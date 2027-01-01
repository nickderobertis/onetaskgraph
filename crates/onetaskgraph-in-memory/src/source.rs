//! The source itself and the factory that builds one.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use chrono::Utc;
use onetaskgraph_plugin_api::{
    Asset, AssetName, AssetPayload, AssetUpload, AssetUploads, AssetWrite, AssetsWritten,
    Capabilities, Comment, CommentBody, CommentOrigin, Cursor, DependencyEdge, DependencyEndpoint,
    DependencySupport, Direction, Document, DocumentQuery, Health, HeldVersion, ItemKind,
    ItemWrite, Label, LinkTypes, MetadataKey, NativeId, NewComment, Page, PageRequest,
    ParentAnswer, ParentWrite, Priority, Project, ProjectFilter, ProjectQuery, Relations,
    SecretResolver, SourceError, SourceName, SourcePlugin, Status, StatusCategory, Task, TaskQuery,
    TaskRef, TaskSource, TaskUpdate, TaskUpdateOutcome, TextFields, TextQuery, TitleTemplate,
    UpdatedField, Visibility, WriteSupport, WriteTarget, asset_sha256, assetless, commentless,
    documentless, read_content, relinked, serve_asset_references, unwritable, unwritable_field,
};
use schemars::{Schema, schema_for};

use crate::config::{CapabilityConfig, HeldComment, InMemoryConfig};
use crate::filter::{labels_match, status_matches, text_matches};

/// The plugin kind an `in-memory` source's `plugin:` field names.
pub const KIND: &str = "in-memory";

/// The factory for [`InMemorySource`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Plugin;

impl SourcePlugin for Plugin {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn config_schema(&self) -> Schema {
        schema_for!(InMemoryConfig)
    }

    fn build(
        &self,
        name: &SourceName,
        config: &serde_json::Value,
        _secrets: &dyn SecretResolver,
    ) -> Result<Box<dyn TaskSource>, SourceError> {
        let config: InMemoryConfig =
            serde_json::from_value(config.clone()).map_err(|error| SourceError::Config {
                message: format!("source {name}: {error}"),
            })?;
        // Shape is all serde checked; InMemorySource::new refuses the rest, and names
        // the source this configuration block belongs to.
        InMemorySource::new(config)
            .map(|source| Box::new(source) as Box<dyn TaskSource>)
            .map_err(|error| match error {
                SourceError::Config { message } => SourceError::Config {
                    message: format!("source {name}: {message}"),
                },
                other => other,
            })
    }
}

/// The work this source serves, which a write to it changes.
///
/// Separate from the capability block on purpose: what a source *declares* is fixed by
/// the configuration that built it and never moves, while the work behind it does. One
/// mutex over the work alone means a read of the declaration never contends with a write,
/// and means no lock is ever held while the declaration is being consulted.
#[derive(Debug, Default)]
struct Held {
    tasks: Vec<Task>,
    projects: Vec<Project>,
    documents: Vec<Document>,
    /// Every task's comments, in the order they were written, each beside its task.
    comments: Vec<HeldComment>,
    labels: Vec<Label>,
    task_dependencies: Vec<DependencyEdge>,
    project_dependencies: Vec<DependencyEdge>,
    /// Each task's parent, by the child's id.
    parents: BTreeMap<NativeId, NativeId>,
    /// Every record's image assets, each beside the record it belongs to.
    assets: Vec<HeldAsset>,
    /// Every asset's bytes this source was ever sent, by SHA-256: what it serves at each URL.
    ///
    /// Addressed by content, as a hosted destination's uploads are, so a write that reuses an
    /// upload by its digest — a copy undone, putting back what a record held before — finds
    /// the bytes it names even after the record itself was given others.
    blobs: BTreeMap<Digest, Vec<u8>>,
    /// Each document a write in progress holds, as it read when the hold was taken: what a
    /// held metadata write of it is compared with, under this mutex, before it writes.
    document_holds: BTreeMap<NativeId, Document>,
}

impl Held {
    /// The change token of `task` as this source holds it: the SHA-256 of its fields, its
    /// comments and its forward edges, so any write to any of them moves it, and a token read
    /// twice off an untouched task is the same.
    fn version_of(&self, task: &Task) -> String {
        let fields = Task {
            version: None,
            ..task.clone()
        };
        let comments: Vec<&Comment> = self
            .comments
            .iter()
            .filter(|comment| comment.task == task.id)
            .map(|comment| &comment.comment)
            .collect();
        let edges: Vec<&DependencyEdge> = self
            .task_dependencies
            .iter()
            .filter(|edge| edge.from == task.id)
            .collect();
        // A parent moves the token; a task with none is spelled exactly as before parents
        // existed, so its token is unchanged.
        let bytes = match self.parents.get(&task.id) {
            None => serde_json::to_vec(&(fields, comments, edges)),
            Some(parent) => serde_json::to_vec(&(fields, comments, edges, parent)),
        }
        .expect("a task, its comments and its edges serialise");
        format!("{VERSION_PREFIX}{}", asset_sha256(&bytes))
    }

    /// `task`, carrying the token this source gives it, and its content as a read answers it —
    /// the `## Links` section the engine rendered stripped.
    fn versioned(&self, task: Task) -> Task {
        let version = Some(self.version_of(&task));
        let content = read_content(task.content, &task.metadata);
        Task {
            version,
            content,
            ..task
        }
    }

    /// The relations of the task `id`, as this source holds them.
    fn relations(&self, id: &NativeId) -> Option<Relations> {
        let task = self.tasks.iter().find(|task| &task.id == id)?.clone();
        let children = self
            .parents
            .iter()
            .filter(|(_, parent)| *parent == id)
            .map(|(child, _)| child.clone())
            .collect();
        Some(Relations {
            task: self.versioned(task),
            parent: self.parents.get(id).cloned(),
            children,
            children_complete: true,
        })
    }
}

/// What every token this source gives starts with.
const VERSION_PREFIX: &str = "mem1|";

/// The SHA-256 of an asset's bytes, as `asset_sha256` spells it: made only from a payload that
/// [`AssetPayload::checked`] has accepted, so its digest is well formed and any bytes it carries
/// hash to it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Digest(String);

impl Digest {
    /// The digest of `payload`, once it has passed [`AssetPayload::checked`].
    fn of(payload: &AssetPayload) -> Result<Self, SourceError> {
        payload.checked()?;
        Ok(Self(payload.sha256.clone()))
    }
}

/// Which kind of record an asset belongs to: the two that hold assets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Task,
    Document,
}

/// One image asset of one record: its name, and the digest of the bytes it is.
#[derive(Debug)]
struct HeldAsset {
    /// The kind of record it belongs to.
    owner: Owner,
    /// The record it belongs to.
    record: NativeId,
    name: AssetName,
    sha256: Digest,
}

/// The URL this source serves the asset `name` with digest `sha256` at.
///
/// Addressed by content, as a hosted destination's upload is: bytes that did not change keep
/// their URL, and bytes that did get a new one.
fn served_at(sha256: &str, name: &AssetName) -> String {
    format!("in-memory://assets/{sha256}/{name}")
}

/// A source that serves exactly the work it was constructed with, plus whatever has been
/// written into it since.
///
/// A write lands in this process and nowhere else, which is the whole of what an
/// in-memory source is: it holds no file, so nothing of a user's work outlives the run.
#[derive(Debug)]
pub struct InMemorySource {
    capabilities: CapabilityConfig,
    /// Whether this source's configuration opted in to assignees.
    assignees: bool,
    held: Mutex<Held>,
}

