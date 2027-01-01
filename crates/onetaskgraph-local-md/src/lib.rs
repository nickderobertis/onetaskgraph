//! A stateless onetaskgraph source over hand-authored Markdown files.
//!
//! # What this source declares, field by field
//!
//! One verdict per field of [`Capabilities`]. This source reads the whole folder before it
//! answers anything, so every predicate is applied here rather than pushed at a remote
//! service — which is what `Support::Native` means in the plugin contract: *the source
//! applies this predicate itself*, wherever it applies it. No *predicate* here is
//! unsupported, and none could be: a filter over files already read is a filter over files
//! already read. `documents` is not a predicate at all — it says whether this source has
//! documents in the first place, and this one does: a third folder beside the other two.
//!
//! *Proven* means a shared journey drives it against the real binary over this source's
//! own row in `crates/onetaskgraph-e2e-support/src/fixtures.rs`, and
//! `every_row_declares_exactly_what_its_plugin_reports` is what keeps this list and
//! [`capabilities`](TaskSource::capabilities) from parting.
//!
//! | Field | Verdict |
//! | --- | --- |
//! | `projects` | **Supported and proven.** `projects/` is a folder of its own, and a task's `project:` key is what files it under one. |
//! | `documents` | **Supported and proven.** `documents/` is a folder of its own beside the other two, read on the same terms: recursively, with a file's path under it and without `.md` as its identifier. A document's front matter is a task's minus the two things a document is not — no `status` and no `depends_on` — and both are refused rather than ignored. |
//! | `comments` | **Supported and proven.** A task's comments are an optional trailing `## Comments` section of the task's own file — human-readable, full fidelity, never JSON — in exactly the shape [`COMMENTS_HEADING`] documents. The section is not the task's content, and nothing a copy writes into the file adds, changes or removes it. |
//! | `assets` | **Supported and proven.** A record's image assets are files in a directory of their own beside the record's file — `<id>.assets/` — under the names its content references them by; written with the record, replaced and removed with it, and never touched for a record whose content references none. See `docs/local-md.md`. |
//! | `priority` | **Supported,** and proven by this crate's `tests/priority.rs`. A task's optional `priority:` front-matter key holds `none`, `urgent`, `high`, `medium` or `low`; an absent key is `none`, `none` is never written, and any other value makes the file malformed naming the key. A project has no priority, so the key there is refused rather than ignored. |
//! | `assignees` | **Supported,** when `config.assignees: true`, and proven by `onetaskgraph-e2e`'s `assignees` journeys. A task's `assignees:` front-matter list holds every person it is assigned to, as the strings given; a write replaces it with one person or none. Without the setting the key is neither read nor written, and every file is exactly what it was before assignees existed. |
//! | `filter_by_priority` | **Supported,** and proven by this crate's `tests/priority.rs`, over that `priority:` key: a task is kept when its priority is any value asked for. |
//! | `filter_by_comment_activity` | **Supported,** and proven by this crate's `tests/commented_since.rs`, over the comments section each task file already holds: a task is kept when one of its comments' `created_at` or `updated_at` is at or after `commented_since`. A task here has no `updated_at` of its own, so those comment times are the only evidence read, and a task with no comments section never matches. |
//! | `filter_by_metadata` | **Supported,** and proven by this crate's `tests/metadata_origin.rs`, over the `metadata:` front-matter map each task file already holds: a task is kept when every value the query names is a string equal to it at that key and nested path. Applied in process over the files a task read parses anyway. |
//! | `filter_by_origin` | **Supported,** and proven by the same tests, over the `onetaskgraph.origin` entry of that map: a task is kept when it is exactly the query's qualified id. |
//! | `reconcile_status` | **Unsupported — unsupportable.** A file's own `status:` is the whole of a task's status, with no closure beside it to contradict it, so nothing could need reconciling. |
//! | `complete_by_issue` | **Unsupported — unsupportable.** A folder holds no issue a landing's `closes` names, and its status is its closure. |
//! | `orphan_tasks` | **Supported and proven.** A task document with no `project:` key belongs to none. |
//! | `filter_by_label` | **Supported and proven,** over the `labels:` key, requiring every label asked for and excluding every label refused. |
//! | `filter_by_status` | **Supported and proven,** over `status:` through this instance's own `status_mapping`. |
//! | `search_title` | **Supported and proven,** over the `title:` key. |
//! | `search_content` | **Supported and proven,** over the document body below the front matter. |
//! | `task_dependencies` | **Supported and proven,** in both directions: the reverse read scans the folder's own `depends_on` keys, which is a read of data already in hand rather than an index. |
//! | `project_dependencies` | **Supported and proven,** in both directions, the same way. |
//! | `max_page_size` | **Supported and proven.** [`MAX_PAGE_SIZE`], the largest page one folder scan returns. |
//!
//! # Where this source's root is measured from
//!
//! [`LocalMdConfig::root`] may be relative, and which directory it is relative to is the
//! configuration layer that supplied it rather than anything this source decides: a
//! configuration document's relative root is resolved against the directory holding that
//! document before this plugin is built, and one from the environment layer or a flag
//! resolves against the process working directory. See [`DOCUMENT_RELATIVE_FIELDS`], and
//! "Relative paths in a configuration document" in `README.md` for the whole rule.
//!
//! # Where this source says an entity is
//!
//! Every task, project and document this source reports carries a `Location::Path` naming
//! the canonicalized absolute path of the file it was read from — the same path this source
//! already computes, because the configured root and every traversed path are canonicalized
//! and an identifier escaping the root is refused. That is what the location contract is
//! for on this backend: a reader holding one of these entities can print the path or read
//! the contents out for a person, knowing nothing about this plugin.
//!
//! # What this source writes in place
//!
//! Beside a copy's whole-file write, five narrow writes edit a file that is already there
//! and leave every byte they do not own as it was: a task's `status:` line, its `priority:`
//! line, its `delivered_by:` entry, its content — the body between the front matter and the
//! comments section — and one entry of the `metadata:` block of a task, a project or a
//! document. All five replace the file through a staging file and a rename, so a reader
//! sees the record before the write or after it and never part of either. The content write
//! and the metadata write are also verified by reading the edited text back before anything
//! is written, and refuse rather than reformat what they cannot edit narrowly;
//! [`STAGING_SUFFIX`] states the metadata write's rules and
//! [`set_task_content`](TaskSource::set_task_content) on [`LocalMdSource`] the content
//! write's.
#![deny(missing_docs)]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        RwLock, RwLockReadGuard, RwLockWriteGuard,
        atomic::{AtomicU64, Ordering},
    },
};

use chrono::{DateTime, Utc};
use onetaskgraph_plugin_api::{
    Asset, AssetName, AssetWrite, AssetsWritten, Capabilities, Classification, Comment,
    CommentBody, CommentCopy, CommentOrigin, Cursor, DependencyEdge, DependencyEndpoint,
    DependencyKind, DependencySupport, Designator, Direction, Document, DocumentQuery, Health,
    HeldVersion, ItemKind, ItemWrite, Label, LabelFilter, Location, MetadataKey, NativeId,
    NewComment, Page, PageRequest, Priority, Project, ProjectFilter, ProjectQuery, Repository,
    SecretResolver, SourceError, SourceName, SourcePlugin, Status, StatusCategory, Support, Task,
    TaskDetailRead, TaskQuery, TaskRef, TaskSource, TaskUpdate, TaskUpdateOutcome, TextFields,
    TextQuery, TitleTemplate, UpdatedField, Visibility, WriteSupport, WriteTarget,
};
use schemars::{Schema, schema_for};
use serde::{Deserialize, Serialize};

mod assets;
pub mod change_token;
mod containment;
mod hold;
#[cfg(windows)]
mod probe;
#[cfg(any(windows, test))]
mod unlinking;
mod yaml;

/// The registry name for this plugin.
pub const KIND: &str = "local-md";

/// The `config:` fields of this plugin whose value is a filesystem path, as dotted paths
/// into the block.
///
/// A relative value at one of these, **supplied by a configuration document**, is resolved
/// against the directory holding that document before this plugin is built; supplied
/// through the environment or a flag it keeps resolving against the process working
/// directory, because there is no document to rebase it on. The rule is stated once, for a
/// reader of either side, under "Relative paths in a configuration document" in
/// `README.md`.
///
/// Spelled here because a plugin's fields are the plugin's: this is what
/// [`SourcePlugin::document_relative_paths`] answers with, and
/// `document_relative_fields_are_fields_this_plugin_declares` in `tests/plugin.rs` holds
/// every name here to the configuration schema this plugin publishes.
// llmlint: ignore[invalid_states_unrepresentable] These are field names of this plugin's
// own `config:` block, and the type that would make a wrong one unrepresentable does not
// exist: every string is a syntactically valid field name, and what makes one *valid* is
// being a property of the schema `config_schema` publishes, which is a fact about this
// plugin rather than about a type. `document_relative_fields_are_fields_this_plugin_declares`
// in `tests/plugin.rs` is the executable check that holds every name here to that schema.
pub const DOCUMENT_RELATIVE_FIELDS: &[&str] = &["root"];
/// The largest page returned by a folder scan.
pub const MAX_PAGE_SIZE: u32 = 200;

/// Configuration for a Markdown folder source.
#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocalMdConfig {
    /// Folder containing `tasks/`, `projects/` and `documents/`.
    pub root: PathBuf,
    /// Case-insensitive source status to normalized-category mapping.
    #[serde(default = "default_statuses")]
    pub status_mapping: BTreeMap<String, StatusCategory>,
    /// The link types this source would mirror natively — none, as a folder of Markdown has no
    /// relation of its own: a type naming a `native` word is refused when the source is built.
    #[serde(default)]
    pub link_types: BTreeMap<String, onetaskgraph_plugin_api::LinkTypeConfig>,
    /// Whether this source's tasks hold assignees, in an `assignees:` list of their front
    /// matter. `false`, the default, reads no task's and writes none — every file is read and
    /// written exactly as it was before assignees existed.
    #[serde(default)]
    pub assignees: bool,
}

/// The mapping a source with no `status_mapping:` of its own reads statuses through.
///
/// **Every normalized category's own canonical word classifies as that category**, so a
/// task that persists the word onetaskgraph itself prints — `in-progress` as readily as
/// `queued` or `done` — reads back as what it says rather than as unknown. That is a rule
/// about the whole vocabulary rather than a list somebody keeps in step:
/// `every_normalized_category_word_reads_back_as_itself` in `tests/status_mapping.rs`
/// drives it off [`StatusCategory`]'s own variants, so a category added later with no
/// word here fails there.
///
/// The display aliases sit beside those words rather than instead of them: `in progress`
/// and `doing` for `in-progress`, `in review` for `in-review`, `canceled` for `cancelled`.
fn default_statuses() -> BTreeMap<String, StatusCategory> {
    [
        ("draft", StatusCategory::Draft),
        ("backlog", StatusCategory::Backlog),
        ("todo", StatusCategory::Todo),
        ("queued", StatusCategory::Queued),
        ("in progress", StatusCategory::InProgress),
        ("in-progress", StatusCategory::InProgress),
        ("doing", StatusCategory::InProgress),
        ("in review", StatusCategory::InReview),
        ("in-review", StatusCategory::InReview),
        ("done", StatusCategory::Done),
        ("cancelled", StatusCategory::Cancelled),
        ("canceled", StatusCategory::Cancelled),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect()
}

/// Factory for [`LocalMdSource`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Plugin;

impl SourcePlugin for Plugin {
    fn kind(&self) -> &'static str {
        KIND
    }
    fn config_schema(&self) -> Schema {
        schema_for!(LocalMdConfig)
    }
    fn document_relative_paths(&self) -> &'static [&'static str] {
        DOCUMENT_RELATIVE_FIELDS
    }
    fn build(
        &self,
        name: &SourceName,
        config: &serde_json::Value,
        _secrets: &dyn SecretResolver,
    ) -> Result<Box<dyn TaskSource>, SourceError> {
        let config: LocalMdConfig =
            serde_json::from_value(config.clone()).map_err(|e| SourceError::Config {
                message: format!("source {name}: {e}"),
            })?;
        LocalMdSource::new(config)
            .map(|s| Box::new(s.named(name.clone())) as Box<dyn TaskSource>)
            .map_err(|e| match e {
                SourceError::Config { message } => SourceError::Config {
                    message: format!("source {name}: {message}"),
                },
                other => other,
            })
    }
}

/// A source which re-scans its canonical root for every request.
#[derive(Debug, Clone)]
pub struct LocalMdSource {
    root: PathBuf,
    /// The name this source's configuration gave it, once it is known.
    ///
    /// What tells `T-1` and `work:T-1` apart as one task in a `delivers` list. A source built
    /// without one — straight from [`LocalMdSource::new`] — recognises only a bare entry as
    /// naming a task of its own.
    name: Option<SourceName>,
    statuses: BTreeMap<String, StatusCategory>,
    /// The holds this source has taken on its records' files.
    holds: hold::Holds,
    /// Whether this source's configuration opted in to assignees.
    assignees: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FrontMatter {
    title: Option<String>,
    #[serde(default = "default_status")]
    status: String,
    /// A task's priority, read as YAML's own value rather than as [`Priority`] so a value
    /// that is not one is refused naming the key and the five it may be, rather than in
    /// serde's words. `None` is the key being absent and nothing else: an explicit
    /// `priority: null` is a value, and one that is not a priority.
    #[serde(default, deserialize_with = "present_value")]
    priority: Option<serde_json::Value>,
    #[serde(default)]
    labels: Vec<LabelInput>,
    project: FiledUnder,
    #[serde(default)]
    depends_on: Vec<Dependency>,
    // llmlint: ignore[invalid_states_unrepresentable, boundary_inputs_validated] `Task::url` and `Project::url` are frozen as `Option<String>` in the plugin contract, which permits source-native URL-like values; parsing here would narrow that approved boundary and is the contract owner's decision.
    url: Option<String>,
    #[serde(default)]
    metadata: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    repositories: Vec<Repository>,
    #[serde(default)]
    classification: Classification,
    /// The tasks this one delivers, read as JSON rather than as strings so an entry that is
    /// not a task id is refused naming it rather than failing the whole front matter in
    /// serde's words.
    delivers: Option<serde_json::Value>,
    /// Every task that delivers this one, read on the terms `delivers` is.
    delivered_by: Option<serde_json::Value>,
    /// A task's parent, a task of this source; never written by a file that has none.
    #[serde(default)]
    parent: Option<NativeId>,
    /// A task's assignees, read only by a source that opted in; absent is unassigned.
    #[serde(default)]
    assignees: Option<Vec<String>>,
}
/// What a front matter's `project:` key is read into, by every kind of record and by the
/// scoped read's look at that key alone — one type, so what the two accept cannot part. It is
/// the contract's own project id, which a record carries through unchanged.
type FiledUnder = Option<NativeId>;

/// The one key a scoped read looks at before it parses a record, read into the type the
/// record's own parse reads it into and ignoring every other key.
#[derive(Deserialize)]
struct Filing {
    #[serde(default)]
    project: FiledUnder,
}

fn default_status() -> String {
    "backlog".to_owned()
}

/// The front-matter keys every kind of file in this source carries.
///
/// A plain struct rather than a `#[serde(flatten)]` member of [`FrontMatter`] and
/// [`DocumentFrontMatter`]: both are `deny_unknown_fields`, serde cannot deny an unknown
/// field beside a flattened one, and denying them is exactly what makes a `status:` under
/// `documents/` a refusal rather than a shrug.
struct SharedFront {
    title: Option<String>,
    labels: Vec<LabelInput>,
    project: FiledUnder,
    url: Option<String>,
    metadata: BTreeMap<String, serde_json::Value>,
    repositories: Vec<Repository>,
    classification: Classification,
}

impl FrontMatter {
    /// This front matter split into what every kind carries, and what only work does.
    fn split(
        self,
    ) -> (
        SharedFront,
        String,
        Vec<Dependency>,
        Delivery,
        Option<serde_json::Value>,
    ) {
        (
            SharedFront {
                title: self.title,
                labels: self.labels,
                project: self.project,
                url: self.url,
                metadata: self.metadata,
                repositories: self.repositories,
                classification: self.classification,
            },
            self.status,
            self.depends_on,
            Delivery {
                delivers: self.delivers,
                delivered_by: self.delivered_by,
            },
            self.priority,
        )
    }
}

/// The two task lists a front matter holds, before they are read as task ids.
struct Delivery {
    delivers: Option<serde_json::Value>,
    delivered_by: Option<serde_json::Value>,
}

impl From<DocumentFrontMatter> for SharedFront {
    fn from(front: DocumentFrontMatter) -> Self {
        Self {
            title: front.title,
            labels: front.labels,
            project: front.project,
            url: front.url,
            metadata: front.metadata,
            repositories: front.repositories,
            classification: front.classification,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Dependency {
    // llmlint: ignore[invalid_states_unrepresentable] `NativeId` is deliberately an opaque, unvalidated string in the frozen plugin contract; this input shape preserves that contract until conversion.
    Id(String),
    Detailed {
        // llmlint: ignore[invalid_states_unrepresentable] `NativeId` is deliberately an opaque, unvalidated string in the frozen plugin contract; this input shape preserves that contract until conversion.
        id: String,
        #[serde(default)]
        kind: EdgeKind,
        /// What the far end is, when it is not the same kind of item as the near one.
        item: Option<EndpointKind>,
        /// The tracker an opaque far end is in, when it is one: `id` is then that tracker's
        /// native id, and names nothing of this folder.
        #[serde(default)]
        designator: Option<Designator>,
    },
}
/// What an expanded dependency endpoint names.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum EndpointKind {
    Task,
    Project,
}
impl From<EndpointKind> for ItemKind {
    fn from(kind: EndpointKind) -> Self {
        match kind {
            EndpointKind::Task => Self::Task,
            EndpointKind::Project => Self::Project,
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum LabelInput {
    // llmlint: ignore[invalid_states_unrepresentable] A simple label supplies both the display name and the opaque `NativeId`; the frozen contract intentionally imposes no identifier grammar.
    Name(String),
    Detailed {
        // llmlint: ignore[invalid_states_unrepresentable] `NativeId` is deliberately an opaque, unvalidated string in the frozen plugin contract; this input shape preserves that contract until conversion.
        id: String,
        name: String,
        color: Option<String>,
    },
}
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum EdgeKind {
    #[default]
    Blocks,
    Related,
}

/// The front matter of a document, which is a task's minus what a document does not have.
///
/// `deny_unknown_fields` is what makes the two omissions the contract rather than a
/// convention: a `status:` or a `depends_on:` under `documents/` is refused naming the
/// key, instead of being read and quietly dropped. A document is not work, so it has no
/// place in a status filter and none in a dependency graph.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DocumentFrontMatter {
    title: Option<String>,
    #[serde(default)]
    labels: Vec<LabelInput>,
    project: FiledUnder,
    // llmlint: ignore[invalid_states_unrepresentable, boundary_inputs_validated] `Document::url` is frozen as `Option<String>` in the plugin contract, which permits source-native URL-like values; parsing here would narrow that approved boundary and is the contract owner's decision.
    url: Option<String>,
    #[serde(default)]
    metadata: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    repositories: Vec<Repository>,
    #[serde(default)]
    classification: Classification,
}

/// One work item's Markdown file, read: a task or a project.
///
/// A document is not one of these and has no `Entry`: it carries neither the status nor
/// the edges below, so it is read straight into the contract's own [`Document`].
struct Entry {
    common: Common,
    status: Status,
    /// [`Priority::None`] for a project, which has no priority.
    priority: Priority,
    dependencies: Vec<DependencyEdge>,
    /// Empty for a project, which delivers nothing and is delivered by nothing.
    delivers: Vec<TaskRef>,
    delivered_by: Vec<TaskRef>,
    /// The file's change token, for a task; `None` for a project.
    version: Option<String>,
    /// A task's parent; `None` for a project, which has none.
    parent: Option<NativeId>,
    /// A task's assignees, for a source that opted in; `None` otherwise, and for a project.
    assignees: Option<Vec<String>>,
}

/// What every Markdown file of this source carries, whichever folder it is in.
struct Common {
    id: NativeId,
    title: String,
    body: Option<String>,
    labels: Vec<Label>,
    project: Option<NativeId>,
    url: Option<String>,
    location: Location,
    metadata: BTreeMap<String, serde_json::Value>,
    repositories: Vec<Repository>,
    classification: Classification,
}

/// Which of this source's three folders an item lives in.
///
/// The folder **is** the discriminator, for tasks, projects and documents alike; see this
/// crate's `docs/local-md.md` for why that was chosen over a metadata marker and over a
/// distinct file extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Task,
    Project,
    Document,
}

/// Whether `id` names a record inside its kind's folder: not empty, not absolute and with no
/// `..` segment, so looking it up can never reach outside this source's root.
fn confined_id(id: &str) -> bool {
    !id.is_empty()
        && Path::new(id)
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
}

fn held_as(record: onetaskgraph_plugin_api::MetadataRecord, id: &NativeId) -> hold::HeldRecord {
    hold::HeldRecord {
        record,
        id: id.clone(),
    }
}

fn kind_of(record: onetaskgraph_plugin_api::MetadataRecord) -> Kind {
    match record {
        onetaskgraph_plugin_api::MetadataRecord::Task => Kind::Task,
        onetaskgraph_plugin_api::MetadataRecord::Project => Kind::Project,
        onetaskgraph_plugin_api::MetadataRecord::Document => Kind::Document,
    }
}

impl Kind {
    const fn directory(self) -> &'static str {
        match self {
            Self::Task => "tasks",
            Self::Project => "projects",
            Self::Document => "documents",
        }
    }

    /// What one item of this kind is called, for a message a user has to act on.
    const fn noun(self) -> &'static str {
        match self {
            Self::Task => "task",
            Self::Project => "project",
            Self::Document => "document",
        }
    }
}

/// The two kinds this source reads a status and a dependency list for.
///
/// Separate from [`Kind`] because a document has neither: a signature taking one of these
/// cannot be handed a document, so the branch that would have to answer *what status does
/// a document have* does not exist to be answered wrongly.
#[derive(Debug, Clone, Copy)]
enum WorkKind {
    Task,
    Project,
}

impl WorkKind {
    const fn kind(self) -> Kind {
        match self {
            Self::Task => Kind::Task,
            Self::Project => Kind::Project,
        }
    }

    /// What a dependency edge of this kind points at, at both ends.
    const fn item(self) -> ItemKind {
        match self {
            Self::Task => ItemKind::Task,
            Self::Project => ItemKind::Project,
        }
    }
}

impl LocalMdSource {
    /// The page `p` of the tasks of `tasks` every predicate `q` carries keeps.
    fn narrowed<T: std::borrow::Borrow<Task>>(
        &self,
        tasks: impl Iterator<Item = T>,
        q: &TaskQuery,
        p: &PageRequest,
    ) -> Result<Page<Task>, SourceError> {
        let items = tasks
            .filter(|t| {
                let t: &Task = t.borrow();
                labels_match(&t.labels, &q.labels)
                    && (q.statuses.is_empty() || q.statuses.contains(&t.status.category))
                    && (q.priorities.is_empty() || q.priorities.contains(&t.priority))
                    && q.metadata_matches(&t.metadata)
                    && q.origin_matches(&t.metadata)
                    && match &q.project {
                        ProjectFilter::Any => true,
                        ProjectFilter::Orphans => t.project.is_none(),
                        ProjectFilter::Is(id) => t.project.as_ref() == Some(id),
                    }
                    && q.text
                        .as_ref()
                        .is_none_or(|x| text_match(&t.title, t.content.as_deref(), x))
            })
            .map(|t| t.borrow().clone())
            .collect();
        let items = self.commented_since(items, q)?;
        self.paginate(items, p)
    }

    /// Canonicalize and validate a configured source root.
    pub fn new(config: LocalMdConfig) -> Result<Self, SourceError> {
        let root = fs::canonicalize(&config.root).map_err(|e| SourceError::Config {
            message: format!("cannot canonicalize root {}: {e}", config.root.display()),
        })?;
        if !root.is_dir() {
            return Err(SourceError::Config {
                message: format!("root {} is not a directory", root.display()),
            });
        }
        onetaskgraph_plugin_api::LinkTypes::checked(KIND, &config.link_types, &[], &[])?;
        Ok(Self {
            root,
            name: None,
            statuses: config
                .status_mapping
                .into_iter()
                .map(|(k, v)| (k.to_lowercase(), v))
                .collect(),
            holds: hold::Holds::default(),
            assignees: config.assignees,
        })
    }

    /// This source, knowing the name its configuration gave it.
    #[must_use]
    pub fn named(mut self, name: SourceName) -> Self {
        self.name = Some(name);
        self
    }

    fn directory(&self, kind: Kind) -> Result<PathBuf, SourceError> {
        let path = self.root.join(kind.directory());
        if !path.exists() {
            return Ok(path);
        }
        // llmlint: ignore[changed_behavior_has_e2e] `exists` immediately above followed by
        // `canonicalize` failing is a filesystem TOCTOU race; deterministically forcing that
        // exact interval requires mocking the filesystem layer, which repository tests forbid.
        let canonical = fs::canonicalize(&path).map_err(|e| SourceError::Config {
            message: format!("cannot resolve {}: {e}", path.display()),
        })?;
        if !containment::within(&self.root, &canonical) {
            return Err(SourceError::Config {
                message: format!(
                    "{} escapes configured root {} (resolved as {})",
                    path.display(),
                    self.root.display(),
                    canonical.display()
                ),
            });
        }
        Ok(canonical)
    }

    fn paths(&self, kind: Kind) -> Result<Vec<PathBuf>, SourceError> {
        let _replacement = replacement_reader();

        fn visit(
            root: &Path,
            dir: &Path,
            visited: &mut BTreeSet<PathBuf>,
            out: &mut Vec<PathBuf>,
        ) -> Result<(), SourceError> {
            if !dir.exists() {
                return Ok(());
            }
            if !visited.insert(dir.to_path_buf()) {
                return Err(SourceError::Config {
                    message: format!("directory cycle reaches {}", dir.display()),
                });
            }
            let entries = match fs::read_dir(dir) {
                // A folder gone since it was listed holds nothing to list.
                Err(e) if gone(dir, &e) => return Ok(()),
                entries => entries.map_err(|e| SourceError::Unavailable {
                    message: format!("cannot read {}: {e}", dir.display()),
                })?,
            };
            for entry in entries {
                #[cfg(test)]
                let entry = interrupted(dir).map_or(entry, Err);
                let entry = match entry {
                    // A folder removed while it is listed holds nothing more to list, exactly
                    // as one gone before it was opened: macOS reports that removal through the
                    // iterator as *not found* rather than ending the listing. `emptied` is what
                    // decides it, so a folder still standing keeps its error.
                    Err(e) if emptied(dir, &e) => return Ok(()),
                    entry => entry.map_err(|e| SourceError::Unavailable {
                        message: format!("cannot read entry in {}: {e}", dir.display()),
                    })?,
                };
                let path = entry.path();
                // A narrow metadata write's staging file is never an item, and is skipped
                // before it is resolved: it may be renamed away between the listing and here.
                if entry
                    .file_name()
                    .to_string_lossy()
                    .ends_with(STAGING_SUFFIX)
                {
                    continue;
                }
                // Only a link is resolved to confine it. Anything else is named by the folder
                // it was listed in — already resolved and confined — and its own name, which
                // is its resolved path already. Resolving a plain file instead would ask the
                // filesystem to spell a path while a replacement is renamed over it, and
                // Windows can answer that instant with a spelling that is not under the root.
                //
                // An entry gone between the listing and here — another process deleting
                // or renaming it — is skipped: it is not a record of this folder any more,
                // and nothing about it was read to call malformed. `gone` is what decides
                // that, so a Windows entry that is merely on its way out is skipped here
                // too rather than reported.
                // llmlint: ignore[boundary_inputs_validated, changed_behavior_has_e2e] The
                // window between classifying an entry and reading it by path is the one the
                // code this replaces had between `canonicalize` and the read, not a new one:
                // an entry swapped for a link in between is followed either way. Closing it
                // needs a no-follow open relative to the folder's handle, which `std` does not
                // offer on every platform this ships on; and a process that can swap entries
                // under the root can already write whatever a record says. Forcing that swap
                // into that instant deterministically needs a double of the filesystem, which
                // the repository's test rules forbid.
                let linked = match entry.file_type() {
                    // llmlint: ignore[changed_behavior_has_e2e] The refusal this arm now
                    // classifies cannot be posed against this call: a `DirEntry`'s file type
                    // comes out of the listing that just named the entry — `d_type` on the
                    // filesystems this runs on, the `FindNextFile` record on Windows — so it
                    // opens nothing and never refuses for a pending deletion. It goes through
                    // `gone` so this site decides an entry's fate through the one
                    // classification the other three decide it through rather than a second
                    // spelling of half of it, and `gone` is driven both ways, over the real
                    // read interface, by this crate's own unit tests. Making this call open
                    // anything needs a filesystem that answers `DT_UNKNOWN`, which the suite
                    // cannot supply and a double would not be evidence about.
                    Err(e) if gone(&path, &e) => continue,
                    file_type => file_type
                        .map_err(|e| SourceError::Unavailable {
                            message: format!("cannot read {}: {e}", path.display()),
                        })?
                        .is_symlink(),
                };
                let canonical = if linked {
                    let canonical = match fs::canonicalize(&path) {
                        Err(e) if gone(&path, &e) && vanished(&path) => {
                            continue;
                        }
                        // A link that is still there and leads nowhere is the author's to
                        // mend, so it is reported rather than skipped.
                        canonical => canonical.map_err(|e| SourceError::Malformed {
                            message: format!("{}: {e}", path.display()),
                        })?,
                    };
                    if !containment::within(root, &canonical) {
                        return Err(SourceError::Config {
                            message: format!(
                                "{} escapes configured root {} (resolved as {})",
                                path.display(),
                                root.display(),
                                canonical.display()
                            ),
                        });
                    }
                    canonical
                } else {
                    dir.join(entry.file_name())
                };
                // A record's own asset directory holds files, never records — a `.md` file
                // kept there as an asset among them.
                let assets_of_a_record = canonical
                    .extension()
                    .is_some_and(|x| x == assets::DIRECTORY_EXTENSION)
                    && canonical.with_extension("md").is_file();
                if canonical.is_dir() && assets_of_a_record {
                    continue;
                }
                if canonical.is_dir() {
                    visit(root, &canonical, visited, out)?;
                } else if canonical
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| x.eq_ignore_ascii_case("md"))
                {
                    if canonical
                        .strip_prefix(root)
                        .ok()
                        .and_then(Path::to_str)
                        .is_none()
                    {
                        return Err(SourceError::Malformed {
                            message: format!("{} is not a UTF-8 path", canonical.display()),
                        });
                    }
                    out.push(canonical);
                }
            }
            Ok(())
        }
        let directory = self.directory(kind)?;
        let mut paths = Vec::new();
        visit(&self.root, &directory, &mut BTreeSet::new(), &mut paths)?;
        paths.sort();
        paths.dedup();
        Ok(paths)
    }

