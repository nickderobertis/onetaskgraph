//! A project read whole in one request, and a comment added to a document by one update that
//! says whether the document is still the one this host read.
//!
//! **What shows a change.** The time a body was last edited shows a body, and the board item's
//! time its status and every other field. Nothing shows a title, whether an issue is open, a
//! dependency, an item added or removed, or a comment, so [`graphql::PLAN_LIGHT`] asks for those
//! outright; and nothing shows a label or an option a person renamed, so it asks what each one
//! held is called now. An item is taken from what this host holds only when every one of those
//! is as it was, and it is refetched whole otherwise.
//!
//! **A time is trusted only once it has settled** ([`change_token::SETTLED`]): GitHub's times
//! are whole seconds, so an item changed within a minute of being read may change again in the
//! second it was read, at the very time held. Such an item is asked for whole in the same
//! request as the rest.
//!
//! **A document is held by its body's time and its title alone**, because an approval is a
//! comment on it, which moves the issue's own time and its card's: everything else of it — its
//! labels, its origin, its comments — is asked for outright, and a document just approved is
//! not fetched again.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use onetaskgraph_plugin_api::{
    CommentBody, DependencyEdge, DependencyEndpoint, DependencyKind, Document, DocumentComment,
    ItemKind, Label, NativeId, SeenComment, SeenDocument, SourceError, Task, WholeOf, WholeProject,
    WrittenBy,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{
    BOARD_ITEMS_PAGE_SIZE, BoardKind, GitHubProjectsSource, MAX_PAGE_SIZE, NESTED_PAGE_SIZE,
    ORIGIN_FIELD, ORIGIN_KEY, PLAN_PAGE_SIZE, PRIORITY_FIELD, Resolved, SERVED_AT, STATUS_FIELD,
    SubIssues, change_token, comment_from, comment_page, document_far_end, graphql, labels,
    next_cursor, optional_str, optional_time, related_kind, required_bool, required_str,
    unresolvable_node, validate_cursor_progress, written_by,
};

/// The most slots one read is asked with: past it a project is read whole instead.
const MOST_SLOTS: usize = 100;
/// How many moved items one request asks for, which bounds what one answer carries.
const MOVED_BATCH: usize = 25;

/// What this source keeps of a whole read beside the records themselves:
/// [`WholeProject::context`].
#[derive(Debug, Default, Serialize, Deserialize)]
struct Context {
    /// The node id of this board.
    board: String,
    /// Every item GitHub listed, the project among them, by its id.
    items: BTreeMap<String, Marked>,
    /// Every issue outside the project something in it is blocked by, by its id.
    fars: BTreeMap<String, Far>,
}

/// What an item was when it was read, and what it was read as.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Marked {
    kind: Kind,
    #[serde(flatten)]
    mark: Mark,
}

/// Everything that tells whether an item has moved since it was read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Mark {
    title: String,
    /// When its body was last edited; `None` for one never edited.
    edited: Option<DateTime<Utc>>,
    updated: DateTime<Utc>,
    standing: Standing,
    /// Each of its cards, with when it last changed.
    cards: Vec<(String, DateTime<Utc>)>,
    /// The `Status` option and the `Priority` option it sits in, each by id and name.
    options: [Option<(String, String)>; 2],
    blockers: Vec<String>,
    settled: Settled,
}

/// Whether an issue is open, as GitHub answers its `state` and its `stateReason`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Standing {
    Open,
    /// Closed, for the reason GitHub gives in its own word, where it gives one.
    Closed(Option<String>),
}

impl Standing {
    fn of(state: Option<&str>, reason: Option<&str>) -> Self {
        // As the resolver reads it: an open issue's reason says how it came to be reopened.
        if state == Some("CLOSED") {
            Self::Closed(reason.map(str::to_owned))
        } else {
            Self::Open
        }
    }
}

/// How much of an item can be told by its times, when it was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Settled {
    /// Nothing: its body was edited too shortly before.
    Nothing,
    /// Its body alone.
    Body,
    /// All of it, and its mark is the whole of what its times are of.
    Whole,
}

/// What an item of the project is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Project,
    Task,
    Document,
    /// An issue filed under the project that is not on this board, and so is none of its work.
    OffBoard,
}

/// An issue outside the project, by what its kind turns on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Far {
    kind: ItemKind,
    edited: Option<DateTime<Utc>>,
    parent: Option<String>,
    sub_issues: u64,
    settled: bool,
}

/// One item of the project being put together.
struct Item {
    mark: Mark,
    record: Record,
}

/// What an item is read as. Work carries the edges recorded in its body, which follow its
/// native ones.
enum Record {
    Project(onetaskgraph_plugin_api::Project, Vec<DependencyEdge>),
    Task(Task, Vec<DependencyEdge>),
    Document(Document),
    OffBoard,
}

