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
//! **Projects.** A project is never filed under another, so the board's `no:parent-issue` filter
//! answers every one (494 of the 4,458), beside the tasks and documents filed nowhere. Two things
//! are asked beside it, in the same first request ([`graphql::LISTED_ITEMS`]), because a filter
//! reads an index that can be behind:
//!
//! - the board's newest [`MAX_PAGE_SIZE`] items, by no filter at all, which reads no index: an
//!   item added a moment ago is the last of them;
//! - the newest issues the board-scoped issue search names, because `ProjectV2.items` itself can
//!   be behind on an issue just added — see [`GitHubProjectsSource::board`]. It is read on past
//!   its first page only while a page still names an item the board did not.
//!
//! An item whose parent that index left out is among what the filter answers already.
//!
//! **Documents.** A document is an issue whose metadata slot records a title template, whatever
//! its title, and no filter of a board reads a body. The issue search does, slot included: 4,456
//! of those 4,458 issues answered a search for the slot's own opening words, and the other two
//! hold none. So a listing of documents asks that search ([`graphql::LISTED_DOCUMENTS`]) for the
//! entry's key, and, for what its index left out, for the issues it holds no slot of at all;
//! beside it the board ([`graphql::LISTED_NEWEST`]) answers its drafts, which no search finds,
//! and its newest items by no filter. The two halves are sent side by side, and a hundred issues
//! with their bodies took 3.3 seconds to answer.
//!
//! An issue no search has anything of is told by counting: the board says how many issues it
//! holds and the search how many it does, which agreed on each of six boards on 2027-01-01. When
//! the board holds more than its newest items account for, the whole board is read instead, which
//! is slow and leaves nothing out.
//!
//! **The order.** Each kind keeps the order it had when the whole was read, in which a page of it
//! begins where the last one ended. Projects came from the issue search, the newest first: by when
//! each was created and then by its issue's number, as the search ordered each of the three pairs
//! a public board's 495 held of one second on 2027-01-01. Documents came from the board, in the
//! order they were added to it, which is that of their board items' database ids: it ordered each
//! of the 1,487 items two boards were read for that day, where the times their issues were created
//! misplaced ten.
//!
//! Every row is confirmed by its own parent and sub-issues, or by its own body, so nothing a
//! filter or a search let through is ever reported. What stays unseen until GitHub's index has it
//! is a change to an item that is already there: an older issue recorded as a document, or taken
//! out of its project, in the last moments.
//!
//! **Nothing is cut short in silence.** A board's items have no limit, where its issue search
//! stops at [`SEARCH_RESULT_LIMIT`] results. That is what a project listing used to be read from,
//! and on that same board it answered 102 of the projects there. A search for documents goes on
//! past that limit from the creation time it stopped at. Should the search for projects still be
//! naming items the board left out when it stops, the listing is refused, saying so.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::Poll;

use chrono::{DateTime, SecondsFormat, Utc};
use onetaskgraph_plugin_api::{Cursor, ItemKind, NativeId, SourceError, TitleTemplate};
use serde_json::{Value, json};

use super::{
    BOARD_ITEMS_PAGE_SIZE, BoardKind, ContentKind, GitHubProjectsSource, LISTED_BODY_BATCH,
    LISTED_DETAIL_BATCH, MAX_PAGE_SIZE, NESTED_PAGE_SIZE, Resolved, SubIssues, graphql,
    offset_page, optional_str, optional_time, required_bool, required_str, sub_issue_total,
    title_template, validate_cursor_progress,
};

/// How many results GitHub's issue search answers at most, however many issues match.
pub(super) const SEARCH_RESULT_LIMIT: usize = 1_000;

/// How many requests a listing has under way at once: enough that a page of it waits for one of
/// them and not for each, and few beside the hundred GitHub allows an account.
const SIDE_BY_SIDE: usize = 4;

/// The id of an item of a board, which is not the id of the issue or draft on it.
#[derive(Clone, PartialEq, Eq, Hash)]
struct BoardItemId(String);

/// An item of a board: its id, and its number among every item GitHub holds, which grows as they
/// are added to one.
#[derive(Clone)]
struct BoardItem {
    id: BoardItemId,
    added: u64,
}