    /// One listed file's whole text, or `None` when it is gone from its folder since it was
    /// listed — which [`gone`] decides, so a file Windows is only part-way through removing
    /// reads as gone rather than as a record this source may not have.
    fn read_listed(path: &Path) -> Result<Option<String>, SourceError> {
        let _replacement = replacement_reader();
        // llmlint: ignore[boundary_inputs_validated] This read by path is the other end of the
        // window `paths` states where it classifies the entry: the code this replaces read by
        // path after `canonicalize` and followed a swapped-in link just the same. Closing it
        // needs a no-follow open relative to the folder's handle, which `std` does not offer
        // on every platform this ships on.
        match fs::read_to_string(path) {
            Err(e) if gone(path, &e) => Ok(None),
            text => text.map(Some).map_err(|e| SourceError::Malformed {
                message: format!("{}: {e}", path.display()),
            }),
        }
    }

    /// One file's whole text.
    fn read_text(path: &Path) -> Result<String, SourceError> {
        let _replacement = replacement_reader();
        fs::read_to_string(path).map_err(|e| SourceError::Malformed {
            message: format!("{}: {e}", path.display()),
        })
    }

    /// The YAML front matter and the body of `text`, the contents of the file at `path`, split
    /// apart.
    ///
    /// The YAML is [`front_yaml`]'s, whose last line keeps its line ending.
    fn split_text<'t>(path: &Path, text: &'t str) -> Result<(&'t str, &'t str), SourceError> {
        front_matter(text)
            .and_then(|(_, body_at)| Some((front_yaml(text)?, &text[body_at..])))
            .ok_or_else(|| unfronted(path))
    }

    /// Everything a task, a project and a document all carry, read out of one file.
    ///
    /// The location is that file's own canonical absolute path, which is what makes this
    /// backend's answer to *where is it* something a reader can act on: print the path, or
    /// read the contents out, with no knowledge of this plugin.
    fn common(
        &self,
        kind: Kind,
        path: &Path,
        body: &str,
        front: SharedFront,
    ) -> Result<Common, SourceError> {
        let base = self.directory(kind)?;
        let relative = path
            .strip_prefix(&base)
            .map_err(|_| SourceError::Malformed {
                message: format!("{} is outside {}", path.display(), base.display()),
            })?;
        let not_utf8 = || SourceError::Malformed {
            message: format!("{} is not a UTF-8 path", path.display()),
        };
        let id = relative
            .with_extension("")
            .to_str()
            .ok_or_else(not_utf8)?
            .replace('\\', "/");
        let fallback = body
            .lines()
            .find_map(|line| {
                line.strip_prefix("# ")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .map(str::to_owned)
            .unwrap_or_else(|| {
                relative
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
        // Exactly the content the file holds — `body_text` has already taken off the file's
        // own framing — so whitespace at either end is content like any other.
        Ok(Common {
            id: NativeId(id),
            title: front.title.unwrap_or(fallback),
            body: (!body.is_empty()).then(|| body.to_owned()),
            labels: labels_of(front.labels),
            project: front.project,
            url: front.url,
            location: Location::Path(path.to_str().ok_or_else(not_utf8)?.to_owned()),
            metadata: front.metadata,
            repositories: Repository::unique(front.repositories).map_err(|message| {
                SourceError::Malformed {
                    message: format!("{}: {message}", path.display()),
                }
            })?,
            classification: front.classification,
        })
    }

    fn parse(&self, kind: WorkKind, path: &Path) -> Result<Entry, SourceError> {
        self.parse_text(kind, path, &Self::read_text(path)?)
    }

    /// The work item `text` reads as, were it the contents of the file at `path`.
    fn parse_text(&self, kind: WorkKind, path: &Path, text: &str) -> Result<Entry, SourceError> {
        // Every caller canonicalizes and confines the path before parsing it. Keeping that
        // invariant explicit here makes future internal callers notice if they skip the
        // boundary check without duplicating an unreachable user-facing branch.
        debug_assert!(path.starts_with(&self.root));
        let (yaml, body) = Self::split_text(path, text)?;
        let mut front: FrontMatter = yaml::from_str(yaml).map_err(|e| SourceError::Malformed {
            message: format!("{}: {e}", path.display()),
        })?;
        let parent = front.parent.take();
        let assignees = front.assignees.take();
        let (shared, status, depends_on, delivery, priority) = front.split();
        // A task's comments section is not its content: what a query searches, a copy reads
        // and `task show` prints as the body is everything above it. A project has no
        // comments, so a `## Comments` heading in one is ordinary content.
        // Nor is a stored answers block, which ends a task's text above its section and a
        // project's body.
        let content = match kind {
            WorkKind::Task => {
                let (above, comments) = sectioned(body);
                content_of(above, comments.is_some())
            }
            WorkKind::Project => content_of(body, false),
        };
        let common = self.common(kind.kind(), path, content, shared)?;
        let status = Status {
            category: self
                .statuses
                .get(&status.to_lowercase())
                .copied()
                .unwrap_or(StatusCategory::Unknown),
            name: status,
        };
        let from = common.id.clone();
        let item_kind = kind.item();
        // A bare `depends_on: [b]` names this source's own item, colons and all, so it
        // stays an opaque native id. The expanded form is where an author says otherwise:
        // `{id: other:P-9, item: project}` names a far end this source cannot hold, and
        // `DependencyEndpoint::new` is what validates that qualified id.
        let dependencies = depends_on
            .into_iter()
            .map(|d| match d {
                // llmlint: ignore[boundary_inputs_validated] Dependency targets use the frozen contract's deliberately opaque, unvalidated `NativeId`; rejecting a value here would narrow that public contract.
                Dependency::Id(id) => Ok(DependencyEdge {
                    from: DependencyEndpoint::from_native(from.clone(), item_kind),
                    to: DependencyEndpoint::from_native(NativeId(id), item_kind),
                    kind: DependencyKind::Blocks,
                }),
                Dependency::Detailed {
                    id,
                    kind,
                    item,
                    designator,
                } => Ok(DependencyEdge {
                    from: DependencyEndpoint::from_native(from.clone(), item_kind),
                    to: match designator {
                        Some(designator) => DependencyEndpoint::opaque(
                            designator,
                            id,
                            item.map_or(item_kind, Into::into),
                        ),
                        None => DependencyEndpoint::new(id, item.map_or(item_kind, Into::into)),
                    }
                    .map_err(|message| SourceError::Malformed {
                        message: format!("{}: {message}", path.display()),
                    })?,
                    kind: match kind {
                        EdgeKind::Blocks => DependencyKind::Blocks,
                        EdgeKind::Related => DependencyKind::Related,
                    },
                }),
            })
            .collect::<Result<Vec<_>, SourceError>>()?;
        let priority = match (kind, priority) {
            (_, None) => Priority::None,
            (WorkKind::Task, Some(value)) => priority_of(path, &value)?,
            (WorkKind::Project, Some(_)) => {
                return Err(SourceError::Malformed {
                    message: format!(
                        "{}: `priority` belongs to a task, and this is a project; next: remove \
                         it, or move it to a task of this project",
                        path.display()
                    ),
                });
            }
        };
        let (delivers, delivered_by) = match kind {
            WorkKind::Task => (
                self.task_list("delivers", &common.id, path, delivery.delivers.as_ref())?,
                self.task_list(
                    "delivered_by",
                    &common.id,
                    path,
                    delivery.delivered_by.as_ref(),
                )?,
            ),
            WorkKind::Project => {
                if delivery.delivers.is_some() || delivery.delivered_by.is_some() {
                    return Err(SourceError::Malformed {
                        message: format!(
                            "{}: `delivers` and `delivered_by` belong to a task, and this is a \
                             project; next: move them to the task that delivers",
                            path.display()
                        ),
                    });
                }
                (Vec::new(), Vec::new())
            }
        };
        Ok(Entry {
            common,
            status,
            priority,
            dependencies,
            delivers,
            delivered_by,
            version: matches!(kind, WorkKind::Task).then(|| change_token::spell(text.as_bytes())),
            parent: parent.filter(|_| matches!(kind, WorkKind::Task)),
            // Every person the file names, as many as a person wrote there; read only once the
            // source opted in, and never of a project.
            assignees: (self.assignees && matches!(kind, WorkKind::Task))
                .then(|| assignees.unwrap_or_default()),
        })
    }

    /// One of a task file's two task lists, read as task ids.
    fn task_list(
        &self,
        field: &str,
        id: &NativeId,
        path: &Path,
        value: Option<&serde_json::Value>,
    ) -> Result<Vec<TaskRef>, SourceError> {
        TaskRef::from_value(field, id, self.name.as_ref(), value).map_err(|message| {
            SourceError::Malformed {
                message: format!("{}: {message}", path.display()),
            }
        })
    }

    /// One file under `documents/`, read straight into the contract's own type.
    ///
    /// There is no `Entry` on this path because there is nothing to hold in one: a
    /// document has no status and no edges, so what a work item's parse computes for those
    /// two has nothing here to compute it from.
    fn parse_document(&self, path: &Path) -> Result<Document, SourceError> {
        self.parse_document_text(path, &Self::read_text(path)?)
    }

    /// The document `text` reads as, were it the contents of the file at `path`.
    fn parse_document_text(&self, path: &Path, text: &str) -> Result<Document, SourceError> {
        debug_assert!(path.starts_with(&self.root));
        let (yaml, body) = Self::split_text(path, text)?;
        let front: DocumentFrontMatter =
            yaml::from_str(yaml).map_err(|e| SourceError::Malformed {
                message: format!("{}: {e}", path.display()),
            })?;
        let common = self.common(Kind::Document, path, content_of(body, false), front.into())?;
        Ok(Document {
            version: None,
            id: common.id,
            title: common.title,
            content: common.body,
            project: common.project,
            labels: common.labels,
            url: common.url,
            location: Some(common.location),
            created_at: None,
            updated_at: None,
            metadata: common.metadata,
            repositories: common.repositories,
            classification: common.classification,
        })
    }

    /// Every record of `kind` that `scope` could admit, read in full.
    ///
    /// A file removed since the folder was listed is skipped. A file whose front matter
    /// files it outside `scope` is skipped before it is parsed, so a record another project
    /// holds cannot fail a query about this one; a file that cannot be shown to be outside it
    /// is parsed, and fails the read when it does not parse. `scope` is only ever a
    /// narrowing, and the caller still applies it to what comes back.
    fn parse_work_records(
        &self,
        kind: WorkKind,
        scope: &ProjectFilter,
    ) -> Result<Vec<Entry>, SourceError> {
        self.paths(kind.kind())?
            .into_iter()
            .filter_map(|path| match Self::read_listed(&path) {
                Ok(Some(text)) if outside(&text, scope) => None,
                Ok(Some(text)) => Some(self.parse_text(kind, &path, &text)),
                Ok(None) => None,
                Err(error) => Some(Err(error)),
            })
            .collect()
    }

    /// As [`Self::parse_work_records`], for the files under `documents/`.
    fn parse_document_records(&self, scope: &ProjectFilter) -> Result<Vec<Document>, SourceError> {
        self.paths(Kind::Document)?
            .into_iter()
            .filter_map(|path| match Self::read_listed(&path) {
                Ok(Some(text)) if outside(&text, scope) => None,
                Ok(Some(text)) => Some(self.parse_document_text(&path, &text)),
                Ok(None) => None,
                Err(error) => Some(Err(error)),
            })
            .collect()
    }

    /// The confined path `id` names under `kind`, when this source holds one, resolved by
    /// [`Self::confined`].
    fn locate(&self, kind: Kind, id: &NativeId) -> Result<Option<PathBuf>, SourceError> {
        let _replacement = replacement_reader();
        let base = self.directory(kind)?;
        let candidate = base.join(&id.0).with_extension("md");
        if !candidate.exists() {
            return Ok(None);
        }
        self.confined(&base, &candidate)
    }

    /// Where `candidate`, a record's path under `base`, really is, by the rule
    /// [`Self::paths`] lists by: its folder resolved and confined — `base` already is, so a
    /// folder that is `base` is not resolved again — the file itself resolved only when it is
    /// a link, and containment judged by [`containment::within`], whatever spelling Windows
    /// resolves either in. Another process may be renaming a replacement over that file,
    /// and Windows can spell a plain file resolved in that instant with a path outside the
    /// root, so a plain file is never resolved. `None` when the record is not there — its
    /// folder absent, a segment a file rather than a folder, or the file gone in between —
    /// and a link that leads nowhere is malformed, as the listing reports it.
    fn confined(&self, base: &Path, candidate: &Path) -> Result<Option<PathBuf>, SourceError> {
        // Not there, or under a segment that is a file rather than a folder: no record.
        let absent = |path: &Path, e: &std::io::Error| {
            gone(path, e) || e.kind() == std::io::ErrorKind::NotADirectory
        };
        let unreadable = |path: &Path, e: std::io::Error| SourceError::Unavailable {
            message: format!("cannot read {}: {e}", path.display()),
        };
        let (Some(folder), Some(name)) = (candidate.parent(), candidate.file_name()) else {
            return Ok(None);
        };
        let inside = |path: &Path| {
            if containment::within(base, path) {
                Ok(())
            } else {
                Err(SourceError::Config {
                    message: format!(
                        "{} escapes configured root {} (resolved as {})",
                        candidate.display(),
                        self.root.display(),
                        path.display()
                    ),
                })
            }
        };
        // The record's own folder is `base` itself — already resolved and confined — unless
        // its id names a subfolder, and only then is the folder resolved again.
        let folder = if folder == base {
            folder.to_path_buf()
        } else {
            let folder = match fs::canonicalize(folder) {
                Err(e) if absent(folder, &e) => return Ok(None),
                folder_path => folder_path.map_err(|e| unreadable(folder, e))?,
            };
            inside(&folder)?;
            folder
        };
        let path = folder.join(name);
        match fs::symlink_metadata(&path) {
            Err(e) if absent(&path, &e) => Ok(None),
            Err(e) => Err(unreadable(&path, e)),
            Ok(meta) if meta.file_type().is_symlink() => {
                let canonical = fs::canonicalize(&path).map_err(|e| SourceError::Malformed {
                    message: format!("{}: {e}", path.display()),
                })?;
                inside(&canonical)?;
                Ok(Some(canonical))
            }
            Ok(_) => Ok(Some(path)),
        }
    }

    /// The record `id` names under `kind`, found by [`Self::confined`]: a file gone in
    /// between is not held, as a listing would skip it, and a link that leads nowhere is
    /// malformed, as the listing reports it.
    fn find_listed(&self, kind: WorkKind, id: &NativeId) -> Result<Option<Entry>, SourceError> {
        let base = self.directory(kind.kind())?;
        let candidate = base.join(&id.0).with_extension("md");
        let Some(path) = self.confined(&base, &candidate)? else {
            return Ok(None);
        };
        Self::read_listed(&path)?
            .map(|text| self.parse_text(kind, &path, &text))
            .transpose()
    }

    fn find(&self, kind: WorkKind, id: &NativeId) -> Result<Option<Entry>, SourceError> {
        self.locate(kind.kind(), id)?
            .map(|path| self.parse(kind, &path))
            .transpose()
    }

    fn paginate<T>(&self, items: Vec<T>, page: &PageRequest) -> Result<Page<T>, SourceError> {
        if page.limit == 0 {
            return Err(SourceError::Config {
                message: "page limit must be at least 1".to_owned(),
            });
        }
        let start = match &page.cursor {
            None => 0,
            Some(Cursor(raw)) => raw.parse::<usize>().map_err(|_| SourceError::Malformed {
                message: format!("cursor {raw:?} was not issued by local-md"),
            })?,
        };
        if start > items.len() {
            return Err(SourceError::Malformed {
                message: format!("cursor points past {} results", items.len()),
            });
        }
        let total = items.len();
        let limit = page.limit.min(MAX_PAGE_SIZE) as usize;
        let end = start.saturating_add(limit).min(items.len());
        let mut items = items;
        let tail = items.split_off(start);
        let window = tail.into_iter().take(end - start).collect();
        Ok(Page {
            items: window,
            next: (end < total).then(|| Cursor(end.to_string())),
        })
    }
}

/// A key that is there, whatever it holds — `null` included, which serde would otherwise read
/// as the key being absent.
fn present_value<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<serde_json::Value>, D::Error> {
    serde_json::Value::deserialize(deserializer).map(Some)
}

/// The priority one task file's `priority:` key holds, or why the file is malformed.
fn priority_of(path: &Path, value: &serde_json::Value) -> Result<Priority, SourceError> {
    let parsed = match value {
        serde_json::Value::String(word) => word.parse::<Priority>(),
        other => Err(format!("{other} is not a priority")),
    };
    parsed.map_err(|reason| SourceError::Malformed {
        message: format!(
            "{}: `priority`: {reason}; next: write one of none, urgent, high, medium or low, \
             or remove the key for none",
            path.display()
        ),
    })
}

/// The labels one file's `labels:` key names, in the order it names them.
fn labels_of(inputs: Vec<LabelInput>) -> Vec<Label> {
    inputs
        .into_iter()
        .map(|label| match label {
            LabelInput::Name(name) => Label {
                // llmlint: ignore[boundary_inputs_validated] `NativeId` deliberately accepts every upstream string in the frozen plugin contract; lowercasing the label name is this source's stable opaque-id mapping, not a validation boundary.
                id: NativeId(name.to_lowercase()),
                name,
                color: None,
            },
            LabelInput::Detailed { id, name, color } => Label {
                // llmlint: ignore[boundary_inputs_validated] `NativeId` is deliberately unvalidated and opaque in the frozen plugin contract, so this source must preserve the author's explicit id.
                id: NativeId(id),
                name,
                color,
            },
        })
        .collect()
}

fn labels_match(labels: &[Label], f: &LabelFilter) -> bool {
    let has = |n: &String| labels.iter().any(|l| l.name.eq_ignore_ascii_case(n));
    (f.any_of.is_empty() || f.any_of.iter().any(has))
        && f.all_of.iter().all(has)
        && !f.none_of.iter().any(has)
}
fn text_match(title: &str, body: Option<&str>, q: &TextQuery) -> bool {
    let t = q.terms.to_lowercase();
    match q.fields {
        TextFields::Title => title.to_lowercase().contains(&t),
        TextFields::Content => body.is_some_and(|b| b.to_lowercase().contains(&t)),
        TextFields::TitleOrContent => {
            title.to_lowercase().contains(&t) || body.is_some_and(|b| b.to_lowercase().contains(&t))
        }
    }
}

impl LocalMdSource {
    /// Run `write`, a write of the task `id`, as one step with checking the task is at the
    /// version the write in progress is held to, if it is held: the task's file is held under the
    /// lock beside it — the same lock a copy's hold takes, which every held write of it in any
    /// process waits for — its bytes read and their token compared, and `write` made only when
    /// they match, before the lock is let go. So no other held write lands between the check and
    /// the write. A write that is not held — and an edit made outside this store — takes no lock,
    /// and is not excluded.
    async fn held<T>(
        &self,
        id: Option<&NativeId>,
        write: impl std::future::Future<Output = Result<T, SourceError>>,
    ) -> Result<T, SourceError> {
        let Some((id, version)) =
            id.and_then(|id| HeldVersion::expected(id).map(|version| (id, version)))
        else {
            return write.await;
        };
        // A task this folder does not hold is answered as the write answers it.
        let Some(file) = self.locate(Kind::Task, id)? else {
            return write.await;
        };
        let record = held_as(onetaskgraph_plugin_api::MetadataRecord::Task, id);
        // A write this source makes inside one it already holds the lock for — a rendering with
        // its assets, made by the rendering write — is still checked, under the lock it holds.
        let taken = !self.holds.holding(&record);
        if taken {
            self.holds.take(&record, &file)?;
        }
        let checked = match std::fs::read(&file) {
            Ok(bytes) => {
                let found = change_token::spell(&bytes);
                if change_token::order(&found, &version) == Some(std::cmp::Ordering::Equal) {
                    Ok(())
                } else {
                    Err(HeldVersion::moved(id, Some(found)))
                }
            }
            Err(error) => Err(SourceError::Unavailable {
                message: format!("could not read {}: {error}", file.display()),
            }),
        };
        let written = match checked {
            Ok(()) => write.await,
            Err(refused) => Err(refused),
        };
        if taken {
            self.holds.release(&record);
        }
        written
    }

    /// Run `write`, a write of the document `id` this folder already holds, under the lock
    /// beside its file — the one [`hold_item`](TaskSource::hold_item) takes — so it waits for
    /// whoever holds that document in any process and no write of it lands inside another's
    /// hold. A write made inside a hold this source already has runs under that hold; a
    /// document this folder does not hold yet has no file to lock, and is written as it was.
    /// An edit made outside this store takes no lock, and is not excluded.
    fn document_locked<T>(
        &self,
        id: Option<&NativeId>,
        write: impl FnOnce() -> Result<T, SourceError>,
    ) -> Result<T, SourceError> {
        let Some(id) = id else {
            return write();
        };
        let Some(file) = self.locate(Kind::Document, id)? else {
            return write();
        };
        let record = held_as(onetaskgraph_plugin_api::MetadataRecord::Document, id);
        if self.holds.holding(&record) {
            return write();
        }
        self.holds.take(&record, &file)?;
        let written = write();
        self.holds.release(&record);
        written
    }

    /// The task's rendering, written as [`set_task_rendering`](TaskSource::set_task_rendering)
    /// writes it, under an admission its caller already holds: the trait's rendering write and
    /// the rendering with its assets each ask the gate once and hold that one admission until
    /// every file of the operation is written.
    async fn write_task_rendering(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        answers: &BTreeMap<String, serde_json::Value>,
    ) -> Result<Option<()>, SourceError> {
        self.held(Some(id), async {
            // A rendering replaces the content, and keeps the task's `## Links` section.
            let content = &match self.locate(Kind::Task, id)? {
                Some(path) => {
                    let stored = stored_task(self.parse(WorkKind::Task, &path)?);
                    onetaskgraph_plugin_api::relinked(
                        content,
                        stored.content.as_deref(),
                        &stored.metadata,
                    )
                }
                None => content.to_owned(),
            };
            self.set_rendering(
                Kind::Task,
                id,
                &Rendering {
                    content,
                    provenance,
                    answers,
                    title_template: None,
                },
                |path, text| {
                    self.parse_text(WorkKind::Task, path, text)
                        .map(task)
                        .map(unversioned)
                },
                |task, content, provenance| {
                    task.content = onetaskgraph_plugin_api::read_content(
                        (!content.is_empty()).then(|| content.to_owned()),
                        &task.metadata,
                    );
                    task.metadata
                        .insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
                },
                |task| &task.title,
            )
        })
        .await
    }

    /// The document's rendering, on the terms of [`Self::write_task_rendering`].
    fn write_document_rendering(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        answers: &BTreeMap<String, serde_json::Value>,
        title_template: Option<&TitleTemplate>,
    ) -> Result<Option<()>, SourceError> {
        self.set_rendering(
            Kind::Document,
            id,
            &Rendering {
                content,
                provenance,
                answers,
                title_template,
            },
            |path, text| self.parse_document_text(path, text),
            |document, content, provenance| {
                document.content = (!content.is_empty()).then(|| content.to_owned());
                document
                    .metadata
                    .insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
                if let Some(title_template) = title_template {
                    title_template.record(&mut document.metadata);
                }
            },
            |document| &document.title,
        )
    }

    /// The document's rendering, its title template when one is given, and its asset directory
    /// when its assets are.
    fn document_rendered(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        answers: &BTreeMap<String, serde_json::Value>,
        assets: Option<&AssetWrite>,
        title_template: Option<&TitleTemplate>,
    ) -> Result<Option<AssetsWritten>, SourceError> {
        let staged = assets
            .map(|assets| {
                Ok::<_, SourceError>((
                    self.asset_files(Kind::Document, Some(id), assets)?,
                    self.snapshot(Kind::Document, Some(id))?,
                ))
            })
            .transpose()?;
        if self
            .write_document_rendering(id, content, provenance, answers, title_template)?
            .is_none()
        {
            return Ok(None);
        }
        if let Some((files, before)) = staged {
            self.install(Kind::Document, id, &files, before)?;
        }
        Ok(Some(AssetsWritten {
            id: id.clone(),
            content: (!content.is_empty()).then(|| content.to_owned()),
        }))
    }
}

#[async_trait::async_trait]
impl TaskSource for LocalMdSource {
    fn kind(&self) -> &'static str {
        KIND
    }
    fn order_versions(&self, a: &str, b: &str) -> Option<std::cmp::Ordering> {
        change_token::order(a, b)
    }
    /// A held write is checked and made as one step under the lock beside the task's file: see
    /// `LocalMdSource::held`.
    fn holds_versions(&self) -> bool {
        true
    }
    /// Every part: `md1` is the digest of the task's one file, which holds its fields, its
    /// comments and its forward edges alike.
    fn version_coverage(&self) -> onetaskgraph_plugin_api::VersionCoverage {
        onetaskgraph_plugin_api::VersionCoverage::whole()
    }
    // Any file is stored as an image is: beside the record, or uploaded and linked.
    fn stores_file_assets(&self) -> bool {
        true
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            projects: Support::Native,
            documents: Support::Native,
            comments: Support::Native,
            assets: Support::Native,
            priority: Support::Native,
            filter_by_priority: Support::Native,
            filter_by_comment_activity: Support::Native,
            filter_by_metadata: Support::Native,
            filter_by_origin: Support::Native,
            reconcile_status: Support::Unsupported,
            complete_by_issue: Support::Unsupported,
            orphan_tasks: Support::Native,
            filter_by_label: Support::Native,
            filter_by_status: Support::Native,
            search_title: Support::Native,
            search_content: Support::Native,
            task_dependencies: DependencySupport::BothDirections,
            project_dependencies: DependencySupport::BothDirections,
            max_page_size: MAX_PAGE_SIZE,
            assignees: if self.assignees {
                Support::Native
            } else {
                Support::Unsupported
            },
        }
    }
    fn writes(&self) -> WriteSupport {
        WriteSupport::Supported
    }
    async fn health(&self) -> Result<Health, SourceError> {
        self.paths(Kind::Task)?;
        self.paths(Kind::Project)?;
        self.paths(Kind::Document)?;
        Ok(Health {
            reachable: true,
            detail: Some(format!("reading Markdown under {}", self.root.display())),
        })
    }
    /// A folder on this machine: what is written here stays on the host, so a configuration
    /// declaring this source private declares a host-local destination, which is what private
    /// means for it.
    async fn visibility(&self, _target: &WriteTarget<'_>) -> Result<Visibility, SourceError> {
        Ok(Visibility::Private)
    }
    /// The records `candidates` name: a path naming a record file under this folder's `tasks/`,
    /// `projects/` or `documents/`, and a native id, looked up in each of the three, each read
    /// from its own file and no other; and a URL equal to a record's front-matter `url`, which
    /// any URL candidate makes this read — the front matter of every record file, never a body. That read fails as a listing does, on a file it
    /// cannot read or whose front matter does not parse, because a record it skipped could be
    /// the one the URL names. Any other candidate — a path elsewhere, an id that would leave the
    /// folder — reads nothing, so a public copy naming no file here and no URL never opens one,
    /// however many records the folder holds or however malformed another file is.
    async fn addressed_records(
        &self,
        candidates: &[onetaskgraph_plugin_api::Address],
    ) -> Result<Vec<onetaskgraph_plugin_api::AddressedRecord>, SourceError> {
        use onetaskgraph_plugin_api::{Address, AddressedRecord, MetadataRecord};
        let kinds = [
            (Kind::Task, MetadataRecord::Task),
            (Kind::Project, MetadataRecord::Project),
            (Kind::Document, MetadataRecord::Document),
        ];
        let mut named: BTreeSet<(Kind, String)> = BTreeSet::new();
        for candidate in candidates {
            match candidate {
                Address::Native(id) if confined_id(&id.0) => {
                    named.extend(kinds.iter().map(|(kind, _)| (*kind, id.0.clone())));
                }
                Address::Native(_) => {}
                Address::Location(path) => {
                    let path = Path::new(path);
                    if path.extension().and_then(|extension| extension.to_str()) != Some("md") {
                        continue;
                    }
                    for (kind, _) in &kinds {
                        if let Some(id) = path
                            .strip_prefix(self.directory(*kind)?)
                            .ok()
                            .and_then(|relative| {
                                relative.with_extension("").to_str().map(str::to_owned)
                            })
                            .map(|id| id.replace('\\', "/"))
                            .filter(|id| confined_id(id))
                        {
                            named.insert((*kind, id));
                        }
                    }
                }
            }
        }
        let urls: BTreeSet<&str> = candidates
            .iter()
            .filter_map(|candidate| match candidate {
                Address::Location(address) if address.contains("://") => Some(address.as_str()),
                _ => None,
            })
            .collect();
        if !urls.is_empty() {
            for (kind, _) in &kinds {
                let directory = self.directory(*kind)?;
                for path in self.paths(*kind)? {
                    let Some(url) = front_matter_url(&path)? else {
                        continue;
                    };
                    if !urls.contains(url.as_str()) {
                        continue;
                    }
                    if let Some(id) = path
                        .strip_prefix(&directory)
                        .ok()
                        .and_then(|relative| {
                            relative.with_extension("").to_str().map(str::to_owned)
                        })
                        .map(|id| id.replace('\\', "/"))
                    {
                        named.insert((*kind, id));
                    }
                }
            }
        }
        let mut found = Vec::new();
        for (kind, id) in named {
            let id = NativeId(id);
            let record = match kind {
                Kind::Task => self.find(WorkKind::Task, &id)?.map(task).map(|task| {
                    AddressedRecord::reported(
                        MetadataRecord::Task,
                        task.id,
                        task.location.as_ref(),
                        task.url.as_deref(),
                        &task.metadata,
                    )
                }),
                Kind::Project => self
                    .find(WorkKind::Project, &id)?
                    .map(project)
                    .map(|project| {
                        AddressedRecord::reported(
                            MetadataRecord::Project,
                            project.id,
                            project.location.as_ref(),
                            project.url.as_deref(),
                            &project.metadata,
                        )
                    }),
                Kind::Document => self
                    .locate(Kind::Document, &id)?
                    .map(|path| self.parse_document(&path))
                    .transpose()?
                    .map(|document| {
                        AddressedRecord::reported(
                            MetadataRecord::Document,
                            document.id,
                            document.location.as_ref(),
                            document.url.as_deref(),
                            &document.metadata,
                        )
                    }),
            };
            found.extend(record);
        }
        Ok(found)
    }
    async fn get_task(&self, id: &NativeId) -> Result<Option<Task>, SourceError> {
        Ok(self.find(WorkKind::Task, id)?.map(task))
    }
    async fn get_project(&self, id: &NativeId) -> Result<Option<Project>, SourceError> {
        Ok(self.find(WorkKind::Project, id)?.map(project))
    }
    async fn query_tasks(&self, q: &TaskQuery, p: &PageRequest) -> Result<Page<Task>, SourceError> {
        let tasks = self.parse_work_records(WorkKind::Task, &q.project)?;
        self.narrowed(tasks.into_iter().map(task), q, p)
    }
    /// Every query over the whole folder answered from one read of it, since the reading is all
    /// that one of them costs; one naming a project reads that project's tasks for itself.
    async fn query_tasks_batch(
        &self,
        asks: &[(TaskQuery, PageRequest)],
    ) -> Vec<Result<Page<Task>, SourceError>> {
        let folder: std::cell::OnceCell<Result<Vec<Task>, SourceError>> =
            std::cell::OnceCell::new();
        asks.iter()
            .map(|(q, p)| {
                if q.project != ProjectFilter::Any {
                    let tasks = self.parse_work_records(WorkKind::Task, &q.project)?;
                    return self.narrowed(tasks.into_iter().map(task), q, p);
                }
                let tasks = folder.get_or_init(|| {
                    let tasks = self.parse_work_records(WorkKind::Task, &ProjectFilter::Any)?;
                    Ok(tasks.into_iter().map(task).collect())
                });
                match tasks {
                    Ok(tasks) => self.narrowed(tasks.iter(), q, p),
                    Err(error) => Err(error.clone()),
                }
            })
            .collect()
    }
    async fn query_projects(
        &self,
        q: &ProjectQuery,
        p: &PageRequest,
    ) -> Result<Page<Project>, SourceError> {
        let items = self
            .parse_work_records(WorkKind::Project, &ProjectFilter::Any)?
            .into_iter()
            .map(project)
            .filter(|x| {
                labels_match(&x.labels, &q.labels)
                    && (q.statuses.is_empty() || q.statuses.contains(&x.status.category))
                    && q.text
                        .as_ref()
                        .is_none_or(|z| text_match(&x.title, x.content.as_deref(), z))
            })
            .collect();
        self.paginate(items, p)
    }
    /// Every document under `documents/`, narrowed by every predicate `q` carries.
    ///
    /// The same three a task query carries minus the status filter, because a document has
    /// no status for one to compare against.
    async fn query_documents(
        &self,
        q: &DocumentQuery,
        p: &PageRequest,
    ) -> Result<Page<Document>, SourceError> {
        let items = self
            .parse_document_records(&q.project)?
            .into_iter()
            .filter(|d| {
                labels_match(&d.labels, &q.labels)
                    && match &q.project {
                        ProjectFilter::Any => true,
                        ProjectFilter::Orphans => d.project.is_none(),
                        ProjectFilter::Is(id) => d.project.as_ref() == Some(id),
                    }
                    && q.text
                        .as_ref()
                        .is_none_or(|x| text_match(&d.title, d.content.as_deref(), x))
            })
            .collect();
        self.paginate(items, p)
    }
    async fn get_document(&self, id: &NativeId) -> Result<Option<Document>, SourceError> {
        self.locate(Kind::Document, id)?
            .map(|path| self.parse_document(&path))
            .transpose()
    }
    async fn labels(&self, p: &PageRequest) -> Result<Page<Label>, SourceError> {
        let mut seen = BTreeSet::new();
        // Documents too: a label a document carries is a label of this source, and reading
        // one more folder that is already on disk is the same read as the other two.
        let mut items: Vec<Label> = self
            .parse_work_records(WorkKind::Task, &ProjectFilter::Any)?
            .into_iter()
            .chain(self.parse_work_records(WorkKind::Project, &ProjectFilter::Any)?)
            .flat_map(|d| d.common.labels)
            .chain(
                self.parse_document_records(&ProjectFilter::Any)?
                    .into_iter()
                    .flat_map(|d| d.labels),
            )
            .filter(|l| seen.insert(l.name.to_lowercase()))
            .collect();
        items.sort_by(|left, right| left.id.0.cmp(&right.id.0));
        self.paginate(items, p)
    }
    async fn task_dependencies(
        &self,
        id: &NativeId,
        d: Direction,
        p: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        self.edges(WorkKind::Task, id, d, p)
    }
    async fn project_dependencies(
        &self,
        id: &NativeId,
        d: Direction,
        p: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        self.edges(WorkKind::Project, id, d, p)
    }
    async fn write_task(&self, write: &ItemWrite<Task>) -> Result<NativeId, SourceError> {
        let _admitted = record_gate(false).await?;
        self.held(write.target.as_ref(), async {
            self.write_task_with(write, None)
        })
        .await
    }
    /// The lock file beside the record's own file, as [`hold`] says.
    fn hold_item(
        &self,
        record: onetaskgraph_plugin_api::MetadataRecord,
        id: &NativeId,
    ) -> Result<bool, SourceError> {
        let Some(file) = self.locate(kind_of(record), id)? else {
            return Ok(false);
        };
        self.holds.take(&held_as(record, id), &file)?;
        Ok(true)
    }
    fn release_item(&self, record: onetaskgraph_plugin_api::MetadataRecord, id: &NativeId) {
        self.holds.release(&held_as(record, id));
    }
    /// The record's file, byte for byte.
    fn item_snapshot(
        &self,
        record: onetaskgraph_plugin_api::MetadataRecord,
        id: &NativeId,
    ) -> Option<Vec<u8>> {
        let file = self.locate(kind_of(record), id).ok()??;
        std::fs::read(file).ok()
    }
    /// The record's file put back to `snapshot` under its hold, staged and renamed into place.
    fn restore_item(
        &self,
        record: onetaskgraph_plugin_api::MetadataRecord,
        id: &NativeId,
        snapshot: &[u8],
    ) -> Result<(), SourceError> {
        let Some(file) = self.locate(kind_of(record), id)? else {
            return Ok(());
        };
        self.holds.take(&held_as(record, id), &file)?;
        let text = String::from_utf8(snapshot.to_vec()).map_err(|error| SourceError::Malformed {
            message: format!("the snapshot of {} is not UTF-8: {error}", file.display()),
        });
        let written = text.and_then(|text| replace_atomically(&file, &text));
        self.holds.release(&held_as(record, id));
        written
    }
    /// Take one key out of a record's front matter, every other byte of the file as it was —
    /// held to reading back as that record less that one key, as a metadata write is.
    async fn remove_record_metadata(
        &self,
        record: onetaskgraph_plugin_api::MetadataRecord,
        id: &NativeId,
        key: &MetadataKey,
    ) -> Result<Option<Option<String>>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.held(
            (record == onetaskgraph_plugin_api::MetadataRecord::Task).then_some(id),
            async {
                let Some(before) = self.record_metadata(record, id).await? else {
                    return Ok(None);
                };
                let Some(path) = self.locate(kind_of(record), id)? else {
                    return Ok(None);
                };
                if before.contains_key(key.as_str()) {
                    let text = Self::read_text(&path)?;
                    let edited = with_metadata_entry(&text, key.as_str(), None)
                        .map_err(|unnarrow| unnarrow.refusal_to("remove", &path, key.as_str()))?;
                    // Held to reading back as the record less that one key before anything is written,
                    // so a removal that would read back otherwise — or not at all — leaves the file as
                    // it was.
                    let mut wanted = before;
                    wanted.remove(key.as_str());
                    if self.metadata_in(record, &path, &edited).ok().as_ref() != Some(&wanted) {
                        return Err(Unnarrow {
                            reason:
                                "the edited file would read back as more than that one key removed"
                                    .to_owned(),
                            next: TIDY_BLOCK,
                        }
                        .refusal_to("remove", &path, key.as_str()));
                    }
                    replace_atomically(&path, &edited)?;
                }
                Ok(Some(self.written_version(record, id).await))
            },
        )
        .await
    }
    /// Every record whose file carries `key` at the create key — read off this
    /// machine, where a create lands at once, so it never lags.
    async fn created_with_key(
        &self,
        record: onetaskgraph_plugin_api::MetadataRecord,
        key: &str,
        _since: Option<chrono::DateTime<chrono::Utc>>,
        _target: &WriteTarget<'_>,
    ) -> Result<Vec<NativeId>, SourceError> {
        let wanted = serde_json::Value::String(key.to_owned());
        let carries = |metadata: &BTreeMap<String, serde_json::Value>| {
            metadata.get(MetadataKey::CREATE_KEY) == Some(&wanted)
        };
        Ok(match record {
            onetaskgraph_plugin_api::MetadataRecord::Task => self
                .parse_work_records(WorkKind::Task, &ProjectFilter::Any)?
                .into_iter()
                .map(task)
                .filter(|task| carries(&task.metadata))
                .map(|task| task.id)
                .collect(),
            onetaskgraph_plugin_api::MetadataRecord::Project => self
                .parse_work_records(WorkKind::Project, &ProjectFilter::Any)?
                .into_iter()
                .map(project)
                .filter(|project| carries(&project.metadata))
                .map(|project| project.id)
                .collect(),
            onetaskgraph_plugin_api::MetadataRecord::Document => self
                .parse_document_records(&ProjectFilter::Any)?
                .into_iter()
                .filter(|document| carries(&document.metadata))
                .map(|document| document.id)
                .collect(),
        })
    }
    /// The task as its file now holds it: what this source's latest write of it wrote, read off
    /// this machine — no remote party is asked anything.
    async fn written_task(&self, id: &NativeId) -> Option<Task> {
        self.get_task(id).await.ok().flatten()
    }
    /// The token of the record's file as this source's latest write of it left it.
    async fn written_version(
        &self,
        record: onetaskgraph_plugin_api::MetadataRecord,
        id: &NativeId,
    ) -> Option<String> {
        match record {
            onetaskgraph_plugin_api::MetadataRecord::Task => {
                self.get_task(id).await.ok().flatten()?.version
            }
            onetaskgraph_plugin_api::MetadataRecord::Project => {
                self.get_project(id).await.ok().flatten()?.version
            }
            onetaskgraph_plugin_api::MetadataRecord::Document => {
                self.get_document(id).await.ok().flatten()?.version
            }
        }
    }
    /// The file the record is, as a read reports it: its canonical absolute path, found without
    /// reading it.
    fn written_location(
        &self,
        record: onetaskgraph_plugin_api::MetadataRecord,
        id: &NativeId,
    ) -> Option<Location> {
        let kind = match record {
            onetaskgraph_plugin_api::MetadataRecord::Task => Kind::Task,
            onetaskgraph_plugin_api::MetadataRecord::Project => Kind::Project,
            onetaskgraph_plugin_api::MetadataRecord::Document => Kind::Document,
        };
        let path = self.locate(kind, id).ok()??;
        Some(Location::Path(path.to_str()?.to_owned()))
    }
    /// Every refusal [`write_task`](TaskSource::write_task) makes of what a task carries — its
    /// two task lists, its status against this folder's mapping, its content against the
    /// sections this folder reads out of a file — made without touching a file.
    async fn check_task_write(&self, write: &ItemWrite<Task>) -> Result<(), SourceError> {
        let task = &write.item;
        let near = write.target.as_ref().unwrap_or(&task.id);
        for (field, list) in [
            ("delivers", &task.delivers),
            ("delivered_by", &task.delivered_by),
        ] {
            self.representable_list(field, near, list)?;
        }
        self.render(
            &Outgoing::Work {
                kind: WorkKind::Task,
                status: &task.status,
                priority: task.priority,
                depends_on: &write.depends_on,
                delivers: &task.delivers,
                delivered_by: &task.delivered_by,
                parent: None,
                assignees: task.assignees.as_deref().unwrap_or_default(),
                fields: Fields {
                    id: &task.id,
                    title: &task.title,
                    content: task.content.as_deref(),
                    labels: &task.labels,
                    project: task.project.as_ref(),
                    metadata: &task.metadata,
                    repositories: &task.repositories,
                    classification: task.classification,
                },
            },
            None,
        )
        .map(|_| ())
    }
    /// A task written with the answers it was rendered from stored after its content, in the
    /// one write that lands the file; see [`ANSWERS_OPEN`].
    async fn write_task_rendered(
        &self,
        write: &ItemWrite<Task>,
        answers: &BTreeMap<String, serde_json::Value>,
    ) -> Result<NativeId, SourceError> {
        let _admitted = record_gate(false).await?;
        self.held(write.target.as_ref(), async {
            self.write_task_with(write, Some(answers))
        })
        .await
    }
    /// One file under `projects/`. An update of a project whose file stores an answers block
    /// keeps that block byte for byte when the project written records a rendering's
    /// provenance — a copy over it, a status written by one — and drops it with the provenance
    /// otherwise; see `docs/local-md.md`.
    async fn write_project(&self, write: &ItemWrite<Project>) -> Result<NativeId, SourceError> {
        let _admitted = record_gate(false).await?;
        self.write_project_with(write, None)
    }
    /// A project written with the answers it was rendered from stored after its content, on
    /// the terms of [`write_task_rendered`](TaskSource::write_task_rendered).
    async fn write_project_rendered(
        &self,
        write: &ItemWrite<Project>,
        answers: &BTreeMap<String, serde_json::Value>,
    ) -> Result<NativeId, SourceError> {
        let _admitted = record_gate(false).await?;
        self.write_project_with(write, Some(answers))
    }
    /// One file under `documents/`, on exactly the terms a task lands under `tasks/`.
    ///
    /// `write.depends_on` reaches nothing here, which is the contract rather than an
    /// omission: nothing may point at a document, so [`Outgoing::Document`] has nowhere to
    /// carry an edge and no status to disagree with this folder's mapping.
    // llmlint: ignore[boundary_inputs_validated] `ItemWrite` carries `depends_on` for all three kinds and the frozen contract says nothing about a document's being empty, so a non-empty one is not an input this plugin may rule on. `in-memory`, the reference implementation of this method, ignores it for the same recorded reason; refusing here would make this the one source that rejects a call every other source accepts, which is a change to the contract rather than to this plugin and is its owner's to make.
    async fn write_document(&self, write: &ItemWrite<Document>) -> Result<NativeId, SourceError> {
        let _admitted = record_gate(false).await?;
        self.document_locked(write.target.as_ref(), || {
            self.write_document_with(write, None)
        })
    }
    /// A document written with the answers it was rendered from, on the terms of
    /// [`write_task_rendered`](TaskSource::write_task_rendered).
    async fn write_document_rendered(
        &self,
        write: &ItemWrite<Document>,
        answers: &BTreeMap<String, serde_json::Value>,
    ) -> Result<NativeId, SourceError> {
        let _admitted = record_gate(false).await?;
        self.document_locked(write.target.as_ref(), || {
            self.write_document_with(write, Some(answers))
        })
    }
    /// Whether this folder's `status_mapping` has a word reading back as `category` — the
    /// word [`set_task_status`](TaskSource::set_task_status) writes. The default mapping has
    /// one for every category, so a folder that configures none writes them all.
    fn maps_status(&self, kind: ItemKind, category: StatusCategory) -> bool {
        let _ = kind;
        let word = self.word_for(category);
        self.statuses
            .get(&word.to_lowercase())
            .copied()
            .unwrap_or(StatusCategory::Unknown)
            == category
    }

    /// Rewrite the one `status:` entry of the task's front matter, and nothing else.
    ///
    /// A task already in `category` is left byte for byte as it is, word and all: a rewrite
    /// would respell a status the file already holds. Otherwise the word written is one this
    /// folder's `status_mapping` reads back as `category` — the category's own spelling when
    /// the mapping has it, else the first word that maps there — and a category the mapping
    /// reaches with no word is refused in the words a copy of that status is.
    async fn set_task_status(
        &self,
        id: &NativeId,
        category: StatusCategory,
    ) -> Result<Option<Status>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.held(Some(id), async {
            self.set_status(WorkKind::Task, id, category)
        })
        .await
    }