impl Record {
    const fn kind(&self) -> Kind {
        match self {
            Self::Project(..) => Kind::Project,
            Self::Task(..) => Kind::Task,
            Self::Document(_) => Kind::Document,
            Self::OffBoard => Kind::OffBoard,
        }
    }
}

/// A project being put together: its items in GitHub's order, the project first, and the
/// comments of every one that may be a document.
#[derive(Default)]
struct Gathered {
    board: String,
    order: Vec<String>,
    items: BTreeMap<String, Item>,
    comments: BTreeMap<String, Vec<DocumentComment>>,
    fars: BTreeMap<String, Far>,
}

fn malformed(message: impl Into<String>) -> SourceError {
    SourceError::Malformed {
        message: message.into(),
    }
}

fn nodes<'a>(value: &'a Value, pointer: &str) -> Result<&'a Vec<Value>, SourceError> {
    value
        .pointer(pointer)
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(format!("GitHub project read has no {pointer}")))
}

/// Whether every one of `times` lies far enough before the answer `node` came in that no later
/// change can share its second. An answer that does not say when it was served, or a time it
/// leaves out, says nothing.
fn settled(
    node: &Value,
    times: impl IntoIterator<Item = Option<DateTime<Utc>>>,
) -> Result<bool, SourceError> {
    let Some(served) = optional_time(node, SERVED_AT)? else {
        return Ok(false);
    };
    Ok(times
        .into_iter()
        .all(|time| time.is_some_and(|time| change_token::settled(time, time, served))))
}

/// The time `field` of `node`, which GitHub always gives.
fn required_time(node: &Value, field: &str) -> Result<DateTime<Utc>, SourceError> {
    optional_time(node, field)?
        .ok_or_else(|| malformed(format!("GitHub response is missing the time {field}")))
}

/// The option a `PlanValue` names, by its id and its name.
fn option(value: &Value) -> Option<(String, String)> {
    Some((
        value.get("optionId")?.as_str()?.to_owned(),
        value.get("name")?.as_str()?.to_owned(),
    ))
}

/// An issue as a `PlanItem` answers it, in the shape the resolver reads one: each board field
/// asked for by name as a page of the card's values.
fn reshaped(node: &Value) -> Result<Value, SourceError> {
    let mut issue = node.clone();
    let cards = issue
        .pointer_mut("/projectItems/nodes")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| malformed("GitHub issue projectItems.nodes is not an array"))?;
    for card in cards {
        let values: Vec<Value> = ["status", "priority", "origin"]
            .iter()
            .filter_map(|field| card.get(*field))
            .filter(|value| value.get("field").is_some())
            .cloned()
            .collect();
        card["fieldValues"] = json!({"nodes": values, "pageInfo": {"hasNextPage": false}});
    }
    // Its far ends are ids alone here, which the resolver would read as whole ones.
    if let Some(issue) = issue.as_object_mut() {
        issue.remove("blockedBy");
    }
    Ok(issue)
}

/// The edges of `id`: to each of `blockers`, whose kinds `kinds` gives, then `recorded`.
fn edges(
    id: &str,
    near: ItemKind,
    blockers: &[String],
    kinds: &BTreeMap<String, ItemKind>,
    recorded: Vec<DependencyEdge>,
) -> Result<Vec<DependencyEdge>, SourceError> {
    blockers
        .iter()
        .map(|far| {
            let kind = kinds
                .get(far)
                .ok_or_else(|| malformed(format!("GitHub answered nothing of issue {far}")))?;
            Ok(DependencyEdge {
                from: DependencyEndpoint::from_native(NativeId(id.to_owned()), near),
                to: DependencyEndpoint::from_native(NativeId(far.clone()), *kind),
                kind: DependencyKind::Blocks,
            })
        })
        .chain(recorded.into_iter().map(Ok))
        .collect()
}

impl GitHubProjectsSource {
    /// Everything of the project `of` names, `held` standing for what of it has not moved.
    pub(super) async fn read_whole(
        &self,
        of: WholeOf<'_>,
        held: Option<&WholeProject>,
    ) -> Result<Option<WholeProject>, SourceError> {
        // A source whose sub-issues are child tasks holds no project, and one reading assignees
        // pages them per item, which no read here does.
        if self.sub_issues == SubIssues::Parent || self.assignees {
            return Ok(None);
        }
        let held = held.and_then(|held| {
            let context: Context = serde_json::from_value(held.context.clone()).ok()?;
            Some((held, context))
        });
        let gathered = match (&held, of) {
            (Some((held, context)), WholeOf::Project(id)) if held.project.id == *id => {
                match self.light(held, context).await? {
                    Some(gathered) => Some(gathered),
                    None => self.whole(of).await?,
                }
            }
            _ => self.whole(of).await?,
        };
        let Some(mut gathered) = gathered else {
            return Ok(None);
        };
        self.know_fars(&mut gathered).await?;
        self.assembled(gathered)
    }

