//! Which projects, or which documents, a board holds when no project narrows the question —
//! found without reading the whole board.
//!
//! **What is asked.** A page of a board's items is slow for what it carries of each item — its
//! body above all — and not for how many items it names. Measured on a public board of 4,458
//! items on 2027-01-01: a page of 100 items took 4.4 seconds with every field this source
//! reports, 3.1 with the body alone, and 1.2 with only the ids, title, parent and sub-issue
//! count a kind is told by. So the rows of a listing are found first, by those few fields, and
//! the rest is read for the rows a caller's page holds.
//!
//! **Which rows GitHub is asked for.** A document is an item whose title begins
//! [`DESIGN_TITLE_PREFIX`](super::DESIGN_TITLE_PREFIX), which the board's own filter answers
//! (`title:"DESIGN: *"`, 714 of the 4,458). A project is never filed under another, so the
//! board's `no:parent-issue` filter answers every one (494 of them), beside the tasks and
//! documents filed nowhere.
//!
//! **What an index is behind on.** Each of those filters reads an index, so three things are
//! asked beside it, in the same first request ([`graphql::LISTED_ITEMS`]):
//!
//! - the items that index left out. `no:parent-issue` holds them already, being every item the
//!   index has no parent for; for a title it is the bucket `-title:*`, every item it has none for;
//! - the board's newest [`MAX_PAGE_SIZE`] items, by no filter at all, which reads no index: an
//!   item added a moment ago is the last of them;
//! - the newest issues the board-scoped issue search names, because `ProjectV2.items` itself can
//!   be behind on an issue just added — see [`GitHubProjectsSource::board`]. It is read on past
//!   its first page only while a page still names an item the board did not.
//!
//! Every row is confirmed by its own title, parent and sub-issues, so nothing a filter let
//! through is ever reported. What stays unseen until GitHub's index has it is a change to an item
//! that is already there: an older item renamed into a document, or taken out of its project, in
//! the last moments.
//!
//! **Nothing is cut short in silence.** A board's items have no limit, where its issue search
//! stops at [`SEARCH_RESULT_LIMIT`] results. That is what a project listing used to be read from,
//! and on that same board it answered 102 of the projects there. Should the search still be
//! naming items the board left out when it stops, the listing is refused, saying so.

use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::task::Poll;

use onetaskgraph_plugin_api::{Cursor, ItemKind, NativeId, SourceError};
use serde_json::{Value, json};

use super::{
    BoardKind, ContentKind, DESIGN_TITLE_PREFIX, GitHubProjectsSource, LISTED_BODY_BATCH,
    LISTED_DETAIL_BATCH, MAX_PAGE_SIZE, NESTED_PAGE_SIZE, Resolved, SubIssues, graphql,
    offset_page, optional_str, required_bool, required_str, sub_issue_total,
    validate_cursor_progress,
};

/// How many results GitHub's issue search answers at most, however many issues match.
pub(super) const SEARCH_RESULT_LIMIT: usize = 1_000;

/// How many requests a listing has under way at once: enough that a page of it waits for one of
/// them and not for each, and few beside the hundred GitHub allows an account.
const SIDE_BY_SIDE: usize = 4;

/// Which kind of item a listing is of.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Listing {
    Projects,
    Documents,
}

/// What a listing found before reading any item of it whole: its rows, and the items it had to
/// read whole to find them, or has read whole for a page of them since.
#[derive(Clone, Default)]
pub(super) struct Listed {
    rows: Vec<Row>,
    whole: BTreeMap<NativeId, Resolved>,
}

impl Listed {
    /// Put `item`, as this process just wrote it, in place of what was read of it.
    pub(super) fn written(&mut self, item: &Resolved) {
        if self.rows.iter().any(|row| row.id == item.id) {
            self.whole.insert(item.id.clone(), item.clone());
        }
    }

    /// Forget the item `id`, which this process just deleted.
    pub(super) fn forget(&mut self, id: &NativeId) {
        self.rows.retain(|row| row.id != *id);
        self.whole.remove(id);
    }
}