    /// Rewrite the one `status:` entry of the project file's front matter, and nothing else,
    /// on exactly the terms [`set_task_status`](TaskSource::set_task_status) rewrites a task's.
    async fn set_project_status(
        &self,
        id: &NativeId,
        category: StatusCategory,
    ) -> Result<Option<Status>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.set_status(WorkKind::Project, id, category)
    }

    /// Every task's relations, read off one scan of `tasks/`: its `parent:` front-matter entry,
    /// every task whose `parent:` names it, and its links in its metadata.
    async fn read_relations(
        &self,
        ids: &[NativeId],
    ) -> Vec<Result<Option<onetaskgraph_plugin_api::Relations>, SourceError>> {
        // One read of the folder answers every id, so a folder that cannot be read is every
        // id's answer; each id is then answered on its own.
        let records = match self.parse_work_records(WorkKind::Task, &ProjectFilter::Any) {
            Ok(records) => records,
            Err(error) => return ids.iter().map(|_| Err(error.clone())).collect(),
        };
        let parents: Vec<(NativeId, Option<NativeId>)> = records
            .iter()
            .map(|entry| (entry.common.id.clone(), entry.parent.clone()))
            .collect();
        let mut by_id: BTreeMap<NativeId, Entry> = records
            .into_iter()
            .map(|entry| (entry.common.id.clone(), entry))
            .collect();
        ids.iter()
            .map(|id| {
                let Some(entry) = by_id.remove(id) else {
                    return Ok(None);
                };
                let parent = entry.parent.clone();
                Ok(Some(onetaskgraph_plugin_api::Relations {
                    task: task(entry),
                    parent,
                    children: parents
                        .iter()
                        .filter(|(_, parent)| parent.as_ref() == Some(id))
                        .map(|(child, _)| child.clone())
                        .collect(),
                    children_complete: true,
                }))
            })
            .collect()
    }

    /// Each child's `parent:` front-matter entry written, or removed for none, leaving every
    /// other byte of its file as it was — refused for a parent this folder does not hold and for
    /// one that is the child or already under it.
    async fn set_parents(
        &self,
        writes: &[onetaskgraph_plugin_api::ParentWrite],
    ) -> Vec<Result<onetaskgraph_plugin_api::ParentAnswer, SourceError>> {
        let mut answers = Vec::with_capacity(writes.len());
        for write in writes {
            answers.push(self.set_parent(write));
        }
        answers
    }

    /// Rewrite the one `priority:` entry of the task's front matter, and nothing else —
    /// removing it for `none`, which is what an absent key reads as.
    ///
    /// A task already holding `priority` is left byte for byte as it is, an explicit
    /// `priority: none` included. The file is replaced exactly as a status write replaces it.
    async fn set_task_priority(
        &self,
        id: &NativeId,
        priority: Priority,
    ) -> Result<Option<Priority>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.held(Some(id), async {
            let Some(path) = self.locate(Kind::Task, id)? else {
                return Ok(None);
            };
            if self.parse(WorkKind::Task, &path)?.priority == priority {
                return Ok(Some(priority));
            }
            let written = (priority != Priority::None).then(|| priority.as_str());
            self.rewrite_front_entry(&path, "priority", written)?;
            Ok(Some(self.parse(WorkKind::Task, &path)?.priority))
        })
        .await
    }

    /// Replace the task's content — the body between its front matter and its comments
    /// section — with `content` byte for byte, and nothing else.
    ///
    /// The front matter and the comments section are kept byte for byte, and the content is
    /// framed by [`framed`], so a later read answers exactly `content` — whitespace at either
    /// end included — or none for content with no text at all. Content identical to what the
    /// file holds writes nothing.
    ///
    /// The edited text is read back before anything is written, and the write is refused,
    /// the file left as it was, when it would read back as more than the content changed:
    /// content that would itself read as a comments section, or — for a task whose front
    /// matter has no `title:` — content whose first `# ` heading would change the title the
    /// task is read with. The file is replaced through a staging file and a rename, by the
    /// rules [`STAGING_SUFFIX`] states.
    async fn set_task_content(
        &self,
        id: &NativeId,
        content: &str,
    ) -> Result<Option<()>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.held(Some(id), async {
            let Some(path) = self.locate(Kind::Task, id)? else {
                return Ok(None);
            };
            self.replace_content(&path, content).map(Some)
        })
        .await
    }

    /// Rewrite the one `delivered_by:` entry of the task's front matter, and nothing else —
    /// removing it when the list is empty.
    async fn set_delivered_by(
        &self,
        id: &NativeId,
        delivered_by: &[TaskRef],
    ) -> Result<Option<()>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.held(Some(id), async {
            self.representable_list("delivered_by", id, delivered_by)?;
            let Some(path) = self.locate(Kind::Task, id)? else {
                return Ok(None);
            };
            self.parse(WorkKind::Task, &path)?;
            // A list of strings always renders as JSON, which is a YAML flow sequence.
            let rendered = (!delivered_by.is_empty())
                .then(|| serde_json::to_string(delivered_by).expect("a list of task ids renders"));
            self.rewrite_front_entry(&path, "delivered_by", rendered.as_deref())?;
            Ok(Some(()))
        })
        .await
    }

    /// Edit the one entry for `key` in the task's front-matter `metadata:` block, and nothing
    /// else; see [`STAGING_SUFFIX`] for how the file is replaced and what is refused.
    async fn set_task_metadata(
        &self,
        id: &NativeId,
        key: &MetadataKey,
        value: &serde_json::Value,
    ) -> Result<Option<Task>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.held(Some(id), async {
            // Compared without the file's change token, which any edit moves, and answered with
            // the token of the file as it was written.
            let Some(written) = self.set_metadata(
                Kind::Task,
                id,
                key,
                value,
                |path, text| {
                    self.parse_text(WorkKind::Task, path, text)
                        .map(task)
                        .map(unversioned)
                },
                |task| &mut task.metadata,
            )?
            else {
                return Ok(None);
            };
            Ok(Some(Task {
                version: self
                    .find(WorkKind::Task, id)?
                    .and_then(|entry| entry.version),
                ..written
            }))
        })
        .await
    }

    /// Edit every entry of the task file the update names — each front-matter key, each
    /// `metadata:` entry, the content — in one replacement of the file, and nothing else.
    ///
    /// Every edit is the narrow one its own verb makes, so every byte the update did not name
    /// stays as it was, comments section and stored answers included. A field already holding
    /// the requested value is not edited, and an update in which nothing differs does not open
    /// the file for writing. The edited text is read back before anything is written and must
    /// be the task as it was with exactly the named fields changed; when it is not, the write
    /// is refused and the file left as it was. The status is written under the name it was
    /// given, which this folder's `status_mapping` must read as its category — or, for a name
    /// that is only the category's own word, under this folder's word for that category.
    async fn update_task(
        &self,
        id: &NativeId,
        update: &TaskUpdate,
    ) -> Result<Option<TaskUpdateOutcome>, SourceError> {
        self.held(Some(id), async {
            update.consistent()?;
            if update.assignees.is_some() && !self.assignees {
                return Err(onetaskgraph_plugin_api::unwritable_field(KIND, "assignees"));
            }
            // A status named by its category's own word, which this folder's mapping does not read
            // as that category, is the category and nothing more: it is written in this folder's
            // own word for it, exactly as `set_task_status` writes one. Any other name is written
            // as it is, or refused when the mapping would read it as something else.
            let status = update.status.as_ref().map(|status| {
                let canonical = status.name == category_name(status.category);
                if canonical
                    && self
                        .representable_status(status, &StatusHolder::own(id))
                        .is_err()
                {
                    Status {
                        category: status.category,
                        name: self.word_for(status.category),
                    }
                } else {
                    status.clone()
                }
            });
            if let Some(status) = &status {
                self.representable_status(status, &StatusHolder::own(id))?;
            }
            let update = &TaskUpdate {
                status,
                ..update.clone()
            };
            if let Some(delivers) = &update.delivers {
                self.representable_list("delivers", id, delivers)?;
            }
            let Some(path) = self.locate(Kind::Task, id)? else {
                return Ok(None);
            };
            let text = Self::read_text(&path)?;
            let entry = self.parse_text(WorkKind::Task, &path, &text)?;
            let edges_before = entry.dependencies.clone();
            // The content as stored, its `## Links` section included, so a write naming the
            // content a link write composed is compared with — and replaces — all of it.
            let before = stored_task(entry);
            let mut wanted = update.applied_to(&before);
            // A content write keeps what a person sees of the task's links: its `## Links`
            // section, re-rendered from the links it holds once written.
            if let Some(content) = &update.content {
                wanted.content = Some(onetaskgraph_plugin_api::relinked(
                    content,
                    before.content.as_deref(),
                    &wanted.metadata,
                ));
            }
            let edges = update.depends_on.as_ref().map(|edges| {
                edges
                    .iter()
                    .map(|edge| DependencyEdge {
                        from: DependencyEndpoint::from_native(id.clone(), ItemKind::Task),
                        to: edge.to.clone(),
                        kind: edge.kind,
                    })
                    .collect::<Vec<_>>()
            });
            // Edges are a set: the same far ends in another order are the edges the task holds.
            let edges_differ = edges.as_ref().is_some_and(|edges| {
                edges.len() != edges_before.len()
                    || edges.iter().any(|edge| !edges_before.contains(edge))
            });
            let edited = self.updated_text(
                &path,
                &text,
                &before,
                &wanted,
                edges.as_deref().filter(|_| edges_differ),
            )?;
            if edited == text {
                return Ok(Some(TaskUpdateOutcome {
                    delivers_before: before.delivers.clone(),
                    task: as_read(before),
                    written: std::collections::BTreeSet::new(),
                }));
            }
            // Edited text that does not read at all — a key the edit added repeating one beyond the
            // block this source sees, say — reads back as nothing like what was wanted.
            let reads_back = self
                .parse_text(WorkKind::Task, &path, &edited)
                .is_ok_and(|reread| {
                    let edges_after = &reread.dependencies;
                    let edges_landed = edges.as_ref().is_none_or(|edges| {
                        edges.len() == edges_after.len()
                            && edges.iter().all(|edge| edges_after.contains(edge))
                    });
                    // The content a link write sends carries the `## Links` section a read
                    // strips, so what was wanted is compared as a read would answer it.
                    unversioned(task(reread)) == unversioned(as_read(wanted.clone()))
                        && (!edges_differ || edges_landed)
                });
            if !reads_back {
                return Err(SourceError::Refused {
                    message: format!(
                        "{}: cannot update this task without changing more than the update names: \
                         the edited file would read back otherwise; next: tidy the file's front \
                         matter by hand, one `key: value` entry to a line, and update it again",
                        path.display()
                    ),
                });
            }
            let _admitted = record_gate(false).await?;
            replace_atomically(&path, &edited)?;
            let after = task(self.parse(WorkKind::Task, &path)?);
            let before = as_read(before);
            let mut written = update.changed(&before, &after);
            if edges_differ {
                written.insert(UpdatedField::DependsOn);
            }
            Ok(Some(TaskUpdateOutcome {
                task: after,
                written,
                delivers_before: before.delivers,
            }))
        })
        .await
    }

    /// As [`set_task_metadata`](TaskSource::set_task_metadata), for a file under `projects/`.
    async fn set_project_metadata(
        &self,
        id: &NativeId,
        key: &MetadataKey,
        value: &serde_json::Value,
    ) -> Result<Option<Project>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.set_metadata(
            Kind::Project,
            id,
            key,
            value,
            |path, text| self.parse_text(WorkKind::Project, path, text).map(project),
            |project| &mut project.metadata,
        )
    }

    /// As [`set_task_metadata`](TaskSource::set_task_metadata), for a file under `documents/`,
    /// verified against a document's own front matter.
    async fn set_document_metadata(
        &self,
        id: &NativeId,
        key: &MetadataKey,
        value: &serde_json::Value,
    ) -> Result<Option<Document>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.document_locked(Some(id), || {
            self.set_metadata(
                Kind::Document,
                id,
                key,
                value,
                |path, text| self.parse_document_text(path, text),
                |document| &mut document.metadata,
            )
        })
    }
    /// The files in the task's own asset directory; see `docs/local-md.md`.
    async fn task_assets(&self, id: &NativeId) -> Result<Vec<Asset>, SourceError> {
        self.held_assets(Kind::Task, id)
    }
    /// The files in the document's own asset directory; see `docs/local-md.md`.
    async fn document_assets(&self, id: &NativeId) -> Result<Vec<Asset>, SourceError> {
        self.held_assets(Kind::Document, id)
    }
    async fn task_asset(
        &self,
        id: &NativeId,
        name: &AssetName,
    ) -> Result<Option<Vec<u8>>, SourceError> {
        self.asset_bytes(Kind::Task, id, name)
    }
    async fn document_asset(
        &self,
        id: &NativeId,
        name: &AssetName,
    ) -> Result<Option<Vec<u8>>, SourceError> {
        self.asset_bytes(Kind::Document, id, name)
    }
    /// The task's file, written as [`write_task`](TaskSource::write_task) writes it, and then
    /// its asset directory made to hold exactly `assets`; the content is stored unchanged,
    /// because a reference to `./<name>` already names the file beside it.
    async fn write_task_with_assets(
        &self,
        write: &ItemWrite<Task>,
        answers: Option<&BTreeMap<String, serde_json::Value>>,
        assets: &AssetWrite,
    ) -> Result<AssetsWritten, SourceError> {
        let _admitted = record_gate(false).await?;
        self.held(write.target.as_ref(), async {
            let files = self.asset_files(Kind::Task, write.target.as_ref(), assets)?;
            let before = self.snapshot(Kind::Task, write.target.as_ref())?;
            let id = self.write_task_with(write, answers)?;
            self.install(Kind::Task, &id, &files, before)?;
            Ok(AssetsWritten {
                id,
                content: write.item.content.clone(),
            })
        })
        .await
    }
    /// The document's file and its asset directory, on the terms of
    /// [`write_task_with_assets`](TaskSource::write_task_with_assets).
    async fn write_document_with_assets(
        &self,
        write: &ItemWrite<Document>,
        answers: Option<&BTreeMap<String, serde_json::Value>>,
        assets: &AssetWrite,
    ) -> Result<AssetsWritten, SourceError> {
        let _admitted = record_gate(false).await?;
        self.document_locked(write.target.as_ref(), || {
            let files = self.asset_files(Kind::Document, write.target.as_ref(), assets)?;
            let before = self.snapshot(Kind::Document, write.target.as_ref())?;
            let id = self.write_document_with(write, answers)?;
            self.install(Kind::Document, &id, &files, before)?;
            Ok(AssetsWritten {
                id,
                content: write.item.content.clone(),
            })
        })
    }
    /// The task's rendering, replaced as [`set_task_rendering`](TaskSource::set_task_rendering)
    /// replaces it, and then its asset directory made to hold exactly `assets`.
    async fn set_task_rendering_with_assets(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        answers: &BTreeMap<String, serde_json::Value>,
        assets: &AssetWrite,
    ) -> Result<Option<AssetsWritten>, SourceError> {
        // One admission for the rendering and the asset directory together, held until both
        // are written.
        let _admitted = record_gate(false).await?;
        self.held(Some(id), async {
            let files = self.asset_files(Kind::Task, Some(id), assets)?;
            let before = self.snapshot(Kind::Task, Some(id))?;
            if self
                .write_task_rendering(id, content, provenance, answers)
                .await?
                .is_none()
            {
                return Ok(None);
            }
            self.install(Kind::Task, id, &files, before)?;
            Ok(Some(AssetsWritten {
                id: id.clone(),
                content: (!content.is_empty()).then(|| content.to_owned()),
            }))
        })
        .await
    }
    /// The document's rendering and its asset directory, on the terms of
    /// [`set_task_rendering_with_assets`](TaskSource::set_task_rendering_with_assets).
    async fn set_document_rendering_with_assets(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        answers: &BTreeMap<String, serde_json::Value>,
        assets: &AssetWrite,
    ) -> Result<Option<AssetsWritten>, SourceError> {
        // One admission for the rendering and the asset directory together, held until both
        // are written.
        let _admitted = record_gate(false).await?;
        self.document_rendered(id, content, provenance, answers, Some(assets), None)
    }
    /// The document's rendering, and its asset directory when one is given, with the title
    /// template as the one more entry of its metadata.
    async fn set_document_rendering_titled(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        answers: &BTreeMap<String, serde_json::Value>,
        assets: Option<&AssetWrite>,
        title_template: &TitleTemplate,
    ) -> Result<Option<AssetsWritten>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.document_rendered(
            id,
            content,
            provenance,
            answers,
            assets,
            Some(title_template),
        )
    }
    async fn delete_task(&self, id: &NativeId) -> Result<(), SourceError> {
        let _admitted = record_gate(false).await?;
        self.delete_entry(Kind::Task, id)
    }
    async fn delete_project(&self, id: &NativeId) -> Result<(), SourceError> {
        let _admitted = record_gate(false).await?;
        self.delete_entry(Kind::Project, id)
    }
    async fn delete_document(&self, id: &NativeId) -> Result<(), SourceError> {
        let _admitted = record_gate(false).await?;
        self.document_locked(Some(id), || self.delete_entry(Kind::Document, id))
    }
    /// Every item this source writes is a file of its own, which holds its answers block.
    fn keeps_template_answers(&self) -> bool {
        true
    }
    /// The answers block of the task's file, read as YAML; see [`ANSWERS_OPEN`].
    async fn task_template_answers(
        &self,
        id: &NativeId,
    ) -> Result<Option<BTreeMap<String, serde_json::Value>>, SourceError> {
        self.stored_answers(Kind::Task, id)
    }
    /// The answers block of the document's file, read as YAML; see [`ANSWERS_OPEN`].
    async fn document_template_answers(
        &self,
        id: &NativeId,
    ) -> Result<Option<BTreeMap<String, serde_json::Value>>, SourceError> {
        self.stored_answers(Kind::Document, id)
    }
    /// The answers block of the project's file, read as YAML; see [`ANSWERS_OPEN`].
    async fn project_template_answers(
        &self,
        id: &NativeId,
    ) -> Result<Option<BTreeMap<String, serde_json::Value>>, SourceError> {
        self.stored_answers(Kind::Project, id)
    }
    /// Replace the task's content, provenance and stored answers in one write of its file,
    /// keeping its front matter otherwise and its comments section byte for byte.
    async fn set_task_rendering(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        answers: &BTreeMap<String, serde_json::Value>,
    ) -> Result<Option<()>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.write_task_rendering(id, content, provenance, answers)
            .await
    }
    /// Replace the document's content, provenance and stored answers in one write of its
    /// file, on the terms of [`set_task_rendering`](TaskSource::set_task_rendering).
    async fn set_document_rendering(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        answers: &BTreeMap<String, serde_json::Value>,
    ) -> Result<Option<()>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.write_document_rendering(id, content, provenance, answers, None)
    }
    /// Replace the project's content, provenance and stored answers in one write of its file,
    /// on the terms of [`set_task_rendering`](TaskSource::set_task_rendering).
    async fn set_project_rendering(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &serde_json::Value,
        answers: &BTreeMap<String, serde_json::Value>,
    ) -> Result<Option<()>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.set_rendering(
            Kind::Project,
            id,
            &Rendering {
                content,
                provenance,
                answers,
                title_template: None,
            },
            |path, text| self.parse_text(WorkKind::Project, path, text).map(project),
            |project, content, provenance| {
                project.content = (!content.is_empty()).then(|| content.to_owned());
                project
                    .metadata
                    .insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
            },
            |project| &project.title,
        )
    }
    async fn task_comments(
        &self,
        task: &NativeId,
        page: &PageRequest,
    ) -> Result<Option<Page<Comment>>, SourceError> {
        let Some(file) = self.task_file(task)? else {
            return Ok(None);
        };
        self.paginate(file.comments, page).map(Some)
    }
    /// Each task with the page of its comments `comments` names, the two out of one read of
    /// its file.
    async fn get_task_details(
        &self,
        ids: &[NativeId],
        comments: Option<&PageRequest>,
    ) -> Vec<Result<Option<TaskDetailRead>, SourceError>> {
        ids.iter()
            .map(|id| self.task_detail(id, comments))
            .collect()
    }
    async fn add_comment(
        &self,
        task: &NativeId,
        comment: &NewComment,
    ) -> Result<Option<Comment>, SourceError> {
        let _admitted = record_gate(true).await?;
        self.held(Some(task), async {
            if let Some(author) = &comment.author {
                representable_author(author)?;
            }
            representable_body(&comment.body)?;
            let Some(mut file) = self.task_file(task)? else {
                return Ok(None);
            };
            let (now, minted) = minted_comment_id(&file.comments);
            let added = Comment {
                origin: None,
                id: minted,
                author: comment.author.clone(),
                created_at: Some(now),
                updated_at: Some(now),
                body: comment.body.as_str().to_owned(),
                url: None,
            };
            file.comments.push(added.clone());
            file.rewrite()?;
            Ok(Some(added))
        })
        .await
    }
    async fn edit_comment(
        &self,
        task: &NativeId,
        comment: &NativeId,
        body: &CommentBody,
    ) -> Result<Option<Comment>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.held(Some(task), async {
            representable_body(body)?;
            let Some(mut file) = self.task_file(task)? else {
                return Ok(None);
            };
            let Some(edited) = file.comments.iter_mut().find(|held| &held.id == comment) else {
                return Ok(None);
            };
            edited.body = body.as_str().to_owned();
            edited.updated_at = Some(this_second());
            let edited = edited.clone();
            file.rewrite()?;
            Ok(Some(edited))
        })
        .await
    }
    async fn delete_comment(
        &self,
        task: &NativeId,
        comment: &NativeId,
    ) -> Result<Option<NativeId>, SourceError> {
        let _admitted = record_gate(false).await?;
        self.held(Some(task), async {
            let Some(mut file) = self.task_file(task)? else {
                return Ok(None);
            };
            let Some(at) = file.comments.iter().position(|held| &held.id == comment) else {
                return Ok(None);
            };
            file.comments.remove(at);
            file.rewrite()?;
            Ok(Some(comment.clone()))
        })
        .await
    }
    /// Write a copied comment with its origin stored natively: the comment takes the origin's
    /// own id, author and times, and its marker line records the origin's task and address.
    ///
    /// The origin's id is the comment's id unless another comment of this task already holds
    /// it, when an id is minted as `add` mints one and the origin's is recorded beside it. A
    /// time the origin did not give is this second's.
    async fn write_comment_copy(
        &self,
        task: &NativeId,
        existing: Option<&NativeId>,
        copy: &CommentCopy,
    ) -> Result<Option<Comment>, SourceError> {
        let _admitted = record_gate(true).await?;
        self.held(Some(task), async {
            if let Some(author) = &copy.origin.author {
                representable_author(author)?;
            }
            representable_origin(&copy.origin)?;
            representable_body(&copy.body)?;
            let Some(mut file) = self.task_file(task)? else {
                return Ok(None);
            };
            let now = this_second();
            let written = |id: NativeId| Comment {
                id,
                author: copy.origin.author.clone(),
                // To the second, as the marker records them: the answer is what a read gives back.
                created_at: Some(to_the_second(copy.origin.created_at.unwrap_or(now))),
                updated_at: Some(to_the_second(copy.origin.updated_at.unwrap_or(now))),
                body: copy.body.as_str().to_owned(),
                url: None,
                origin: Some(copy.origin.clone()),
            };
            let held = match existing {
                Some(existing) => {
                    let Some(held) = file.comments.iter_mut().find(|held| &held.id == existing)
                    else {
                        return Ok(None);
                    };
                    *held = written(existing.clone());
                    held.clone()
                }
                None => {
                    let taken = file.comments.iter().any(|held| held.id == copy.origin.id);
                    let id = if taken || copy.origin.id.as_str().is_empty() {
                        minted_comment_id(&file.comments).1
                    } else {
                        copy.origin.id.clone()
                    };
                    let added = written(id);
                    file.comments.push(added.clone());
                    added
                }
            };
            file.rewrite()?;
            Ok(Some(held))
        })
        .await
    }
}