    /// Every item and every body, asked for at once.
    async fn whole(&self, of: WholeOf<'_>) -> Result<Option<Gathered>, SourceError> {
        let (mut document, mut id, project) = match of {
            WholeOf::Project(id) => (graphql::PLAN_WHOLE, id.0.clone(), "/node"),
            WholeOf::Document(id) => (graphql::PLAN_OF_DOCUMENT, id.0.clone(), "/node/project"),
        };
        let mut project = project;
        let mut gathered = Gathered::default();
        let mut after: Option<String> = None;
        loop {
            let mut variables = plan_variables();
            variables.insert("id".into(), json!(id));
            variables.insert("planFirst".into(), json!(PLAN_PAGE_SIZE));
            variables.insert("after".into(), json!(after));
            let data = match self.graphql(document, Value::Object(variables)).await {
                Ok(data) => data,
                Err(error) if unresolvable_node(&error) => return Ok(None),
                Err(error) => return Err(error),
            };
            let Some(root) = data
                .pointer(project)
                .filter(|node| node.get("id").is_some())
            else {
                return Ok(None);
            };
            let viewer = viewer(&data)?;
            if gathered.order.is_empty() {
                self.gather(&mut gathered, root, viewer, true).await?;
            }
            for node in nodes(root, "/subIssues/nodes")? {
                self.gather(&mut gathered, node, viewer, false).await?;
            }
            let Some(next) = next_cursor(&root["subIssues"])? else {
                return Ok(Some(gathered));
            };
            validate_cursor_progress(after.as_deref(), &next.0)?;
            after = Some(next.0);
            // Every later page is asked of the project itself, whatever named it first.
            id = required_str(root, "id")?.to_owned();
            (document, project) = (graphql::PLAN_WHOLE, "/node");
        }
    }

    /// Take one item answered whole into `gathered`, its comments with it.
    async fn gather(
        &self,
        gathered: &mut Gathered,
        node: &Value,
        viewer: &str,
        root: bool,
    ) -> Result<(), SourceError> {
        let id = required_str(node, "id")?.to_owned();
        let item = self.item(node, root).await?;
        if gathered.board.is_empty()
            && let Some(board) = self.board_of(node)?
        {
            gathered.board = board;
        }
        if item.record.kind() == Kind::Document && node.get("comments").is_some() {
            let comments = self.comments_of(node, &id, viewer).await?;
            gathered.comments.insert(id.clone(), comments);
        }
        if !gathered.items.contains_key(&id) {
            gathered.order.push(id.clone());
        }
        gathered.items.insert(id, item);
        Ok(())
    }

    /// The node id of this board, as a card of `node` on it names it.
    fn board_of(&self, node: &Value) -> Result<Option<String>, SourceError> {
        self.board_entry(nodes(node, "/projectItems/nodes")?)
            .map(|card| {
                required_str(card.get("project").unwrap_or(&Value::Null), "id").map(str::to_owned)
            })
            .transpose()
    }

    /// Every comment of the document `id`, the first page as `node` carries it.
    async fn comments_of(
        &self,
        node: &Value,
        id: &str,
        viewer: &str,
    ) -> Result<Vec<DocumentComment>, SourceError> {
        let mut comments = Vec::new();
        let mut page = comment_page(node, id, None)?;
        loop {
            comments.extend(
                page.items
                    .into_iter()
                    .map(|comment| written_by(comment, viewer)),
            );
            let Some(after) = page.next else {
                return Ok(comments);
            };
            let data = self
                .graphql(
                    graphql::ISSUE_COMMENTS,
                    json!({"id": id, "first": MAX_PAGE_SIZE, "after": after.0}),
                )
                .await?;
            page = comment_page(&data["node"], id, Some(&after.0))?;
        }
    }