impl InMemorySource {
    /// Build a source over `config`, refusing one it could not serve coherently.
    ///
    /// The check belongs here rather than beside the constructor: an [`InMemoryConfig`]
    /// is deserialized straight out of a user's file, shape is all serde can check, and a
    /// duplicate id or a dangling edge makes later queries answer *wrongly* rather than
    /// loudly. Validating on the way in is what keeps an incoherent source from existing.
    pub fn new(config: InMemoryConfig) -> Result<Self, SourceError> {
        config
            .validate()
            .map_err(|message| SourceError::Config { message })?;
        LinkTypes::checked(KIND, &config.link_types, &[], &[])?;
        let assignees = config.assignees;
        let mut tasks = config.tasks;
        // Opted in, a task configured without assignees is held unassigned.
        if assignees {
            for task in &mut tasks {
                task.assignees.get_or_insert_with(Vec::new);
            }
        }
        Ok(Self {
            capabilities: config.capabilities,
            assignees,
            held: Mutex::new(Held {
                tasks,
                projects: config.projects,
                documents: config.documents,
                comments: config.comments,
                labels: config.labels,
                task_dependencies: config.task_dependencies,
                project_dependencies: config.project_dependencies,
                parents: config.parents,
                assets: Vec::new(),
                blobs: BTreeMap::new(),
                document_holds: BTreeMap::new(),
            }),
        })
    }

    /// What this source declares, as its configuration set it.
    fn declared(&self) -> &CapabilityConfig {
        &self.capabilities
    }

    /// The work behind this source.
    ///
    /// A poisoned mutex means a previous caller panicked mid-write, so what is behind it
    /// may be half a write. Saying so is the contract's [`SourceError::Unavailable`]
    /// rather than a second panic, which would take the whole query down with it.
    fn held(&self) -> Result<MutexGuard<'_, Held>, SourceError> {
        self.held.lock().map_err(|_| SourceError::Unavailable {
            message: "this source's work was left half-written by an earlier panic".to_owned(),
        })
    }

    /// The work behind this source, locked for a write of the task `id` — and, when that write
    /// is held to a version, refused under the same lock when the task is at any other: the
    /// check and the write the caller then makes under the guard are one step, so no other write
    /// to this source lands between them.
    fn held_for(&self, id: Option<&NativeId>) -> Result<MutexGuard<'_, Held>, SourceError> {
        let held = self.held()?;
        if let Some((id, version)) =
            id.and_then(|id| HeldVersion::expected(id).map(|version| (id, version)))
            && let Some(task) = held.tasks.iter().find(|task| &task.id == id)
        {
            let found = held.version_of(task);
            if found != version {
                return Err(HeldVersion::moved(id, Some(found)));
            }
        }
        Ok(held)
    }

    /// Slice `items` into the page `page` asks for.
    ///
    /// The cursor is this plugin's own encoding — a decimal offset — and stays
    /// opaque to the engine, which is why it round-trips through a string.
    fn paginate<T: Clone>(&self, items: &[T], page: &PageRequest) -> Result<Page<T>, SourceError> {
        let start = match &page.cursor {
            None => 0usize,
            Some(Cursor(raw)) => {
                let offset = raw.parse::<usize>().map_err(|_| SourceError::Malformed {
                    message: format!("cursor {raw:?} was not issued by the in-memory source"),
                })?;
                // Parsing is not the same as being ours. `next` is only ever `Some` while
                // `end < items.len()`, so every cursor this source hands out addresses a row
                // that exists — an offset at or past the end is one it never issued, and
                // answering it with an empty page would look like a walk that simply ended.
                if offset >= items.len() {
                    return Err(SourceError::Malformed {
                        message: format!(
                            "cursor {raw:?} was not issued by the in-memory source; it points \
                             past the {} result(s) available",
                            items.len()
                        ),
                    });
                }
                offset
            }
        };
        // A page of no rows is not a page. Refuse it rather than quietly serving one row,
        // which would turn a caller's bug into a walk that never advances.
        if page.limit == 0 {
            return Err(SourceError::Config {
                message: "a page limit of 0 is not a page; ask for at least 1 row".to_owned(),
            });
        }
        // At least 1 by its type, so this can never narrow a page to nothing.
        let ceiling = self.declared().max_page_size.get();
        let limit = page.limit.min(ceiling) as usize;
        let end = start.saturating_add(limit).min(items.len());
        let window = items.get(start..end).unwrap_or_default().to_vec();
        let next = (end < items.len()).then(|| Cursor(end.to_string()));
        Ok(Page {
            items: window,
            next,
        })
    }

    /// Whether a task survives every predicate this source declared `Native`.
    fn task_matches(&self, task: &Task, query: &TaskQuery) -> bool {
        let declared = self.declared();

        if declared.filter_by_label.is_native() && !labels_match(&task.labels, &query.labels) {
            return false;
        }
        if declared.filter_by_status.is_native()
            && !status_matches(task.status.category, &query.statuses)
        {
            return false;
        }
        if declared.filter_by_priority.is_native()
            && !query.priorities.is_empty()
            && !query.priorities.contains(&task.priority)
        {
            return false;
        }
        if declared.filter_by_metadata.is_native() && !query.metadata_matches(&task.metadata) {
            return false;
        }
        if declared.filter_by_origin.is_native() && !query.origin_matches(&task.metadata) {
            return false;
        }
        if !self.project_matches(task, &query.project) {
            return false;
        }
        self.text_survives(&task.title, task.content.as_deref(), query.text.as_ref())
    }

    /// Whether a task survives the comment-activity predicate, over the comments held beside
    /// it — kept whenever the predicate is not declared `Native`, which is rule 2's wider set.
    fn comment_activity_matches(
        &self,
        comments: &[HeldComment],
        task: &Task,
        query: &TaskQuery,
    ) -> bool {
        !self.declared().filter_by_comment_activity.is_native()
            || query.comments_match(
                comments
                    .iter()
                    .filter(|held| held.task == task.id)
                    .map(|held| &held.comment),
            )
    }

    /// Whether a task survives the project predicate.
    ///
    /// `Orphans` is gated on `orphan_tasks` and `Is(..)` on `projects`, because a
    /// source without projects cannot honour either and must return the wider set.
    fn project_matches(&self, task: &Task, filter: &ProjectFilter) -> bool {
        self.filed_matches(task.project.as_ref(), filter)
    }

    /// Whether an item filed under `project` survives the project predicate.
    ///
    /// Shared by tasks and documents because the predicate is the same one: both are
    /// filed under a project or under none, and both declare the same two capabilities
    /// about it. A second copy of this for documents would be a second place for
    /// `Orphans` to start meaning something else.
    fn filed_matches(&self, project: Option<&NativeId>, filter: &ProjectFilter) -> bool {
        let declared = self.declared();
        match filter {
            ProjectFilter::Any => true,
            ProjectFilter::Orphans => !declared.orphan_tasks.is_native() || project.is_none(),
            ProjectFilter::Is(id) => !declared.projects.is_native() || project == Some(id),
        }
    }

    /// Whether a project survives every predicate this source declared `Native`.
    fn project_survives(&self, project: &Project, query: &ProjectQuery) -> bool {
        let declared = self.declared();

        if declared.filter_by_label.is_native() && !labels_match(&project.labels, &query.labels) {
            return false;
        }
        if declared.filter_by_status.is_native()
            && !status_matches(project.status.category, &query.statuses)
        {
            return false;
        }
        self.text_survives(
            &project.title,
            project.content.as_deref(),
            query.text.as_ref(),
        )
    }

    /// Whether a document survives every predicate this source declared `Native`.
    ///
    /// The same three predicates a task query carries minus the status filter, because a
    /// document has no status for one to compare against.
    fn document_survives(&self, document: &Document, query: &DocumentQuery) -> bool {
        let declared = self.declared();

        if declared.filter_by_label.is_native() && !labels_match(&document.labels, &query.labels) {
            return false;
        }
        if !self.filed_matches(document.project.as_ref(), &query.project) {
            return false;
        }
        self.text_survives(
            &document.title,
            document.content.as_deref(),
            query.text.as_ref(),
        )
    }

    /// Apply the text predicate only when this source applies **every** half the
    /// query asks about.
    ///
    /// Half-applying it would break rule 2. A `title-or-content` search against a
    /// source that searches titles but not bodies would drop every row matching
    /// only in the body — a *narrower* result than the truth, which is the one
    /// failure the engine cannot compensate for. So a predicate this source
    /// cannot fully honour is ignored outright and the wider set goes back.
    fn text_survives(&self, title: &str, content: Option<&str>, query: Option<&TextQuery>) -> bool {
        let Some(query) = query else { return true };
        let declared = self.declared();
        let can_apply = match query.fields {
            TextFields::Title => declared.search_title.is_native(),
            TextFields::Content => declared.search_content.is_native(),
            TextFields::TitleOrContent => {
                declared.search_title.is_native() && declared.search_content.is_native()
            }
        };
        !can_apply || text_matches(title, content, query)
    }

    /// The edges at `id`, in `direction`, over one forward edge list.
    ///
    /// A source declaring [`DependencySupport::ForwardOnly`] refuses the reverse
    /// direction rather than answering it emptily: the engine emulates that
    /// direction itself, so a call arriving here is a bug worth naming, and rule 3
    /// of the contract forbids a silently empty dependency read.
    fn edges(
        edges: &[DependencyEdge],
        id: &NativeId,
        direction: Direction,
        support: DependencySupport,
        what: &str,
    ) -> Result<Vec<DependencyEdge>, SourceError> {
        match direction {
            Direction::DependsOn => Ok(edges
                .iter()
                .filter(|edge| &edge.from == id)
                .cloned()
                .collect()),
            Direction::DependedOnBy if support.answers_reverse() => Ok(edges
                .iter()
                .filter(|edge| &edge.to == id)
                .cloned()
                .collect()),
            Direction::DependedOnBy => Err(SourceError::Refused {
                message: format!(
                    "this source declares {what} as forward-only, so the engine emulates the \
                     reverse direction; it must not be asked for it"
                ),
            }),
        }
    }
}