/// The line that opens the template answers a task, a project or a document stores in its own
/// file:
/// this line, the answers as a YAML mapping, and a line that is exactly [`ANSWERS_CLOSE`],
/// after the content and before a task's comments section. `docs/local-md.md` describes the
/// block for a person.
///
/// What the code holds to: the block is found as the **last** such block the
/// text above the section ends in, so content can never end in one where none follows — a
/// write whose content would read back that way is refused — and every write but a rendering
/// write edits around it byte for byte. A project's file keeps one after its content, which an
/// update that still records the project's provenance keeps byte for byte.
pub const ANSWERS_OPEN: &str = "<!-- onetaskgraph:template-answers";

/// The line that closes the stored answers block.
pub const ANSWERS_CLOSE: &str = "-->";

/// What one rendering write puts in a file: the content, the provenance entry and the
/// answers, which land together or not at all.
struct Rendering<'a> {
    content: &'a str,
    provenance: &'a serde_json::Value,
    answers: &'a BTreeMap<String, serde_json::Value>,
    /// The title template a document's rendering states, recorded in the same write.
    title_template: Option<&'a TitleTemplate>,
}

/// The text above a task's comments section — or a document's whole body — split into the
/// part holding the content and the YAML of the answers block that ends it, when one does.
///
/// Blank lines after the block — the one before a comments section, or any a person left at
/// the end of the file — are framing rather than part of it.
fn answered(above: &str) -> Option<(&str, &str)> {
    let text = above.trim_end_matches('\n');
    let close_at = text.strip_suffix(ANSWERS_CLOSE)?.len();
    if close_at == 0 || !text[..close_at].ends_with('\n') {
        return None;
    }
    let open_line = format!("{ANSWERS_OPEN}\n");
    let open_at = match text[..close_at].rfind(&format!("\n{open_line}")) {
        Some(at) => at + 1,
        None if text.starts_with(&open_line) => 0,
        None => return None,
    };
    Some((
        &above[..open_at],
        &text[open_at + open_line.len()..close_at],
    ))
}

/// The content the text above a task's comments section — or a document's whole body —
/// holds: everything above its answers block when it ends in one, less this format's own
/// framing.
fn content_of(above: &str, sectioned: bool) -> &str {
    match answered(above) {
        Some((region, _)) => body_text(region, true),
        None => body_text(above, sectioned),
    }
}

/// The answers block that stores `answers`, refused only when YAML cannot write them at all:
/// whether what it writes reads back as the same values is the caller's read-back to check.
fn answers_block(answers: &BTreeMap<String, serde_json::Value>) -> Result<String, SourceError> {
    let yaml = yaml::to_string(answers).map_err(|e| SourceError::Refused {
        message: format!(
            "cannot represent these template answers as YAML: {e}; next: give answers JSON and \
             YAML both carry"
        ),
    })?;
    Ok(format!("{ANSWERS_OPEN}\n{yaml}{ANSWERS_CLOSE}\n"))
}

/// The body a file holds for `content` with `block` stored after it and — for a task —
/// `section`, its comments section, after those, so [`content_of`] reads `content` back.
fn answered_body(content: &str, block: &str, section: &str) -> String {
    let mut text = framed(content, true);
    text.push_str(block);
    if !section.is_empty() {
        text.push('\n');
        text.push_str(section);
    }
    text
}

/// The heading line that opens a task file's comments section.
///
/// # The comments section, rule by rule
///
/// A task's comments are an **optional trailing section of the task's own file**, after its
/// body, human-readable and at full fidelity:
///
/// ```markdown
/// ## Comments
///
/// <!-- onetaskgraph:comment id="20260913T151107Z-1" author="ada" created_at="2026-09-13T15:11:07Z" updated_at="2026-09-13T15:11:07Z" -->
/// ### ada — 2026-09-13T15:11:07Z
///
/// The body, byte-for-byte: any Markdown, including its own `##` headings.
///
/// <!-- /onetaskgraph:comment -->
/// ```
///
/// - The section is this heading line followed by one or more comment blocks, and nothing but
///   blank lines between and after them to the end of the file. A `## Comments` heading
///   anywhere else, or one followed by anything that is not a comment block, is ordinary task
///   content. A task with no comments has no section: removing the last removes the heading.
/// - A block opens with the marker line [`COMMENT_OPEN`] carrying `id`, `author` when one was
///   given, `created_at` and `updated_at`, each double-quoted with `&`, `"`, `<` and `>`
///   written as the four XML entities. A human heading follows — `### <author> — <created_at>`,
///   or `### comment — <created_at>` without an author — then a blank line, the body verbatim,
///   a blank line, and [`COMMENT_CLOSE`] on a line of its own. The marker is the source of
///   truth; the heading is for a person and is regenerated on every write.
/// - A body containing a line that is exactly [`COMMENT_CLOSE`] is refused rather than
///   escaped, because escaping it would store a body other than the one written.
/// - A comment id is minted as `<created_at in UTC as YYYYMMDDTHHMMSSZ>-<n>`, with `n` the
///   microsecond within that second it was minted at, plus one, or a later instant's when the
///   file already holds that id. It is never renumbered and never minted again for another
///   comment, a deleted one's included.
/// - The section is not the task's content: every read reports content as the body above it,
///   so a content search never matches a comment. A copy written into the file keeps its
///   existing section byte for byte, and content that would itself read as a section is
///   refused rather than turned into comments nobody wrote.
///
/// `docs/local-md.md` describes the same section for a person; this is its one executable
/// source.
pub const COMMENTS_HEADING: &str = "## Comments";

/// The start of the marker line that opens one comment block.
pub const COMMENT_OPEN: &str = "<!-- onetaskgraph:comment ";

/// The line that closes one comment block.
pub const COMMENT_CLOSE: &str = "<!-- /onetaskgraph:comment -->";

/// The end of the marker line that opens one comment block.
const MARKER_END: &str = " -->";

/// The start of the line a copied comment's body opens with, recording where it was copied
/// from: `<!-- onetaskgraph:comment-origin task="…" id="…" url="…" -->`, `id` and `url` only
/// when they say something the comment's own marker does not.
///
/// A line of the body rather than attributes of the marker, so a release of this plugin from
/// before comments had origins — which refuses a marker carrying an attribute it does not know,
/// and would then read the whole section as task content — still reads every comment, the line
/// merely part of that comment's text.
pub const COPIED_FROM_LINE_OPEN: &str = "<!-- onetaskgraph:comment-origin ";

/// One task file, read for its comments: where its content ends and what its section holds.
struct TaskFile {
    path: PathBuf,
    /// The whole file, exactly as it was read.
    text: String,
    /// Where the body begins: everything before this is the front matter and its delimiters.
    body_at: usize,
    /// Where the comments section begins, or the end of the file when there is none.
    section_at: usize,
    comments: Vec<Comment>,
}

impl TaskFile {
    /// Write the file back with `comments` as its section, touching nothing above it.
    ///
    /// The one blank line that separates a section from the content is added with the section
    /// and removed with it, so a task that gains and then loses its only comment reads back
    /// with the content it had. The file is replaced through a staging file and a rename, so a
    /// reader sees the section as it was or as it is now and never part of either.
    fn rewrite(&self) -> Result<(), SourceError> {
        let above = &self.text[self.body_at..self.section_at];
        let had_section = self.section_at < self.text.len();
        let content = body_text(above, had_section);
        let mut written = String::with_capacity(self.text.len() + 256);
        written.push_str(&self.text[..self.body_at]);
        if self.comments.is_empty() {
            written.push_str(&framed(content, false));
        } else {
            // The content above is kept as it reads, so a comment added, edited or removed
            // never moves a byte of what a read reports as the task's content.
            written.push_str(&framed(content, true));
            written.push_str(&rendered_section(&self.comments));
        }
        write_atomically(&self.path, &written)
    }
}

impl LocalMdSource {
    /// `tasks` narrowed to those one of whose comments was created or last edited at or after
    /// the query's `commented_since`, read from each task file's own comments section — every
    /// task, untouched, when the query carries no instant.
    ///
    /// A task here carries no `updated_at`, so its comments' own times are the only evidence
    /// there is, and only the files every other predicate already kept are read for them.
    fn commented_since(&self, tasks: Vec<Task>, q: &TaskQuery) -> Result<Vec<Task>, SourceError> {
        if q.commented_since.is_none() {
            return Ok(tasks);
        }
        let mut kept = Vec::new();
        for task in tasks {
            let commented = self
                .task_file(&task.id)?
                .is_some_and(|file| q.comments_match(&file.comments));
            if commented {
                kept.push(task);
            }
        }
        Ok(kept)
    }

    /// The task file `id` names, read for its comments, or `None` when there is no such task.
    ///
    /// The task is read exactly as [`get_task`](TaskSource::get_task) reads it first, so a
    /// file that is not a readable task is refused for the reason that read gives rather than
    /// written into.
    fn task_file(&self, id: &NativeId) -> Result<Option<TaskFile>, SourceError> {
        let Some(path) = self.locate(Kind::Task, id)? else {
            return Ok(None);
        };
        let text = Self::read_text(&path)?;
        self.parse_text(WorkKind::Task, &path, &text)?;
        Self::task_file_of(path, text).map(Some)
    }

    /// The task and the page of its comments `comments` names, both out of one read of its
    /// file — so the two are always one revision of the task, which two reads of a file a
    /// person may be saving cannot promise.
    fn task_detail(
        &self,
        id: &NativeId,
        comments: Option<&PageRequest>,
    ) -> Result<Option<TaskDetailRead>, SourceError> {
        let Some(path) = self.locate(Kind::Task, id)? else {
            return Ok(None);
        };
        let text = Self::read_text(&path)?;
        let read = task(self.parse_text(WorkKind::Task, &path, &text)?);
        let comments = comments.map(|page| {
            Self::task_file_of(path, text)
                .and_then(|file| self.paginate(file.comments, page))
                .map(Some)
        });
        Ok(Some(TaskDetailRead {
            task: read,
            comments,
        }))
    }

    /// The task file at `path`, whose whole text is `text`, split into what a comment write
    /// needs.
    fn task_file_of(path: PathBuf, text: String) -> Result<TaskFile, SourceError> {
        let (_, body_at) = front_matter(&text).ok_or_else(|| unfronted(&path))?;
        let (content, comments) = sectioned(&text[body_at..]);
        let section_at = body_at + content.len();
        let comments = comments.unwrap_or_default();
        let mut seen = BTreeSet::new();
        if let Some(repeated) = comments.iter().find(|held| !seen.insert(&held.id)) {
            return Err(SourceError::Malformed {
                message: format!(
                    "{}: two comments share the id {}; next: give one of them an id of its own \
                     in its marker line, so an edit or a delete names one comment",
                    path.display(),
                    repeated.id
                ),
            });
        }
        Ok(TaskFile {
            path,
            text,
            body_at,
            section_at,
            comments,
        })
    }
}

/// Where one file's YAML front matter is, and the byte its body begins at.
fn front_matter(text: &str) -> Option<(&str, usize)> {
    for (open, close) in [("---\n", "\n---\n"), ("---\r\n", "\r\n---\r\n")] {
        if let Some(rest) = text.strip_prefix(open) {
            return rest
                .find(close)
                .map(|at| (&rest[..at], open.len() + at + close.len()));
        }
    }
    None
}

/// The YAML of `text`'s front matter as a reader parses it: [`front_matter`]'s, with the line
/// ending its last line has in the file — the one the closing `---` follows.
///
/// That ending is part of the last line's value, not of the delimiter. A `|` block scalar,
/// which this source's own writer lays every multi-line string out as, ends there when it is
/// the front matter's last value, and without its ending it would read back one newline short
/// of what was written — so the task this source had just written would read as something
/// else, and every narrow edit that put a line after that scalar would move its value.
fn front_yaml(text: &str) -> Option<&str> {
    let (yaml, _) = front_matter(text)?;
    let (open, ending) = if text.starts_with("---\r\n") {
        (5, 2)
    } else {
        (4, 1)
    };
    Some(&text[open..open + yaml.len() + ending])
}