    /// One item as an answer carrying it whole gives it.
    async fn item(&self, node: &Value, root: bool) -> Result<Item, SourceError> {
        let id = required_str(node, "id")?;
        let resolved = self.resolve_issue_as(&reshaped(node)?, false).await?;
        let cards = nodes(node, "/projectItems/nodes")?;
        let own = self.board_entry(cards);
        let blocked = node
            .get("blockedBy")
            .ok_or_else(|| malformed(format!("GitHub issue {id} has no blockedBy")))?;
        let more_blockers = required_bool(&blocked["pageInfo"], "hasNextPage")?;
        let blockers = if more_blockers {
            self.native_dependency_ids(&NativeId(id.to_owned())).await?
        } else {
            nodes(blocked, "/nodes")?
                .iter()
                .map(|far| required_str(far, "id").map(str::to_owned))
                .collect::<Result<_, _>>()?
        };
        let edited = optional_time(node, "lastEditedAt")?;
        let updated = required_time(node, "updatedAt")?;
        let cards: Vec<(String, DateTime<Utc>)> = cards
            .iter()
            .map(|card| {
                Ok((
                    required_str(card, "id")?.to_owned(),
                    required_time(card, "updatedAt")?,
                ))
            })
            .collect::<Result<_, SourceError>>()?;
        // A card past the page this read carries is one whose time it does not show, and so is a
        // blocker.
        let shown =
            !more_blockers && !required_bool(&node["projectItems"]["pageInfo"], "hasNextPage")?;
        let times = std::iter::once(Some(updated)).chain(cards.iter().map(|(_, at)| Some(*at)));
        let settled = if !settled(node, [edited.or(optional_time(node, "createdAt")?)])? {
            Settled::Nothing
        } else if shown && self::settled(node, times)? {
            Settled::Whole
        } else {
            Settled::Body
        };
        let mark = Mark {
            title: required_str(node, "title")?.to_owned(),
            edited,
            updated,
            standing: Standing::of(
                optional_str(node, "state")?,
                optional_str(node, "stateReason")?,
            ),
            options: ["status", "priority"].map(|field| own.and_then(|card| option(&card[field]))),
            blockers,
            settled,
            cards,
        };
        let record = match resolved {
            Some(resolved) => self.recorded_as(&resolved, root)?,
            None => Record::OffBoard,
        };
        Ok(Item { mark, record })
    }

    /// What `resolved` is in its project: the record this source reports it as, with the edges
    /// recorded in its body.
    fn recorded_as(&self, resolved: &Resolved, root: bool) -> Result<Record, SourceError> {
        let recorded = |near| {
            DependencyEdge::recorded(&resolved.slot, &resolved.id, near, &self.name, Some(near))
                .map_err(malformed)
        };
        Ok(match resolved.kind {
            BoardKind::Document => Record::Document(Document {
                version: None,
                ..resolved.document()
            }),
            BoardKind::Work(ItemKind::Project) if root => Record::Project(
                onetaskgraph_plugin_api::Project {
                    version: None,
                    ..resolved.project()
                },
                recorded(ItemKind::Project)?,
            ),
            BoardKind::Work(_) => Record::Task(
                Task {
                    version: None,
                    ..resolved.task()?
                },
                recorded(ItemKind::Task)?,
            ),
        })
    }