#[async_trait::async_trait]
impl TaskSource for InMemorySource {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            assignees: if self.assignees {
                onetaskgraph_plugin_api::Support::Native
            } else {
                onetaskgraph_plugin_api::Support::Unsupported
            },
            ..Capabilities::from(self.declared())
        }
    }

    /// A held write is checked and made under the one mutex over this source's work: see
    /// `InMemorySource::held_for`.
    fn holds_versions(&self) -> bool {
        true
    }

    /// A hold on a document is the document as it reads now, kept under this source's mutex:
    /// a held metadata write of it is compared with that and made in one step under the same
    /// mutex, so it lands only on the document the holder read. One write holds a document at a
    /// time; a second is refused rather than made to wait, since both run in this process.
    /// A task and a project have no such hold here.
    fn hold_item(
        &self,
        record: onetaskgraph_plugin_api::MetadataRecord,
        id: &NativeId,
    ) -> Result<bool, SourceError> {
        if record != onetaskgraph_plugin_api::MetadataRecord::Document {
            return Ok(false);
        }
        let mut held = self.held()?;
        let Some(document) = held.documents.iter().find(|d| &d.id == id).cloned() else {
            return Ok(false);
        };
        if held.document_holds.contains_key(id) {
            return Err(SourceError::Refused {
                message: format!(
                    "document {id} is held by another write in progress, so nothing was written"
                ),
            });
        }
        held.document_holds.insert(id.clone(), document);
        Ok(true)
    }

    fn release_item(&self, record: onetaskgraph_plugin_api::MetadataRecord, id: &NativeId) {
        if record == onetaskgraph_plugin_api::MetadataRecord::Document
            && let Ok(mut held) = self.held()
        {
            held.document_holds.remove(id);
        }
    }

    /// Every part: `mem1` is the digest of the task's fields, its comments and its forward
    /// edges together, so any change to any of them moves it.
    fn version_coverage(&self) -> onetaskgraph_plugin_api::VersionCoverage {
        onetaskgraph_plugin_api::VersionCoverage::whole()
    }

    async fn health(&self) -> Result<Health, SourceError> {
        let held = self.held()?;
        Ok(Health {
            reachable: true,
            detail: Some(format!(
                "{} task(s), {} project(s) held in memory",
                held.tasks.len(),
                held.projects.len()
            )),
        })
    }

    /// This process's memory: nothing written here leaves the host, so a configuration
    /// declaring this source private declares a host-local destination.
    async fn visibility(&self, _target: &WriteTarget<'_>) -> Result<Visibility, SourceError> {
        Ok(Visibility::Private)
    }

    async fn get_task(&self, id: &NativeId) -> Result<Option<Task>, SourceError> {
        let held = self.held()?;
        Ok(held
            .tasks
            .iter()
            .find(|t| &t.id == id)
            .cloned()
            .map(|task| held.versioned(task)))
    }

    async fn get_project(&self, id: &NativeId) -> Result<Option<Project>, SourceError> {
        Ok(self.held()?.projects.iter().find(|p| &p.id == id).cloned())
    }

    async fn query_tasks(
        &self,
        query: &TaskQuery,
        page: &PageRequest,
    ) -> Result<Page<Task>, SourceError> {
        let held = self.held()?;
        let matched: Vec<Task> = held
            .tasks
            .iter()
            .filter(|task| self.task_matches(task, query))
            .filter(|task| self.comment_activity_matches(&held.comments, task, query))
            .cloned()
            .map(|task| held.versioned(task))
            .collect();
        drop(held);
        self.paginate(&matched, page)
    }

    /// A source declaring `projects: unsupported` has no project table at all,
    /// and the "wider set" of a table that does not exist is the empty one — so
    /// this short-circuits rather than ignoring the predicate the way rule 2 asks
    /// of a *filter*.
    async fn query_projects(
        &self,
        query: &ProjectQuery,
        page: &PageRequest,
    ) -> Result<Page<Project>, SourceError> {
        if !self.declared().projects.is_native() {
            return Ok(Page::last(Vec::new()));
        }
        let matched: Vec<Project> = self
            .held()?
            .projects
            .iter()
            .filter(|project| self.project_survives(project, query))
            .cloned()
            .collect();
        self.paginate(&matched, page)
    }

    /// A source declaring `documents: unsupported` has no document table at all, so it
    /// refuses rather than answering an empty page — an empty page reads as a source that
    /// has documents and holds none matching, which is the one wrong answer this method
    /// can give.
    async fn get_document(&self, id: &NativeId) -> Result<Option<Document>, SourceError> {
        self.documentary()?;
        Ok(self.held()?.documents.iter().find(|d| &d.id == id).cloned())
    }

    /// As [`get_document`](Self::get_document) for the refusal, and as `query_tasks` for
    /// everything else: every predicate this source declares native is applied, and every
    /// one it does not is ignored so the wider set goes back.
    async fn query_documents(
        &self,
        query: &DocumentQuery,
        page: &PageRequest,
    ) -> Result<Page<Document>, SourceError> {
        self.documentary()?;
        let matched: Vec<Document> = self
            .held()?
            .documents
            .iter()
            .filter(|document| self.document_survives(document, query))
            .cloned()
            .collect();
        self.paginate(&matched, page)
    }

    async fn labels(&self, page: &PageRequest) -> Result<Page<Label>, SourceError> {
        let labels = self.held()?.labels.clone();
        self.paginate(&labels, page)
    }

    async fn task_dependencies(
        &self,
        id: &NativeId,
        direction: Direction,
        page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        let edges = Self::edges(
            &self.held()?.task_dependencies,
            id,
            direction,
            self.declared().task_dependencies,
            "task dependencies",
        )?;
        self.paginate(&edges, page)
    }

    async fn project_dependencies(
        &self,
        id: &NativeId,
        direction: Direction,
        page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        let edges = Self::edges(
            &self.held()?.project_dependencies,
            id,
            direction,
            self.declared().project_dependencies,
            "project dependencies",
        )?;
        self.paginate(&edges, page)
    }

    fn writes(&self) -> WriteSupport {
        self.declared().writes
    }

    /// The task as this process now holds it, with the token a read of it gives.
    async fn written_task(&self, id: &NativeId) -> Option<Task> {
        self.get_task(id).await.ok().flatten()
    }
    /// A written task's `key` is dropped rather than refused: it is the handle of wherever
    /// the task was read, and refusing it would stop a copy out of Linear or a GitHub board
    /// landing here at all. A configured key is refused; see [`InMemoryConfig::validate`].
    async fn write_task(&self, write: &ItemWrite<Task>) -> Result<NativeId, SourceError> {
        self.writable(&write.item.metadata)?;
        if write.item.priority != Priority::None && !self.declared().priority.is_native() {
            return Err(unwritable_field(KIND, "priority"));
        }
        if write.item.assignees.is_some() && !self.assignees {
            return Err(unwritable_field(KIND, "assignees"));
        }
        let near = write.target.as_ref().unwrap_or(&write.item.id);
        listed("delivers", near, &write.item.delivers)?;
        listed("delivered_by", near, &write.item.delivered_by)?;
        self.creatable(write.target.as_ref(), &write.item.title)?;
        let mut held = self.held_for(write.target.as_ref())?;
        let id = match &write.target {
            Some(target) => {
                let position = position_of(held.tasks.iter().map(|task| &task.id), target)
                    .ok_or_else(|| missing(target, "task"))?;
                // The token a written task arrives with is its source's; this source derives its
                // own from what it holds whenever the task is read, so none is stored.
                // The task's `## Links` section is re-rendered from the links it holds.
                let content = write.item.content.as_deref().map(|content| {
                    relinked(
                        content,
                        held.tasks[position].content.as_deref(),
                        &write.item.metadata,
                    )
                });
                // A write naming no assignees leaves the task's as they are.
                let assignees = write
                    .item
                    .assignees
                    .clone()
                    .or_else(|| held.tasks[position].assignees.clone());
                held.tasks[position] = Task {
                    id: target.clone(),
                    key: None,
                    version: None,
                    content,
                    assignees,
                    ..write.item.clone()
                };
                target.clone()
            }
            None => {
                let id = unused(held.tasks.iter().map(|task| &task.id), &write.item.id);
                held.tasks.push(Task {
                    id: id.clone(),
                    key: None,
                    version: None,
                    // Opted in, a task created naming no assignees is unassigned.
                    assignees: write
                        .item
                        .assignees
                        .clone()
                        .or_else(|| self.assignees.then(Vec::new)),
                    ..write.item.clone()
                });
                id
            }
        };
        // The item above has already changed; this is the call after it failing. See
        // [`CapabilityConfig::half_written_titles`].
        self.half_written(write.target.as_ref(), &write.item.title)?;
        held.adopt_labels(&write.item.labels);
        let edges = rooted(&write.depends_on, &id, ItemKind::Task);
        replace_edges(&mut held.task_dependencies, &id, edges);
        Ok(id)
    }

    async fn write_project(&self, write: &ItemWrite<Project>) -> Result<NativeId, SourceError> {
        self.writable(&write.item.metadata)?;
        self.creatable(write.target.as_ref(), &write.item.title)?;
        let mut held = self.held()?;
        let id = match &write.target {
            Some(target) => {
                let position = position_of(held.projects.iter().map(|project| &project.id), target)
                    .ok_or_else(|| missing(target, "project"))?;
                held.projects[position] = Project {
                    id: target.clone(),
                    ..write.item.clone()
                };
                target.clone()
            }
            None => {
                let id = unused(
                    held.projects.iter().map(|project| &project.id),
                    &write.item.id,
                );
                held.projects.push(Project {
                    id: id.clone(),
                    ..write.item.clone()
                });
                id
            }
        };
        self.half_written(write.target.as_ref(), &write.item.title)?;
        held.adopt_labels(&write.item.labels);
        let edges = rooted(&write.depends_on, &id, ItemKind::Project);
        replace_edges(&mut held.project_dependencies, &id, edges);
        Ok(id)
    }

    async fn write_document(&self, write: &ItemWrite<Document>) -> Result<NativeId, SourceError> {
        self.documentary()?;
        self.writable(&write.item.metadata)?;
        self.creatable(write.target.as_ref(), &write.item.title)?;
        let mut held = self.held()?;
        let id = match &write.target {
            Some(target) => {
                let position =
                    position_of(held.documents.iter().map(|document| &document.id), target)
                        .ok_or_else(|| missing(target, "document"))?;
                held.documents[position] = Document {
                    id: target.clone(),
                    ..write.item.clone()
                };
                target.clone()
            }
            None => {
                let id = unused(
                    held.documents.iter().map(|document| &document.id),
                    &write.item.id,
                );
                held.documents.push(Document {
                    id: id.clone(),
                    ..write.item.clone()
                });
                id
            }
        };
        self.half_written(write.target.as_ref(), &write.item.title)?;
        held.adopt_labels(&write.item.labels);
        // No edges are recorded, and that is the contract rather than an omission: a
        // document takes part in no dependency graph, so `depends_on` has nothing here to
        // point at and nothing points at a document.
        Ok(id)
    }

    async fn delete_document(&self, id: &NativeId) -> Result<(), SourceError> {
        self.documentary()?;
        self.deletable(id)?;
        let mut held = self.held()?;
        held.documents.retain(|document| &document.id != id);
        held.assets
            .retain(|asset| !(asset.owner == Owner::Document && &asset.record == id));
        Ok(())
    }

    async fn task_assets(&self, id: &NativeId) -> Result<Vec<Asset>, SourceError> {
        self.listed_assets(Owner::Task, id)
    }

    async fn document_assets(&self, id: &NativeId) -> Result<Vec<Asset>, SourceError> {
        self.listed_assets(Owner::Document, id)
    }

    async fn task_asset(
        &self,
        id: &NativeId,
        name: &AssetName,
    ) -> Result<Option<Vec<u8>>, SourceError> {
        self.asset_bytes(Owner::Task, id, name)
    }

    async fn document_asset(
        &self,
        id: &NativeId,
        name: &AssetName,
    ) -> Result<Option<Vec<u8>>, SourceError> {
        self.asset_bytes(Owner::Document, id, name)
    }

    /// The task as [`write_task`](TaskSource::write_task) writes it, its references pointed at
    /// where this source serves each asset and what it served recorded under
    /// `onetaskgraph.assets` — a payload without bytes reusing the URL the record already
    /// records for it — and its asset set replaced by exactly `assets`.
    async fn write_task_with_assets(
        &self,
        write: &ItemWrite<Task>,
        answers: Option<&BTreeMap<String, serde_json::Value>>,
        assets: &AssetWrite,
    ) -> Result<AssetsWritten, SourceError> {
        let _ = answers;
        let uploads = self.uploads(assets)?;
        let mut item = write.item.clone();
        // Absent content stays absent: there is nothing in it to point at an upload.
        let served = item
            .content
            .as_deref()
            .map(|content| serve_asset_references(content, &mut item.metadata, &uploads));
        item.content = served;
        let id = self
            .write_task(&ItemWrite {
                target: write.target.clone(),
                item: item.clone(),
                depends_on: write.depends_on.clone(),
            })
            .await?;
        self.keep_assets(Owner::Task, &id, assets)?;
        Ok(AssetsWritten {
            id,
            content: item.content,
        })
    }

    /// The document, on the terms of
    /// [`write_task_with_assets`](TaskSource::write_task_with_assets).
    async fn write_document_with_assets(
        &self,
        write: &ItemWrite<Document>,
        answers: Option<&BTreeMap<String, serde_json::Value>>,
        assets: &AssetWrite,
    ) -> Result<AssetsWritten, SourceError> {
        let _ = answers;
        let uploads = self.uploads(assets)?;
        let mut item = write.item.clone();
        // Absent content stays absent: there is nothing in it to point at an upload.
        let served = item
            .content
            .as_deref()
            .map(|content| serve_asset_references(content, &mut item.metadata, &uploads));
        item.content = served;
        let id = self
            .write_document(&ItemWrite {
                target: write.target.clone(),
                item: item.clone(),
                depends_on: Vec::new(),
            })
            .await?;
        self.keep_assets(Owner::Document, &id, assets)?;
        Ok(AssetsWritten {
            id,
            content: item.content,
        })
    }

    /// Set the held task's status, keeping its name when the category is the one it already
    /// holds and otherwise naming it in the category's own spelling — an in-memory source has
    /// no vocabulary of its own to take a word from.
    async fn set_task_status(
        &self,
        id: &NativeId,
        category: StatusCategory,
    ) -> Result<Option<Status>, SourceError> {
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        let mut held = self.held_for(Some(id))?;
        let Some(task) = held.tasks.iter_mut().find(|task| &task.id == id) else {
            return Ok(None);
        };
        set_category(&mut task.status, category);
        Ok(Some(task.status.clone()))
    }

    /// The held project's status, and nothing else about it, on the terms a task's is set.
    async fn set_project_status(
        &self,
        id: &NativeId,
        category: StatusCategory,
    ) -> Result<Option<Status>, SourceError> {
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        let mut held = self.held()?;
        let Some(project) = held.projects.iter_mut().find(|project| &project.id == id) else {
            return Ok(None);
        };
        set_category(&mut project.status, category);
        Ok(Some(project.status.clone()))
    }

    async fn set_task_priority(
        &self,
        id: &NativeId,
        priority: Priority,
    ) -> Result<Option<Priority>, SourceError> {
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        if !self.declared().priority.is_native() {
            return Err(unwritable_field(KIND, "priority"));
        }
        let mut held = self.held_for(Some(id))?;
        Ok(held
            .tasks
            .iter_mut()
            .find(|task| &task.id == id)
            .map(|task| {
                task.priority = priority;
                task.priority
            }))
    }

    async fn set_task_content(
        &self,
        id: &NativeId,
        content: &str,
    ) -> Result<Option<()>, SourceError> {
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        let mut held = self.held_for(Some(id))?;
        Ok(held
            .tasks
            .iter_mut()
            .find(|task| &task.id == id)
            .map(|task| {
                task.content = Some(relinked(content, task.content.as_deref(), &task.metadata));
            }))
    }

    /// Replace one task's content and its provenance entry together. Answers are not kept:
    /// what this source holds dies with its process, so there is no later render to read them.
    async fn set_task_rendering(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        _answers: &BTreeMap<String, serde_json::Value>,
    ) -> Result<Option<()>, SourceError> {
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        let mut held = self.held_for(Some(id))?;
        Ok(held
            .tasks
            .iter_mut()
            .find(|task| &task.id == id)
            .map(|task| {
                task.content = Some(relinked(content, task.content.as_deref(), &task.metadata));
                task.metadata
                    .insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
            }))
    }

    /// The task's rendering replaced as [`set_task_rendering`](TaskSource::set_task_rendering)
    /// replaces it, its references pointed at where this source serves each asset, what it
    /// served recorded, and its asset set replaced by exactly `assets`.
    async fn set_task_rendering_with_assets(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        _answers: &BTreeMap<String, serde_json::Value>,
        assets: &AssetWrite,
    ) -> Result<Option<AssetsWritten>, SourceError> {
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        let uploads = self.uploads(assets)?;
        let served = {
            let mut held = self.held_for(Some(id))?;
            let Some(task) = held.tasks.iter_mut().find(|task| &task.id == id) else {
                return Ok(None);
            };
            task.metadata
                .insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
            let served = serve_asset_references(content, &mut task.metadata, &uploads);
            task.content = Some(relinked(&served, task.content.as_deref(), &task.metadata));
            served
        };
        self.keep_assets(Owner::Task, id, assets)?;
        Ok(Some(AssetsWritten {
            id: id.clone(),
            content: Some(served),
        }))
    }

    /// The document's rendering and its asset set, on the terms of
    /// [`set_task_rendering_with_assets`](TaskSource::set_task_rendering_with_assets).
    async fn set_document_rendering_with_assets(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        _answers: &BTreeMap<String, serde_json::Value>,
        assets: &AssetWrite,
    ) -> Result<Option<AssetsWritten>, SourceError> {
        self.documentary()?;
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        let uploads = self.uploads(assets)?;
        let served = {
            let mut held = self.held()?;
            let Some(document) = held
                .documents
                .iter_mut()
                .find(|document| &document.id == id)
            else {
                return Ok(None);
            };
            document
                .metadata
                .insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
            let served = serve_asset_references(content, &mut document.metadata, &uploads);
            document.content = Some(served.clone());
            served
        };
        self.keep_assets(Owner::Document, id, assets)?;
        Ok(Some(AssetsWritten {
            id: id.clone(),
            content: Some(served),
        }))
    }

    /// The document's rendering on the terms of the two calls below and above, and its title
    /// template kept as the metadata entry it is here.
    async fn set_document_rendering_titled(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        answers: &BTreeMap<String, serde_json::Value>,
        assets: Option<&AssetWrite>,
        title_template: &TitleTemplate,
    ) -> Result<Option<AssetsWritten>, SourceError> {
        let written = match assets {
            Some(assets) => {
                self.set_document_rendering_with_assets(id, content, provenance, answers, assets)
                    .await?
            }
            None => self
                .set_document_rendering(id, content, provenance, answers)
                .await?
                .map(|()| AssetsWritten {
                    id: id.clone(),
                    content: Some(content.to_owned()),
                }),
        };
        if written.is_some()
            && let Some(document) = self
                .held()?
                .documents
                .iter_mut()
                .find(|document| &document.id == id)
        {
            title_template.record(&mut document.metadata);
        }
        Ok(written)
    }

    /// Replace one document's content and its provenance entry together, on the terms of
    /// [`set_task_rendering`](TaskSource::set_task_rendering).
    async fn set_document_rendering(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        _answers: &BTreeMap<String, serde_json::Value>,
    ) -> Result<Option<()>, SourceError> {
        self.documentary()?;
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        let mut held = self.held()?;
        Ok(held
            .documents
            .iter_mut()
            .find(|document| &document.id == id)
            .map(|document| {
                document.content = Some(content.to_owned());
                document
                    .metadata
                    .insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
            }))
    }

    /// Replace one project's content and its provenance entry together, on the terms of
    /// [`set_task_rendering`](TaskSource::set_task_rendering).
    async fn set_project_rendering(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        _answers: &BTreeMap<String, serde_json::Value>,
    ) -> Result<Option<()>, SourceError> {
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        let mut held = self.held()?;
        Ok(held
            .projects
            .iter_mut()
            .find(|project| &project.id == id)
            .map(|project| {
                project.content = Some(content.to_owned());
                project
                    .metadata
                    .insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
            }))
    }

    async fn set_delivered_by(
        &self,
        id: &NativeId,
        delivered_by: &[TaskRef],
    ) -> Result<Option<()>, SourceError> {
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        listed("delivered_by", id, delivered_by)?;
        let mut held = self.held_for(Some(id))?;
        let Some(task) = held.tasks.iter_mut().find(|task| &task.id == id) else {
            return Ok(None);
        };
        task.delivered_by = delivered_by.to_vec();
        Ok(Some(()))
    }

    /// Set one key of the held task's metadata, on the terms every write of this source keeps:
    /// a source with no write side refuses, and so does a key its configuration says it cannot
    /// carry. A value it already holds is left where it is.
    async fn set_task_metadata(
        &self,
        id: &NativeId,
        key: &MetadataKey,
        value: &serde_json::Value,
    ) -> Result<Option<Task>, SourceError> {
        self.metadata_writable(key)?;
        let mut held = self.held_for(Some(id))?;
        let written = held
            .tasks
            .iter_mut()
            .find(|task| &task.id == id)
            .map(|task| {
                set_key(&mut task.metadata, key, value);
                task.clone()
            });
        Ok(written.map(|task| held.versioned(task)))
    }

    /// Apply every named field to the held task in place, under the one lock, and nothing
    /// else: a field already holding the value is left as it is, and so are the task's edges
    /// when the named set is the one it holds. The status is stored as it was given, name and
    /// all — this source keeps whatever word a caller spells a status with.
    async fn update_task(
        &self,
        id: &NativeId,
        update: &TaskUpdate,
    ) -> Result<Option<TaskUpdateOutcome>, SourceError> {
        update.consistent()?;
        self.writable(
            &update
                .metadata_set
                .iter()
                .map(|(key, value)| (key.as_str().to_owned(), value.clone()))
                .collect(),
        )?;
        if update
            .priority
            .is_some_and(|priority| priority != Priority::None)
            && !self.declared().priority.is_native()
        {
            return Err(unwritable_field(KIND, "priority"));
        }
        if update.assignees.is_some() && !self.assignees {
            return Err(unwritable_field(KIND, "assignees"));
        }
        if let Some(delivers) = &update.delivers {
            listed("delivers", id, delivers)?;
        }
        let mut held = self.held_for(Some(id))?;
        let Some(position) = position_of(held.tasks.iter().map(|task| &task.id), id) else {
            return Ok(None);
        };
        let before = held.tasks[position].clone();
        let mut after = update.applied_to(&before);
        // A content write keeps the task's `## Links` section, re-rendered from its links.
        if let Some(content) = &update.content {
            after.content = Some(relinked(
                content,
                before.content.as_deref(),
                &after.metadata,
            ));
        }
        let mut written = update.changed(&before, &after);
        if let Some(edges) = &update.depends_on {
            let wanted = rooted(edges, id, ItemKind::Task);
            let current: Vec<&DependencyEdge> = held
                .task_dependencies
                .iter()
                .filter(|edge| &edge.from == id)
                .collect();
            let same =
                current.len() == wanted.len() && wanted.iter().all(|edge| current.contains(&edge));
            if !same {
                replace_edges(&mut held.task_dependencies, id, wanted);
                written.insert(UpdatedField::DependsOn);
            }
        }
        held.tasks[position] = after.clone();
        Ok(Some(TaskUpdateOutcome {
            task: held.versioned(after),
            written,
            delivers_before: before.delivers,
        }))
    }

    async fn set_project_metadata(
        &self,
        id: &NativeId,
        key: &MetadataKey,
        value: &serde_json::Value,
    ) -> Result<Option<Project>, SourceError> {
        self.metadata_writable(key)?;
        let mut held = self.held()?;
        Ok(held
            .projects
            .iter_mut()
            .find(|project| &project.id == id)
            .map(|project| {
                set_key(&mut project.metadata, key, value);
                project.clone()
            }))
    }

    async fn set_document_metadata(
        &self,
        id: &NativeId,
        key: &MetadataKey,
        value: &serde_json::Value,
    ) -> Result<Option<Document>, SourceError> {
        self.documentary()?;
        self.metadata_writable(key)?;
        let mut held = self.held()?;
        let Some(position) = held.documents.iter().position(|d| &d.id == id) else {
            return Ok(None);
        };
        // The compare-and-set of a held write: the write the engine holds to this document
        // lands only while the document is what the hold was taken on, checked under the
        // mutex the write is made under. Any other write of it is made as it always was.
        let conditional = HeldVersion::expected(id).is_some();
        if conditional
            && held
                .document_holds
                .get(id)
                .is_some_and(|read| read != &held.documents[position])
        {
            return Err(SourceError::Refused {
                message: format!(
                    "document {id} changed after the write in progress read it, so nothing \
                     was written"
                ),
            });
        }
        set_key(&mut held.documents[position].metadata, key, value);
        let written = held.documents[position].clone();
        if conditional && held.document_holds.contains_key(id) {
            held.document_holds.insert(id.clone(), written.clone());
        }
        Ok(Some(written))
    }

    async fn read_relations(
        &self,
        ids: &[NativeId],
    ) -> Vec<Result<Option<Relations>, SourceError>> {
        match self.held() {
            Ok(held) => ids.iter().map(|id| Ok(held.relations(id))).collect(),
            Err(error) => ids.iter().map(|_| Err(error.clone())).collect(),
        }
    }

    async fn set_parents(&self, writes: &[ParentWrite]) -> Vec<Result<ParentAnswer, SourceError>> {
        // A source declaring no write side is held to it, as every other write here is.
        if !self.declared().writes.is_supported() {
            return writes.iter().map(|_| Err(unwritable(KIND))).collect();
        }
        let mut held = match self.held() {
            Ok(held) => held,
            Err(error) => return writes.iter().map(|_| Err(error.clone())).collect(),
        };
        writes
            .iter()
            .map(|write| Ok(held.set_parent(write)))
            .collect()
    }

    async fn delete_task(&self, id: &NativeId) -> Result<(), SourceError> {
        self.deletable(id)?;
        let mut held = self.held()?;
        held.tasks.retain(|task| &task.id != id);
        held.task_dependencies
            .retain(|edge| edge.from.id() != id.0 && edge.to.id() != id.0);
        // A comment is on its task, so a task that is gone takes them with it: leaving them
        // would hand a later task created under the same id comments nobody wrote on it.
        held.comments.retain(|comment| &comment.task != id);
        held.assets
            .retain(|asset| asset.owner != Owner::Task || &asset.record != id);
        Ok(())
    }

    async fn task_comments(
        &self,
        task: &NativeId,
        page: &PageRequest,
    ) -> Result<Option<Page<Comment>>, SourceError> {
        self.commented()?;
        let on_task: Vec<Comment> = {
            let held = self.held()?;
            if !held.tasks.iter().any(|held_task| &held_task.id == task) {
                return Ok(None);
            }
            // A copy wrote its origin into the body as the hidden marker, which this source
            // keeps as it was given; it is read back out of every comment, as the trait asks.
            held.comments
                .iter()
                .filter(|comment| &comment.task == task)
                .map(|comment| comment.comment.clone().unmarked())
                .collect()
        };
        // An empty list has no row for a cursor to point at, so a task with no comments is
        // one empty last page rather than a refusal of the first cursor.
        if on_task.is_empty() && page.cursor.is_none() {
            return Ok(Some(Page::last(Vec::new())));
        }
        self.paginate(&on_task, page).map(Some)
    }

    async fn add_comment(
        &self,
        task: &NativeId,
        comment: &NewComment,
    ) -> Result<Option<Comment>, SourceError> {
        self.commented()?;
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        let mut held = self.held_for(Some(task))?;
        if !held.tasks.iter().any(|held_task| &held_task.id == task) {
            return Ok(None);
        }
        let now = Utc::now();
        let added = Comment {
            origin: None,
            id: held.unused_comment_id(),
            author: comment.author.clone(),
            created_at: Some(now),
            updated_at: Some(now),
            body: comment.body.as_str().to_owned(),
            url: None,
        };
        held.comments.push(HeldComment {
            task: task.clone(),
            comment: added.clone(),
        });
        Ok(Some(added.unmarked()))
    }

    async fn edit_comment(
        &self,
        task: &NativeId,
        comment: &NativeId,
        body: &CommentBody,
    ) -> Result<Option<Comment>, SourceError> {
        self.commented()?;
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        let mut held = self.held_for(Some(task))?;
        let Some(found) = held
            .comments
            .iter_mut()
            .find(|held| &held.task == task && &held.comment.id == comment)
        else {
            return Ok(None);
        };
        // A comment a copy wrote is still that copy after an edit: its marker is carried over.
        found.comment.body = CommentOrigin::kept(&found.comment.body, body)?
            .as_str()
            .to_owned();
        found.comment.updated_at = Some(Utc::now());
        Ok(Some(found.comment.clone().unmarked()))
    }

    async fn delete_comment(
        &self,
        task: &NativeId,
        comment: &NativeId,
    ) -> Result<Option<NativeId>, SourceError> {
        self.commented()?;
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        let mut held = self.held_for(Some(task))?;
        let before = held.comments.len();
        held.comments
            .retain(|held| !(&held.task == task && &held.comment.id == comment));
        Ok((held.comments.len() < before).then(|| comment.clone()))
    }

    async fn delete_project(&self, id: &NativeId) -> Result<(), SourceError> {
        self.deletable(id)?;
        let mut held = self.held()?;
        held.projects.retain(|project| &project.id != id);
        held.project_dependencies
            .retain(|edge| edge.from.id() != id.0 && edge.to.id() != id.0);
        // A task filed under a project that is gone is an orphan, not a task filed under
        // nothing that exists: leaving the id would make `get_task` report membership of
        // a project no query can reach.
        for task in &mut held.tasks {
            if task.project.as_ref() == Some(id) {
                task.project = None;
            }
        }
        Ok(())
    }
}