/// `text` with its front matter's top-level `key` entry replaced by `key: value`, or removed
/// when `value` is `None`, and every other byte exactly as it was — or `None` when `text` has
/// no front matter.
///
/// An entry is its `key:` line and every line after it that continues it: an indented line,
/// or a `- ` sequence item, with any blank line between two of those — and the blank lines
/// after it too when its value ends in a block scalar that keeps them, by [`keeps_breaks`].
/// An absent key is added as the last line of the front matter. The
/// line ending written is the one the file already uses.
fn with_front_entry(text: &str, key: &str, value: Option<&str>) -> Option<String> {
    let (open, newline) = if text.starts_with("---\r\n") {
        ("---\r\n", "\r\n")
    } else {
        ("---\n", "\n")
    };
    let (yaml, _) = front_matter(text)?;
    let start = open.len();
    let end = start + yaml.len();
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut at = start;
    while at < end {
        let next = text[at..end].find('\n').map_or(end, |found| at + found + 1);
        lines.push((at, next));
        at = next;
    }
    let prefix = format!("{key}:");
    let written = value.map(|value| format!("{key}: {value}"));
    let Some(index) = lines
        .iter()
        .position(|&(from, _)| text[from..].starts_with(&prefix))
    else {
        let Some(written) = written else {
            return Some(text.to_owned());
        };
        let separator = if end > start { newline } else { "" };
        return Some(format!(
            "{}{separator}{written}{}",
            &text[..end],
            &text[end..]
        ));
    };
    let content = |at: usize| {
        lines
            .get(at)
            .map(|&(from, to)| text[from..to].trim_end_matches(['\r', '\n']))
    };
    let mut last = index;
    let mut next = index + 1;
    while let Some(line) = content(next) {
        if line.trim().is_empty() {
            next += 1;
        } else if line.starts_with([' ', '\t']) || line == "-" || line.starts_with("- ") {
            last = next;
            next += 1;
        } else {
            break;
        }
    }
    if keeps_breaks((index..=last).filter_map(content)) {
        while content(last + 1).is_some_and(|line| line.trim().is_empty()) {
            last += 1;
        }
    }
    let from = lines[index].0;
    let to = lines[last].1;
    let ended = text[..to].ends_with('\n');
    Some(match written {
        Some(written) => format!(
            "{}{written}{}{}",
            &text[..from],
            if ended { newline } else { "" },
            &text[to..]
        ),
        // The entry was the last line, so the line ending before it goes with it.
        None if !ended && from > start => {
            let before = text[..from].strip_suffix(newline).unwrap_or(&text[..from]);
            format!("{before}{}", &text[to..])
        }
        None => format!("{}{}", &text[..from], &text[to..]),
    })
}

/// Whether the read of the entry at `path` that failed with `error` failed because the entry
/// is no longer there to be read.
///
/// This is the one place the read path decides a file's fate, and it decides it from two
/// things: how the read failed, and — for the one failure that is ambiguous — what
/// [`unlinked`] answers about the path.
///
/// *Not found* says gone on every platform. *Access is denied* is the ambiguous one, and it
/// is ambiguous on Windows alone: a file another process has unlinked while a handle to it
/// is still open is not removed from its folder until that handle closes, and through that
/// interval every open of it is refused with exactly the answer an access-control entry that
/// denies this reader gives. So that failure is put to the probe, and only a file the
/// filesystem says has been unlinked counts as gone. A file refused for any other
/// reason is the error it is, and is reported under its own path rather than passed over —
/// a record this source cannot read is the author's to mend, and silently dropping it would
/// answer a query with less than the folder holds and say nothing about it.
fn gone(path: &Path, error: &std::io::Error) -> bool {
    match error.kind() {
        std::io::ErrorKind::NotFound => true,
        std::io::ErrorKind::PermissionDenied => unlinked(path),
        _ => false,
    }
}