    /// What `held` still holds of its project, and whole what has moved since — or `None` when
    /// it holds too much to ask about in one request, or too little of use.
    async fn light(
        &self,
        held: &WholeProject,
        context: &Context,
    ) -> Result<Option<Gathered>, SourceError> {
        let documents: Vec<&str> = held
            .documents
            .iter()
            .map(|document| document.id.as_str())
            .collect();
        let labels: BTreeMap<&str, &Label> = held
            .tasks
            .iter()
            .flat_map(|task| &task.labels)
            .chain(&held.project.labels)
            .map(|label| (label.id.as_str(), label))
            .collect();
        // Asked for whole beside the rest: its times prove nothing, so nothing held of it does.
        let unsettled: Vec<&str> = context
            .items
            .iter()
            .filter(|(_, held)| match held.kind {
                Kind::Document => held.mark.settled == Settled::Nothing,
                _ => held.mark.settled != Settled::Whole,
            })
            .map(|(id, _)| id.as_str())
            .collect();
        let slots = documents.len() + labels.len() + context.fars.len() + unsettled.len();
        if slots > MOST_SLOTS || context.board.is_empty() {
            return Ok(None);
        }
        let held_items = context.items.len();
        let first = if held_items > PLAN_PAGE_SIZE as usize {
            MAX_PAGE_SIZE
        } else {
            PLAN_PAGE_SIZE
        };
        let label_ids: Vec<&str> = labels.keys().copied().collect();
        let far_ids: Vec<&str> = context.fars.keys().map(String::as_str).collect();
        let mut gathered = Gathered {
            board: context.board.clone(),
            ..Gathered::default()
        };
        let mut listed: Vec<(String, Value)> = Vec::new();
        let mut asked: Option<Value> = None;
        let mut after: Option<String> = None;
        loop {
            let mut variables = plan_variables();
            variables.insert("id".into(), json!(held.project.id));
            variables.insert("board".into(), json!(context.board));
            for (at, held) in ["statusHeld", "priorityHeld"].into_iter().enumerate() {
                let sits = |held: &Marked| held.mark.options[at].is_some();
                variables.insert(held.into(), json!(context.items.values().any(sits)));
            }
            variables.insert("planFirst".into(), json!(first));
            variables.insert("after".into(), json!(after));
            // Asked once, with the first page: a later one is of the items alone.
            let whole = after.is_none() && !(documents.is_empty() && unsettled.is_empty());
            if !whole {
                // GitHub refuses a variable nothing asked for uses.
                variables.retain(|name, _| !["first", "originField"].contains(&name.as_str()));
            }
            if after.is_none() {
                slotted(&mut variables, "document", &documents);
                slotted(&mut variables, "label", &label_ids);
                slotted(&mut variables, "far", &far_ids);
                slotted(&mut variables, "item", &unsettled);
            }
            let data = match self
                .graphql(graphql::PLAN_LIGHT, Value::Object(variables))
                .await
            {
                Ok(data) => data,
                // One id held is gone, and GitHub refuses the whole request for it.
                Err(error) if unresolvable_node(&error) => return Ok(None),
                Err(error) => return Err(error),
            };
            let Some(root) = data.get("node").filter(|node| node.get("id").is_some()) else {
                return Ok(None);
            };
            if listed.is_empty() {
                listed.push((required_str(root, "id")?.to_owned(), root.clone()));
            }
            for node in nodes(root, "/subIssues/nodes")? {
                listed.push((required_str(node, "id")?.to_owned(), node.clone()));
            }
            let next = next_cursor(&root["subIssues"])?;
            asked.get_or_insert(data);
            let Some(next) = next else { break };
            validate_cursor_progress(after.as_deref(), &next.0)?;
            after = Some(next.0);
        }
        let asked = asked.expect("one answer was read");
        let viewer = viewer(&asked)?;
        let slot = |name: &str, at: usize| {
            asked
                .get(format!("{name}{at}"))
                .filter(|node| node.get("id").is_some())
        };
        let options = options(&asked["board"])?;
        let renamed: BTreeMap<&str, Option<Label>> = label_ids
            .iter()
            .enumerate()
            .map(|(at, id)| Ok((*id, slot("label", at).map(label_of).transpose()?)))
            .collect::<Result<_, SourceError>>()?;
        for (at, id) in far_ids.iter().enumerate() {
            let was = &context.fars[*id];
            if let Some(node) = slot("far", at)
                && was.settled
                && far(node, was.kind)?.is_some_and(|now| {
                    (&now.edited, &now.parent, now.sub_issues)
                        == (&was.edited, &was.parent, was.sub_issues)
                })
            {
                gathered.fars.insert((*id).to_owned(), was.clone());
            }
        }
        let fresh: BTreeMap<&str, &Value> = unsettled
            .iter()
            .enumerate()
            .filter_map(|(at, id)| Some((*id, slot("item", at)?)))
            .collect();
        let answered: BTreeMap<&str, &Value> = documents
            .iter()
            .enumerate()
            .filter_map(|(at, id)| Some((*id, slot("document", at)?)))
            .collect();
        let was = Held::of(held);
        let mut moved = Vec::new();
        for (id, node) in &listed {
            let root = *id == held.project.id.0;
            if let Some(whole) = fresh.get(id.as_str()) {
                self.gather(&mut gathered, whole, viewer, root).await?;
                continue;
            }
            let kept = match context.items.get(id).map(|held| (&held.mark, held.kind)) {
                Some((mark, Kind::Document)) => match answered.get(id.as_str()) {
                    Some(now) => {
                        let kept = self.kept_document(&was, id, mark, node, now)?;
                        if kept.is_some() {
                            let comments = self.comments_of(now, id, viewer).await?;
                            gathered.comments.insert(id.clone(), comments);
                        }
                        kept
                    }
                    None => None,
                },
                Some((mark, kind)) => was.kept(id, kind, mark, node, &options, &renamed)?,
                None => None,
            };
            gathered.order.push(id.clone());
            match kept {
                Some(item) => {
                    gathered.items.insert(id.clone(), item);
                }
                None => moved.push(id.as_str()),
            }
        }
        for batch in moved.chunks(MOVED_BATCH) {
            let mut variables = plan_variables();
            slotted(&mut variables, "item", batch);
            let data = self
                .graphql(graphql::PLAN_MOVED, Value::Object(variables))
                .await?;
            let viewer = super::whole::viewer(&data)?;
            for (at, id) in batch.iter().enumerate() {
                // An item gone since it was listed is in no project now.
                if let Some(node) = data
                    .get(format!("item{at}"))
                    .filter(|node| node.get("id").is_some())
                {
                    let root = *id == held.project.id.0;
                    let item = self.item(node, root).await?;
                    if item.record.kind() == Kind::Document {
                        let comments = self.comments_of(node, id, viewer).await?;
                        gathered.comments.insert((*id).to_owned(), comments);
                    }
                    gathered.items.insert((*id).to_owned(), item);
                }
            }
        }
        Ok(Some(gathered))
    }