impl InMemorySource {
    /// What a write of `assets` serves each asset at: a payload carrying bytes at the URL its
    /// digest addresses, those bytes kept to serve there, and one without them at the URL its
    /// record already records.
    fn uploads(&self, assets: &AssetWrite) -> Result<AssetUploads, SourceError> {
        if !self.declared().assets.is_native() {
            return Err(assetless(KIND));
        }
        // Nothing is kept here: the bytes are stored by `keep_assets`, once the whole write has
        // been accepted and its record written, so a refusal leaves nothing behind.
        let mut uploads = AssetUploads::default();
        for payload in &assets.assets {
            let digest = Digest::of(payload)?;
            if uploads.0.contains_key(&payload.name) {
                return Err(SourceError::Refused {
                    message: format!(
                        "the asset {} is given twice; next: give each asset once",
                        payload.name
                    ),
                });
            }
            let url =
                match &payload.bytes {
                    Some(_) => served_at(&payload.sha256, &payload.name),
                    // Reused only when this source really holds the bytes the record names — or
                    // this very write sends them under another name: a record a caller handed over
                    // is no evidence of an upload on its own.
                    None => assets
                        .recorded_assets
                        .as_ref()
                        .and_then(|recorded| recorded.reusable(&payload.name, &payload.sha256))
                        .filter(|url| !url.is_empty())
                        .filter(|_| {
                            assets.assets.iter().any(|other| {
                                other.bytes.is_some() && other.sha256 == payload.sha256
                            }) || self
                                .held()
                                .is_ok_and(|held| held.blobs.contains_key(&digest))
                        })
                        .map(str::to_owned)
                        .ok_or_else(|| SourceError::Refused {
                            message: format!(
                                "the asset {} carries no bytes and nothing records an upload of it \
                             with sha256 {}; next: send its bytes",
                                payload.name, payload.sha256
                            ),
                        })?,
                };
            uploads.0.insert(
                payload.name.clone(),
                AssetUpload {
                    sha256: payload.sha256.clone(),
                    url,
                },
            );
        }
        Ok(uploads)
    }