/// Whether the filesystem says the entry at `path` has been unlinked — marked for deletion
/// while a handle still holds it, or gone from its folder outright.
///
/// Windows is the only platform where a refused read can mean either, so
/// [`probe::unlinked`] is the only probe and it is compiled only there. Elsewhere this is
/// always `false`, which is a refused read staying the refusal it was.
fn unlinked(path: &Path) -> bool {
    #[cfg(test)]
    if let Some(answer) = probed(path) {
        return answer;
    }
    #[cfg(windows)]
    {
        probe::unlinked(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// What a test answers in [`unlinked`]'s place, so both of the read path's outcomes
/// can be driven wherever the suite runs rather than on Windows alone.
///
/// `None` is *no opinion about this path*, which falls through to the real probe: a test
/// answers for its own files and leaves every other file in the run — including another
/// test's, running at the same time in this process — to the platform.
#[cfg(test)]
type StandIn = fn(&Path) -> Option<bool>;

/// The stand-in in force, if a test has installed one.
#[cfg(test)]
static PROBE: RwLock<Option<StandIn>> = RwLock::new(None);

/// What the installed stand-in, if there is one, answers about `path`.
#[cfg(test)]
fn probed(path: &Path) -> Option<bool> {
    let probe = *PROBE
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    probe.and_then(|probe| probe(path))
}

/// Whether the listing of the folder at `dir`, which failed part-way through with `error`,
/// failed because the folder itself has gone since it was opened.
///
/// The iterator's error names no entry, so the failure alone cannot say which thing left: it
/// is put to [`gone`] for the folder, and the folder must then be [`vanished`] as well. A
/// folder that is still there keeps the error it was given, whatever that error says.
fn emptied(dir: &Path, error: &std::io::Error) -> bool {
    gone(dir, error) && vanished(dir)
}

/// What a test poses as the error the listing of `dir` meets next, in place of the entry the
/// iterator gave — the error macOS's iterator returns for a folder removed under it, which
/// the platforms this suite also runs on end the listing for instead.
///
/// `None` is *no interruption here*, and leaves every other folder in the run to the real
/// iterator, as [`StandIn`] does for the probe.
#[cfg(test)]
type Interruption = fn(&Path) -> Option<std::io::Error>;

#[cfg(test)]
static INTERRUPTION: RwLock<Option<Interruption>> = RwLock::new(None);

#[cfg(test)]
fn interrupted(dir: &Path) -> Option<std::io::Error> {
    let interruption = *INTERRUPTION
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    interruption.and_then(|interruption| interruption(dir))
}

/// Whether the entry at `path`, which could not be resolved, is gone from its folder rather
/// than a link that leads nowhere.
///
/// Its metadata answering is not on its own evidence that it is still there: Windows serves
/// that answer out of the folder listing when the entry will not open, and the listing goes
/// on naming a file the filesystem is part-way through removing. So an entry that is there
/// to `std` is put to the probe as well.
fn vanished(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Err(e) => gone(path, &e),
        Ok(_) => unlinked(path),
    }
}

/// Whether the file whose contents are `text` provably files its record outside `scope`.
///
/// Read far more leniently than a record is: only the front matter's `project` key, through
/// [`Filing`], ignoring every other key. A file with no front matter names no project. Front
/// matter whose `project` key [`Filing`] cannot read — or that is not YAML at all — is not
/// provably outside, so the caller parses it in full and it fails as itself.
fn outside(text: &str, scope: &ProjectFilter) -> bool {
    let wanted = match scope {
        ProjectFilter::Any => return false,
        ProjectFilter::Orphans => None,
        ProjectFilter::Is(id) => Some(id),
    };
    let project = match front_yaml(text) {
        None => None,
        Some(yaml) => match yaml::from_str::<Filing>(yaml) {
            Ok(filing) => filing.project,
            Err(_) => return false,
        },
    };
    project.as_ref() != wanted
}

/// The `url` the front matter of the record file at `path` sets, read without reading the body:
/// the lines up to the closing `---` alone. `None` when it sets none or the file is gone since
/// it was listed; an error when it cannot be read or its front matter does not parse.
fn front_matter_url(path: &Path) -> Result<Option<String>, SourceError> {
    use std::io::BufRead as _;

    #[derive(Deserialize)]
    struct Addressing {
        // llmlint: ignore[invalid_states_unrepresentable, boundary_inputs_validated] Read as the record's own parse reads `url`, an `Option<String>` the plugin contract freezes; it is only compared for equality with a candidate the engine found.
        #[serde(default)]
        url: Option<String>,
    }

    let malformed = |e: &dyn std::fmt::Display| SourceError::Malformed {
        message: format!("{}: {e}", path.display()),
    };
    let _replacement = replacement_reader();
    let file = match fs::File::open(path) {
        Err(e) if gone(path, &e) => return Ok(None),
        file => file.map_err(|e| malformed(&e))?,
    };
    let mut lines = std::io::BufReader::new(file).lines();
    match lines.next().transpose().map_err(|e| malformed(&e))? {
        Some(first) if first.trim_end_matches('\r') == "---" => {}
        _ => return Err(unfronted(path)),
    }
    let mut text = String::new();
    loop {
        let Some(line) = lines.next().transpose().map_err(|e| malformed(&e))? else {
            return Err(unfronted(path));
        };
        let line = line.trim_end_matches('\r');
        if line == "---" {
            break;
        }
        text.push_str(line);
        text.push('\n');
    }
    let front: Addressing = yaml::from_str(&text).map_err(|e| malformed(&e))?;
    Ok(front.url)
}

/// The refusal for a file with no front matter this source can find.
fn unfronted(path: &Path) -> SourceError {
    SourceError::Malformed {
        message: format!(
            "{}: expected YAML front matter delimited by ---",
            path.display()
        ),
    }
}

/// The content a body holds, given the text above its comments section (or the whole body)
/// and whether a section follows it.
///
/// Exactly the bytes a person wrote, less only this format's own framing: at most one line
/// break straight after the front matter, the one line break that ends the file's content,
/// and — when a comments section follows — one blank line before it. So content with leading
/// or trailing whitespace reads back as itself, and a hand-written file with a single blank
/// line under its front matter or before its comments reads without it. What this no longer
/// does is trim: a hand-written file with further blank lines, or spaces, at either end of its
/// content reads with them, because they are the file's content.
/// [`framed`] is the inverse, and every write of content goes through it.
fn body_text(above: &str, sectioned: bool) -> &str {
    let break_off = |text: &str| -> usize {
        if text.ends_with("\r\n") {
            2
        } else if text.ends_with('\n') {
            1
        } else {
            0
        }
    };
    let mut text = above;
    text = text
        .strip_prefix("\r\n")
        .or_else(|| text.strip_prefix('\n'))
        .unwrap_or(text);
    for _ in 0..if sectioned { 2 } else { 1 } {
        text = &text[..text.len() - break_off(text)];
    }
    text
}

/// The text a body holds above its comments section so that [`body_text`] reads `content`
/// back exactly: a leading line break when the content itself begins with one, the line break
/// that ends it, and the blank line before a section when one follows.
fn framed(content: &str, sectioned: bool) -> String {
    let mut text = String::with_capacity(content.len() + 3);
    if content.starts_with('\n') || content.starts_with("\r\n") {
        text.push('\n');
    }
    text.push_str(content);
    text.push('\n');
    if sectioned {
        text.push('\n');
    }
    text
}

/// A task body split into its content and its trailing comments section, when it has one.
///
/// Every line that is exactly [`COMMENTS_HEADING`] is a candidate, earliest first, and the
/// first from which the rest of the body reads as comment blocks to its end is the section.
/// Earliest first is what keeps a body's own `## Comments` line — inside a comment, or in
/// content followed by prose — from being read as the section: a comment's body is consumed
/// whole up to its closing line, and a heading followed by prose is not a run of blocks.
fn sectioned(body: &str) -> (&str, Option<Vec<Comment>>) {
    let mut at = 0;
    while at <= body.len() {
        let line_end = body[at..].find('\n').map_or(body.len(), |end| at + end);
        if &body[at..line_end] == COMMENTS_HEADING
            && let Some(comments) = section(&body[at..])
        {
            return (&body[..at], Some(comments));
        }
        if line_end == body.len() {
            break;
        }
        at = line_end + 1;
    }
    (body, None)
}

/// The comments `text` holds when it is exactly a section, or `None` when it is not one.
fn section(text: &str) -> Option<Vec<Comment>> {
    let mut rest = text.strip_prefix(COMMENTS_HEADING)?.strip_prefix('\n')?;
    let mut comments = Vec::new();
    loop {
        rest = rest.trim_start_matches('\n');
        if rest.is_empty() {
            return (!comments.is_empty()).then_some(comments);
        }
        let (comment, after) = block(rest)?;
        comments.push(comment);
        rest = after;
    }
}

/// One comment block at the start of `text`, and what follows it.
fn block(text: &str) -> Option<(Comment, &str)> {
    let (marker, rest) = text.split_once('\n')?;
    let attributes = attributes(
        marker
            .strip_prefix(COMMENT_OPEN)?
            .strip_suffix(MARKER_END)?,
    )?;
    let (heading, rest) = rest.split_once('\n')?;
    heading.strip_prefix("### ")?;
    let rest = rest.strip_prefix('\n')?;
    let closing = closing_line(rest)?;
    let body = rest[..closing].strip_suffix("\n\n")?;
    let after = &rest[closing + COMMENT_CLOSE.len()..];
    let after = match after.strip_prefix('\n') {
        Some(after) => after,
        None if after.is_empty() => after,
        None => return None,
    };
    if body.is_empty() {
        return None;
    }
    let mut id = None;
    let mut author = None;
    let mut created_at = None;
    let mut updated_at = None;
    for (name, value) in attributes {
        let slot = match name {
            "id" => &mut id,
            "author" => &mut author,
            "created_at" => &mut created_at,
            "updated_at" => &mut updated_at,
            _ => return None,
        };
        if slot.replace(value).is_some() {
            return None;
        }
    }
    // A copied comment's body opens with the line recording its origin.
    let (origin, body) = match origin_line(body) {
        Some((origin, rest)) => (origin, rest),
        None => (OriginLine::default(), body),
    };
    if body.is_empty() {
        return None;
    }
    let timestamp = |value: &str| {
        DateTime::parse_from_rfc3339(value)
            .ok()
            .map(|at| at.with_timezone(&Utc))
    };
    let id = id.filter(|id| !id.is_empty())?;
    let created_at = timestamp(&created_at?)?;
    let updated_at = timestamp(&updated_at?)?;
    // An origin time the line records overrides the marker's: empty when the origin gave none.
    let origin_time = |recorded: Option<String>, own: DateTime<Utc>| match recorded {
        None => Some(Some(own)),
        Some(value) if value.is_empty() => Some(None),
        Some(value) => timestamp(&value).map(Some),
    };
    let origin_created = origin_time(origin.created_at, created_at)?;
    let origin_updated = origin_time(origin.updated_at, updated_at)?;
    // A copied comment: its own id, author and times are its origin's, and the origin line
    // records the rest.
    let origin = origin.task.map(|task| CommentOrigin {
        task,
        id: NativeId(origin.id.unwrap_or_else(|| id.clone())),
        author: author.clone(),
        created_at: origin_created,
        updated_at: origin_updated,
        url: origin.url,
    });
    Some((
        Comment {
            origin,
            id: NativeId(id),
            author,
            created_at: Some(created_at),
            updated_at: Some(updated_at),
            body: body.to_owned(),
            url: None,
        },
        after,
    ))
}

/// The byte a line that is exactly [`COMMENT_CLOSE`] starts at, if `text` has one.
fn closing_line(text: &str) -> Option<usize> {
    let mut at = 0;
    loop {
        let found = at + text[at..].find(COMMENT_CLOSE)?;
        let starts_line = found == 0 || text.as_bytes()[found - 1] == b'\n';
        let end = found + COMMENT_CLOSE.len();
        let ends_line = end == text.len() || text.as_bytes()[end] == b'\n';
        if starts_line && ends_line {
            return Some(found);
        }
        at = found + 1;
    }
}

/// A marker line's `name="value"` pairs, unescaped, or `None` when it is not a list of them.
fn attributes(text: &str) -> Option<Vec<(&str, String)>> {
    let mut pairs = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let (name, after) = rest.split_once("=\"")?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
        {
            return None;
        }
        let (value, after) = after.split_once('"')?;
        pairs.push((name, unescaped(value)));
        rest = match after.strip_prefix(' ') {
            Some(after) if !after.is_empty() => after,
            Some(_) => return None,
            None if after.is_empty() => after,
            None => return None,
        };
    }
    Some(pairs)
}

/// An attribute value as a marker line writes it.
fn escaped(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// An attribute value as a marker line wrote it, read back.
fn unescaped(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// A timestamp as the section spells one: RFC 3339 in UTC, to the second.
fn stamped(at: &DateTime<Utc>) -> String {
    at.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// The section holding `comments`, in the order given.
fn rendered_section(comments: &[Comment]) -> String {
    let mut section = format!("{COMMENTS_HEADING}\n");
    for comment in comments {
        section.push('\n');
        section.push_str(&rendered_block(comment));
    }
    section
}

/// The origin line a copied comment's body opens with: its task, and — each only when it
/// differs from what the comment's own marker says — its id, its address, and its two times.
#[derive(Default)]
struct OriginLine {
    task: Option<String>,
    id: Option<String>,
    url: Option<String>,
    /// The origin's own time, when the marker's whole second is not it: an RFC 3339 instant,
    /// or empty for an origin that gave none.
    created_at: Option<String>,
    /// As `created_at`, for when it last changed.
    updated_at: Option<String>,
}

/// The origin line `body` opens with and the body after it; `None` for a body that opens with
/// no such line.
fn origin_line(body: &str) -> Option<(OriginLine, &str)> {
    let (line, rest) = body.split_once('\n')?;
    let attributes = attributes(
        line.strip_prefix(COPIED_FROM_LINE_OPEN)?
            .strip_suffix(MARKER_END)?,
    )?;
    let mut origin = OriginLine::default();
    for (name, value) in attributes {
        let slot = match name {
            "task" => &mut origin.task,
            "id" => &mut origin.id,
            "url" => &mut origin.url,
            "created_at" => &mut origin.created_at,
            "updated_at" => &mut origin.updated_at,
            _ => return None,
        };
        if slot.replace(value).is_some() {
            return None;
        }
    }
    // A line naming no qualified task is no origin, and the body keeps it as written.
    if !origin
        .task
        .as_deref()
        .is_some_and(onetaskgraph_plugin_api::CommentOrigin::is_qualified_task)
    {
        return None;
    }
    Some((origin, rest))
}

/// What an origin time reads back as from the marker alone: its whole second.
fn to_the_second(at: DateTime<Utc>) -> DateTime<Utc> {
    DateTime::from_timestamp(at.timestamp(), 0).unwrap_or(at)
}

/// An origin time as the origin line records it, when the comment's own marker would not read
/// back as it: absent when the marker's second is the origin's time, and otherwise the instant
/// in full or, for an origin that gave none, empty.
fn origin_time(origin: Option<DateTime<Utc>>, own: Option<DateTime<Utc>>) -> Option<String> {
    if origin.is_some() && origin == own.map(to_the_second) {
        return None;
    }
    Some(origin.map_or_else(String::new, |at| {
        at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
    }))
}

/// One comment block, marker first and closing line last.
fn rendered_block(comment: &Comment) -> String {
    let mut marker = format!("{COMMENT_OPEN}id=\"{}\"", escaped(comment.id.as_str()));
    if let Some(author) = &comment.author {
        marker.push_str(&format!(" author=\"{}\"", escaped(author)));
    }
    let created = comment.created_at.as_ref().map(stamped).unwrap_or_default();
    let updated = comment.updated_at.as_ref().map(stamped).unwrap_or_default();
    marker.push_str(&format!(
        " created_at=\"{}\" updated_at=\"{}\"",
        escaped(&created),
        escaped(&updated)
    ));
    marker.push_str(MARKER_END);
    let mut body = String::new();
    if let Some(origin) = &comment.origin {
        body.push_str(&format!(
            "{COPIED_FROM_LINE_OPEN}task=\"{}\"",
            escaped(&origin.task)
        ));
        if origin.id != comment.id {
            body.push_str(&format!(" id=\"{}\"", escaped(origin.id.as_str())));
        }
        if let Some(url) = &origin.url {
            body.push_str(&format!(" url=\"{}\"", escaped(url)));
        }
        for (name, origin, own) in [
            ("created_at", origin.created_at, comment.created_at),
            ("updated_at", origin.updated_at, comment.updated_at),
        ] {
            if let Some(at) = origin_time(origin, own) {
                body.push_str(&format!(" {name}=\"{}\"", escaped(&at)));
            }
        }
        body.push_str(MARKER_END);
        body.push('\n');
    }
    body.push_str(&comment.body);
    let who = comment.author.as_deref().unwrap_or("comment");
    format!("{marker}\n### {who} — {created}\n\n{body}\n\n{COMMENT_CLOSE}\n")
}

/// A new comment id and the second it is written at: `<that second in UTC as
/// YYYYMMDDTHHMMSSZ>-<n>`, `n` the microsecond within it the id is minted at, plus one.
///
/// An id names the instant it was minted at, so no later mint can spell an id this file held
/// before: a comment deleted and another added in the same second get different ids, and a
/// `--comments` copy reading the folder sees one comment gone and another new rather than one
/// edited. The smallest free number would hand the deleted comment's id straight to the next
/// one. An instant whose id the file already holds — a copied comment keeping its origin's id,
/// or one written by hand — is passed over for the next.
fn minted_comment_id(comments: &[Comment]) -> (DateTime<Utc>, NativeId) {
    loop {
        let now = Utc::now();
        let second = DateTime::from_timestamp(now.timestamp(), 0).unwrap_or(now);
        let candidate = NativeId(format!(
            "{}-{}",
            second.format("%Y%m%dT%H%M%SZ"),
            now.timestamp_subsec_micros() + 1
        ));
        if !comments.iter().any(|held| held.id == candidate) {
            return (second, candidate);
        }
        std::thread::yield_now();
    }
}

/// Now, to the second — the precision the section writes a time down in, so a comment reads
/// back with exactly the times it was written with.
fn this_second() -> DateTime<Utc> {
    let now = Utc::now();
    DateTime::from_timestamp(now.timestamp(), 0).unwrap_or(now)
}

/// Refuse a body the section cannot hold byte for byte.
fn representable_body(body: &CommentBody) -> Result<(), SourceError> {
    if body.as_str().starts_with(COPIED_FROM_LINE_OPEN) {
        return Err(SourceError::Refused {
            message: format!(
                "cannot represent this comment body: its first line opens with {COPIED_FROM_LINE_OPEN}, \
                 which in a task file records where a copied comment came from rather than \
                 what it says; next: change that line"
            ),
        });
    }
    if body.as_str().split('\n').any(|line| line == COMMENT_CLOSE) {
        return Err(SourceError::Refused {
            message: format!(
                "cannot represent this comment body: it contains a line that is exactly \
                 {COMMENT_CLOSE}, which closes a comment in a task file and would end this one \
                 early; next: change that line"
            ),
        });
    }
    Ok(())
}

/// Refuse an origin the origin line cannot record so that it reads back as given: one naming
/// no qualified task, which reads back as no origin at all, and a task, an id or an address
/// holding a line break or another control character, which would end the line part way
/// through it.
fn representable_origin(origin: &CommentOrigin) -> Result<(), SourceError> {
    if !CommentOrigin::is_qualified_task(&origin.task) {
        return Err(SourceError::Refused {
            message: format!(
                "cannot record a copied comment whose origin names the task {:?}: an origin \
                 here names a qualified task id, `<source>:<native task id>`; next: copy it \
                 from a configured source",
                origin.task
            ),
        });
    }
    for (what, value) in [
        ("task", Some(origin.task.as_str())),
        ("id", Some(origin.id.as_str())),
        ("address", origin.url.as_deref()),
    ] {
        if value.is_some_and(|value| value.chars().any(char::is_control)) {
            return Err(SourceError::Refused {
                message: format!(
                    "cannot record a copied comment whose origin {what} is {value:?}: it is \
                     written on one line, so it must hold no line break or control character; \
                     next: correct it at the origin"
                ),
            });
        }
    }
    Ok(())
}

/// Refuse an author the section cannot hold on one heading line.
fn representable_author(author: &str) -> Result<(), SourceError> {
    if author.trim().is_empty() || author.chars().any(char::is_control) {
        return Err(SourceError::Refused {
            message: format!(
                "cannot represent the author {author:?}: an author here is written on one \
                 heading line, so it must say something and hold no line break or control \
                 character; next: give the name on one line"
            ),
        });
    }
    Ok(())
}
impl LocalMdSource {
    fn edges(
        &self,
        kind: WorkKind,
        id: &NativeId,
        d: Direction,
        p: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        // Every edge a file holds is `from` that file's own record, so what one item depends on
        // is in its file alone; what depends on it can be in any file, and is scanned for.
        let records = match d {
            Direction::DependsOn => self.find_listed(kind, id)?.into_iter().collect(),
            Direction::DependedOnBy => self.parse_work_records(kind, &ProjectFilter::Any)?,
        };
        let edges = records
            .into_iter()
            .flat_map(|x| x.dependencies)
            .filter(|e| match d {
                Direction::DependsOn => &e.from == id,
                Direction::DependedOnBy => &e.to == id,
            })
            .collect();
        self.paginate(edges, p)
    }
}
impl LocalMdSource {
    /// One parent write, decided on the folder as it stands and made in the child's file.
    fn set_parent(
        &self,
        write: &onetaskgraph_plugin_api::ParentWrite,
    ) -> Result<onetaskgraph_plugin_api::ParentAnswer, SourceError> {
        use onetaskgraph_plugin_api::ParentAnswer;
        let Some(path) = self.locate(Kind::Task, &write.child)? else {
            return Ok(ParentAnswer::Missing {
                what: write.child.clone(),
            });
        };
        let child = self.parse(WorkKind::Task, &path)?;
        if let Some(expected) = &write.if_version {
            let found = child.version.clone().unwrap_or_default();
            if change_token::order(&found, expected) != Some(std::cmp::Ordering::Equal) {
                return Ok(ParentAnswer::VersionMoved { found: Some(found) });
            }
        }
        if child.parent == write.parent {
            return Ok(ParentAnswer::Unchanged {
                version: child.version,
            });
        }
        let written = match &write.parent {
            None => None,
            Some(parent) => {
                let parents: BTreeMap<NativeId, Option<NativeId>> = self
                    .parse_work_records(WorkKind::Task, &ProjectFilter::Any)?
                    .into_iter()
                    .map(|entry| (entry.common.id, entry.parent))
                    .collect();
                if !parents.contains_key(parent) {
                    return Ok(ParentAnswer::Missing {
                        what: parent.clone(),
                    });
                }
                let mut at = Some(parent.clone());
                let mut seen = std::collections::BTreeSet::new();
                while let Some(ancestor) = at {
                    if ancestor == write.child {
                        return Ok(ParentAnswer::Refused {
                            reason: format!(
                                "making {parent} the parent of {} would be a cycle: {parent} \
                                 is already under it",
                                write.child
                            ),
                        });
                    }
                    if !seen.insert(ancestor.clone()) {
                        break;
                    }
                    at = parents.get(&ancestor).cloned().flatten();
                }
                Some(
                    serde_json::to_string(&parent.0).map_err(|error| SourceError::Malformed {
                        message: format!("{parent} cannot be written as a parent: {error}"),
                    })?,
                )
            }
        };
        self.rewrite_front_entry(&path, "parent", written.as_deref())?;
        Ok(ParentAnswer::Written {
            version: self.parse(WorkKind::Task, &path)?.version,
        })
    }
}

/// `task` without its change token, for comparing what a file reads as before and after an
/// edit: the token is the file's digest, so it moves with any edit at all.
fn unversioned(task: Task) -> Task {
    Task {
        version: None,
        ..task
    }
}
/// `task` as a read answers it: its `## Links` section stripped when it holds links.
fn as_read(task: Task) -> Task {
    Task {
        content: onetaskgraph_plugin_api::read_content(task.content, &task.metadata),
        ..task
    }
}

fn task(d: Entry) -> Task {
    as_read(stored_task(d))
}

/// The task an entry is, its content as the file stores it — a `## Links` section included.
fn stored_task(d: Entry) -> Task {
    Task {
        version: d.version,
        id: d.common.id,
        // A folder of Markdown has no handle of its own: a task's id *is* the path a
        // person reads it by, so a key here would be a second spelling of the id rather
        // than the short backend handle the field means.
        key: None,
        title: d.common.title,
        content: d.common.body,
        status: d.status,
        priority: d.priority,
        labels: d.common.labels,
        project: d.common.project,
        url: d.common.url,
        location: Some(d.common.location),
        created_at: None,
        updated_at: None,
        metadata: d.common.metadata,
        repositories: d.common.repositories,
        delivers: d.delivers,
        delivered_by: d.delivered_by,
        classification: d.common.classification,
        assignees: d.assignees,
    }
}
fn project(d: Entry) -> Project {
    Project {
        version: None,
        id: d.common.id,
        title: d.common.title,
        content: d.common.body,
        status: d.status,
        labels: d.common.labels,
        url: d.common.url,
        location: Some(d.common.location),
        created_at: None,
        updated_at: None,
        metadata: d.common.metadata,
        repositories: d.common.repositories,
        classification: d.common.classification,
    }
}

/// One item on its way into a Markdown file, and what its own kind carries.
///
/// The write path is written once over this rather than three times over the three
/// contract types — and it is an enum rather than one struct with optional members because
/// a document has no status and no edges while a task has both. Neither *a document with a
/// status* nor *a task without one* is a value this type can hold, so the write path has no
/// such case to get wrong.
enum Outgoing<'a> {
    /// A task or a project.
    Work {
        kind: WorkKind,
        status: &'a Status,
        /// [`Priority::None`] for a project, which has no priority.
        priority: Priority,
        depends_on: &'a [DependencyEdge],
        /// Empty for a project.
        delivers: &'a [TaskRef],
        /// Empty for a project.
        delivered_by: &'a [TaskRef],
        /// The task's parent, kept from the file a write replaces; `None` for a project.
        parent: Option<&'a NativeId>,
        /// The task's assignees; empty for a project, for an unassigned task and for every
        /// task of a source that has not opted in, none of which writes the key.
        assignees: &'a [String],
        fields: Fields<'a>,
    },
    /// A document, which takes part in no dependency graph and has no status.
    Document { fields: Fields<'a> },
}

/// The item a status refusal is about: what names it, and the item it was copied from.
struct StatusHolder<'a> {
    id: &'a NativeId,
    title: Option<&'a str>,
    /// The qualified id of the item this one was copied from, when it was.
    origin: Option<&'a str>,
}

impl<'a> StatusHolder<'a> {
    /// A task this folder already holds, written by a verb of its own.
    const fn own(id: &'a NativeId) -> Self {
        Self {
            id,
            title: None,
            origin: None,
        }
    }

    /// How a refusal names the item: by its origin when it has one, else by its own id, with
    /// its title beside either.
    fn described(&self) -> String {
        let named = self.origin.unwrap_or(&self.id.0);
        match self.title {
            Some(title) => format!("task {named} ({title:?})"),
            None => format!("task {named}"),
        }
    }
}

/// What every item on its way out carries, whichever kind it is.
struct Fields<'a> {
    id: &'a NativeId,
    title: &'a str,
    content: Option<&'a str>,
    labels: &'a [Label],
    project: Option<&'a NativeId>,
    metadata: &'a BTreeMap<String, serde_json::Value>,
    repositories: &'a [Repository],
    classification: Classification,
}

impl<'a> Outgoing<'a> {
    /// Which of this source's folders this item is filed in.
    const fn kind(&self) -> Kind {
        match self {
            Self::Work { kind, .. } => kind.kind(),
            Self::Document { .. } => Kind::Document,
        }
    }

    const fn fields(&self) -> &Fields<'a> {
        match self {
            Self::Work { fields, .. } | Self::Document { fields } => fields,
        }
    }
}

/// The front matter this source writes, which is the subset of [`FrontMatter`] a copy
/// carries: `url` is the destination's own and is never written.
///
/// `status` is omitted entirely for a document, so what lands under `documents/` is a
/// [`DocumentFrontMatter`] — which refuses that key — rather than a task's front matter
/// with one value left blank.
#[derive(Serialize)]
struct WrittenFrontMatter {
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<String>,
    /// Absent for `none`, so a task with no priority is written exactly as it was before
    /// this source held one.
    #[serde(skip_serializing_if = "Option::is_none")]
    priority: Option<&'static str>,
    /// Absent for nobody, so an unassigned task — and every task of a source that has not
    /// opted in — is written exactly as it was before this source held assignees.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    assignees: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    labels: Vec<WrittenLabel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<String>,
    /// A task's parent; absent for none, so a task without one is written as it always was.
    #[serde(skip_serializing_if = "Option::is_none")]
    parent: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    depends_on: Vec<WrittenDependency>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    metadata: BTreeMap<String, serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    repositories: Vec<String>,
    /// Absent while public, so a public item is written exactly as it was before this
    /// source held a classification.
    #[serde(skip_serializing_if = "Classification::is_public")]
    classification: Classification,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    delivers: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    delivered_by: Vec<String>,
}

#[derive(Serialize)]
struct WrittenLabel {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

/// Always the expanded form, so the level and the kind of every far end are written down
/// rather than left to the shorthand's defaults.
#[derive(Serialize)]
struct WrittenDependency {
    /// First for an opaque far end, and absent for every other, so one is written exactly as
    /// it was before this source held any.
    #[serde(skip_serializing_if = "Option::is_none")]
    designator: Option<Designator>,
    id: String,
    kind: &'static str,
    item: &'static str,
}

impl WrittenDependency {
    /// The far end of `edge`, as a front matter writes it.
    fn of(edge: &DependencyEdge) -> Self {
        Self {
            designator: edge.to.designator().cloned(),
            id: edge.to.id().to_owned(),
            kind: match edge.kind {
                DependencyKind::Blocks => "blocks",
                DependencyKind::Related => "related",
            },
            item: match edge.to.kind {
                ItemKind::Task => "task",
                ItemKind::Project => "project",
            },
        }
    }
}

/// This vocabulary's own spelling of a category, for a message a user has to act on.
fn category_name(category: StatusCategory) -> &'static str {
    match category {
        StatusCategory::Draft => "draft",
        StatusCategory::Backlog => "backlog",
        StatusCategory::Todo => "todo",
        StatusCategory::Queued => "queued",
        StatusCategory::InProgress => "in-progress",
        StatusCategory::InReview => "in-review",
        StatusCategory::Done => "done",
        StatusCategory::Cancelled => "cancelled",
        StatusCategory::Unknown => "unknown",
    }
}

/// The relative path, without its extension, a created document is filed under.
///
/// A native id is opaque and a path is not, so every character a path gives meaning to is
/// replaced rather than obeyed: `..` cannot be spelled, a separator cannot escape the
/// configured root, and a dot cannot make `a.b` and `a` name the same file once `.md` is
/// appended.
fn document_stem(id: &NativeId) -> Result<String, SourceError> {
    let parts: Vec<String> = id
        .as_str()
        .split(['/', '\\'])
        .map(|part| {
            part.chars()
                .map(|character| {
                    if character.is_ascii_alphanumeric() || matches!(character, '_' | '-') {
                        character
                    } else {
                        '-'
                    }
                })
                .collect::<String>()
        })
        .filter(|part| !part.trim_matches('-').is_empty())
        .collect();
    if parts.is_empty() {
        return Err(SourceError::Refused {
            message: format!(
                "{id} has no character a file name can be made of; next: copy it under an id \
                 carrying at least one letter, digit, underscore or dash"
            ),
        });
    }
    Ok(parts.join("/"))
}

impl LocalMdSource {
    /// Create or update one file, answering with the id it is filed under.
    ///
    /// The content is written exactly as it is, with or without `answers`, and the answers
    /// are stored after it, so a read answers exactly that content and those answers — none,
    /// for a plain write; the whole file is read back before anything is written and refused,
    /// naming the field, when it would not. Every write then goes through a staging file and
    /// a rename, so a reader sees the file that was there — or none — or the whole new one,
    /// and a failed write leaves the first and no staging file behind.
    fn write_entry(
        &self,
        target: Option<&NativeId>,
        answers: Option<&BTreeMap<String, serde_json::Value>>,
        outgoing: &Outgoing<'_>,
    ) -> Result<NativeId, SourceError> {
        let kind = outgoing.kind();
        let (id, path) = match target {
            Some(target) => (target.clone(), self.existing(kind, target)?),
            None => self.unused(kind, outgoing.fields().id)?,
        };
        // An update of a project still recording a rendering's provenance — a copy over it, or
        // a status a copy writes — keeps the answers block its file stores, byte for byte:
        // those answers are the file's, and when the provenance that travelled with the copy
        // is not theirs, a regenerate reads them as out of step rather than trusting them. A
        // project written with no provenance — a plain body replacing a rendering — keeps
        // none, because no entry it records says which answers are its.
        let kept = match (target, kind, answers) {
            (Some(_), Kind::Project, None)
                if outgoing
                    .fields()
                    .metadata
                    .contains_key(MetadataKey::TEMPLATE_KEY)
                    && path.is_file() =>
            {
                let existing = Self::read_text(&path)?;
                let held = Self::answers_in(kind, &path, &existing)?;
                let (_, body_at) = front_matter(&existing).ok_or_else(|| unfronted(&path))?;
                let body = &existing[body_at..];
                answered(body)
                    .map(|(region, _)| body[region.len()..].to_owned())
                    .zip(held)
            }
            _ => None,
        };
        let mut document = match &kept {
            Some((block, _)) => {
                let mut document = self.render(outgoing, None)?;
                let (_, body_at) = front_matter(&document).ok_or_else(|| unfronted(&path))?;
                document.truncate(body_at);
                document.push_str(&answered_body(
                    outgoing.fields().content.unwrap_or_default(),
                    block,
                    "",
                ));
                document
            }
            None => self.render(outgoing, answers)?,
        };
        let answers = answers.or(kept.as_ref().map(|(_, held)| held));
        // An update of a task keeps the comments section the file already has, byte for byte:
        // a copy writes the task, and nothing a copy does adds, changes or removes a comment.
        // Only a file can hold a section: anything else at that path is left for the write
        // below to report. A file that cannot be read is refused rather than overwritten,
        // because overwriting it would drop whatever comments it holds unread.
        if let (Some(_), Kind::Task) = (target, kind)
            && path.is_file()
        {
            let existing = fs::read_to_string(&path).map_err(|e| SourceError::Unavailable {
                message: format!(
                    "cannot read {} to keep its comments before writing it: {e}",
                    path.display()
                ),
            })?;
            if let Some((_, body_at)) = front_matter(&existing) {
                let body = &existing[body_at..];
                let (content, comments) = sectioned(body);
                if comments.is_some() {
                    document.push('\n');
                    document.push_str(&body[content.len()..]);
                }
            }
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| SourceError::Unavailable {
                message: format!("cannot create {}: {e}", parent.display()),
            })?;
        }
        let content = outgoing.fields().content.unwrap_or_default();
        self.reads_back(kind, &path, &document, content, answers)?;
        write_atomically(&path, &document)?;
        Ok(id)
    }

    /// Refuse `text`, the whole file about to be written at `path`, unless it reads back with
    /// exactly `content` as its content and exactly `answers` as its stored answers — none,
    /// when there are none.
    fn reads_back(
        &self,
        kind: Kind,
        path: &Path,
        text: &str,
        content: &str,
        answers: Option<&BTreeMap<String, serde_json::Value>>,
    ) -> Result<(), SourceError> {
        let read = match kind {
            // As stored, its `## Links` section included, which is what was written.
            Kind::Task => stored_task(self.parse_text(WorkKind::Task, path, text)?).content,
            Kind::Document => self.parse_document_text(path, text)?.content,
            Kind::Project => self.parse_text(WorkKind::Project, path, text)?.common.body,
        };
        if read.as_deref().unwrap_or_default() != content {
            return Err(SourceError::Refused {
                message: format!(
                    "{}: cannot represent the field `content`: it would read back as {:?} rather \
                     than as itself, because of how it ends — in what this source reads as its \
                     own comments section or stored answers; next: change how the content ends",
                    path.display(),
                    read.as_deref().unwrap_or_default()
                ),
            });
        }
        if Self::answers_in(kind, path, text)?.as_ref() != answers {
            return Err(SourceError::Refused {
                message: format!(
                    "{}: cannot represent these template answers: written as YAML they would not \
                     read back as the same values; next: give answers that read back as \
                     themselves, such as strings without control characters",
                    path.display()
                ),
            });
        }
        Ok(())
    }

    /// The answers stored in `text`, the contents of the file at `path`, when it stores any.
    fn answers_in(
        kind: Kind,
        path: &Path,
        text: &str,
    ) -> Result<Option<BTreeMap<String, serde_json::Value>>, SourceError> {
        let (_, body) = Self::split_text(path, text)?;
        let block = match kind {
            Kind::Task => answered(sectioned(body).0),
            Kind::Document | Kind::Project => answered(body),
        };
        let Some((_, yaml)) = block else {
            return Ok(None);
        };
        yaml::from_str::<Option<BTreeMap<String, serde_json::Value>>>(yaml)
            .map(|answers| Some(answers.unwrap_or_default()))
            .map_err(|e| SourceError::Malformed {
                message: format!(
                    "{}: the stored template answers are not a YAML mapping: {e}; next: correct \
                     the block between `{ANSWERS_OPEN}` and `{ANSWERS_CLOSE}`, or remove it",
                    path.display()
                ),
            })
    }

    /// The answers the record `id` names under `kind` stores, when it stores any.
    ///
    /// The record is read as a query reads it first, so a file that is not a readable record
    /// is refused for the reason that read gives.
    fn stored_answers(
        &self,
        kind: Kind,
        id: &NativeId,
    ) -> Result<Option<BTreeMap<String, serde_json::Value>>, SourceError> {
        let Some(path) = self.locate(kind, id)? else {
            return Ok(None);
        };
        let text = Self::read_text(&path)?;
        match kind {
            Kind::Document => drop(self.parse_document_text(&path, &text)?),
            Kind::Task => drop(self.parse_text(WorkKind::Task, &path, &text)?),
            Kind::Project => drop(self.parse_text(WorkKind::Project, &path, &text)?),
        }
        Self::answers_in(kind, &path, &text)
    }

    /// Replace the content, the [`MetadataKey::TEMPLATE_KEY`] entry and the stored answers of
    /// the record `id` names under `kind` — a task or a document — in one write, and nothing
    /// else; see [`set_task_rendering`](TaskSource::set_task_rendering).
    ///
    /// The provenance entry is edited by the rules a narrow metadata write follows
    /// ([`STAGING_SUFFIX`]); the body becomes the content, framed as a content write frames
    /// it, then the answers block, then — for a task — its comments section byte for byte.
    /// The edited file is read back before anything is written, and the write is refused, the
    /// file left as it was, unless it reads as the record did with exactly those three things
    /// changed. A rendering the file already holds writes nothing; a file this process cannot
    /// write is refused before anything is staged; and the file is replaced through a staging
    /// file and a rename.
    fn set_rendering<R: PartialEq>(
        &self,
        kind: Kind,
        id: &NativeId,
        rendering: &Rendering<'_>,
        read: impl Fn(&Path, &str) -> Result<R, SourceError>,
        expect: impl Fn(&mut R, &str, &serde_json::Value),
        title: impl Fn(&R) -> &str,
    ) -> Result<Option<()>, SourceError> {
        let Some(path) = self.locate(kind, id)? else {
            return Ok(None);
        };
        let text = Self::read_text(&path)?;
        let mut expected = read(&path, &text)?;
        let keyed =
            with_metadata_entry(&text, MetadataKey::TEMPLATE_KEY, Some(rendering.provenance))
                .map_err(|unnarrow| unnarrow.refusal_for(&path, MetadataKey::TEMPLATE_KEY))?;
        let keyed = match rendering.title_template {
            Some(title_template) => with_metadata_entry(
                &keyed,
                TitleTemplate::METADATA_KEY,
                Some(&serde_json::Value::from(title_template.as_str())),
            )
            .map_err(|unnarrow| unnarrow.refusal_for(&path, TitleTemplate::METADATA_KEY))?,
            None => keyed,
        };
        let (_, body_at) = front_matter(&keyed).ok_or_else(|| unfronted(&path))?;
        let body = &keyed[body_at..];
        let section = match kind {
            Kind::Task => &body[sectioned(body).0.len()..],
            Kind::Document | Kind::Project => "",
        };
        let mut edited = keyed[..body_at].to_owned();
        edited.push_str(&answered_body(
            rendering.content,
            &answers_block(rendering.answers)?,
            section,
        ));
        expect(&mut expected, rendering.content, rendering.provenance);
        let after = read(&path, &edited).map_err(|error| SourceError::Refused {
            message: format!(
                "{}: the rendering would leave a file this source cannot read: {error}; next: \
                 {TIDY_BLOCK}",
                path.display()
            ),
        })?;
        if after != expected {
            let reason = if title(&after) == title(&expected) {
                "the file would read back as more than its content, its provenance and its \
                 answers changed"
                    .to_owned()
            } else {
                format!(
                    "this {} has no `title:` in its front matter, so it is titled {:?} by its \
                     content, and this content would title it {:?}",
                    kind.noun(),
                    title(&expected),
                    title(&after)
                )
            };
            return Err(SourceError::Refused {
                message: format!(
                    "{}: cannot represent the field `content`: {reason}; next: give the {} a \
                     `title:` in its front matter, or change how the content ends",
                    path.display(),
                    kind.noun()
                ),
            });
        }
        self.reads_back(
            kind,
            &path,
            &edited,
            rendering.content,
            Some(rendering.answers),
        )?;
        if edited != text {
            write_atomically(&path, &edited)?;
        }
        Ok(Some(()))
    }

    /// [`write_task`](TaskSource::write_task), storing `answers` after the content when given.
    fn write_task_with(
        &self,
        write: &ItemWrite<Task>,
        answers: Option<&BTreeMap<String, serde_json::Value>>,
    ) -> Result<NativeId, SourceError> {
        let task = &write.item;
        let near = write.target.as_ref().unwrap_or(&task.id);
        for (field, list) in [
            ("delivers", &task.delivers),
            ("delivered_by", &task.delivered_by),
        ] {
            self.representable_list(field, near, list)?;
        }
        // A write replacing a task's file keeps what no copy carries: its parent, and its
        // `## Links` section re-rendered from the links it holds. A file that is there but
        // cannot be read or parsed refuses the write, rather than being read as holding neither
        // and losing both; anything else at that path is the write's own to report.
        let existing = match write.target.as_ref() {
            Some(target) => match self.locate(Kind::Task, target)? {
                Some(path) if path.is_file() => Some(self.parse(WorkKind::Task, &path)?),
                _ => None,
            },
            None => None,
        };
        let parent = existing.as_ref().and_then(|entry| entry.parent.clone());
        // A write naming no assignees keeps the ones the file it replaces holds; a source that
        // has not opted in writes none.
        let assignees = if self.assignees {
            task.assignees
                .clone()
                .or_else(|| existing.as_ref().and_then(|entry| entry.assignees.clone()))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let content = task.content.as_deref().map(|content| {
            onetaskgraph_plugin_api::relinked(
                content,
                existing
                    .as_ref()
                    .and_then(|entry| entry.common.body.as_deref()),
                &task.metadata,
            )
        });
        self.write_entry(
            write.target.as_ref(),
            answers,
            &Outgoing::Work {
                kind: WorkKind::Task,
                status: &task.status,
                priority: task.priority,
                depends_on: &write.depends_on,
                delivers: &task.delivers,
                delivered_by: &task.delivered_by,
                parent: parent.as_ref(),
                assignees: &assignees,
                fields: Fields {
                    id: &task.id,
                    title: &task.title,
                    content: content.as_deref(),
                    labels: &task.labels,
                    project: task.project.as_ref(),
                    metadata: &task.metadata,
                    repositories: &task.repositories,
                    classification: task.classification,
                },
            },
        )
    }

    /// [`write_project`](TaskSource::write_project), storing `answers` after the content when
    /// given.
    fn write_project_with(
        &self,
        write: &ItemWrite<Project>,
        answers: Option<&BTreeMap<String, serde_json::Value>>,
    ) -> Result<NativeId, SourceError> {
        let project = &write.item;
        self.write_entry(
            write.target.as_ref(),
            answers,
            &Outgoing::Work {
                kind: WorkKind::Project,
                status: &project.status,
                priority: Priority::None,
                depends_on: &write.depends_on,
                delivers: &[],
                delivered_by: &[],
                parent: None,
                assignees: &[],
                fields: Fields {
                    id: &project.id,
                    title: &project.title,
                    content: project.content.as_deref(),
                    labels: &project.labels,
                    project: None,
                    metadata: &project.metadata,
                    repositories: &project.repositories,
                    classification: project.classification,
                },
            },
        )
    }

    /// [`write_document`](TaskSource::write_document), storing `answers` after the content
    /// when given.
    fn write_document_with(
        &self,
        write: &ItemWrite<Document>,
        answers: Option<&BTreeMap<String, serde_json::Value>>,
    ) -> Result<NativeId, SourceError> {
        let document = &write.item;
        self.write_entry(
            write.target.as_ref(),
            answers,
            &Outgoing::Document {
                fields: Fields {
                    id: &document.id,
                    title: &document.title,
                    content: document.content.as_deref(),
                    labels: &document.labels,
                    project: document.project.as_ref(),
                    metadata: &document.metadata,
                    repositories: &document.repositories,
                    classification: document.classification,
                },
            },
        )
    }

    /// Remove one item, so a copy that could not finish leaves this folder as it was.
    ///
    /// An id naming no file is not an error: it is already gone, which is the state this
    /// asks for. `existing` refuses that case because an *update* of a missing item is a
    /// caller mistake, and this is not one.
    ///
    /// The record's assets go after its file, so an asset that will not go leaves the record
    /// removed and the failure naming the asset; asked again, the delete finds no record and
    /// removes what that one left.
    fn delete_entry(&self, kind: Kind, id: &NativeId) -> Result<(), SourceError> {
        let path = match self.existing(kind, id) {
            Ok(path) => path,
            Err(SourceError::Refused { .. }) => return self.delete_leftover_assets(kind, id),
            Err(other) => return Err(other),
        };
        // An asset leading out of the folder is refused before the record goes.
        assets::checked(&self.root, &path)?;
        fs::remove_file(&path).map_err(|e| SourceError::Unavailable {
            message: format!("cannot remove {}: {e}", path.display()),
        })?;
        assets::remove(&self.root, &path)
    }

    /// Remove the assets a record `id` names left behind when its file is already gone.
    ///
    /// Reached only through the folder the record's file was in, resolved and confined to this
    /// source's own, so an id can name no directory outside it.
    fn delete_leftover_assets(&self, kind: Kind, id: &NativeId) -> Result<(), SourceError> {
        let base = self.directory(kind)?;
        let candidate = base.join(&id.0).with_extension("md");
        let (Some(parent), Some(file)) = (candidate.parent(), candidate.file_name()) else {
            return Ok(());
        };
        let Ok(parent) = fs::canonicalize(parent) else {
            return Ok(());
        };
        if !parent.starts_with(&base) {
            return Ok(());
        }
        assets::remove(&self.root, &parent.join(file))
    }

    /// The file and the assets of the item `target` names, as they are before a write over it:
    /// `None` for a create, or a target this folder does not hold.
    fn snapshot(&self, kind: Kind, target: Option<&NativeId>) -> Result<Option<Held>, SourceError> {
        let Some(path) = target
            .map(|target| self.locate(kind, target))
            .transpose()?
            .flatten()
        else {
            return Ok(None);
        };
        Ok(Some(Held {
            text: Self::read_text(&path)?,
            assets: assets::files(&self.root, &path)?,
        }))
    }

    /// Make the item `id` hold exactly `files` as its assets, its file just written; and when
    /// that fails, take the write back — the file and the assets as `before` held them, or
    /// neither for a create — so the write lands whole or not at all.
    fn install(
        &self,
        kind: Kind,
        id: &NativeId,
        files: &[(AssetName, Vec<u8>)],
        before: Option<Held>,
    ) -> Result<(), SourceError> {
        let path = self.existing(kind, id)?;
        let Err(failed) = assets::replace(&self.root, &path, files) else {
            return Ok(());
        };
        // Best effort, and the failure that started it is what is reported: a putting back that
        // itself fails would only hide why the write did not land.
        // llmlint: ignore[changed_behavior_has_e2e] A putting back that itself fails needs a
        // second filesystem failure staged between the first and this — the same folder refusing
        // one write and then another — which no journey can arrange without a double of the
        // filesystem, which the repository's test rules forbid. Its result is deliberately
        // discarded for the reason above; the restoration that succeeds is proven.
        match before {
            Some(held) => {
                let _ = write_atomically(&path, &held.text);
                let _ = assets::replace(&self.root, &path, &held.assets);
            }
            None => {
                let _ = fs::remove_file(&path);
                let _ = assets::remove(&self.root, &path);
            }
        }
        Err(failed)
    }

    /// The assets the item `id` names holds, or none when there is no such item.
    fn held_assets(&self, kind: Kind, id: &NativeId) -> Result<Vec<Asset>, SourceError> {
        match self.locate(kind, id)? {
            Some(path) => assets::listed(&self.root, &path),
            None => Ok(Vec::new()),
        }
    }

    /// The bytes of the asset `name` the item `id` names holds, when it holds it.
    fn asset_bytes(
        &self,
        kind: Kind,
        id: &NativeId,
        name: &AssetName,
    ) -> Result<Option<Vec<u8>>, SourceError> {
        match self.locate(kind, id)? {
            Some(path) => assets::bytes(&self.root, &path, name),
            None => Ok(None),
        }
    }

    /// Every asset `write` carries with its bytes, checked against what the item `target`
    /// names already holds before anything is written.
    fn asset_files(
        &self,
        kind: Kind,
        target: Option<&NativeId>,
        write: &AssetWrite,
    ) -> Result<Vec<(AssetName, Vec<u8>)>, SourceError> {
        let existing = match target {
            Some(target) => self.locate(kind, target)?,
            None => None,
        };
        assets::resolved(&self.root, existing.as_deref(), write)
    }

    /// The path of the item `id` names in that folder, refusing when there is no such file.
    fn existing(&self, kind: Kind, id: &NativeId) -> Result<PathBuf, SourceError> {
        let base = self.directory(kind)?;
        let candidate = base.join(&id.0).with_extension("md");
        if !candidate.exists() {
            return Err(SourceError::Refused {
                message: format!(
                    "{id} names no {} here; next: copy with --recreate to create one \
                     instead of updating",
                    kind.noun()
                ),
            });
        }
        self.confined(&base, &candidate)?
            .ok_or_else(|| SourceError::Refused {
                message: format!(
                    "{id} names no {} here; next: copy with --recreate to create one \
                 instead of updating",
                    kind.noun()
                ),
            })
    }

    /// A path nothing in that folder occupies, and the id it will be read back under.
    fn unused(&self, kind: Kind, id: &NativeId) -> Result<(NativeId, PathBuf), SourceError> {
        let base = self.directory(kind)?;
        let stem = document_stem(id)?;
        for attempt in 1..=1_000_u32 {
            let candidate = if attempt == 1 {
                stem.clone()
            } else {
                format!("{stem}-{attempt}")
            };
            let path = base.join(format!("{candidate}.md"));
            if !path.exists() {
                return Ok((NativeId(candidate), path));
            }
        }
        Err(SourceError::Refused {
            message: format!(
                "every name from {stem} to {stem}-1000 is taken under {}; next: tidy that \
                 folder, or copy into a source whose ids this one does not already hold",
                base.display()
            ),
        })
    }

    /// Rewrite the one `status:` entry of the task's or project's front matter, and nothing
    /// else — the shared body of the two status writes.
    fn set_status(
        &self,
        work: WorkKind,
        id: &NativeId,
        category: StatusCategory,
    ) -> Result<Option<Status>, SourceError> {
        let Some(path) = self.locate(work.kind(), id)? else {
            return Ok(None);
        };
        let entry = self.parse(work, &path)?;
        if entry.status.category == category {
            return Ok(Some(entry.status));
        }
        let word = self.word_for(category);
        let status = Status {
            category,
            name: word,
        };
        self.representable_status(&status, &StatusHolder::own(id))?;
        // A string always renders as a YAML scalar.
        let rendered = yaml::to_string(&status.name).expect("a status word renders");
        self.rewrite_front_entry(&path, "status", Some(rendered.trim_end()))?;
        Ok(Some(status))
    }

    /// Refuse a status this folder would read back as another category, in the one wording a
    /// copy and a status write share.
    fn representable_status(
        &self,
        status: &Status,
        item: &StatusHolder<'_>,
    ) -> Result<(), SourceError> {
        let held = self.statuses.get(&status.name.to_lowercase()).copied();
        let mapped = held.unwrap_or(StatusCategory::Unknown);
        if mapped == status.category {
            return Ok(());
        }
        // A name the mapping already reads as another category is one every other item at
        // that name is read by: remapping it would misread all of them, so the remedy is the
        // item's own status, at the source whose name and category disagree.
        if held.is_some() {
            let source = item
                .origin
                .and_then(|origin| origin.split_once(':'))
                .map(|(source, _)| source.to_owned())
                .or_else(|| self.name.as_ref().map(ToString::to_string))
                .unwrap_or_else(|| "<source>".to_owned());
            return Err(SourceError::Refused {
                message: format!(
                    "cannot represent the field `status` of {}: its status name {:?} disagrees \
                     with its category {} at the source, and this source reads {:?} as {}; \
                     next: bring the item's status in line at the source — for a board, \
                     `onetaskgraph task status reconcile --source {source}` — then write it \
                     again",
                    item.described(),
                    status.name,
                    category_name(status.category),
                    status.name,
                    category_name(mapped),
                ),
            });
        }
        Err(SourceError::Refused {
            message: format!(
                "cannot represent the field `status`: this source reads {:?} as {}, not {}; \
                 next: map {:?} to {} under this source's status_mapping",
                status.name,
                category_name(mapped),
                category_name(status.category),
                status.name,
                category_name(status.category),
            ),
        })
    }

    /// Refuse a task list naming its own task or one task twice, naming the field.
    fn representable_list(
        &self,
        field: &str,
        near: &NativeId,
        list: &[TaskRef],
    ) -> Result<(), SourceError> {
        TaskRef::listed(field, near, self.name.as_ref(), list.to_vec())
            .map(|_| ())
            .map_err(|message| SourceError::Refused {
                message: format!("cannot represent the field `{field}`: {message}"),
            })
    }

    /// The word this folder writes a status in `category` as.
    ///
    /// The category's own spelling when the mapping reads that word as it — `queued`, or
    /// `in progress` for `in-progress` — else the first word the mapping sends there, else the
    /// category's own spelling, which [`Self::representable_status`] then refuses by name.
    ///
    /// The spoken spelling is preferred over the hyphenated one where the mapping holds
    /// both, which the default mapping now does: `in-progress` is there so a task that
    /// persists the canonical word reads back as that category, and what a person reads in
    /// a file this source writes stays `in progress`. Stating the preference is what keeps
    /// that from resting on the order a `BTreeMap` happens to hold two words in.
    ///
    /// The spoken preference is `in-progress`'s alone, because it is what this folder wrote
    /// before the canonical word was read: `in-review` arrived with both words read, so it is
    /// written as the category's own spelling, the word every other tool prints.
    fn word_for(&self, category: StatusCategory) -> String {
        let spelled = category_name(category);
        let spoken = if category == StatusCategory::InProgress {
            spelled.replace('-', " ")
        } else {
            spelled.to_owned()
        };
        let words: Vec<&String> = self
            .statuses
            .iter()
            .filter(|(_, held)| **held == category)
            .map(|(word, _)| word)
            .collect();
        words
            .iter()
            .find(|word| word.as_str() == spoken)
            .or_else(|| words.iter().find(|word| word.as_str() == spelled))
            .or_else(|| words.first())
            .map_or_else(|| spelled.to_owned(), |word| (*word).clone())
    }

    /// Replace one top-level entry of a task file's front matter, leaving every other byte
    /// of the file as it was, and refuse a result this source could not read back.
    ///
    /// The file is replaced the way a metadata write replaces one — a staging file and a
    /// rename, by the rules [`STAGING_SUFFIX`] states — so a reader sees the task as it was
    /// or as it is now, and never part of either.
    fn rewrite_front_entry(
        &self,
        path: &Path,
        key: &str,
        value: Option<&str>,
    ) -> Result<(), SourceError> {
        let text = fs::read_to_string(path).map_err(|e| SourceError::Malformed {
            message: format!("{}: {e}", path.display()),
        })?;
        let rewritten = with_front_entry(&text, key, value).ok_or_else(|| unfronted(path))?;
        let Some(yaml) = front_yaml(&rewritten) else {
            return Err(unfronted(path));
        };
        yaml::from_str::<FrontMatter>(yaml).map_err(|e| SourceError::Malformed {
            message: format!(
                "{}: rewriting `{key}` would leave front matter this source cannot read: {e}; \
                 next: tidy that entry of the file by hand",
                path.display()
            ),
        })?;
        replace_atomically(path, &rewritten)
    }

    /// `text`, the task file at `path` read as `before`, with every field in which `wanted`
    /// differs edited narrowly, and the forward edges replaced by `edges` when given.
    fn updated_text(
        &self,
        path: &Path,
        text: &str,
        before: &Task,
        wanted: &Task,
        edges: Option<&[DependencyEdge]>,
    ) -> Result<String, SourceError> {
        // The content first, on the file as it was read: it verifies itself against a read of
        // that file, and every edit after it is to the front matter alone.
        let mut edited = match &wanted.content {
            Some(content) if wanted.content != before.content => {
                self.content_edited(path, text, content)?
            }
            _ => text.to_owned(),
        };
        let unfront = || unfronted(path);
        // A string always renders as a YAML scalar, and a list of strings as JSON, which is a
        // YAML flow sequence.
        let scalar = |value: &str| {
            yaml::to_string(&value)
                .expect("a string renders")
                .trim_end()
                .to_owned()
        };
        let mut front = |key: &str, value: Option<&str>| -> Result<(), SourceError> {
            edited = with_front_entry(&edited, key, value).ok_or_else(unfront)?;
            Ok(())
        };
        if wanted.title != before.title {
            front("title", Some(&scalar(&wanted.title)))?;
        }
        if wanted.status != before.status {
            front("status", Some(&scalar(&wanted.status.name)))?;
        }
        if wanted.priority != before.priority {
            front(
                "priority",
                (wanted.priority != Priority::None).then(|| wanted.priority.as_str()),
            )?;
        }
        if wanted.delivers != before.delivers {
            let list = (!wanted.delivers.is_empty()).then(|| {
                serde_json::to_string(&wanted.delivers).expect("a list of task ids renders")
            });
            front("delivers", list.as_deref())?;
        }
        if self.assignees && wanted.assignees.is_some() && wanted.assignees != before.assignees {
            let list = wanted
                .assignees
                .as_ref()
                .filter(|people| !people.is_empty())
                .map(|people| serde_json::to_string(people).expect("a list of people renders"));
            front("assignees", list.as_deref())?;
        }
        if wanted.repositories != before.repositories {
            let list = (!wanted.repositories.is_empty()).then(|| {
                serde_json::to_string(&wanted.repositories).expect("a list of origins renders")
            });
            front("repositories", list.as_deref())?;
        }
        if let Some(edges) = edges {
            let written: Vec<WrittenDependency> = edges.iter().map(WrittenDependency::of).collect();
            let list = (!written.is_empty())
                .then(|| serde_json::to_string(&written).expect("a list of endpoints renders"));
            front("depends_on", list.as_deref())?;
        }
        let keys: BTreeSet<&String> = before
            .metadata
            .keys()
            .chain(wanted.metadata.keys())
            .collect();
        for key in keys {
            let value = wanted.metadata.get(key);
            if before.metadata.get(key) != value {
                edited = with_metadata_entry(&edited, key, value).map_err(|unnarrow| {
                    unnarrow.refusal_to(if value.is_some() { "set" } else { "remove" }, path, key)
                })?;
            }
        }
        Ok(edited)
    }

    /// Replace the content of the task file at `path` with `content`, by the rules
    /// [`set_task_content`](TaskSource::set_task_content) states.
    fn replace_content(&self, path: &Path, content: &str) -> Result<(), SourceError> {
        let text = Self::read_text(path)?;
        // The task's `## Links` section, re-rendered from the links it holds, stays with it.
        let stored = stored_task(self.parse_text(WorkKind::Task, path, &text)?);
        let content =
            onetaskgraph_plugin_api::relinked(content, stored.content.as_deref(), &stored.metadata);
        let edited = self.content_edited(path, &text, &content)?;
        if edited == text {
            return Ok(());
        }
        replace_atomically(path, &edited)
    }

    /// `text`, the task file at `path`, with its content replaced by `content` by the rules
    /// [`set_task_content`](TaskSource::set_task_content) states — `text` itself when the
    /// content is already that — or the refusal of content that would not read back as itself.
    fn content_edited(
        &self,
        path: &Path,
        text: &str,
        content: &str,
    ) -> Result<String, SourceError> {
        let before = task(self.parse_text(WorkKind::Task, path, text)?);
        let (_, body_at) = front_matter(text).ok_or_else(|| unfronted(path))?;
        let body = &text[body_at..];
        let above = sectioned(body).0;
        // The stored answers block and the comments section, each byte for byte: neither is
        // the content, so neither moves when it does.
        let kept_at = answered(above).map_or(above.len(), |(region, _)| region.len());
        let block = above.len() - kept_at;
        let kept = &body[kept_at..];
        let mut edited = String::with_capacity(body_at + content.len() + kept.len() + 3);
        edited.push_str(&text[..body_at]);
        edited.push_str(&framed(content, !kept.is_empty()));
        let written_to = edited.len() + block;
        edited.push_str(kept);
        if edited == text {
            return Ok(edited);
        }
        let refused = |reason: String, next: &str| SourceError::Refused {
            message: format!(
                "{}: cannot represent the field `content`: {reason}; next: {next}",
                path.display()
            ),
        };
        if sectioned(&edited[body_at..]).0.len() != written_to - body_at {
            return Err(refused(
                format!(
                    "it ends in a `{COMMENTS_HEADING}` section of comment blocks, which this \
                     source reads as the task's comments rather than its content"
                ),
                "change that heading in the content",
            ));
        }
        let after = task(self.parse_text(WorkKind::Task, path, &edited)?);
        if Self::answers_in(Kind::Task, path, &edited)? != Self::answers_in(Kind::Task, path, text)?
        {
            return Err(refused(
                "it ends in what this source reads as its own stored answers block".to_owned(),
                "change how the content ends",
            ));
        }
        // What a read will report is exactly what was asked for, or nothing is written — the
        // `## Links` section a link write composed read as a read answers it.
        let expected =
            onetaskgraph_plugin_api::read_content(Some(content.to_owned()), &after.metadata);
        if after.content.as_deref().unwrap_or_default() != expected.as_deref().unwrap_or_default() {
            return Err(refused(
                format!(
                    "it would read back as {:?} rather than as itself",
                    after.content.as_deref().unwrap_or_default()
                ),
                "end the content with something other than a lone carriage return",
            ));
        }
        if after.title != before.title {
            return Err(refused(
                format!(
                    "this task has no `title:` in its front matter, so it is titled {:?} by its \
                     content, and this content would title it {:?}",
                    before.title, after.title
                ),
                "give the task a `title:` in its front matter, or keep its heading",
            ));
        }
        // Nothing else a read reports can have moved: the front matter and the section are
        // the very bytes they were, and the title is the one member a read derives from the
        // content.
        Ok(edited)
    }

    /// One file's whole text, or a refusal naming the field this source cannot hold.
    ///
    /// The content is framed exactly, and with `answers` the answers block follows it.
    fn render(
        &self,
        outgoing: &Outgoing<'_>,
        answers: Option<&BTreeMap<String, serde_json::Value>>,
    ) -> Result<String, SourceError> {
        let is_task = matches!(
            outgoing,
            Outgoing::Work {
                kind: WorkKind::Task,
                ..
            }
        );
        let (status, priority, depends_on, delivers, delivered_by, parent, assignees) =
            match outgoing {
                Outgoing::Work {
                    status,
                    priority,
                    depends_on,
                    delivers,
                    delivered_by,
                    parent,
                    assignees,
                    ..
                } => (
                    Some(*status),
                    *priority,
                    *depends_on,
                    *delivers,
                    *delivered_by,
                    *parent,
                    *assignees,
                ),
                Outgoing::Document { .. } => (
                    None,
                    Priority::None,
                    [].as_slice(),
                    [].as_slice(),
                    [].as_slice(),
                    None,
                    [].as_slice(),
                ),
            };
        // A status named by its category's own word, which this folder's mapping does not read
        // as that category, is the category and nothing more: it is written in this folder's own
        // word for it, exactly as `update_task` and `set_task_status` write one. Any other name
        // is written as it is, or refused when the mapping would read it as something else.
        let status: Option<Status> = status.map(|status| {
            let fields = outgoing.fields();
            let holder = StatusHolder {
                id: fields.id,
                title: Some(fields.title),
                origin: fields
                    .metadata
                    .get(TaskQuery::ORIGIN_KEY)
                    .and_then(serde_json::Value::as_str),
            };
            if status.name == category_name(status.category)
                && self.representable_status(status, &holder).is_err()
            {
                Status {
                    category: status.category,
                    name: self.word_for(status.category),
                }
            } else {
                status.clone()
            }
        });
        if let Some(status) = &status {
            let fields = outgoing.fields();
            self.representable_status(
                status,
                &StatusHolder {
                    id: fields.id,
                    title: Some(fields.title),
                    origin: fields
                        .metadata
                        .get(TaskQuery::ORIGIN_KEY)
                        .and_then(serde_json::Value::as_str),
                },
            )?;
        }
        let status = status.as_ref();
        let outgoing = outgoing.fields();
        let front = WrittenFrontMatter {
            title: outgoing.title.to_owned(),
            status: status.map(|status| status.name.clone()),
            priority: (priority != Priority::None).then(|| priority.as_str()),
            assignees: assignees.to_vec(),
            labels: outgoing
                .labels
                .iter()
                .map(|label| WrittenLabel {
                    id: label.id.0.clone(),
                    name: label.name.clone(),
                    color: label.color.clone(),
                })
                .collect(),
            project: outgoing.project.map(|id| id.0.clone()),
            parent: parent.map(|id| id.0.clone()),
            depends_on: depends_on.iter().map(WrittenDependency::of).collect(),
            metadata: outgoing.metadata.clone(),
            repositories: outgoing
                .repositories
                .iter()
                .map(|repository| repository.as_str().to_owned())
                .collect(),
            classification: outgoing.classification,
            delivers: delivers.iter().map(ToString::to_string).collect(),
            delivered_by: delivered_by.iter().map(ToString::to_string).collect(),
        };
        let yaml = yaml::to_string(&front).map_err(|e| SourceError::Malformed {
            message: format!("cannot render front matter for {}: {e}", outgoing.id),
        })?;
        // The one line break that ends the rendering, whose place the closing `---` line's own
        // takes, and nothing more: the blank lines before it are the last value's when that is
        // a block scalar keeping its trailing line breaks (`|+`), which a trim would drop.
        let yaml = yaml.strip_suffix('\n').unwrap_or(&yaml);
        if let Some(answers) = answers {
            let content = outgoing.content.unwrap_or_default();
            return Ok(format!(
                "---\n{yaml}\n---\n{}",
                answered_body(content, &answers_block(answers)?, "")
            ));
        }
        // Framed exactly rather than trimmed, so a read answers the very bytes written: a
        // rendered item's `body_digest` is the hash of its content, and a copy that moved a
        // byte of it would report a hand edit nobody made.
        let body = framed(outgoing.content.unwrap_or_default(), false);
        // Content that would itself read back as a comments section is refused: writing it
        // would turn part of a task's content into comments nobody wrote, which is the one
        // thing a copy may never do to a comment.
        if is_task && sectioned(&body).1.is_some() {
            return Err(SourceError::Refused {
                message: format!(
                    "cannot represent the field `content` of {}: it ends in a `{COMMENTS_HEADING}` \
                     section of comment blocks, which this source reads as the task's comments \
                     rather than its content; next: change that heading in the content being \
                     copied",
                    outgoing.id
                ),
            });
        }
        Ok(format!("---\n{yaml}\n---\n{body}"))
    }
}

/// The suffix of the staging file a narrow metadata write replaces a record through.
///
/// # A narrow metadata write, rule by rule
///
/// [`set_task_metadata`](TaskSource::set_task_metadata), and its project and document
/// siblings, edit **exactly one entry** of the record's front-matter `metadata:` block and
/// leave every other byte of the file as it was, line endings included:
///
/// - The entry is written on one line as `"<key>": <compact JSON>` at the block's own entry
///   indent. An entry already there for the key — whatever shape it was written in: a flow
///   value, a plain `key: value`, a nested block mapping, a block scalar with blank lines in
///   it, an indentless sequence — is replaced whole; a missing one is added after the block's
///   last entry; a file with no `metadata:` block gains one, entries indented two spaces, as
///   the last entry of its front matter. A key matches when its decoded spelling, quoted or
///   plain, is the key's own.
/// - A key already holding the value is no write at all: the file is not opened for writing
///   and no staging file is made.
/// - The edited text is read back before anything is written, through the reader a query of
///   that kind uses, and must be the record as it was with that one key set. When it is not,
///   or when the block cannot be edited narrowly — a one-line `metadata: {…}`, a tab, an entry
///   this source cannot find the key of, a key written twice — the write is refused naming
///   the file, and the file is left as it was. Nothing is ever reformatted.
/// - The new bytes go to a staging file beside the record, named
///   `.<file name>.<process id>-<counter>` followed by this suffix, which is then renamed over
///   the record, so a reader sees the old file or the new one and never part of either. A
///   file ending in this suffix is never listed as a task, a project or a document, and a
///   staging file whose write or rename fails is removed.
pub const STAGING_SUFFIX: &str = ".onetaskgraph-staging";

/// How many staging files this process has named, so two writes in it never share one.
static STAGED: AtomicU64 = AtomicU64::new(0);
static REPLACEMENTS: RwLock<()> = RwLock::new(());

// This lock carries no data that a panic could leave inconsistent: its only purpose is to
// keep readers outside the Windows interval in which an atomic replacement changes handles.
// Keep synchronizing after a panic instead of turning every later read and write into an error.
fn replacement_reader() -> RwLockReadGuard<'static, ()> {
    REPLACEMENTS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn replacement_writer() -> RwLockWriteGuard<'static, ()> {
    REPLACEMENTS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Why a narrow metadata write could not be made, and what to do about it.
struct Unnarrow {
    reason: String,
    next: &'static str,
}

impl Unnarrow {
    /// The refusal naming `path` and `key`.
    fn refusal(self, path: &Path, key: &MetadataKey) -> SourceError {
        self.refusal_for(path, key.as_str())
    }

    /// The refusal naming `path` and `key`, a key this product reserves included.
    fn refusal_for(self, path: &Path, key: &str) -> SourceError {
        self.refusal_to("set", path, key)
    }

    /// The refusal of `verb` — setting or removing — the key `key` at `path`.
    fn refusal_to(self, verb: &str, path: &Path, key: &str) -> SourceError {
        SourceError::Refused {
            message: format!(
                "{}: cannot {verb} the metadata key `{key}` without changing anything else: {}; \
                 next: {}",
                path.display(),
                self.reason,
                self.next
            ),
        }
    }
}

/// The next action for a `metadata:` block this source cannot find its way around.
const TIDY_BLOCK: &str = "write the file's `metadata:` as a block mapping indented with spaces, \
                          one `key: value` entry to a line, and set the key again";

impl LocalMdSource {
    /// The metadata a `record`'s file at `path` would read as, were it `text`.
    fn metadata_in(
        &self,
        record: onetaskgraph_plugin_api::MetadataRecord,
        path: &Path,
        text: &str,
    ) -> Result<BTreeMap<String, serde_json::Value>, SourceError> {
        Ok(match record {
            onetaskgraph_plugin_api::MetadataRecord::Task => {
                task(self.parse_text(WorkKind::Task, path, text)?).metadata
            }
            onetaskgraph_plugin_api::MetadataRecord::Project => {
                project(self.parse_text(WorkKind::Project, path, text)?).metadata
            }
            onetaskgraph_plugin_api::MetadataRecord::Document => {
                self.parse_document_text(path, text)?.metadata
            }
        })
    }

    /// The metadata of the `record` `id` as its file now reads, or `None` when there is none.
    async fn record_metadata(
        &self,
        record: onetaskgraph_plugin_api::MetadataRecord,
        id: &NativeId,
    ) -> Result<Option<BTreeMap<String, serde_json::Value>>, SourceError> {
        Ok(match record {
            onetaskgraph_plugin_api::MetadataRecord::Task => {
                self.get_task(id).await?.map(|task| task.metadata)
            }
            onetaskgraph_plugin_api::MetadataRecord::Project => {
                self.get_project(id).await?.map(|project| project.metadata)
            }
            onetaskgraph_plugin_api::MetadataRecord::Document => self
                .get_document(id)
                .await?
                .map(|document| document.metadata),
        })
    }

    /// Set `key` to `value` in the metadata of the record `id` names under `kind`, by the rules
    /// [`STAGING_SUFFIX`] states.
    ///
    /// `read` is the reader a query uses for that kind — which is what makes the verification
    /// a read of the right front matter — and `metadata` reaches the map a record holds.
    fn set_metadata<R: PartialEq>(
        &self,
        kind: Kind,
        id: &NativeId,
        key: &MetadataKey,
        value: &serde_json::Value,
        read: impl Fn(&Path, &str) -> Result<R, SourceError>,
        metadata: impl Fn(&mut R) -> &mut BTreeMap<String, serde_json::Value>,
    ) -> Result<Option<R>, SourceError> {
        let Some(path) = self.locate(kind, id)? else {
            return Ok(None);
        };
        let text = Self::read_text(&path)?;
        let mut record = read(&path, &text)?;
        if metadata(&mut record).get(key.as_str()) == Some(value) {
            return Ok(Some(record));
        }
        let written = compact(value);
        let alone =
            yaml::from_str::<BTreeMap<String, serde_json::Value>>(&format!("value: {written}"));
        if alone
            .ok()
            .and_then(|mut read| read.remove("value"))
            .as_ref()
            != Some(value)
        {
            return Err(Unnarrow {
                reason: format!(
                    "the value {written}, written as JSON, does not read back through this \
                     source's YAML as the same value"
                ),
                next: "set a value that reads back as itself, such as one without a control or \
                       line-separator character in a string",
            }
            .refusal(&path, key));
        }
        let edited = with_metadata_entry(&text, key.as_str(), Some(value))
            .map_err(|unnarrow| unnarrow.refusal(&path, key))?;
        metadata(&mut record).insert(key.as_str().to_owned(), value.clone());
        let reread = read(&path, &edited).map_err(|error| {
            Unnarrow {
                reason: format!("the edited front matter would not read back: {error}"),
                next: TIDY_BLOCK,
            }
            .refusal(&path, key)
        })?;
        if reread != record {
            return Err(Unnarrow {
                reason: "the edited file would read back as more than that one key changed"
                    .to_owned(),
                next: TIDY_BLOCK,
            }
            .refusal(&path, key));
        }
        replace_atomically(&path, &edited)?;
        read(&path, &Self::read_text(&path)?).map(Some)
    }
}

/// `value` as compact JSON.
fn compact(value: &serde_json::Value) -> String {
    // A `serde_json::Value` always serializes: its map keys are strings.
    serde_json::to_string(value).expect("a JSON value renders")
}

/// One item's file and its assets, as they were before a write that may have to be taken back.
struct Held {
    text: String,
    assets: Vec<(AssetName, Vec<u8>)>,
}

/// Ask a caller's request gate, if the call in progress has one, before a record is written:
/// a folder of Markdown is metered by nothing, so it names its writes `local` and is told no
/// reading after one. `creating` is whether the write creates content — a comment.
///
/// The admission ends once that record's write is over — answered, failed or dropped. An
/// operation that writes several files of one record (a rendering with its assets) asks once
/// and writes through ungated helpers, so it never asks again while holding an admission.
async fn record_gate(
    creating: bool,
) -> Result<onetaskgraph_plugin_api::AdmittedRequest, SourceError> {
    <dyn onetaskgraph_plugin_api::RequestGate>::before(&onetaskgraph_plugin_api::GatedRequest {
        resource: "local".to_owned(),
        content_creating: creating,
        cost_hint: None,
    })
    .await
}

/// Write `text` at `path` — replacing the file there, or creating one where there is none —
/// through a staging file and a rename, by the rules [`STAGING_SUFFIX`] states.
///
/// A file already there that this process cannot write is refused before anything is
/// staged: a rename would replace it regardless of its own permissions, and a file a person
/// made read-only is one they meant not to have rewritten.
fn write_atomically(path: &Path, text: &str) -> Result<(), SourceError> {
    let unavailable = |e: std::io::Error| SourceError::Unavailable {
        message: format!("cannot write {}: {e}", path.display()),
    };
    if path.exists() {
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .map_err(unavailable)?;
        return replace_atomically(path, text);
    }
    staged(path, text, None)
}

/// Replace the file at `path` with `text` through a staging file beside it and a rename.
fn replace_atomically(path: &Path, text: &str) -> Result<(), SourceError> {
    let unavailable = |e: std::io::Error| SourceError::Unavailable {
        message: format!("cannot write {}: {e}", path.display()),
    };
    let permissions = fs::metadata(path).map_err(unavailable)?.permissions();
    staged(path, text, Some(permissions))
}

/// Write `text` to a staging file beside `path` — with `permissions`, when given — and rename
/// it over `path`; a staging file whose write or rename fails is removed.
fn staged(
    path: &Path,
    text: &str,
    permissions: Option<fs::Permissions>,
) -> Result<(), SourceError> {
    let unavailable = |e: std::io::Error| SourceError::Unavailable {
        message: format!("cannot write {}: {e}", path.display()),
    };
    let _replacement = replacement_writer();
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let directory = path.parent().unwrap_or(Path::new("."));
    let staging = directory.join(format!(
        ".{name}.{}-{}{STAGING_SUFFIX}",
        std::process::id(),
        STAGED.fetch_add(1, Ordering::Relaxed)
    ));
    let written = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staging)?;
        file.write_all(text.as_bytes())?;
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&staging, path)
    })();
    written.map_err(|e| {
        // The staging file may never have been created; either way none is left behind.
        let _ = fs::remove_file(&staging);
        unavailable(e)
    })
}