/// One item as a listing first reads it: what tells its kind, and how to read it whole.
#[derive(Clone)]
pub(super) struct Row {
    id: NativeId,
    /// Its board item's id, when the board itself named it rather than the issue search.
    item: Option<String>,
    filed: bool,
}

/// One item's light fields, before they say whether the listing wants it.
struct Candidate {
    id: NativeId,
    /// Its board item's id, when the board itself named it rather than the issue search.
    item: Option<String>,
    title: String,
    content: Content,
}

/// What a board item holds that a listing may be of. A draft is filed nowhere and holds nothing.
#[derive(Clone, Copy)]
enum Content {
    Draft,
    Issue { filed: bool, sub_issues: u64 },
}

/// What an item's light fields say of whether it is of the listing's kind.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Listed,
    /// An issue filed nowhere and holding no sub-issue: a project only if its body marks it one.
    OnlyIfMarked,
    Another,
}

/// What a request of light rows answered: each node's own id, whatever it holds, beside the
/// candidate it is when it is an issue or a draft.
type Rows = Vec<(String, Option<Candidate>)>;

impl Listing {
    fn kind(self) -> BoardKind {
        match self {
            Self::Projects => BoardKind::Work(ItemKind::Project),
            Self::Documents => BoardKind::Document,
        }
    }

    /// The board filter answering a superset of this kind, as its index has them.
    fn filter(self) -> String {
        match self {
            Self::Projects => "no:parent-issue".to_owned(),
            Self::Documents => format!("title:\"{DESIGN_TITLE_PREFIX}*\""),
        }
    }

    /// The issue search's qualifiers for the same, newest first.
    fn search(self) -> String {
        match self {
            Self::Projects => "no:parent-issue sort:created-desc".to_owned(),
            Self::Documents => format!(
                "in:title \"{}\" sort:created-desc",
                DESIGN_TITLE_PREFIX.trim_end()
            ),
        }
    }

    /// [`BoardKind::of`] is the rule; a board draft is no project here, as it never was of a
    /// listing read from the issue search.
    fn verdict(self, candidate: &Candidate) -> Verdict {
        let (filed, sub_issues) = match candidate.content {
            Content::Draft => (false, 0),
            Content::Issue { filed, sub_issues } => (filed, sub_issues),
        };
        match (
            self,
            BoardKind::of(&candidate.title, filed, sub_issues, None),
            candidate.content,
        ) {
            (Self::Documents, BoardKind::Document, _)
            | (Self::Projects, BoardKind::Work(ItemKind::Project), Content::Issue { .. }) => {
                Verdict::Listed
            }
            (
                Self::Projects,
                BoardKind::Work(ItemKind::Task),
                Content::Issue { filed: false, .. },
            ) => Verdict::OnlyIfMarked,
            _ => Verdict::Another,
        }
    }
}

/// Every one of `futures` driven at once, answered in the order given.
async fn side_by_side<F: Future>(futures: Vec<F>) -> Vec<F::Output> {
    let mut running: Vec<Option<Pin<Box<F>>>> = futures
        .into_iter()
        .map(|future| Some(Box::pin(future)))
        .collect();
    let mut answers: Vec<Option<F::Output>> = running.iter().map(|_| None).collect();
    std::future::poll_fn(|context| {
        for (slot, answer) in running.iter_mut().zip(&mut answers) {
            if let Some(future) = slot
                && let Poll::Ready(value) = future.as_mut().poll(context)
            {
                *answer = Some(value);
                *slot = None;
            }
        }
        if running.iter().any(Option::is_some) {
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    })
    .await;
    answers.into_iter().flatten().collect()
}

/// The issue or draft `content` shows, on the board item `item` when the board named it.
fn candidate(content: &Value, item: Option<&str>) -> Result<Option<Candidate>, SourceError> {
    let content_held = match optional_str(content, "__typename")? {
        Some("DraftIssue") => Content::Draft,
        Some("Issue") => Content::Issue {
            filed: content
                .get("parent")
                .is_some_and(|parent| !parent.is_null()),
            sub_issues: sub_issue_total(content)?,
        },
        _ => return Ok(None),
    };
    Ok(Some(Candidate {
        id: NativeId(required_str(content, "id")?.to_owned()),
        item: item.map(str::to_owned),
        title: required_str(content, "title")?.to_owned(),
        content: content_held,
    }))
}

/// The nodes of `connection`, which GitHub answers as an array.
fn nodes(connection: &Value) -> Result<&Vec<Value>, SourceError> {
    connection
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| SourceError::Malformed {
            message: "GitHub listing nodes is not an array".into(),
        })
}