    /// Make the record `id` hold exactly the assets `write` names.
    fn keep_assets(
        &self,
        owner: Owner,
        id: &NativeId,
        write: &AssetWrite,
    ) -> Result<(), SourceError> {
        let mut held = self.held()?;
        held.assets
            .retain(|asset| asset.owner != owner || &asset.record != id);
        for payload in &write.assets {
            let digest = Digest::of(payload)?;
            if let Some(bytes) = &payload.bytes {
                held.blobs.insert(digest.clone(), bytes.clone());
            }
            held.assets.push(HeldAsset {
                owner,
                record: id.clone(),
                name: payload.name.clone(),
                sha256: digest,
            });
        }
        Ok(())
    }

    fn listed_assets(&self, owner: Owner, id: &NativeId) -> Result<Vec<Asset>, SourceError> {
        Ok(self
            .held()?
            .assets
            .iter()
            .filter(|asset| asset.owner == owner && &asset.record == id)
            .map(|asset| Asset {
                name: asset.name.clone(),
                sha256: asset.sha256.0.clone(),
                content_type: asset.name.content_type(),
                path: None,
            })
            .collect())
    }

    fn asset_bytes(
        &self,
        owner: Owner,
        id: &NativeId,
        name: &AssetName,
    ) -> Result<Option<Vec<u8>>, SourceError> {
        let held = self.held()?;
        Ok(held
            .assets
            .iter()
            .find(|asset| asset.owner == owner && &asset.record == id && &asset.name == name)
            .and_then(|asset| held.blobs.get(&asset.sha256))
            .cloned())
    }