    /// The document `id` as it is held, with everything but its body and its title as `now`
    /// answers it — or `None` when its body or its title has moved, or it has left the board.
    fn kept_document(
        &self,
        was: &Held<'_>,
        id: &str,
        mark: &Mark,
        node: &Value,
        now: &Value,
    ) -> Result<Option<Item>, SourceError> {
        let cards = nodes(now, "/projectItems/nodes")?;
        let (Some(document), Some(card)) = (was.documents.get(id), self.board_entry(cards)) else {
            return Ok(None);
        };
        if optional_str(node, "title")? != Some(mark.title.as_str())
            || optional_time(node, "e")? != mark.edited
            || required_bool(&now["labels"]["pageInfo"], "hasNextPage")?
        {
            return Ok(None);
        }
        let mut document = (*document).clone();
        document.labels = labels(now)?;
        document.updated_at = optional_time(now, "updatedAt")?;
        document.metadata.remove(ORIGIN_KEY);
        if let Some(origin) = card
            .pointer("/origin/text")
            .and_then(Value::as_str)
            .filter(|origin| !origin.is_empty())
        {
            document
                .metadata
                .insert(ORIGIN_KEY.to_owned(), json!(origin));
        }
        Ok(Some(Item {
            mark: Mark {
                updated: required_time(now, "updatedAt")?,
                ..mark.clone()
            },
            record: Record::Document(document),
        }))
    }

    /// Learn the kind of every issue outside the project that something in it is blocked by and
    /// `gathered` does not know yet, together.
    async fn know_fars(&self, gathered: &mut Gathered) -> Result<(), SourceError> {
        let wanted: BTreeSet<String> = gathered
            .items
            .values()
            .filter(|item| matches!(item.record, Record::Project(..) | Record::Task(..)))
            .flat_map(|item| &item.mark.blockers)
            .filter(|far| !gathered.items.contains_key(*far))
            .cloned()
            .collect();
        gathered.fars.retain(|far, _| wanted.contains(far));
        let unknown: Vec<&str> = wanted
            .iter()
            .filter(|far| !gathered.fars.contains_key(*far))
            .map(String::as_str)
            .collect();
        for batch in unknown.chunks(MOVED_BATCH) {
            let mut variables = Map::new();
            slotted(&mut variables, "unknown", batch);
            let data = self
                .graphql(graphql::PLAN_MOVED, Value::Object(variables))
                .await?;
            for (at, id) in batch.iter().enumerate() {
                let node = &data[format!("unknown{at}")];
                let known = far(node, related_kind(node, self.sub_issues)?)?
                    .ok_or_else(|| malformed(format!("GitHub answered nothing of issue {id}")))?;
                gathered.fars.insert((*id).to_owned(), known);
            }
        }
        Ok(())
    }

    /// `gathered` as the contract carries it, or `None` when its first item is no project of
    /// this board.
    fn assembled(&self, gathered: Gathered) -> Result<Option<WholeProject>, SourceError> {
        let Gathered {
            board,
            order,
            mut items,
            mut comments,
            fars,
        } = gathered;
        let mut kinds: BTreeMap<String, ItemKind> = fars
            .iter()
            .map(|(id, far)| (id.clone(), far.kind))
            .collect();
        let mut documents_here = BTreeSet::new();
        for (id, item) in &items {
            match item.record.kind() {
                Kind::Project => {
                    kinds.insert(id.clone(), ItemKind::Project);
                }
                Kind::Document => {
                    documents_here.insert(id.clone());
                }
                // An issue off this board is still filed under the project, which makes it work.
                Kind::Task | Kind::OffBoard => {
                    kinds.insert(id.clone(), ItemKind::Task);
                }
            }
        }
        let mut project = None;
        let (mut tasks, mut documents) = (Vec::new(), Vec::new());
        let (mut edged, mut marks) = (BTreeMap::new(), BTreeMap::new());
        let mut said = BTreeMap::new();
        let mut context = Context {
            board,
            items: BTreeMap::new(),
            fars,
        };
        for id in order {
            let Some(Item { mark, record }) = items.remove(&id) else {
                continue;
            };
            let native = NativeId(id.clone());
            let kind = record.kind();
            let mut edged_as = |near, recorded| {
                if let Some(far) = mark
                    .blockers
                    .iter()
                    .find(|far| documents_here.contains(*far))
                {
                    return Err(document_far_end(far));
                }
                edged.insert(
                    native.clone(),
                    edges(&id, near, &mark.blockers, &kinds, recorded)?,
                );
                Ok(())
            };
            match record {
                Record::Project(held, recorded) => {
                    edged_as(ItemKind::Project, recorded)?;
                    project = Some(held);
                }
                Record::Task(task, recorded) => {
                    edged_as(ItemKind::Task, recorded)?;
                    tasks.push(task);
                }
                Record::Document(document) => {
                    if mark.settled != Settled::Nothing {
                        marks.insert(native.clone(), seen_mark(&mark.title, mark.edited));
                    }
                    said.insert(native, comments.remove(&id).unwrap_or_default());
                    documents.push(document);
                }
                Record::OffBoard => {}
            }
            context.items.insert(id, Marked { kind, mark });
        }
        let Some(project) = project else {
            return Ok(None);
        };
        // Only what names this project as its own is filed here, as every listing has it.
        tasks.retain(|task| task.project.as_ref() == Some(&project.id));
        documents.retain(|document| document.project.as_ref() == Some(&project.id));
        Ok(Some(WholeProject {
            project,
            tasks,
            documents,
            edges: edged,
            comments: said,
            marks,
            context: serde_json::to_value(context)
                .map_err(|error| malformed(format!("a project's context: {error}")))?,
        }))
    }