/// The board items of `connection`, each told by its light fields.
fn board_rows(connection: &Value) -> Result<Rows, SourceError> {
    nodes(connection)?
        .iter()
        .map(|node| {
            let item = required_str(node, "id")?;
            let content = node.get("content").unwrap_or(&Value::Null);
            Ok((item.to_owned(), candidate(content, Some(item))?))
        })
        .collect()
}

/// Where `connection` goes on, by its `pageInfo` members `more` and `at` — held to a cursor that
/// is not the one it was asked from.
fn goes_on(
    connection: &Value,
    more: &str,
    at: &str,
    asked: Option<&str>,
) -> Result<Option<String>, SourceError> {
    let info = connection
        .get("pageInfo")
        .ok_or_else(|| SourceError::Malformed {
            message: "GitHub listing connection has no pageInfo".into(),
        })?;
    if !required_bool(info, more)? {
        return Ok(None);
    }
    let next = required_str(info, at)?;
    validate_cursor_progress(asked, next)?;
    Ok(Some(next.to_owned()))
}

/// A whole number GitHub states under `name`.
fn count(connection: &Value, name: &str) -> Result<usize, SourceError> {
    connection
        .get(name)
        .and_then(Value::as_u64)
        .and_then(|count| usize::try_from(count).ok())
        .ok_or_else(|| SourceError::Malformed {
            message: format!("GitHub listing connection has no whole-number {name}"),
        })
}

/// The items a listing has read, in the order they came, and each one's light fields.
#[derive(Default)]
struct Found {
    /// Every board item read, whatever it holds, which is what says a walk has met itself.
    items: HashSet<String>,
    /// Every issue and draft read, so one the search names again is not taken for a new one.
    contents: HashSet<NativeId>,
    candidates: Vec<Candidate>,
}

impl Found {
    /// Take every one of `rows` not read before.
    fn take(&mut self, rows: Rows) {
        for (item, candidate) in rows {
            if !self.items.insert(item) {
                continue;
            }
            if let Some(candidate) = candidate
                && self.contents.insert(candidate.id.clone())
            {
                self.candidates.push(candidate);
            }
        }
    }
}

impl GitHubProjectsSource {
    /// One page of the board's projects or documents: of those `belongs` admits by whether they
    /// are filed under a project, the ones `wanted` keeps — every one, for none — from `offset`,
    /// at most `limit` of them.
    ///
    /// The rows are found once a command, and each item is read whole only when a page holds it.
    /// A `wanted` decides by more of an item than its kind, so it reads every one whole first.
    pub(super) async fn listed_page(
        &self,
        listing: Listing,
        belongs: impl Fn(bool) -> bool,
        wanted: Option<&(dyn Fn(&Resolved) -> bool + Sync)>,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<Resolved>, Option<Cursor>), SourceError> {
        let mut rows = self.listed_rows(listing).await?;
        // This process's own writes answer for themselves: one of this kind the rows left out
        // is added, and one written into another kind, or out of where it was filed, is not kept.
        let mut own: BTreeMap<NativeId, Resolved> = BTreeMap::new();
        for written in self.created()?.iter().chain(self.updated()?.iter()) {
            own.insert(written.id.clone(), written.clone());
        }
        for written in own.values() {
            let of_kind = written.kind == listing.kind()
                && (listing == Listing::Documents || written.content_kind == ContentKind::Issue);
            match rows.iter().position(|row| row.id == written.id) {
                Some(at) if of_kind => rows[at].filed = written.parent.is_some(),
                Some(at) => {
                    rows.remove(at);
                }
                None if of_kind => rows.push(Row {
                    id: written.id.clone(),
                    item: Some(written.item_id.clone()),
                    filed: written.parent.is_some(),
                }),
                None => {}
            }
        }
        rows.retain(|row| belongs(row.filed));
        if let Some(wanted) = wanted {
            let items = self
                .listed_whole(listing, &rows, &own)
                .await?
                .into_iter()
                .filter(|item| wanted(item))
                .collect();
            let page = offset_page(items, offset, limit);
            return Ok((page.items, page.next));
        }
        let page = offset_page(rows, offset, limit);
        Ok((
            self.listed_whole(listing, &page.items, &own).await?,
            page.next,
        ))
    }