    /// Refuse every document call when this source's configuration says it has none.
    ///
    /// In the same words every document-free source uses, because the refusal is the
    /// contract's own [`documentless`] rather than this plugin's wording: a caller that
    /// reached one of these methods anyway must not be able to tell which plugin was
    /// behind it apart from the kind the message names.
    fn documentary(&self) -> Result<(), SourceError> {
        if self.declared().documents.is_native() {
            return Ok(());
        }
        Err(documentless(KIND))
    }

    /// Refuse every comment call when this source's configuration says its tasks have none,
    /// in the contract's own words for the reason [`documentary`](Self::documentary) uses
    /// them.
    fn commented(&self) -> Result<(), SourceError> {
        if self.declared().comments.is_native() {
            return Ok(());
        }
        Err(commentless(KIND))
    }

    /// Refuse a write this source's configuration says it cannot take.
    ///
    /// Both refusals name what a caller has to change: the plugin, when there is no write
    /// side at all, and every key this source cannot carry rather than the first — someone
    /// correcting a document wants the whole list, not one round trip per key.
    fn writable(&self, metadata: &BTreeMap<String, serde_json::Value>) -> Result<(), SourceError> {
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        // Sorted rather than in the order the configuration happened to list them, so the
        // message a caller reads does not reshuffle when the document is reordered.
        let mut refused: Vec<&str> = self
            .declared()
            .unwritable_metadata_keys
            .iter()
            .filter(|key| metadata.contains_key(key.as_str()))
            .map(String::as_str)
            .collect();
        refused.sort_unstable();
        if refused.is_empty() {
            return Ok(());
        }
        Err(SourceError::Refused {
            message: format!(
                "cannot carry the metadata key(s) {}; next: remove them from the item being \
                 copied, or copy into a source that holds them",
                refused.join(", ")
            ),
        })
    }