    /// Add one comment to the document `document` by one update, whose answer says whether the
    /// document is still the one `mark` was read from, or answers it.
    pub(super) async fn comment_seen(
        &self,
        document: &NativeId,
        body: &CommentBody,
        mark: Option<&Value>,
    ) -> Result<SeenComment, SourceError> {
        let input = json!({"subjectId": document.0, "body": body.as_str()});
        let data = match mark {
            Some(_) => {
                self.graphql(graphql::ADD_COMMENT_SEEN, json!({"input": input}))
                    .await?
            }
            None => {
                let mut variables = plan_variables();
                variables.remove("first");
                variables.insert("input".into(), input);
                self.graphql(graphql::ADD_COMMENT_READ, Value::Object(variables))
                    .await?
            }
        };
        self.remember_commented(document)?;
        let answered = |pointer: &str, what: &str| {
            data.pointer(pointer)
                .filter(|value| !value.is_null())
                .ok_or_else(|| malformed(format!("GitHub comment addition returned no {what}")))
        };
        let subject = answered("/addComment/subject", "subject")?;
        if required_str(subject, "id")? != document.0 {
            return Err(malformed(
                "GitHub comment addition answered about another issue",
            ));
        }
        let comment = DocumentComment {
            comment: comment_from(answered("/addComment/commentEdge/node", "comment")?)?,
            // The account the token signs in as is who GitHub records as its author.
            written_by: WrittenBy::ThisSource,
        };
        let document = match mark {
            Some(mark) => {
                let edited = optional_time(subject, "lastEditedAt")?;
                if seen_mark(required_str(subject, "title")?, edited) == *mark {
                    SeenDocument::Unmoved
                } else {
                    SeenDocument::Moved
                }
            }
            None => match self.item(subject, false).await?.record {
                Record::Document(document) => SeenDocument::Whole(Box::new(document)),
                // No longer a document here, which is another than the one that was read.
                _ => SeenDocument::Moved,
            },
        };
        Ok(SeenComment { comment, document })
    }
}

/// What a held project holds, by id.
struct Held<'a> {
    project: &'a onetaskgraph_plugin_api::Project,
    tasks: BTreeMap<&'a str, &'a Task>,
    documents: BTreeMap<&'a str, &'a Document>,
    edges: &'a BTreeMap<NativeId, Vec<DependencyEdge>>,
}

impl<'a> Held<'a> {
    fn of(held: &'a WholeProject) -> Self {
        Self {
            project: &held.project,
            tasks: held
                .tasks
                .iter()
                .map(|task| (task.id.as_str(), task))
                .collect(),
            documents: held
                .documents
                .iter()
                .map(|document| (document.id.as_str(), document))
                .collect(),
            edges: &held.edges,
        }
    }