    /// Every item of `rows` whole, in order: as this process wrote it, as it was read already in
    /// this command, or read now. One GitHub no longer holds, or that is no longer of the
    /// listing's kind, is left out.
    async fn listed_whole(
        &self,
        listing: Listing,
        rows: &[Row],
        own: &BTreeMap<NativeId, Resolved>,
    ) -> Result<Vec<Resolved>, SourceError> {
        let held = self
            .listings()?
            .get(&listing)
            .map(|listed| listed.whole.clone())
            .unwrap_or_default();
        let mut whole: BTreeMap<&NativeId, Resolved> = BTreeMap::new();
        let mut items = Vec::new();
        for row in rows {
            match (own.get(&row.id).or_else(|| held.get(&row.id)), &row.item) {
                (Some(item), _) => {
                    whole.insert(&row.id, item.clone());
                }
                (None, Some(item)) => items.push(item.clone()),
                // A row only the search named was read whole when it was found.
                (None, None) => {}
            }
        }
        let read = self.items_whole(&items).await?;
        if let Some(listed) = self.listings()?.get_mut(&listing) {
            for item in &read {
                listed.whole.insert(item.id.clone(), item.clone());
            }
        }
        let read: BTreeMap<NativeId, Resolved> = read
            .into_iter()
            .map(|item| (item.id.clone(), item))
            .collect();
        Ok(rows
            .iter()
            .filter_map(|row| whole.remove(&row.id).or_else(|| read.get(&row.id).cloned()))
            .filter(|item| item.kind == listing.kind())
            .collect())
    }

    /// The board items `ids` names, each resolved as a read of the board resolves it. An item
    /// taken off the board since is answered as nothing.
    async fn items_whole(&self, ids: &[String]) -> Result<Vec<Resolved>, SourceError> {
        let shared = json!({"nestedFirst":NESTED_PAGE_SIZE,"duplicates":true});
        let mut read = Vec::with_capacity(ids.len());
        for node in self
            .listed_nodes(graphql::LISTED_DETAILS, LISTED_DETAIL_BATCH, ids, &shared)
            .await?
        {
            if let Some(item) = self.resolve(&node)? {
                read.push(item);
            }
        }
        Ok(read)
    }