/// One line of a front matter: where it starts and ends in the file, the end including its
/// line ending when it has one.
#[derive(Clone, Copy)]
struct Line {
    from: usize,
    to: usize,
}

/// `text` with the entry for `key` in its front matter's `metadata:` block set to `value`,
/// by the rules [`STAGING_SUFFIX`] states, or why that cannot be done narrowly.
///
/// A `value` of `None` removes the entry instead — every line of it, and the whole block with
/// it when it was the block's only entry — and a key the block does not hold is no edit.
fn with_metadata_entry(
    text: &str,
    key: &str,
    value: Option<&serde_json::Value>,
) -> Result<String, Unnarrow> {
    let (open, newline) = if text.starts_with("---\r\n") {
        ("---\r\n", "\r\n")
    } else {
        ("---\n", "\n")
    };
    // The one caller has already read a record out of this very text, which needs front matter.
    let (yaml, _) = front_matter(text).expect("a record was read from this text");
    let start = open.len();
    let end = start + yaml.len();
    let mut lines = Vec::new();
    let mut at = start;
    while at < end {
        let next = text[at..end].find('\n').map_or(end, |found| at + found + 1);
        lines.push(Line { from: at, to: next });
        at = next;
    }
    // Front matter whose last line is blank ends in the ending of the line before it, and that
    // blank line — whose own ending is the closing delimiter's — is one of its lines too: a
    // block scalar that keeps its trailing line breaks can end there.
    if yaml.ends_with('\n') {
        lines.push(Line { from: end, to: end });
    }
    let content = |line: Line| text[line.from..line.to].trim_end_matches(['\r', '\n']);
    // Whether `line` ends in a line ending of its own; the front matter's last line does not,
    // because its ending is the closing delimiter's.
    let ended = |line: Line| text[line.from..line.to].ends_with('\n');
    let written_key = serde_json::to_string(key).expect("a string renders");
    let entry = |indent: usize| {
        let value = value.expect("only a set writes an entry");
        format!("{}{written_key}: {}", " ".repeat(indent), compact(value))
    };
    // The text with the lines from `first` through `last` gone. A last line with no ending of
    // its own is the front matter's last, whose ending is the closing delimiter's, so the
    // ending before it goes instead.
    let without = |first: Line, last: Line| {
        let (mut from, to) = (first.from, last.to);
        if !ended(last) && from > start {
            from -= newline.len();
        }
        format!("{}{}", &text[..from], &text[to..])
    };
    // A new line after `line`: that line's own ending ends it, or — for the last line of the
    // front matter, whose ending is the closing delimiter's — a new ending goes before it.
    let after = |line: Line, written: &str| {
        if ended(line) {
            format!("{}{written}{newline}{}", &text[..line.to], &text[line.to..])
        } else {
            format!("{}{newline}{written}{}", &text[..line.to], &text[line.to..])
        }
    };
    // Front matter holding `metadata` twice does not read at all, so the first is the one.
    let Some(block) = lines.iter().position(|&line| {
        !content(line).starts_with([' ', '\t'])
            && entry_key(content(line)).is_some_and(|(found, _)| found == "metadata")
    }) else {
        if value.is_none() {
            return Ok(text.to_owned());
        }
        let written = format!("metadata:{newline}{}", entry(2));
        let separator = if end > start { newline } else { "" };
        return Ok(format!(
            "{}{separator}{written}{}",
            &text[..end],
            &text[end..]
        ));
    };
    let heading = content(lines[block]);
    let (_, colon) = entry_key(heading).expect("the block's own line has a key");
    let inline = heading[colon..].trim();
    if !inline.is_empty() && !inline.starts_with('#') {
        return Err(Unnarrow {
            reason: format!(
                "its `metadata` is written on one line as `{inline}` rather than as a block of \
                 entries"
            ),
            next: TIDY_BLOCK,
        });
    }
    let body: Vec<(usize, Line)> = lines
        .iter()
        .copied()
        .enumerate()
        .skip(block + 1)
        .take_while(|&(_, line)| {
            let line = content(line);
            line.trim().is_empty() || line.starts_with([' ', '\t'])
        })
        .collect();
    let indent_of = |line: &str| line.len() - line.trim_start_matches(' ').len();
    let entry_indent = body
        .iter()
        .map(|&(_, line)| content(line))
        .find(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
        .map(indent_of)
        .unwrap_or(2);
    // Each entry of the block: its decoded key, and its first and last line.
    let mut entries: Vec<(String, usize, usize)> = Vec::new();
    for &(index, line) in &body {
        let line = content(line);
        if line.trim().is_empty() {
            continue;
        }
        let indent = indent_of(line);
        let rest = &line[indent..];
        let number = index + 2;
        if rest.starts_with('\t') && indent <= entry_indent {
            return Err(Unnarrow {
                reason: format!("line {number} of the file is indented with a tab"),
                next: TIDY_BLOCK,
            });
        }
        let continues = indent > entry_indent
            || (indent == entry_indent && (rest == "-" || rest.starts_with("- ")));
        if continues && let Some(last) = entries.last_mut() {
            last.2 = index;
        } else if rest.starts_with('#') {
            // A comment belonging to no entry.
        } else if indent != entry_indent {
            return Err(Unnarrow {
                reason: format!(
                    "line {number} of the file is not indented as the other entries of its \
                     `metadata:` block"
                ),
                next: TIDY_BLOCK,
            });
        } else if let Some((found, _)) = entry_key(rest) {
            entries.push((found, index, index));
        } else {
            return Err(Unnarrow {
                reason: format!(
                    "line {number} of the file is not an entry this source can read the key of"
                ),
                next: TIDY_BLOCK,
            });
        }
    }
    // The blank lines after an entry whose value keeps its trailing line breaks are that
    // value's, so they go with the entry: an entry added after it, or removed or replaced
    // below or in place of it, leaves them where a read finds them.
    for entry in &mut entries {
        let (_, first, last) = entry;
        if keeps_breaks((*first..=*last).map(|at| content(lines[at]))) {
            while lines
                .get(entry.2 + 1)
                .is_some_and(|&line| content(line).trim().is_empty())
            {
                entry.2 += 1;
            }
        }
    }
    let matching: Vec<&(String, usize, usize)> =
        entries.iter().filter(|(found, ..)| found == key).collect();
    if value.is_none() {
        return match matching.as_slice() {
            [] => Ok(text.to_owned()),
            // The block's only entry: the block goes with it, rather than being left as an
            // empty `metadata:` that reads as no map at all.
            &[_] if entries.len() == 1 => {
                let last = body.last().map_or(block, |&(index, _)| index);
                Ok(without(lines[block], lines[last]))
            }
            &[&(_, first, last)] => Ok(without(lines[first], lines[last])),
            _ => Err(Unnarrow {
                reason: format!("its `metadata:` block holds `{key}` more than once"),
                next: "remove all but one of those entries",
            }),
        };
    }
    match (matching.as_slice(), entries.last()) {
        ([], None) => Ok(after(lines[block], &entry(entry_indent))),
        ([], Some(&(_, _, last))) => Ok(after(lines[last], &entry(entry_indent))),
        (&[&(_, first, last)], _) => {
            let (from, to) = (lines[first].from, lines[last].to);
            let ending = if ended(lines[last]) { newline } else { "" };
            Ok(format!(
                "{}{}{ending}{}",
                &text[..from],
                entry(entry_indent),
                &text[to..]
            ))
        }
        _ => Err(Unnarrow {
            reason: format!("its `metadata:` block holds `{key}` more than once"),
            next: "remove all but one of those entries",
        }),
    }
}

/// Whether the entry of front matter whose lines are `lines` ends in a block scalar that keeps
/// its trailing line breaks — `|+`, `>+`, or either with an indentation indicator, which is how
/// this source's own writer lays out a string ending in a blank line — so that the blank lines
/// after the entry are part of its value rather than whitespace between entries.
///
/// A block scalar is open from its header to the first non-blank line indented no deeper than
/// the line the header ends; only a line outside one can open another.
fn keeps_breaks<'l>(lines: impl IntoIterator<Item = &'l str>) -> bool {
    // Where a line's node starts: past its indentation and any `- ` of a sequence item.
    let indent_of = |line: &str| line.len() - line.trim_start_matches([' ', '-']).len();
    // The indentation of the line whose header opened the scalar still open, and whether that
    // scalar keeps its breaks.
    let mut open: Option<(usize, bool)> = None;
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        if open.is_some_and(|(header, _)| indent > header) {
            continue;
        }
        // The last token before a comment, where a header sits.
        let value = line.split(" #").next().unwrap_or(line).trim_end();
        let token = value.rsplit([' ', '\t']).next().unwrap_or(value);
        let header = token.strip_prefix(['|', '>']).filter(|indicators| {
            indicators.len() <= 2
                && indicators
                    .chars()
                    .all(|indicator| matches!(indicator, '+' | '-' | '1'..='9'))
        });
        // Its content is indented deeper than the node holding it: the key the header follows,
        // or the `- ` of the sequence item it is.
        let keyed = value[..value.len() - token.len()].trim_end().ends_with(':');
        let parent = if keyed {
            indent_of(line)
        } else {
            indent_of(line).saturating_sub(2)
        };
        open = header.map(|indicators| (parent, indicators.contains('+')));
    }
    open.is_some_and(|(_, keeps)| keeps)
}