    /// Refuse a narrow metadata write of `key` for the reasons [`writable`](Self::writable)
    /// refuses a whole write carrying it.
    fn metadata_writable(&self, key: &MetadataKey) -> Result<(), SourceError> {
        self.writable(&BTreeMap::from([(
            key.as_str().to_owned(),
            serde_json::Value::Null,
        )]))
    }

    /// Refuse a *create* this source's configuration says it will not take.
    ///
    /// A write naming a target is an update of an item that is already here, and an update
    /// is not what leaves a half-written destination behind — so only the create is
    /// checked. See [`CapabilityConfig::uncreatable_titles`] for why this is configurable.
    fn creatable(&self, target: Option<&NativeId>, title: &str) -> Result<(), SourceError> {
        if target.is_some() {
            return Ok(());
        }
        if !self
            .declared()
            .uncreatable_titles
            .iter()
            .any(|refused| refused == title)
        {
            return Ok(());
        }
        Err(SourceError::Refused {
            message: format!(
                "this source will not create an item titled {title:?}; next: retitle it, or \
                 copy into a source that takes it"
            ),
        })
    }

    /// Refuse an *update* this source's configuration says it stops part way through.
    ///
    /// Called once the item has already been changed, which is the whole point: what is
    /// under test above this source is an engine that meets a destination it has half
    /// written, and no refusal made before the change would pose that question.
    fn half_written(&self, target: Option<&NativeId>, title: &str) -> Result<(), SourceError> {
        if target.is_none() {
            return Ok(());
        }
        if !self
            .declared()
            .half_written_titles
            .iter()
            .any(|refused| refused == title)
        {
            return Ok(());
        }
        Err(SourceError::Refused {
            message: format!(
                "this source stopped part way through updating an item titled {title:?};                  next: the item is half written, so put it back before copying again"
            ),
        })
    }