/// A board's own node id, by which an issue's memberships name it.
struct BoardId(String);

/// Which kind of item a listing is of.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Listing {
    Projects,
    Documents,
}

/// What a listing found: a row for each of its items, read whole or not yet.
#[derive(Clone, Default)]
pub(super) struct Listed {
    rows: Vec<(Place, Row)>,
}

/// Where an item stands in a listing, the first of them the least.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    /// A project's, the newest first: when its issue was created, and that issue's number.
    Created(Reverse<(DateTime<Utc>, u64)>),
    /// A document's, in the order the board holds: what [`BoardItem::added`] is of its item.
    Added(u64),
}

impl Listed {
    /// The listing holding `rows`, each in its place.
    fn placed(mut rows: Vec<(Place, Row)>) -> Self {
        rows.sort_by(|(at, one), (then, other)| (at, &one.id).cmp(&(then, &other.id)));
        Self { rows }
    }

    /// Put `item`, as this process just wrote it, in place of what was read of it.
    pub(super) fn written(&mut self, item: &Resolved) {
        for (_, row) in self.rows.iter_mut().filter(|(_, row)| row.id == item.id) {
            row.held = Held::Whole(Arc::new(item.clone()));
        }
    }

    /// Forget the item `id`, which this process just deleted.
    pub(super) fn forget(&mut self, id: &NativeId) {
        self.rows.retain(|(_, row)| row.id != *id);
    }
}

#[derive(Clone)]
struct Row {
    id: NativeId,
    held: Held,
    filed: bool,
}

/// What a listing has of one of its items: which item of the board to read it by, or all of it.
#[derive(Clone)]
enum Held {
    Item(BoardItemId),
    Whole(Arc<Resolved>),
}

impl Row {
    fn whole(item: Resolved) -> Self {
        Self {
            id: item.id.clone(),
            filed: item.parent.is_some(),
            held: Held::Whole(Arc::new(item)),
        }
    }
}

/// One item's light fields, before they say whether the listing wants it.
struct Candidate {
    id: NativeId,
    created: DateTime<Utc>,
    content: Content,
}

/// What a board item holds that a listing may be of. A draft is filed nowhere and holds nothing.
#[derive(Clone, Copy)]
enum Content {
    Draft,
    Issue {
        filed: bool,
        sub_issues: u64,
        number: u64,
    },
}

/// What an item's light fields say of whether it is a project.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Listed,
    /// An issue filed nowhere and holding no sub-issue: a project only if its body marks it one.
    OnlyIfMarked,
    Another,
}

/// What a request of light rows answered: each board item, whatever it holds, beside the
/// candidate it is when it is an issue or a draft.
type Rows = Vec<(BoardItem, Option<Candidate>)>;

impl Candidate {
    /// Where a project this issue is stands among them.
    fn place(&self) -> Place {
        let number = match self.content {
            Content::Issue { number, .. } => number,
            Content::Draft => 0,
        };
        Place::Created(Reverse((self.created, number)))
    }
}

impl Listing {
    fn kind(self) -> BoardKind {
        match self {
            Self::Projects => BoardKind::Work(ItemKind::Project),
            Self::Documents => BoardKind::Document,
        }
    }
}