/// The decoded key a mapping entry `line` starts with — double-quoted, single-quoted or
/// plain — and the byte just after the `:` that ends it, or `None` when `line` does not start
/// with a key this source can decode.
fn entry_key(line: &str) -> Option<(String, usize)> {
    let (key, after) = if let Some(rest) = line.strip_prefix('"') {
        let mut escaped = false;
        let close = rest
            .char_indices()
            .find_map(|(at, character)| match (escaped, character) {
                (true, _) => {
                    escaped = false;
                    None
                }
                (false, '\\') => {
                    escaped = true;
                    None
                }
                (false, '"') => Some(at),
                (false, _) => None,
            })?;
        let end = 1 + close + 1;
        (serde_json::from_str::<String>(&line[..end]).ok()?, end)
    } else if let Some(rest) = line.strip_prefix('\'') {
        let mut key = String::new();
        let mut characters = rest.char_indices().peekable();
        let close = loop {
            match characters.next()? {
                (_, '\'') if characters.peek().is_some_and(|&(_, next)| next == '\'') => {
                    characters.next();
                    key.push('\'');
                }
                (at, '\'') => break at,
                (_, character) => key.push(character),
            }
        };
        (key, 1 + close + 1)
    } else {
        if line.starts_with([
            '[', '{', '&', '*', '!', '|', '>', '%', '@', '`', '?', '#', ',',
        ]) || line == "-"
            || line.starts_with("- ")
        {
            return None;
        }
        let colon = line.match_indices(':').map(|(at, _)| at).find(|&at| {
            line[at + 1..]
                .chars()
                .next()
                .is_none_or(|next| next == ' ' || next == '\t')
        })?;
        (line[..colon].trim_end().to_owned(), colon)
    };
    let rest = &line[after..];
    let colon = after + (rest.len() - rest.trim_start_matches(' ').len());
    let tail = line[colon..].strip_prefix(':')?;
    tail.chars()
        .next()
        .is_none_or(|next| next == ' ' || next == '\t')
        .then_some((key, colon + 1))
}

#[cfg(test)]
mod tests {
    //! What the read path does with a read it was refused, on each of the probe's two
    //! answers.
    //!
    //! Both tests drive the real source over a real folder — `query_tasks`, the interface a
    //! caller has — and neither stands anything in for the reader. The first stands in for
    //! the *probe*, because the state it answers about exists on one platform alone and both
    //! outcomes are owed wherever this suite runs; the second poses that state for real, on
    //! the platform that has it, and lets the real probe answer.

    use std::fs;
    use std::path::Path;

    use onetaskgraph_plugin_api::{
        PageRequest, SecretResolver, SourceError, SourceName, SourcePlugin, TaskQuery, TaskSource,
    };
    use secrecy::SecretString;
    use serde_json::json;

    struct NoSecrets;
    impl SecretResolver for NoSecrets {
        fn get(&self, _: &str) -> Option<SecretString> {
            None
        }
    }

    /// A folder holding `files`, and this source built over it.
    fn folder(files: &[(&str, &str)]) -> (tempfile::TempDir, Box<dyn TaskSource>) {
        let root = tempfile::tempdir().expect("temporary notes");
        for (relative, text) in files {
            let path = root.path().join(relative);
            fs::create_dir_all(path.parent().expect("a file has a folder")).expect("folders");
            fs::write(&path, text).expect("a file");
        }
        let source = super::Plugin
            .build(
                &SourceName::new("work").unwrap(),
                &json!({ "root": root.path() }),
                &NoSecrets,
            )
            .expect("the folder builds");
        (root, source)
    }

    fn page() -> PageRequest {
        PageRequest {
            limit: 200,
            cursor: None,
        }
    }

    fn message_of(error: SourceError) -> String {
        match error {
            SourceError::Malformed { message } => message,
            other => panic!("expected the record to be reported malformed, got {other:?}"),
        }
    }

    fn unavailable(error: SourceError) -> String {
        match error {
            SourceError::Unavailable { message } => message,
            other => panic!("expected the folder to be reported unavailable, got {other:?}"),
        }
    }

    /// Refuse every read of the file or folder at `path`.
    #[cfg(unix)]
    fn deny(path: &Path) {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).expect("the mode is set");
    }

    /// As above, through an access-control entry that denies everyone the right to read it.
    /// `*S-1-1-0` is the Everyone group named by its own identifier, which no locale spells
    /// differently.
    #[cfg(windows)]
    fn deny(path: &Path) {
        let denied = std::process::Command::new("icacls")
            .arg(path)
            .arg("/deny")
            .arg("*S-1-1-0:(R)")
            .output()
            .expect("icacls runs");
        assert!(
            denied.status.success(),
            "icacls refused: {}",
            String::from_utf8_lossy(&denied.stderr)
        );
    }

    /// Undo [`deny`], so what it was applied to can be cleared away with the folder it is in.
    #[cfg(unix)]
    fn permit(path: &Path) {
        use std::os::unix::fs::PermissionsExt;

        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    }

    #[cfg(windows)]
    fn permit(path: &Path) {
        let _ = std::process::Command::new("icacls")
            .arg(path)
            .arg("/remove:d")
            .arg("*S-1-1-0")
            .output();
    }

    /// [`deny`] the file at `path`, and whether this user is bound by it: one the permission
    /// bits do not bind cannot pose a refused read at all.
    fn deny_file(path: &Path) -> bool {
        deny(path);
        fs::read_to_string(path).is_err()
    }

    /// The same for a folder, which is refused a listing rather than a read.
    fn deny_folder(path: &Path) -> bool {
        deny(path);
        fs::read_dir(path).is_err()
    }

    /// The stand-in probe: an answer for the records and folders these tests name themselves,
    /// and no opinion about any other path in the run, which is what keeps it out of another
    /// test's way.
    fn stand_in(path: &Path) -> Option<bool> {
        match path.file_name()?.to_str()? {
            name if name.starts_with("going") => Some(true),
            name if name.starts_with("sealed") => Some(false),
            _ => None,
        }
    }

    /// Put [`stand_in`] in the probe's place for the rest of this binary's run.
    fn install() {
        *super::PROBE
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(stand_in);
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("a runtime")
    }

    #[test]
    fn a_refused_read_the_probe_calls_unlinked_is_skipped_and_a_durable_one_is_reported() {
        let (root, source) = folder(&[
            ("tasks/mine/a.md", "---\ntitle: A\nproject: mine\n---\n"),
            (
                "tasks/mine/going.md",
                "---\ntitle: Going\nproject: mine\n---\n",
            ),
        ]);
        if !deny_file(&root.path().join("tasks/mine/going.md")) {
            // A user the permission bits do not bind (root) cannot pose the case.
            return;
        }
        install();
        let runtime = runtime();

        // The probe calls it unlinked, so the record is gone rather than unreadable: the
        // listing answers, holding everything the folder still has.
        let listed = runtime
            .block_on(source.query_tasks(&TaskQuery::default(), &page()))
            .expect("a record the probe calls unlinked is skipped, not reported");
        let ids: Vec<&str> = listed.items.iter().map(|task| task.id.0.as_str()).collect();
        assert_eq!(ids, ["mine/a"]);

        // The same refusal, the other answer: a record this reader may not have is the
        // author's to mend, so it is reported under its own path and left where it is.
        let sealed = root.path().join("tasks/mine/sealed.md");
        fs::write(&sealed, "---\ntitle: Sealed\nproject: mine\n---\n").expect("a record");
        assert!(deny_file(&sealed), "the record refuses to be read");
        let message = message_of(
            runtime
                .block_on(source.query_tasks(&TaskQuery::default(), &page()))
                .expect_err("a record that is merely unreadable is reported"),
        );
        assert!(message.contains("sealed.md"), "{message}");
        assert!(
            sealed.exists(),
            "the record was not removed by being reported"
        );
    }

    /// The walk's other two decisions, on the same two answers. A folder it is refused a
    /// listing of, and a link it is refused a resolution of, are each either a thing that has
    /// left its place — passed over, the rest of the folder answering — or a thing this
    /// reader may not have, which is reported under its own path.
    #[test]
    fn a_refused_folder_listing_the_probe_calls_unlinked_is_passed_over_and_a_durable_one_is_reported()
     {
        let (root, source) = folder(&[
            ("tasks/mine/a.md", "---\ntitle: A\nproject: mine\n---\n"),
            (
                "tasks/going-folder/b.md",
                "---\ntitle: B\nproject: mine\n---\n",
            ),
        ]);
        let going = root.path().join("tasks/going-folder");
        if !deny_folder(&going) {
            // A user the permission bits do not bind (root) cannot pose the case.
            permit(&going);
            return;
        }
        install();
        let runtime = runtime();

        let listed = runtime
            .block_on(source.query_tasks(&TaskQuery::default(), &page()))
            .expect("a folder the probe calls unlinked holds nothing to list");
        let ids: Vec<&str> = listed.items.iter().map(|task| task.id.0.as_str()).collect();
        assert_eq!(ids, ["mine/a"]);

        let sealed = root.path().join("tasks/sealed-folder");
        fs::create_dir_all(&sealed).expect("a folder");
        fs::write(sealed.join("c.md"), "---\ntitle: C\nproject: mine\n---\n").expect("a record");
        assert!(deny_folder(&sealed), "the folder refuses to be listed");
        let message = unavailable(
            runtime
                .block_on(source.query_tasks(&TaskQuery::default(), &page()))
                .expect_err("a folder that is merely unlistable is reported"),
        );
        assert!(message.contains("sealed-folder"), "{message}");
        permit(&going);
        permit(&sealed);
    }

    /// The link half of the same pair. The link itself is there either way — what is refused
    /// is resolving it, because its target sits behind a folder this reader may not walk
    /// into — so the two answers are the whole of the difference between skipping it and
    /// reporting it. Unix alone, because a link is what poses the case and making one on
    /// Windows needs a privilege a test runner does not have.
    #[cfg(unix)]
    #[test]
    fn a_link_that_cannot_be_resolved_is_passed_over_or_reported_on_the_same_two_answers() {
        let (root, source) = folder(&[
            ("tasks/mine/a.md", "---\ntitle: A\nproject: mine\n---\n"),
            (
                "elsewhere/target.md",
                "---\ntitle: Target\nproject: mine\n---\n",
            ),
        ]);
        let elsewhere = root.path().join("elsewhere");
        let target = elsewhere.join("target.md");
        std::os::unix::fs::symlink(&target, root.path().join("tasks/going-link.md"))
            .expect("a link");
        // `elsewhere` is not under `tasks/`, so the walk never lists it: the only thing this
        // refusal reaches is the resolution of a link that points into it.
        if !deny_folder(&elsewhere) {
            permit(&elsewhere);
            return;
        }
        install();
        let runtime = runtime();

        let listed = runtime
            .block_on(source.query_tasks(&TaskQuery::default(), &page()))
            .expect("a link the probe calls unlinked is skipped, not reported");
        let ids: Vec<&str> = listed.items.iter().map(|task| task.id.0.as_str()).collect();
        assert_eq!(ids, ["mine/a"]);

        let sealed_link = root.path().join("tasks/sealed-link.md");
        std::os::unix::fs::symlink(&target, &sealed_link).expect("a link");
        let message = message_of(
            runtime
                .block_on(source.query_tasks(&TaskQuery::default(), &page()))
                .expect_err("a link that is still there is reported"),
        );
        assert!(message.contains("sealed-link.md"), "{message}");
        assert!(
            sealed_link.symlink_metadata().is_ok(),
            "the link was not removed by being reported"
        );
        permit(&elsewhere);
    }

    /// The same two outcomes on the platform that has the state, through the real probe: a
    /// file another handle is holding open through its deletion, and one an access-control
    /// entry denies. Both refuse every read with *access is denied* and both are still named
    /// by the folder, so nothing but the probe tells them apart.
    #[cfg(windows)]
    #[test]
    fn a_file_windows_is_part_way_through_removing_is_skipped_and_a_denied_one_is_reported() {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;

        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_DISPOSITION_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
            FileDispositionInfo, SetFileInformationByHandle,
        };

        let (root, source) = folder(&[
            ("tasks/mine/a.md", "---\ntitle: A\nproject: mine\n---\n"),
            (
                "tasks/mine/vanishing.md",
                "---\ntitle: Vanishing\nproject: mine\n---\n",
            ),
        ]);
        let vanishing = root.path().join("tasks/mine/vanishing.md");
        let held = fs::OpenOptions::new()
            .access_mode(DELETE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .open(&vanishing)
            .expect("the record opens");
        // The deletion is asked for through this handle rather than with `DeleteFile`,
        // because `DeleteFile` on a current Windows takes the name out of the folder at once
        // — it asks for POSIX semantics, and the GitHub runner's NTFS gives them, which left
        // this test with an outright removal and nothing for the probe to answer about. The
        // classic disposition is what every deleter that does not ask for POSIX semantics
        // still gets, and it is the state this whole change exists for: the file is marked,
        // the folder goes on naming it, and every open of it is refused until `held` closes.
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: `held` is an open handle carrying DELETE access, and `disposition` is one
        // whole `FILE_DISPOSITION_INFO` whose length is passed with it; both outlive the call.
        assert!(
            unsafe {
                SetFileInformationByHandle(
                    held.as_raw_handle() as HANDLE,
                    FileDispositionInfo,
                    (&raw const disposition).cast(),
                    size_of::<FILE_DISPOSITION_INFO>() as u32,
                )
            } != 0,
            "SetFileInformationByHandle: {}",
            std::io::Error::last_os_error()
        );
        // The state this test is for, rather than an outright removal — without both of
        // these the case was never posed and what follows would prove nothing.
        assert!(
            vanishing.symlink_metadata().is_ok(),
            "the entry left its folder instead of being marked"
        );
        assert_eq!(
            fs::read_to_string(&vanishing)
                .expect_err("a marked file refuses to be read")
                .kind(),
            std::io::ErrorKind::PermissionDenied
        );

        let runtime = runtime();
        let listed = runtime
            .block_on(source.query_tasks(&TaskQuery::default(), &page()))
            .expect("a file being removed is skipped, not reported");
        let ids: Vec<&str> = listed.items.iter().map(|task| task.id.0.as_str()).collect();
        assert_eq!(ids, ["mine/a"]);

        let denied = root.path().join("tasks/mine/denied.md");
        fs::write(&denied, "---\ntitle: Denied\nproject: mine\n---\n").expect("a record");
        assert!(deny_file(&denied), "the record refuses to be read");
        let message = message_of(
            runtime
                .block_on(source.query_tasks(&TaskQuery::default(), &page()))
                .expect_err("a record that is merely unreadable is reported"),
        );
        assert!(message.contains("denied.md"), "{message}");
        assert!(
            denied.exists(),
            "the record was not removed by being reported"
        );
        permit(&denied);
        // The mark is lifted by the last handle closing, which is what leaves the folder
        // clearable when this test is done with it.
        drop(held);
    }

    /// The real probe on a record that will not open (onetaskgraph#3044): one whose folder
    /// has gone, one whose folder Windows is part-way through removing, and one in a folder that
    /// opens which an access-control entry denies. All three refuse to be opened; only the first
    /// two are the record having left.
    #[cfg(windows)]
    #[test]
    fn the_probe_calls_a_record_unlinked_when_its_folder_has_gone_or_is_going_and_not_when_denied()
    {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;

        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE,
            FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo, SetFileInformationByHandle,
        };

        let root = tempfile::tempdir().expect("temporary notes");

        // Gone: neither the record's folder nor the one above it is there.
        assert!(super::probe::unlinked(
            &root.path().join("tasks/theirs/deep-2/39.md")
        ));

        // Going: an empty folder marked for deletion through a handle that still holds it, by
        // the classic disposition for the reason the test above gives for a file.
        let going = root.path().join("going");
        fs::create_dir(&going).expect("a folder");
        let held = fs::OpenOptions::new()
            .access_mode(DELETE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(&going)
            .expect("the folder opens");
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: `held` is an open handle carrying DELETE access, and `disposition` is one
        // whole `FILE_DISPOSITION_INFO` whose length is passed with it; both outlive the call.
        assert!(
            unsafe {
                SetFileInformationByHandle(
                    held.as_raw_handle() as HANDLE,
                    FileDispositionInfo,
                    (&raw const disposition).cast(),
                    size_of::<FILE_DISPOSITION_INFO>() as u32,
                )
            } != 0,
            "SetFileInformationByHandle: {}",
            std::io::Error::last_os_error()
        );
        // The state this case is for: still named by its parent, and refusing to be opened.
        assert!(
            going.symlink_metadata().is_ok(),
            "the folder left its parent instead of being marked"
        );
        assert!(
            fs::read_dir(&going).is_err(),
            "a marked folder refuses a listing"
        );
        assert!(super::probe::unlinked(&going.join("39.md")));
        drop(held);

        // Denied: a record that is there, in a folder that opens, which this reader may not
        // open. The record rather than its folder carries the entry, because a folder's denied
        // listing does not bind the hosted Windows runner's user and a file's does.
        let sealed = root.path().join("sealed");
        fs::create_dir(&sealed).expect("a folder");
        let record = sealed.join("39.md");
        fs::write(&record, "---\ntitle: Sealed\n---\n").expect("a record");
        assert!(deny_file(&record), "the record refuses to be read");
        assert!(!super::probe::unlinked(&record));
        permit(&record);
    }

    /// The error macOS's iterator returned for a folder removed while it was listed —
    /// `No such file or directory (os error 2)` — which is *not found* on every platform.
    fn removed_under_the_iterator() -> std::io::Error {
        std::io::Error::from_raw_os_error(2)
    }

    /// The walk's decision on an iterator error, over real folders: one that has really been
    /// removed and is met with *not found* has gone; one still standing, or met with any
    /// other error, has not.
    #[test]
    fn an_iterator_error_reads_as_gone_only_for_a_folder_that_has_really_been_removed() {
        let root = tempfile::tempdir().expect("temporary notes");
        let removed = root.path().join("deep-0");
        fs::create_dir(&removed).expect("a folder");
        fs::write(removed.join("1.md"), "---\ntitle: One\n---\n").expect("a record");
        fs::remove_dir_all(&removed).expect("the folder is removed");
        let standing = root.path().join("deep-1");
        fs::create_dir(&standing).expect("a folder");

        assert!(super::emptied(&removed, &removed_under_the_iterator()));
        assert!(!super::emptied(&standing, &removed_under_the_iterator()));
        assert!(!super::emptied(
            &removed,
            &std::io::Error::other("the device stopped answering")
        ));
    }

    /// Keyed by folder name so that it has no opinion about another test's folders, which
    /// share this process with it.
    #[cfg(unix)]
    fn interruption(dir: &Path) -> Option<std::io::Error> {
        match dir.file_name()?.to_str()? {
            name if name.starts_with("vanishing") => {
                fs::remove_dir_all(dir).expect("the folder is removed mid-listing");
                Some(removed_under_the_iterator())
            }
            name if name.starts_with("standing") => Some(removed_under_the_iterator()),
            name if name.starts_with("failing") => {
                let _ = fs::remove_dir_all(dir);
                Some(std::io::Error::from_raw_os_error(5))
            }
            _ => None,
        }
    }

    /// A listing whose walk meets a folder removed while it is iterated answers with the
    /// records that remain; one whose iterator fails for a folder still standing, or for a
    /// reason other than its having gone, is reported naming that folder. Unix alone,
    /// because the removal is made while the iterator holds the folder open, which Windows
    /// does not permit.
    #[cfg(unix)]
    #[test]
    fn a_folder_removed_while_it_is_listed_holds_nothing_and_any_other_iterator_error_is_reported()
    {
        let (root, source) = folder(&[
            ("tasks/mine/a.md", "---\ntitle: A\nproject: mine\n---\n"),
            (
                "tasks/vanishing-0/b.md",
                "---\ntitle: B\nproject: mine\n---\n",
            ),
        ]);
        *super::INTERRUPTION
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(interruption);
        let runtime = runtime();

        let listed = runtime
            .block_on(source.query_tasks(&TaskQuery::default(), &page()))
            .expect("a folder removed while it is listed holds nothing to list");
        let ids: Vec<&str> = listed.items.iter().map(|task| task.id.0.as_str()).collect();
        assert_eq!(ids, ["mine/a"]);
        assert!(
            !root.path().join("tasks/vanishing-0").exists(),
            "the folder was really removed"
        );

        let standing = root.path().join("tasks/standing-0");
        fs::create_dir(&standing).expect("a folder");
        fs::write(standing.join("c.md"), "---\ntitle: C\n---\n").expect("a record");
        let message = unavailable(
            runtime
                .block_on(source.query_tasks(&TaskQuery::default(), &page()))
                .expect_err("a folder still standing keeps its iterator error"),
        );
        assert!(message.contains("standing-0"), "{message}");
        fs::remove_dir_all(&standing).expect("the folder is cleared");

        let failing = root.path().join("tasks/failing-0");
        fs::create_dir(&failing).expect("a folder");
        fs::write(failing.join("d.md"), "---\ntitle: D\n---\n").expect("a record");
        let message = unavailable(
            runtime
                .block_on(source.query_tasks(&TaskQuery::default(), &page()))
                .expect_err("an iterator error that is not the folder going is reported"),
        );
        assert!(message.contains("failing-0"), "{message}");
    }
}