    /// Refuse a delete a source with no write side has no business doing, and one its
    /// configuration says it will not take.
    fn deletable(&self, id: &NativeId) -> Result<(), SourceError> {
        if !self.declared().writes.is_supported() {
            return Err(unwritable(KIND));
        }
        if !self
            .declared()
            .undeletable_ids
            .iter()
            .any(|refused| refused == id)
        {
            return Ok(());
        }
        Err(SourceError::Refused {
            message: format!(
                "this source will not remove {id}; next: remove it here by hand, or copy \
                 into a source that takes it back"
            ),
        })
    }
}

/// Refuse a task list naming its own task or one task twice, naming the field.
///
/// With no name of its own to recognise — a plugin learns its configured name nowhere this one
/// reads — only a bare entry is recognised as naming this source's task.
fn listed(field: &str, near: &NativeId, list: &[TaskRef]) -> Result<(), SourceError> {
    TaskRef::listed(field, near, None, list.to_vec())
        .map(|_| ())
        .map_err(|message| SourceError::Refused {
            message: format!("cannot represent the field `{field}`: {message}"),
        })
}

fn set_key(
    metadata: &mut BTreeMap<String, serde_json::Value>,
    key: &MetadataKey,
    value: &serde_json::Value,
) {
    if metadata.get(key.as_str()) != Some(value) {
        metadata.insert(key.as_str().to_owned(), value.clone());
    }
}

/// Where `id` sits among the ids given, or `None` when it sits nowhere.
fn position_of<'a>(ids: impl Iterator<Item = &'a NativeId>, id: &NativeId) -> Option<usize> {
    ids.enumerate()
        .find(|(_, held)| *held == id)
        .map(|(position, _)| position)
}

/// The refusal for a `target` this source does not hold.
fn missing(id: &NativeId, what: &str) -> SourceError {
    SourceError::Refused {
        message: format!(
            "{id} names no {what} this source holds; next: copy with --recreate to create one \
             instead of updating"
        ),
    }
}

/// `wanted` when nothing holds it, or the first `wanted-N` that is free.
///
/// A destination decides its own ids: the id an item was read under at its source is a
/// suggestion, and taking it verbatim when something else already answers to it would make
/// which item a lookup returns arbitrary.
fn unused<'a>(ids: impl Iterator<Item = &'a NativeId>, wanted: &NativeId) -> NativeId {
    let taken: Vec<&NativeId> = ids.collect();
    if !taken.contains(&wanted) {
        return wanted.clone();
    }
    (2_u32..)
        .map(|attempt| NativeId(format!("{wanted}-{attempt}")))
        .find(|candidate| !taken.contains(&candidate))
        .expect("an unbounded suffix eventually clears a finite set of ids")
}

/// The written edges, with this source's own id as the near end of each.
fn rooted(depends_on: &[DependencyEdge], near: &NativeId, kind: ItemKind) -> Vec<DependencyEdge> {
    depends_on
        .iter()
        .map(|edge| DependencyEdge {
            from: DependencyEndpoint::from_native(near.clone(), kind),
            to: edge.to.clone(),
            kind: edge.kind,
        })
        .collect()
}

impl Held {
    /// One parent write, decided and made on what this source holds.
    fn set_parent(&mut self, write: &ParentWrite) -> ParentAnswer {
        let Some(child) = self.tasks.iter().find(|task| task.id == write.child) else {
            return ParentAnswer::Missing {
                what: write.child.clone(),
            };
        };
        let version = self.version_of(child);
        if let Some(expected) = &write.if_version
            && expected != &version
        {
            return ParentAnswer::VersionMoved {
                found: Some(version),
            };
        }
        if self.parents.get(&write.child) == write.parent.as_ref() {
            return ParentAnswer::Unchanged {
                version: Some(version),
            };
        }
        if let Some(parent) = &write.parent {
            if !self.tasks.iter().any(|task| &task.id == parent) {
                return ParentAnswer::Missing {
                    what: parent.clone(),
                };
            }
            if let Some(reason) = cycle(&self.parents, &write.child, parent) {
                return ParentAnswer::Refused { reason };
            }
            self.parents.insert(write.child.clone(), parent.clone());
        } else {
            self.parents.remove(&write.child);
        }
        let version = self
            .tasks
            .iter()
            .find(|task| task.id == write.child)
            .map(|task| self.version_of(task));
        ParentAnswer::Written { version }
    }
}

/// Why making `parent` the parent of `child` would close a cycle, or `None` when it would not:
/// `parent` is `child` itself or already one of its descendants.
fn cycle(
    parents: &BTreeMap<NativeId, NativeId>,
    child: &NativeId,
    parent: &NativeId,
) -> Option<String> {
    let mut at = Some(parent);
    let mut seen = std::collections::BTreeSet::new();
    while let Some(ancestor) = at {
        if ancestor == child {
            return Some(format!(
                "making {parent} the parent of {child} would be a cycle: {parent} is {child} or \
                 already under it"
            ));
        }
        if !seen.insert(ancestor.clone()) {
            break;
        }
        at = parents.get(ancestor);
    }
    None
}

/// Replace every forward edge at `near` with `edges`.
///
/// A write says what an item depends on now, so an edge the copy no longer carries is one
/// the source no longer has — leaving it would make a second copy of an item whose
/// dependency was removed keep depending on it.
fn replace_edges(held: &mut Vec<DependencyEdge>, near: &NativeId, edges: Vec<DependencyEdge>) {
    held.retain(|edge| &edge.from != near);
    held.extend(edges);
}

impl Held {
    /// `C-<n>` for the smallest positive `n` no comment of this source already answers to.
    ///
    /// Unique across the whole source rather than per task, so a comment id pasted against
    /// the wrong task names nothing there instead of naming a different comment.
    fn unused_comment_id(&self) -> NativeId {
        (1_u64..)
            .map(|n| NativeId(format!("C-{n}")))
            .find(|candidate| {
                !self
                    .comments
                    .iter()
                    .any(|held| &held.comment.id == candidate)
            })
            .expect("an unbounded counter eventually clears a finite set of ids")
    }

    /// Learn any label a written item carries that this source did not already know.
    ///
    /// Keyed by id, because that is what `labels` answers with and what a duplicate would
    /// make ambiguous.
    fn adopt_labels(&mut self, labels: &[Label]) {
        for label in labels {
            if !self.labels.iter().any(|held| held.id == label.id) {
                self.labels.push(label.clone());
            }
        }
    }
}

/// Put `status` at `category`, spelled as the category's own word, unless it is already there —
/// in which case the name it holds is kept.
fn set_category(status: &mut Status, category: StatusCategory) {
    if status.category != category {
        *status = Status {
            category,
            name: serde_json::to_value(category)
                .ok()
                .and_then(|spelled| spelled.as_str().map(str::to_owned))
                .expect("a status category serialises as its own word"),
        };
    }
}