/// What the light fields of `candidate` say of whether it is a project. [`BoardKind::of`] is the
/// rule; a board draft is no project here, as it never was of a listing read from the issue
/// search. A document holding sub-issues of its own is told apart when it is read whole.
fn verdict(candidate: &Candidate) -> Verdict {
    let Content::Issue {
        filed, sub_issues, ..
    } = candidate.content
    else {
        return Verdict::Another;
    };
    match BoardKind::of(None, filed, sub_issues, None) {
        BoardKind::Work(ItemKind::Project) => Verdict::Listed,
        BoardKind::Work(ItemKind::Task) if !filed => Verdict::OnlyIfMarked,
        _ => Verdict::Another,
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

/// The issue or draft `content` shows.
fn candidate(content: &Value) -> Result<Option<Candidate>, SourceError> {
    let content_held = match optional_str(content, "__typename")? {
        Some("DraftIssue") => Content::Draft,
        Some("Issue") => Content::Issue {
            filed: content
                .get("parent")
                .is_some_and(|parent| !parent.is_null()),
            sub_issues: sub_issue_total(content)?,
            number: whole_number(content, "number")?,
        },
        _ => return Ok(None),
    };
    Ok(Some(Candidate {
        id: NativeId(required_str(content, "id")?.to_owned()),
        created: created_at(content)?,
        content: content_held,
    }))
}

/// When GitHub says the issue or draft `content` was created.
fn created_at(content: &Value) -> Result<DateTime<Utc>, SourceError> {
    optional_time(content, "createdAt")?.ok_or_else(|| SourceError::Malformed {
        message: "GitHub answered a listing with no createdAt".into(),
    })
}

fn board_item(node: &Value) -> Result<BoardItem, SourceError> {
    Ok(BoardItem {
        id: BoardItemId(required_str(node, "id")?.to_owned()),
        // A `BigInt`, which GitHub answers as a string.
        added: required_str(node, "fullDatabaseId")?
            .parse()
            .map_err(|error| SourceError::Malformed {
                message: format!("GitHub board item fullDatabaseId is not a number: {error}"),
            })?,
    })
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
            let item = board_item(node)?;
            let content = candidate(node.get("content").unwrap_or(&Value::Null))?;
            Ok((item, content))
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
fn whole_number(value: &Value, name: &str) -> Result<u64, SourceError> {
    value
        .get(name)
        .and_then(Value::as_u64)
        .ok_or_else(|| SourceError::Malformed {
            message: format!("GitHub answered a listing with no whole-number {name}"),
        })
}

/// How many `connection` states under `name`.
fn count(connection: &Value, name: &str) -> Result<usize, SourceError> {
    usize::try_from(whole_number(connection, name)?).map_err(|error| SourceError::Malformed {
        message: format!("GitHub answered a listing with a {name} past counting: {error}"),
    })
}

/// The items a listing has read, in the order they came, and each one's light fields.
#[derive(Default)]
struct Found {
    /// Every board item read, whatever it holds, which is what says a walk has met itself.
    items: HashSet<BoardItemId>,
    /// Every issue and draft read, so one the search names again is not taken for a new one.
    contents: HashSet<NativeId>,
    candidates: Vec<(BoardItem, Candidate)>,
}

impl Found {
    /// Take every one of `rows` not read before.
    fn take(&mut self, rows: Rows) {
        for (item, candidate) in rows {
            if !self.items.insert(item.id.clone()) {
                continue;
            }
            if let Some(candidate) = candidate
                && self.contents.insert(candidate.id.clone())
            {
                self.candidates.push((item, candidate));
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
        let mut placed = self.listed_rows(listing).await?;
        // This process's own writes answer for themselves: one of this kind the rows left out
        // is added, and one written into another kind, or out of where it was filed, is not kept.
        let (made, changed) = (self.created()?.clone(), self.updated()?.clone());
        let of_kind = |item: &Resolved| {
            item.kind == listing.kind()
                && (listing == Listing::Documents || item.content_kind == ContentKind::Issue)
        };
        for written in made.iter().chain(&changed) {
            if let Some(at) = placed.iter().position(|(_, row)| row.id == written.id) {
                if of_kind(written) {
                    placed[at].1 = Row::whole(written.clone());
                } else {
                    placed.remove(at);
                }
            }
        }
        let missing = |placed: &[(Place, Row)], item: &Resolved| {
            of_kind(item) && !placed.iter().any(|(_, row)| row.id == item.id)
        };
        for item in &changed {
            if missing(&placed, item)
                && let Some(place) = self.place(listing, item).await?
            {
                placed.push((place, Row::whole(item.clone())));
                placed = Listed::placed(placed).rows;
            }
        }
        // What it made is newer than all the rest.
        let made: Vec<Row> = made
            .iter()
            .filter(|item| missing(&placed, item))
            .map(|item| Row::whole(item.clone()))
            .collect();
        let held = placed.into_iter().map(|(_, row)| row);
        let mut rows: Vec<Row> = match listing {
            Listing::Projects => made.into_iter().rev().chain(held).collect(),
            Listing::Documents => held.chain(made).collect(),
        };
        rows.retain(|row| belongs(row.filed));
        if let Some(wanted) = wanted {
            let items = self
                .listed_whole(listing, &rows)
                .await?
                .into_iter()
                .filter(|item| wanted(item))
                .collect();
            let page = offset_page(items, offset, limit);
            return Ok((page.items, page.next));
        }
        let page = offset_page(rows, offset, limit);
        Ok((self.listed_whole(listing, &page.items).await?, page.next))
    }

    /// Where `item`, which this process changed and the listing left out, stands in it — or `None`
    /// once it is off the board.
    async fn place(&self, listing: Listing, item: &Resolved) -> Result<Option<Place>, SourceError> {
        if let (Listing::Projects, Some(created), Some(number)) =
            (listing, item.created_at, item.number)
        {
            return Ok(Some(Place::Created(Reverse((created, number)))));
        }
        let read = self
            .items_whole(&[BoardItemId(item.item_id.clone())])
            .await?;
        Ok(read.into_iter().next().map(|(place, _)| place))
    }

    /// Every item of `rows` whole, in order, those not read yet read now and kept for the command.
    /// One GitHub no longer holds, or that is no longer of the listing's kind, is left out.
    async fn listed_whole(
        &self,
        listing: Listing,
        rows: &[Row],
    ) -> Result<Vec<Resolved>, SourceError> {
        let unread: Vec<BoardItemId> = rows
            .iter()
            .filter_map(|row| match &row.held {
                Held::Item(item) => Some(item.clone()),
                Held::Whole(_) => None,
            })
            .collect();
        let read: BTreeMap<NativeId, Resolved> = self
            .items_whole(&unread)
            .await?
            .into_iter()
            .map(|(_, item)| (item.id.clone(), item))
            .collect();
        if let Some(listed) = self.listings()?.get_mut(&listing) {
            for item in read.values() {
                listed.written(item);
            }
        }
        Ok(rows
            .iter()
            .filter_map(|row| match &row.held {
                Held::Item(_) => read.get(&row.id).cloned(),
                Held::Whole(item) => Some(item.as_ref().clone()),
            })
            .filter(|item| item.kind == listing.kind())
            .collect())
    }

    /// The board items `ids` names, each resolved as a read of the board resolves it. An item
    /// taken off the board since is answered as nothing. Each is beside its place on the board.
    async fn items_whole(
        &self,
        ids: &[BoardItemId],
    ) -> Result<Vec<(Place, Resolved)>, SourceError> {
        let shared = json!({"nestedFirst":NESTED_PAGE_SIZE,"duplicates":true});
        let ids: Vec<&str> = ids.iter().map(|id| id.0.as_str()).collect();
        let mut read = Vec::with_capacity(ids.len());
        for node in self
            .listed_nodes(graphql::LISTED_DETAILS, LISTED_DETAIL_BATCH, &ids, &shared)
            .await?
        {
            if let Some(item) = self.resolve(&node)? {
                read.push((Place::Added(board_item(&node)?.added), item));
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
        ids: &[&str],
        shared: &Value,
    ) -> Result<Vec<Value>, SourceError> {
        let batches: Vec<&[&str]> = ids.chunks(slots).collect();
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
                    if required_str(&node, "id")? != *id {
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
    async fn listed_rows(&self, listing: Listing) -> Result<Vec<(Place, Row)>, SourceError> {
        if let Some(listed) = self.listings()?.get(&listing) {
            return Ok(listed.rows.clone());
        }
        // Where a sub-issue is a child, nothing on the board is a project.
        if listing == Listing::Projects && self.sub_issues == SubIssues::Parent {
            return Ok(Vec::new());
        }
        let listed = match listing {
            Listing::Projects => self.find_projects().await?,
            Listing::Documents => self.find_documents().await?,
        };
        let rows = listed.rows.clone();
        self.listings()?.insert(listing, listed);
        Ok(rows)
    }

    /// Every project of the board, the newest first, as the issue search they used to be read from
    /// answers them: see the module documentation for what each part answers.
    async fn find_projects(&self) -> Result<Listed, SourceError> {
        let search = self.board_search(Some(PROJECT_SEARCH));
        let data = self
            .graphql(
                graphql::LISTED_ITEMS,
                json!({"owner":self.owner,"number":self.project_number,"first":MAX_PAGE_SIZE,
                       "filter":UNFILED,"search":search,"type":"ISSUE"}),
            )
            .await?;
        let board = self.listed_board(&data)?;
        let mut found = Found::default();
        self.walk_listed(UNFILED, member(board, "matching")?, &mut found)
            .await?;
        found.take(board_rows(member(board, "newest")?)?);

        let mut rows = Vec::new();
        let mut unmarked = Vec::new();
        for (item, candidate) in &found.candidates {
            let verdict = verdict(candidate);
            if verdict == Verdict::Another {
                continue;
            }
            if verdict == Verdict::OnlyIfMarked {
                unmarked.push(candidate.id.clone());
            }
            rows.push((
                candidate.place(),
                Row {
                    id: candidate.id.clone(),
                    held: Held::Item(item.id.clone()),
                    filed: false,
                },
            ));
        }
        let marked = self.marked_projects(&unmarked).await?;
        let unmarked: HashSet<NativeId> = unmarked.into_iter().collect();
        rows.retain(|(_, row)| !unmarked.contains(&row.id) || marked.contains(&row.id));

        let searched = member(&data, "search")?.clone();
        rows.extend(
            self.left_out_of_the_board(&search, searched, &mut found)
                .await?
                .into_iter()
                .map(|(place, item)| (place, Row::whole(item))),
        );
        Ok(Listed::placed(rows))
    }

    /// Every document of the board: see the module documentation for what each part answers.
    async fn find_documents(&self) -> Result<Listed, SourceError> {
        let newest_first = |qualifiers: &str| {
            let sort = SearchOrder::NewestFirst.sort();
            self.board_search(Some(format!("{qualifiers} {sort}").trim_start()))
        };
        // What a document's body names, whatever its title.
        let titled = format!("\"{}\" in:body", TitleTemplate::METADATA_KEY);
        let (held, searched) = tokio::join!(
            self.graphql(
                graphql::LISTED_NEWEST,
                json!({"owner":self.owner,"number":self.project_number,"first":MAX_PAGE_SIZE,
                       "issues":"is:issue","drafts":DRAFTS}),
            ),
            self.graphql(
                graphql::LISTED_DOCUMENTS,
                json!({"search":newest_first(&titled),"unslotted":newest_first(UNSLOTTED),
                       "indexed":newest_first(""),"type":"ISSUE","first":MAX_PAGE_SIZE,
                       "boardItems":BOARD_ITEMS_PAGE_SIZE}),
            )
        );
        let (held, searched) = (held?, searched?);
        let board = self.listed_board(&held)?;
        let newest = nodes(member(board, "newest")?)?;
        if missing_from_the_search(
            count(member(board, "issues")?, "totalCount")?,
            newest,
            member(&searched, "indexed")?,
        )? {
            return self.documents_of_the_whole_board().await;
        }

        let mut found = Documents::new(BoardId(required_str(board, "id")?.to_owned()));
        for (qualifiers, root) in [(titled.as_str(), "search"), (UNSLOTTED, "unslotted")] {
            self.walk_search(qualifiers, member(&searched, root)?, &mut found)
                .await?;
        }
        for node in newest {
            let item = board_item(node)?;
            self.take_document(
                node.get("content").unwrap_or(&Value::Null),
                Some(item),
                &mut found,
            )?;
        }

        // What no light row tells is read whole: a draft's body, and which item of this board an
        // issue on many boards is.
        let mut drafts = Found::default();
        let first = member(board, "drafts")?;
        drafts.take(board_rows(first)?);
        let mut after = goes_on(first, "hasNextPage", "endCursor", None)?;
        while let Some(from) = after {
            let (rows, next) = self.listed_forward(DRAFTS, &from).await?;
            drafts.take(rows);
            after = next;
        }
        let mut items: Vec<BoardItemId> = drafts
            .candidates
            .into_iter()
            .map(|(item, _)| item.id)
            .collect();
        items.extend(
            self.items_by_ids(&found.elsewhere)
                .await?
                .into_iter()
                .flatten()
                .map(|item| BoardItemId(item.item_id)),
        );
        for (place, item) in self.items_whole(&items).await? {
            if item.kind == BoardKind::Document {
                found
                    .rows
                    .insert(item.id.clone(), (place, Row::whole(item)));
            }
        }
        Ok(Listed::placed(found.rows.into_values().collect()))
    }

    /// The documents a read of the whole board answers, which no search bounds.
    async fn documents_of_the_whole_board(&self) -> Result<Listed, SourceError> {
        let items = self.board().await?.items;
        Ok(Listed {
            rows: items
                .into_iter()
                .filter(|item| item.kind == BoardKind::Document)
                // Read in the board's order already, whose items come before any placed since.
                .zip(0..)
                .map(|(item, at)| (Place::Added(at), Row::whole(item)))
                .collect(),
        })
    }

    /// Put `content` among `found` if its slot records a title template: on the board item
    /// `item` when the board named it, and otherwise on the one of its own that is this board's.
    /// An issue whose memberships name none — the search may still hold one taken off the board —
    /// is no item of it.
    fn take_document(
        &self,
        content: &Value,
        item: Option<BoardItem>,
        found: &mut Documents,
    ) -> Result<(), SourceError> {
        if !["Issue", "DraftIssue"].contains(&optional_str(content, "__typename")?.unwrap_or("")) {
            return Ok(());
        }
        let id = NativeId(required_str(content, "id")?.to_owned());
        if found.rows.contains_key(&id) {
            return Ok(());
        }
        let (_, slot) = self.visible(optional_str(content, "body")?.map(str::to_owned))?;
        if title_template(&id.0, &slot)?.is_none() {
            return Ok(());
        }
        let item = match item {
            Some(item) => item,
            None => {
                let memberships = member(content, "projectItems")?;
                let own = nodes(memberships)?.iter().find(|node| {
                    node.pointer("/project/id").and_then(Value::as_str) == Some(&found.board.0)
                });
                match own {
                    Some(own) => board_item(own)?,
                    None => {
                        if required_bool(member(memberships, "pageInfo")?, "hasNextPage")? {
                            found.elsewhere.push(id);
                        }
                        return Ok(());
                    }
                }
            }
        };
        let filed = content
            .get("parent")
            .is_some_and(|parent| !parent.is_null());
        found.rows.insert(
            id.clone(),
            (
                Place::Added(item.added),
                Row {
                    id,
                    held: Held::Item(item.id),
                    filed,
                },
            ),
        );
        Ok(())
    }

    /// Every issue the board-scoped search for `qualifiers` answers, whose first page, newest
    /// first, is `first`: the rest read from both ends side by side until all it counted are
    /// read or an end has read them all. An end that reaches the search's limit goes on with a
    /// search of its own from the creation time it got to.
    async fn walk_search(
        &self,
        qualifiers: &str,
        first: &Value,
        found: &mut Documents,
    ) -> Result<(), SourceError> {
        let total = count(first, "issueCount")?;
        let mut seen = HashSet::new();
        let mut newest = SearchEnd::new(SearchOrder::NewestFirst);
        let mut oldest = SearchEnd::new(SearchOrder::OldestFirst);
        let mut over = self.take_page(&mut newest, first, &mut seen, found)?;
        while !over && seen.len() < total {
            // One page is enough for what is left, so the other end is left alone.
            if total - seen.len() <= MAX_PAGE_SIZE as usize {
                let page = self.documents_page(qualifiers, &newest).await?;
                over = self.take_page(&mut newest, &page, &mut seen, found)?;
                continue;
            }
            let (ahead, behind) = tokio::join!(
                self.documents_page(qualifiers, &newest),
                self.documents_page(qualifiers, &oldest)
            );
            over = self.take_page(&mut newest, &ahead?, &mut seen, found)?;
            over |= self.take_page(&mut oldest, &behind?, &mut seen, found)?;
        }
        Ok(())
    }

    /// The next page of the search for `qualifiers` from `end`.
    async fn documents_page(
        &self,
        qualifiers: &str,
        end: &SearchEnd,
    ) -> Result<Value, SourceError> {
        let bound = end
            .from
            .map_or_else(String::new, |from| format!(" {}", end.order.from(from)));
        let search = self.board_search(Some(&format!("{qualifiers}{bound} {}", end.order.sort())));
        let data = self
            .graphql(
                graphql::LISTED_DOCUMENTS_PAGE,
                json!({"search":search,"type":"ISSUE","first":MAX_PAGE_SIZE,"after":end.after,
                       "boardItems":BOARD_ITEMS_PAGE_SIZE}),
            )
            .await?;
        Ok(member(&data, "search")?.clone())
    }

    /// Take `page`, which `end` was answered, and say whether `end` has now read all there is.
    fn take_page(
        &self,
        end: &mut SearchEnd,
        page: &Value,
        seen: &mut HashSet<String>,
        found: &mut Documents,
    ) -> Result<bool, SourceError> {
        for node in nodes(page)? {
            seen.insert(required_str(node, "id")?.to_owned());
            end.read += 1;
            end.reached = Some(created_at(node)?);
            self.take_document(node, None, found)?;
        }
        let next = goes_on(page, "hasNextPage", "endCursor", end.after.as_deref())?;
        if next.is_some() {
            end.after = next;
            return Ok(false);
        }
        if end.read < SEARCH_RESULT_LIMIT || count(page, "issueCount")? <= end.read {
            return Ok(true);
        }
        if end.reached == end.from {
            return Err(SourceError::Unavailable {
                message: format!(
                    "GitHub project {}/{} holds more than {SEARCH_RESULT_LIMIT} issues created in \
                     one second, which is where its issue search stops, so this list would be \
                     incomplete; next: name a project, whose documents are read from it",
                    self.owner, self.project_number
                ),
            });
        }
        end.from = end.reached.take();
        end.after = None;
        end.read = 0;
        Ok(false)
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
        let mut seen: HashSet<BoardItemId> = rows.iter().map(|(item, _)| item.id.clone()).collect();
        found.take(rows);
        let mut ahead = goes_on(first, "hasNextPage", "endCursor", None)?;
        let mut behind: Option<String> = None;
        let mut tail: Vec<Rows> = Vec::new();
        while let Some(from) = ahead {
            // One page is enough for what is left, so the other end is left alone.
            if total.saturating_sub(seen.len()) <= MAX_PAGE_SIZE as usize {
                let (rows, next) = self.listed_forward(filter, &from).await?;
                let met = rows.iter().any(|(item, _)| !seen.insert(item.id.clone()));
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
                met |= !seen.insert(item.id.clone());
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
        let ids: Vec<&str> = ids.iter().map(|id| id.0.as_str()).collect();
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
            if kind == Some(ItemKind::Project) && title_template(id, &slot)?.is_none() {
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
        search: &str,
        mut page: Value,
        found: &mut Found,
    ) -> Result<Vec<(Place, Resolved)>, SourceError> {
        let mut left_out = Vec::new();
        let mut rows = 0;
        let mut asked: Option<String> = None;
        loop {
            let results = nodes(&page)?;
            rows += results.len();
            let mut unknown = Vec::new();
            let mut places = BTreeMap::new();
            for node in results {
                if let Some(candidate) = candidate(node)?
                    && verdict(&candidate) != Verdict::Another
                    && found.contents.insert(candidate.id.clone())
                {
                    places.insert(candidate.id.clone(), candidate.place());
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
                    .filter(|item| item.kind == Listing::Projects.kind())
                    .filter_map(|item| Some((places.remove(&item.id)?, item))),
            );
            let matches = count(&page, "issueCount")?;
            let next = goes_on(&page, "hasNextPage", "endCursor", asked.as_deref())?;
            let Some(next) = next else {
                if rows >= SEARCH_RESULT_LIMIT && matches > rows && left_out.len() > before {
                    return Err(SourceError::Unavailable {
                        message: format!(
                            "GitHub project {}/{} is behind on more of its projects than can be read: \
                             its own items left out {} that its issue search names, and that \
                             search stops at {SEARCH_RESULT_LIMIT} of the {matches} it matches, \
                             so this list would be incomplete; next: run the command again once \
                             GitHub has caught up",
                            self.owner,
                            self.project_number,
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
            page = member(&data, "search")?.clone();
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

/// The board filter for what is filed under nothing, as its index has it.
const UNFILED: &str = "no:parent-issue";
/// The board filter for its drafts.
const DRAFTS: &str = "is:draft";
/// The issue search's qualifiers for [`UNFILED`], newest first.
const PROJECT_SEARCH: &str = "no:parent-issue sort:created-desc";
/// The issue search's qualifiers for the issues its index holds no metadata slot of.
const UNSLOTTED: &str = "NOT \"onetaskgraph.metadata\" in:body";

/// The documents a listing has found, each in its place.
struct Documents {
    board: BoardId,
    rows: BTreeMap<NativeId, (Place, Row)>,
    /// Those on more boards than a row names, this one not among the ones it does.
    elsewhere: Vec<NativeId>,
}

impl Documents {
    fn new(board: BoardId) -> Self {
        Self {
            board,
            rows: BTreeMap::new(),
            elsewhere: Vec::new(),
        }
    }
}

/// Which end of a search is read first.
#[derive(Clone, Copy)]
enum SearchOrder {
    NewestFirst,
    OldestFirst,
}

impl SearchOrder {
    /// The search qualifier asking for this order.
    const fn sort(self) -> &'static str {
        match self {
            Self::NewestFirst => "sort:created-desc",
            Self::OldestFirst => "sort:created-asc",
        }
    }

    /// The search qualifier for what this order reaches from an issue created at `reached` on.
    fn from(self, reached: DateTime<Utc>) -> String {
        let reached = reached.to_rfc3339_opts(SecondsFormat::Secs, true);
        match self {
            Self::NewestFirst => format!("created:<={reached}"),
            Self::OldestFirst => format!("created:>={reached}"),
        }
    }
}

/// One end of a search being read from both, and how far it has got.
struct SearchEnd {
    order: SearchOrder,
    /// The creation time its current search begins at, past the limit of the one before.
    from: Option<DateTime<Utc>>,
    after: Option<String>,
    /// How many results its current search has answered, and when the last was created.
    read: usize,
    reached: Option<DateTime<Utc>>,
}

impl SearchEnd {
    const fn new(order: SearchOrder) -> Self {
        Self {
            order,
            from: None,
            after: None,
            read: 0,
            reached: None,
        }
    }
}

/// Whether the board holds an issue the search has nothing of: more issues, by `held`, than the
/// search counts in `indexed`, beyond those of `newest` the search is only yet to hear of.
fn missing_from_the_search(
    held: usize,
    newest: &[Value],
    indexed: &Value,
) -> Result<bool, SourceError> {
    let total = count(indexed, "issueCount")?;
    if held <= total {
        return Ok(false);
    }
    let mut known = HashSet::new();
    let mut oldest: Option<DateTime<Utc>> = None;
    for node in nodes(indexed)? {
        known.insert(required_str(node, "id")?);
        let created = created_at(node)?;
        oldest = Some(oldest.map_or(created, |oldest| oldest.min(created)));
    }
    // Every issue the search holds created after the oldest it named is among those it named.
    let named_all = known.len() >= total;
    let mut unheard = 0;
    for content in newest.iter().filter_map(|node| node.get("content")) {
        if optional_str(content, "__typename")? == Some("Issue")
            && !known.contains(required_str(content, "id")?)
        {
            let created = created_at(content)?;
            if named_all || oldest.is_none_or(|oldest| created > oldest) {
                unheard += 1;
            }
        }
    }
    Ok(held > total + unheard)
}

/// What `value` answers under `name`, or the refusal its absence is.
fn member<'a>(value: &'a Value, name: &str) -> Result<&'a Value, SourceError> {
    value.get(name).ok_or_else(|| SourceError::Malformed {
        message: format!("GitHub answered a listing with no {name}"),
    })
}