    /// Every node `ids` names that GitHub still holds, in order, read by `document` — `slots` of
    /// them to a request, each with the variables of `shared` — with [`SIDE_BY_SIDE`] requests
    /// under way at once.
    async fn listed_nodes(
        &self,
        document: &str,
        slots: usize,
        ids: &[String],
        shared: &Value,
    ) -> Result<Vec<Value>, SourceError> {
        let batches: Vec<&[String]> = ids.chunks(slots).collect();
        let mut read = Vec::with_capacity(ids.len());
        for together in batches.chunks(SIDE_BY_SIDE) {
            let asked = together
                .iter()
                .map(|batch| {
                    let mut variables = shared.as_object().cloned().unwrap_or_default();
                    for slot in 0..slots {
                        let id = batch.get(slot).unwrap_or(&batch[0]);
                        variables.insert(format!("id{slot}"), json!(id));
                        variables.insert(format!("send{slot}"), json!(slot < batch.len()));
                    }
                    self.graphql(document, Value::Object(variables))
                })
                .collect();
            for (data, batch) in side_by_side(asked).await.into_iter().zip(together) {
                let mut data = data?;
                for (slot, id) in batch.iter().enumerate() {
                    let node = data
                        .get_mut(format!("i{slot}"))
                        .map(Value::take)
                        .ok_or_else(|| SourceError::Malformed {
                            message: format!("GitHub answered a listing with no item for {id}"),
                        })?;
                    if node.is_null() {
                        continue;
                    }
                    if required_str(&node, "id")? != id {
                        return Err(SourceError::Malformed {
                            message: format!("GitHub answered another item when asked for {id}"),
                        });
                    }
                    read.push(node);
                }
            }
        }
        Ok(read)
    }

    /// Every project or document of the board, by its light fields, found once a command.
    async fn listed_rows(&self, listing: Listing) -> Result<Vec<Row>, SourceError> {
        if let Some(listed) = self.listings()?.get(&listing) {
            return Ok(listed.rows.clone());
        }
        // Where a sub-issue is a child, nothing on the board is a project.
        if listing == Listing::Projects && self.sub_issues == SubIssues::Parent {
            return Ok(Vec::new());
        }
        let listed = self.find_listed(listing).await?;
        let rows = listed.rows.clone();
        self.listings()?.insert(listing, listed);
        Ok(rows)
    }

    async fn find_listed(&self, listing: Listing) -> Result<Listed, SourceError> {
        let filter = listing.filter();
        let search = self.board_search(Some(&listing.search()));
        let data = self
            .graphql(
                graphql::LISTED_ITEMS,
                json!({"owner":self.owner,"number":self.project_number,"first":MAX_PAGE_SIZE,
                       "filter":filter,"unindexed":UNTITLED,
                       "bucketed":listing == Listing::Documents,"search":search,"type":"ISSUE"}),
            )
            .await?;
        let board = self.listed_board(&data)?;
        let member = |name: &str| {
            board.get(name).ok_or_else(|| SourceError::Malformed {
                message: format!("GitHub listing answered no {name} items"),
            })
        };
        let mut found = Found::default();
        self.walk_listed(&filter, member("matching")?, &mut found)
            .await?;
        if listing == Listing::Documents {
            let unindexed = member("unindexed")?;
            found.take(board_rows(unindexed)?);
            let mut after = goes_on(unindexed, "hasNextPage", "endCursor", None)?;
            while let Some(from) = after {
                let (rows, next) = self.listed_forward(UNTITLED, &from).await?;
                found.take(rows);
                after = next;
            }
        }
        found.take(board_rows(member("newest")?)?);

        let mut listed = Listed::default();
        let mut unmarked = Vec::new();
        for candidate in &found.candidates {
            let verdict = listing.verdict(candidate);
            if verdict == Verdict::Another {
                continue;
            }
            if verdict == Verdict::OnlyIfMarked {
                unmarked.push(candidate.id.clone());
            }
            listed.rows.push(Row {
                id: candidate.id.clone(),
                item: candidate.item.clone(),
                filed: matches!(candidate.content, Content::Issue { filed: true, .. }),
            });
        }
        let marked = self.marked_projects(&unmarked).await?;
        listed
            .rows
            .retain(|row| !unmarked.contains(&row.id) || marked.contains(&row.id));

        let searched = data
            .get("search")
            .cloned()
            .ok_or_else(|| SourceError::Malformed {
                message: "GitHub listing answered no search".into(),
            })?;
        for item in self
            .left_out_of_the_board(listing, &search, searched, &mut found)
            .await?
        {
            listed.rows.push(Row {
                id: item.id.clone(),
                item: None,
                filed: item.parent.is_some(),
            });
            listed.whole.insert(item.id.clone(), item);
        }
        Ok(listed)
    }