    /// The project or the task `id` as it is held, with what blocks it as `node` answers it —
    /// or `None` when anything else of it has moved.
    fn kept(
        &self,
        id: &str,
        kind: Kind,
        mark: &Mark,
        node: &Value,
        options: &BTreeMap<String, String>,
        renamed: &BTreeMap<&str, Option<Label>>,
    ) -> Result<Option<Item>, SourceError> {
        let cards: Vec<(&str, DateTime<Utc>)> = nodes(node, "/p/n")?
            .iter()
            .map(|card| Ok((required_str(card, "id")?, required_time(card, "u")?)))
            .collect::<Result<_, SourceError>>()?;
        let named = mark
            .options
            .iter()
            .flatten()
            .all(|(id, name)| options.get(id) == Some(name));
        let moved = optional_str(node, "title")? != Some(mark.title.as_str())
            || optional_time(node, "e")? != mark.edited
            || required_time(node, "u")? != mark.updated
            || Standing::of(optional_str(node, "s")?, optional_str(node, "r")?) != mark.standing
            || !cards
                .iter()
                .copied()
                .eq(mark.cards.iter().map(|(id, at)| (id.as_str(), *at)))
            || !named
            || required_bool(&node["b"]["i"], "hasNextPage")?;
        if moved {
            return Ok(None);
        }
        let relabelled = |labels: &[Label]| -> Option<Vec<Label>> {
            labels
                .iter()
                .map(|label| renamed.get(label.id.as_str()).cloned().flatten())
                .collect()
        };
        // What its body records follows what the board says blocks it.
        let recorded = || {
            self.edges
                .get(&NativeId(id.to_owned()))?
                .get(mark.blockers.len()..)
                .map(<[DependencyEdge]>::to_vec)
        };
        let record = match kind {
            Kind::Project => relabelled(&self.project.labels)
                .zip(recorded())
                .filter(|_| self.project.id.0 == id)
                .map(|(labels, recorded)| {
                    let project = onetaskgraph_plugin_api::Project {
                        labels,
                        ..self.project.clone()
                    };
                    Record::Project(project, recorded)
                }),
            Kind::Task => self.tasks.get(id).and_then(|task| {
                let labels = relabelled(&task.labels)?;
                let task = Task {
                    labels,
                    ..(*task).clone()
                };
                Some(Record::Task(task, recorded()?))
            }),
            // Held by its body's time alone, which `kept_document` compares.
            Kind::Document => None,
            Kind::OffBoard => Some(Record::OffBoard),
        };
        let Some(record) = record else {
            return Ok(None);
        };
        Ok(Some(Item {
            mark: Mark {
                blockers: nodes(node, "/b/n")?
                    .iter()
                    .map(|far| required_str(far, "id").map(str::to_owned))
                    .collect::<Result<_, _>>()?,
                ..mark.clone()
            },
            record,
        }))
    }
}

/// The variables every read of a whole project binds.
fn plan_variables() -> Map<String, Value> {
    [
        ("first", json!(MAX_PAGE_SIZE)),
        ("nestedFirst", json!(NESTED_PAGE_SIZE)),
        ("boardItems", json!(BOARD_ITEMS_PAGE_SIZE)),
        ("duplicates", json!(true)),
        ("statusField", json!(STATUS_FIELD)),
        ("priorityField", json!(PRIORITY_FIELD)),
        ("originField", json!(ORIGIN_FIELD)),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value))
    .collect()
}

/// Bind a slot called `name` to each of `ids`.
fn slotted(variables: &mut Map<String, Value>, name: &str, ids: &[&str]) {
    for (at, id) in ids.iter().enumerate() {
        variables.insert(format!("{name}{at}"), json!(id));
    }
}

/// The login the token signs in as, as an answer says it.
fn viewer(data: &Value) -> Result<&str, SourceError> {
    required_str(data.get("viewer").unwrap_or(&Value::Null), "login")
}

/// What each option of the board's `Status` and `Priority` fields is called now, by its id.
fn options(board: &Value) -> Result<BTreeMap<String, String>, SourceError> {
    ["status", "priority"]
        .iter()
        .filter_map(|field| board.pointer(&format!("/{field}/options"))?.as_array())
        .flatten()
        .map(|option| {
            Ok((
                required_str(option, "id")?.to_owned(),
                required_str(option, "name")?.to_owned(),
            ))
        })
        .collect()
}

fn label_of(node: &Value) -> Result<Label, SourceError> {
    let one = json!({"labels": {"nodes": [node]}});
    labels(&one)?
        .pop()
        .ok_or_else(|| malformed("GitHub answered no label"))
}

/// An issue outside the project as `node` answers it, of `kind`; `None` for one that is not
/// there.
fn far(node: &Value, kind: ItemKind) -> Result<Option<Far>, SourceError> {
    if node.get("id").is_none() {
        return Ok(None);
    }
    let edited = optional_time(node, "lastEditedAt")?;
    Ok(Some(Far {
        kind,
        edited,
        parent: optional_str(node.get("parent").unwrap_or(&Value::Null), "id")?.map(str::to_owned),
        sub_issues: super::sub_issue_total(node)?,
        settled: settled(node, [edited.or(optional_time(node, "createdAt")?)])?,
    }))
}

/// What a document is told from another reading of it by.
fn seen_mark(title: &str, edited: Option<DateTime<Utc>>) -> Value {
    json!({"title": title, "edited": edited})
}