    /// The board an answer of light rows names, or the refusal its absence is.
    fn listed_board<'a>(&self, data: &'a Value) -> Result<&'a Value, SourceError> {
        data.pointer("/listedItems/projectV2")
            .filter(|value| !value.is_null())
            .ok_or_else(|| SourceError::Refused {
                message: format!(
                    "GitHub project {}/{} was not found or is not visible to the token",
                    self.owner, self.project_number
                ),
            })
    }

    /// Every item `filter` answers, whose first page is `first`: the rest walked from both ends
    /// side by side until the two meet, which takes half the time of one walk and no more
    /// requests. Taken in the board's own order.
    async fn walk_listed(
        &self,
        filter: &str,
        first: &Value,
        found: &mut Found,
    ) -> Result<(), SourceError> {
        let total = count(first, "totalCount")?;
        let rows = board_rows(first)?;
        let mut seen: HashSet<String> = rows.iter().map(|(item, _)| item.clone()).collect();
        found.take(rows);
        let mut ahead = goes_on(first, "hasNextPage", "endCursor", None)?;
        let mut behind: Option<String> = None;
        let mut tail: Vec<Rows> = Vec::new();
        while let Some(from) = ahead {
            // One page is enough for what is left, so the other end is left alone.
            if total.saturating_sub(seen.len()) <= MAX_PAGE_SIZE as usize {
                let (rows, next) = self.listed_forward(filter, &from).await?;
                let met = rows.iter().any(|(item, _)| !seen.insert(item.clone()));
                found.take(rows);
                ahead = next.filter(|_| !met);
                continue;
            }
            let (forward, back) = tokio::join!(
                self.listed_forward(filter, &from),
                self.listed_backward(filter, behind.as_deref())
            );
            let ((rows, next), (back, before)) = (forward?, back?);
            let mut met = false;
            for (item, _) in rows.iter().chain(&back) {
                met |= !seen.insert(item.clone());
            }
            found.take(rows);
            tail.push(back);
            ahead = next.filter(|_| !met && before.is_some());
            behind = before;
        }
        for rows in tail.into_iter().rev() {
            found.take(rows);
        }
        Ok(())
    }

    /// One page of light rows `filter` answers after `after`, and where the next begins.
    async fn listed_forward(
        &self,
        filter: &str,
        after: &str,
    ) -> Result<(Rows, Option<String>), SourceError> {
        let data = self
            .graphql(
                graphql::LISTED_FORWARD,
                json!({"owner":self.owner,"number":self.project_number,"filter":filter,
                       "first":MAX_PAGE_SIZE,"after":after}),
            )
            .await?;
        let items = self.listed_items(&data)?;
        Ok((
            board_rows(items)?,
            goes_on(items, "hasNextPage", "endCursor", Some(after))?,
        ))
    }

    /// One page of light rows `filter` answers before `before` — its last page, before none — and
    /// where the page before it ends.
    async fn listed_backward(
        &self,
        filter: &str,
        before: Option<&str>,
    ) -> Result<(Rows, Option<String>), SourceError> {
        let data = self
            .graphql(
                graphql::LISTED_BACKWARD,
                json!({"owner":self.owner,"number":self.project_number,"filter":filter,
                       "first":MAX_PAGE_SIZE,"before":before}),
            )
            .await?;
        let items = self.listed_items(&data)?;
        Ok((
            board_rows(items)?,
            goes_on(items, "hasPreviousPage", "startCursor", before)?,
        ))
    }

    fn listed_items<'a>(&self, data: &'a Value) -> Result<&'a Value, SourceError> {
        self.listed_board(data)?
            .get("items")
            .ok_or_else(|| SourceError::Malformed {
                message: "GitHub listing page has no items".into(),
            })
    }

    /// Which of the issues `ids` — each filed nowhere and holding no sub-issue — carry the
    /// marker that makes them a project, which only their bodies say.
    async fn marked_projects(&self, ids: &[NativeId]) -> Result<HashSet<NativeId>, SourceError> {
        let ids: Vec<String> = ids.iter().map(|id| id.0.clone()).collect();
        let mut marked = HashSet::new();
        for node in self
            .listed_nodes(graphql::LISTED_BODIES, LISTED_BODY_BATCH, &ids, &json!({}))
            .await?
        {
            let id = required_str(&node, "id")?;
            let (_, slot) = self.visible(optional_str(&node, "body")?.map(str::to_owned))?;
            let kind =
                ItemKind::from_metadata(&slot).map_err(|message| SourceError::Malformed {
                    message: format!("GitHub issue {id}: {message}"),
                })?;
            if kind == Some(ItemKind::Project) {
                marked.insert(NativeId(id.to_owned()));
            }
        }
        Ok(marked)
    }

    /// The items of this board the issue search names and no read of its items did, newest
    /// first, from the search's first page `page` on — until a page names none.
    ///
    /// # Errors
    ///
    /// Refuses the listing when the search stopped at [`SEARCH_RESULT_LIMIT`] results while its
    /// last page was still naming such an item, because what lies past them cannot be read.
    async fn left_out_of_the_board(
        &self,
        listing: Listing,
        search: &str,
        mut page: Value,
        found: &mut Found,
    ) -> Result<Vec<Resolved>, SourceError> {
        let mut left_out = Vec::new();
        let mut rows = 0;
        let mut asked: Option<String> = None;
        loop {
            let results = nodes(&page)?;
            rows += results.len();
            let mut unknown = Vec::new();
            for node in results {
                if let Some(candidate) = candidate(node, None)?
                    && listing.verdict(&candidate) != Verdict::Another
                    && found.contents.insert(candidate.id.clone())
                {
                    unknown.push(candidate.id);
                }
            }
            if unknown.is_empty() {
                return Ok(left_out);
            }
            // Read by its own id, and kept only when it says itself that it is on this board: the
            // index may still name one taken off it.
            let before = left_out.len();
            left_out.extend(
                self.items_by_ids(&unknown)
                    .await?
                    .into_iter()
                    .flatten()
                    .filter(|item| item.kind == listing.kind()),
            );
            let matches = count(&page, "issueCount")?;
            let next = goes_on(&page, "hasNextPage", "endCursor", asked.as_deref())?;
            let Some(next) = next else {
                if rows >= SEARCH_RESULT_LIMIT && matches > rows && left_out.len() > before {
                    return Err(SourceError::Unavailable {
                        message: format!(
                            "GitHub project {}/{} is behind on more of its {}s than can be read: \
                             its own items left out {} that its issue search names, and that \
                             search stops at {SEARCH_RESULT_LIMIT} of the {matches} it matches, \
                             so this list would be incomplete; next: run the command again once \
                             GitHub has caught up",
                            self.owner,
                            self.project_number,
                            listing.kind().describes(),
                            left_out.len(),
                        ),
                    });
                }
                return Ok(left_out);
            };
            let data = self
                .graphql(
                    graphql::LISTED_SEARCH,
                    json!({"search":search,"type":"ISSUE","first":MAX_PAGE_SIZE,"after":next}),
                )
                .await?;
            page = data
                .get("search")
                .cloned()
                .ok_or_else(|| SourceError::Malformed {
                    message: "GitHub listing answered no search".into(),
                })?;
            asked = Some(next);
        }
    }

    /// What each listing of this command found, or the refusal a poisoned lock is.
    pub(super) fn listings(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, BTreeMap<Listing, Listed>>, SourceError> {
        self.listings.lock().map_err(|_| SourceError::Unavailable {
            message: "this source's listing of the board was left inconsistent by an earlier \
                      failure; next: run the command again"
                .into(),
        })
    }
}

/// The board filter for the items whose title GitHub's index does not hold. `no:title` is no
/// filter GitHub knows, and answers the whole board.
const UNTITLED: &str = "-title:*";
