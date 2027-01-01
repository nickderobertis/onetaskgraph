//! A plan held as a Linear issue: `plans: issue`.
//!
//! Under the default, `plans: project`, a plan is a Linear project, its tasks are the project's
//! issues and a document is a Linear document. Under `plans: issue` a plan is one issue and
//! everything else is an issue beside it, on the terms a `github-projects` board holds a plan:
//!
//! - **A plan project is an issue**, marked with [`ItemKind::METADATA_KEY`] `project` in its
//!   metadata slot. Any issue named by id reads as a project, so a plan a person made by hand,
//!   or one adopted with `project copy --into`, is one; a listing of projects answers only the
//!   issues this store marked.
//! - **Its tasks are its sub-issues**, which carry no marker, and **a document is a sub-issue
//!   whose slot holds a title template** — [`TitleTemplate::METADATA_KEY`], read before the kind
//!   marker, exactly as the board reads it. An issue without that entry is never a document,
//!   whatever its title says. The template is also what the issue's title is made from, so every
//!   write of a document composes its title through it and sends one that differs.
//! - **Where a write lands.** A new plan issue is created in `config.team` and, where set,
//!   `config.project`; a sub-issue is always created in its plan issue's own team and Linear
//!   project, whatever the configuration says — the [`Placement`] read off the plan issue.
//! - **A status is its issue's own team's.** Every status a plan, a task or a document is
//!   written or read at is a workflow state of the team the issue is in, through the names
//!   `status_mapping` gives a task — so a reader or a writer of an existing plan needs no team
//!   or project setting.
//!
//! The documents it sends are the ones the default sends, every issue selection widened by
//! [`graphql::with_plans`]: the issue's parent answered under the alias `project`, so every
//! reader of an issue's project reads the plan it is under, and its Linear project and team
//! beside it. A source on the default sends every document exactly as it did.
//!
//! **Adoption.** `project copy --into <ID>` makes an existing issue the plan's counterpart. The
//! engine marks that one write with [`ADOPTED_KEY`]; this source keeps it in the issue's slot, so
//! every later write knows: the issue keeps its own title and text, and the plan's content is
//! one collapsed block after that text, which is all a read of the project's content answers.

use onetaskgraph_plugin_api::{
    Document, DocumentQuery, ItemKind, ItemWrite, LabelFilter, MetadataKey, MetadataRecord,
    MigratedItem, MigrationFailure, NativeId, Page, PageRequest, Project, ProjectFilter,
    ProjectQuery, SourceError, StoredFormMigration, Task, TaskQuery, TitleTemplate,
};
use serde_json::{Value, json};

use super::{
    ISSUE, ISSUES, LinearSource, MAX_PAGE_SIZE, Read, connection, map_task, metadata_description,
    reslotted, slot_phrase, superseded,
};

/// The reserved key an adopted issue carries in its slot, `true`: the issue keeps its own title
/// and text, and holds the plan's content in one collapsed block after them.
pub const ADOPTED_KEY: &str = MetadataKey::ADOPTED_KEY;

/// What opens the collapsed block an adopted issue holds its plan's content in, as this source
/// reads and writes a collapsed section: a `<details>` element, which it sends as Linear's own
/// `+++ onetaskgraph plan` section and reads back as this.
const ADOPTED_BLOCK: &str = "<details>\n<summary>onetaskgraph plan</summary>";

/// What closes that block.
const BLOCK_CLOSE: &str = "</details>";

/// How a `linear` source holds a plan; see [`LinearConfig`](super::LinearConfig)'s `plans`.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    serde::Deserialize,
    serde::Serialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "LinearPlans")]
pub enum Plans {
    /// A plan is a Linear project, its tasks the project's issues and a document a Linear
    /// document: what this source has always done.
    #[default]
    Project,
    /// A plan is a Linear issue, its tasks that issue's sub-issues and a document a sub-issue
    /// recording the title template its title is made from.
    Issue,
}

/// Where one issue write lands: the team, the Linear project and the plan issue above it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Placement {
    /// The key of the team the issue is created in, and whose workflow states its status is.
    pub(crate) team: String,
    /// The Linear project it is filed in, when its plan is filed in one.
    pub(crate) project: Option<String>,
    /// The plan issue it is a sub-issue of; `None` for a plan issue itself.
    pub(crate) parent: Option<String>,
}

tokio::task_local! {
    /// The placement every issue write made inside it lands at, in place of the configured
    /// team and project.
    static PLACED: Placement;
}

/// The placement the running write was given, if any.
pub(crate) fn placed() -> Option<Placement> {
    PLACED.try_with(Clone::clone).ok()
}

/// `future`, run with every issue write inside it landing at `placement`.
pub(crate) async fn at<F: std::future::Future>(placement: Placement, future: F) -> F::Output {
    PLACED.scope(placement, future).await
}

/// Which of the three an issue is under `plans: issue`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IssueKind {
    Project,
    Task,
    Document,
}

/// The kind `task` — an issue as a task read reads it — is: a document when its slot holds a
/// title template, whatever its title says, then a project when it holds the project marker,
/// and everything else a task.
///
/// # Errors
///
/// [`SourceError::Malformed`] naming the issue when its title template is not one.
pub(crate) fn kind_of(task: &Task) -> Result<IssueKind, SourceError> {
    kind_by(&task.id, &task.metadata)
}

/// [`kind_of`] the issue `id` whose slot holds `metadata`.
pub(crate) fn kind_by(
    id: &NativeId,
    metadata: &std::collections::BTreeMap<String, Value>,
) -> Result<IssueKind, SourceError> {
    Ok(if title_template(id, metadata)?.is_some() {
        IssueKind::Document
    } else if metadata.get(ItemKind::METADATA_KEY).and_then(Value::as_str)
        == Some(ItemKind::Project.marker())
    {
        IssueKind::Project
    } else {
        IssueKind::Task
    })
}

/// The title template the issue `id`, whose slot holds `metadata`, records, if it records one.
fn title_template(
    id: &NativeId,
    metadata: &std::collections::BTreeMap<String, Value>,
) -> Result<Option<TitleTemplate>, SourceError> {
    TitleTemplate::from_metadata(metadata).map_err(|rule| SourceError::Malformed {
        message: format!("issue {}: {rule}", id.0),
    })
}

/// `task` as a task of a plan answers it: its kind marker taken out of the caller's metadata,
/// as a board takes it out, because the key is this product's.
pub(crate) fn as_task(mut task: Task) -> Task {
    task.metadata.remove(ItemKind::METADATA_KEY);
    task.metadata.remove(ADOPTED_KEY);
    task
}

/// The issue `task` read as a plan project: its title, its status and its labels, and as its
/// content the whole of its own text — or, for an adopted issue, the collapsed block alone,
/// with [`ADOPTED_KEY`] kept in its metadata.
pub(crate) fn as_project(task: Task) -> Project {
    let adopted = task.metadata.get(ADOPTED_KEY) == Some(&Value::Bool(true));
    let mut metadata = task.metadata;
    metadata.remove(ItemKind::METADATA_KEY);
    // The adoption key stays: it is the destination's own record that the issue was adopted,
    // which a copy reads to keep the issue's title and labels as they are.
    let content = if adopted {
        task.content
            .as_deref()
            .and_then(|text| split_adopted(text).1)
    } else {
        task.content
    };
    Project {
        version: task.version,
        id: task.id,
        title: task.title,
        content,
        status: task.status,
        labels: task.labels,
        url: task.url,
        location: task.location,
        created_at: task.created_at,
        updated_at: task.updated_at,
        metadata,
        repositories: task.repositories,
        classification: task.classification,
    }
}

/// The issue `task` read as a document, or `None` when it records no title template: titled as
/// that template [reports](TitleTemplate::reported) the issue's title.
pub(crate) fn as_document(task: Task) -> Result<Option<Document>, SourceError> {
    let Some(titled) = title_template(&task.id, &task.metadata)? else {
        return Ok(None);
    };
    let mut metadata = task.metadata;
    metadata.remove(ItemKind::METADATA_KEY);
    metadata.remove(ADOPTED_KEY);
    Ok(Some(Document {
        version: task.version,
        id: task.id,
        title: titled.reported(&task.title).to_owned(),
        content: task.content,
        project: task.project,
        labels: Vec::new(),
        url: task.url,
        location: task.location,
        created_at: task.created_at,
        updated_at: task.updated_at,
        metadata,
        repositories: task.repositories,
        classification: task.classification,
    }))
}

/// `listed`, each issue read through `read`, which leaves out one that is not what is listed.
fn read_as<T>(
    listed: Page<Task>,
    read: impl Fn(Task) -> Result<Option<T>, SourceError>,
) -> Result<Page<T>, SourceError> {
    Ok(Page {
        items: listed
            .items
            .into_iter()
            .filter_map(|task| read(task).transpose())
            .collect::<Result<_, _>>()?,
        next: listed.next,
    })
}

/// `task` read as a plan, or `None` when it is not marked as one.
fn marked_project(task: Task) -> Result<Option<Project>, SourceError> {
    Ok((kind_of(&task)? == IssueKind::Project).then(|| as_project(task)))
}

/// Take the title template out of `metadata`, a task's or a project's: the entry is what makes
/// an issue a document, so neither is ever stored holding one.
pub(crate) fn untitled(metadata: &mut std::collections::BTreeMap<String, Value>) {
    metadata.remove(TitleTemplate::METADATA_KEY);
}

/// An adopted issue's text split at its collapsed block: the person's own text above it, and
/// the plan's content inside it — `None` for either that is empty or absent.
pub(crate) fn split_adopted(text: &str) -> (Option<String>, Option<String>) {
    let Some(at) = block_start(text) else {
        return ((!text.is_empty()).then(|| text.to_owned()), None);
    };
    let own = text[..at].trim_end_matches('\n');
    let inner = &text[at + ADOPTED_BLOCK.len()..];
    let inner = inner.strip_prefix('\n').unwrap_or(inner);
    let inner = inner
        .trim_end()
        .strip_suffix(BLOCK_CLOSE)
        .unwrap_or(inner)
        .trim_matches('\n');
    (
        (!own.is_empty()).then(|| own.to_owned()),
        (!inner.is_empty()).then(|| inner.to_owned()),
    )
}

/// Where the collapsed plan block opens in `text`, at the start of a line.
fn block_start(text: &str) -> Option<usize> {
    if text.starts_with(ADOPTED_BLOCK) {
        return Some(0);
    }
    text.rfind(&format!("\n{ADOPTED_BLOCK}\n"))
        .or_else(|| {
            text.ends_with(&format!("\n{ADOPTED_BLOCK}"))
                .then(|| text.len() - ADOPTED_BLOCK.len() - 1)
        })
        .map(|at| at + 1)
}

/// The text an adopted issue holds: `own` — the person's — and then `content` in one collapsed
/// block.
pub(crate) fn adopted_text(own: Option<&str>, content: Option<&str>) -> Option<String> {
    let block = format!(
        "{ADOPTED_BLOCK}\n\n{}\n\n{BLOCK_CLOSE}",
        content.unwrap_or_default()
    );
    Some(match own.filter(|own| !own.is_empty()) {
        Some(own) => format!("{own}\n\n{block}"),
        None => block,
    })
}

/// `project`, the task its plan issue is written as.
pub(crate) fn project_task(project: &Project, id: &NativeId) -> Task {
    let mut metadata = project.metadata.clone();
    untitled(&mut metadata);
    metadata.insert(
        ItemKind::METADATA_KEY.to_owned(),
        Value::String(ItemKind::Project.marker().to_owned()),
    );
    Task {
        version: None,
        id: id.clone(),
        key: None,
        title: project.title.clone(),
        content: project.content.clone(),
        status: project.status.clone(),
        priority: onetaskgraph_plugin_api::Priority::None,
        labels: project.labels.clone(),
        project: None,
        url: None,
        location: None,
        created_at: None,
        updated_at: None,
        metadata,
        repositories: project.repositories.clone(),
        delivers: Vec::new(),
        delivered_by: Vec::new(),
        classification: project.classification,
        assignees: None,
    }
}

/// `document`, the task its sub-issue is written as: titled through `titled`, which its slot
/// records, and with no kind marker, because nothing may point at a document.
pub(crate) fn document_task(document: &Document, titled: &TitleTemplate) -> Task {
    let mut metadata = document.metadata.clone();
    metadata.remove(ItemKind::METADATA_KEY);
    titled.record(&mut metadata);
    Task {
        version: None,
        id: document.id.clone(),
        key: None,
        title: titled.issue_title(&document.title),
        content: document.content.clone(),
        status: onetaskgraph_plugin_api::Status {
            category: onetaskgraph_plugin_api::StatusCategory::Todo,
            name: String::new(),
        },
        priority: onetaskgraph_plugin_api::Priority::None,
        labels: Vec::new(),
        project: document.project.clone(),
        url: None,
        location: None,
        created_at: None,
        updated_at: None,
        metadata,
        repositories: document.repositories.clone(),
        delivers: Vec::new(),
        delivered_by: Vec::new(),
        classification: document.classification,
        assignees: None,
    }
}

impl LinearSource {
    /// A task write as the default writes it, at whatever placement the caller runs it at.
    pub(crate) async fn write_task_plain(
        &self,
        write: &ItemWrite<Task>,
    ) -> Result<NativeId, SourceError> {
        match self.write_or_queue(write).await? {
            super::Landed::At(id) => Ok(id),
            super::Landed::Queued => Err(SourceError::Malformed {
                message: "a create was queued outside write_tasks".to_owned(),
            }),
        }
    }

    /// A task write carrying assets, uploaded and linked as the default does, written by
    /// [`Self::write_task_plain`].
    pub(crate) async fn task_with_assets(
        &self,
        write: &ItemWrite<Task>,
        assets: &onetaskgraph_plugin_api::AssetWrite,
    ) -> Result<onetaskgraph_plugin_api::AssetsWritten, SourceError> {
        self.hold_issue_upload(write.target.as_ref(), write.item.project.as_ref())
            .await?;
        let mut write = write.clone();
        let uploads = self.upload_assets(assets).await?;
        let content = onetaskgraph_plugin_api::serve_asset_references(
            write.item.content.as_deref().unwrap_or_default(),
            &mut write.item.metadata,
            &uploads,
        );
        write.item.content = write.item.content.as_ref().map(|_| content);
        let id = self.write_task_plain(&write).await?;
        Ok(onetaskgraph_plugin_api::AssetsWritten {
            id,
            content: write.item.content,
        })
    }

    /// The record a write of `record` is held under: under `plans: issue` every one is an issue,
    /// written and answered as a task.
    pub(crate) fn written_as(&self, record: MetadataRecord) -> MetadataRecord {
        if self.issue_plans() {
            MetadataRecord::Task
        } else {
            record
        }
    }

    /// Whether this source holds a plan as an issue.
    pub(crate) fn issue_plans(&self) -> bool {
        self.plans == Plans::Issue
    }

    /// The kind whose half of `status_mapping` names an item of `kind`'s statuses: a plan held
    /// as an issue is in its team's workflow states, so it is named as a task is.
    pub(crate) fn status_kind(&self, kind: ItemKind) -> ItemKind {
        if self.issue_plans() {
            ItemKind::Task
        } else {
            kind
        }
    }

    /// The issue `id` as a task read reads it, with its description, or `None` when Linear holds
    /// no such issue.
    pub(crate) async fn plan_issue(
        &self,
        id: &NativeId,
    ) -> Result<Option<(Task, Placement, Option<String>)>, SourceError> {
        let Some(data) = self
            .send_to_read(ISSUE, json!({"id": id.0}), super::Refusal::entity_missing)
            .await?
        else {
            return Ok(None);
        };
        let Some(issue) = data.get("issue").filter(|issue| !issue.is_null()) else {
            return Ok(None);
        };
        if !issue.get("archivedAt").is_none_or(Value::is_null) {
            return Ok(None);
        }
        let task = map_task(
            issue,
            &self.name,
            &self.statuses,
            self.spelling(),
            self.assignees,
        )?;
        let placement = Placement {
            team: issue
                .pointer("/team/key")
                .and_then(Value::as_str)
                .ok_or_else(|| SourceError::Malformed {
                    message: "missing issue team key".into(),
                })?
                .to_owned(),
            project: issue
                .pointer("/linearProject/id")
                .and_then(Value::as_str)
                .map(str::to_owned),
            parent: task.project.as_ref().map(|parent| parent.0.clone()),
        };
        let description = issue
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned);
        Ok(Some((task, placement, description)))
    }

    /// Where a sub-issue of the plan issue `plan` lands: that issue's team and Linear project,
    /// under it — refused naming the plan when Linear holds no such issue.
    pub(crate) async fn under_plan(&self, plan: &NativeId) -> Result<Placement, SourceError> {
        if let Some(held) = self
            .plan_placements
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&plan.0)
        {
            return Ok(held.clone());
        }
        let Some((_, placement, _)) = self.plan_issue(plan).await? else {
            return Err(self
                .unseen(super::teams::Unseen::Issue, "the task's project", &plan.0)
                .await);
        };
        let under = Placement {
            team: placement.team,
            project: placement.project,
            parent: Some(plan.0.clone()),
        };
        self.plan_placements
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(plan.0.clone(), under.clone());
        Ok(under)
    }

    /// Where a new plan issue lands: the configured team and project — refused naming the setting
    /// when the source has no team.
    pub(crate) fn new_plan(&self) -> Result<Placement, SourceError> {
        let team = self.team.as_ref().ok_or_else(|| SourceError::Refused {
            message: format!(
                "source {} needs config.team before it can create a plan issue; next: set \
                 config.team, or copy into an existing issue with `--into`",
                self.name
            ),
        })?;
        Ok(Placement {
            team: team.0.clone(),
            project: self.home.as_ref().map(|home| home.0.clone()),
            parent: None,
        })
    }

    /// Where a task or a document filed under `project` lands.
    pub(crate) async fn placement_for(
        &self,
        project: Option<&NativeId>,
    ) -> Result<Placement, SourceError> {
        match project {
            Some(plan) => self.under_plan(plan).await,
            None => self.new_plan(),
        }
    }

    /// The placement `id` already holds, read off the issue, for a write that resolves its
    /// status in the issue's own team.
    pub(crate) async fn placement_of(
        &self,
        id: &NativeId,
    ) -> Result<Option<Placement>, SourceError> {
        Ok(self
            .plan_issue(id)
            .await?
            .map(|(_, placement, _)| placement))
    }

    /// `future` run at the placement `id` holds, so its status resolves in the issue's own
    /// team; `None` when Linear holds no such issue.
    pub(crate) async fn in_team_of<T, F>(
        &self,
        id: &NativeId,
        future: F,
    ) -> Result<Option<T>, SourceError>
    where
        F: std::future::Future<Output = Result<Option<T>, SourceError>>,
    {
        match self.placement_of(id).await? {
            Some(placement) => at(placement, future).await,
            None => Ok(None),
        }
    }

    /// One page of the issues `filter` narrows to, each with its kind.
    async fn plan_page(
        &self,
        filter: Value,
        page: &PageRequest,
    ) -> Result<Page<Task>, SourceError> {
        let data = self
            .send(
                ISSUES,
                json!({"first": page.limit.min(MAX_PAGE_SIZE),
                       "after": page.cursor.as_ref().map(|cursor| &cursor.0),
                       "filter": filter}),
            )
            .await?;
        connection(&data, "issues", |v| {
            map_task(
                v,
                &self.name,
                &self.statuses,
                self.spelling(),
                self.assignees,
            )
        })
    }

    /// The team narrowing a listing of plans is sent with: the configured team's, when it has
    /// one.
    fn plan_team(&self) -> Vec<Value> {
        self.team
            .as_ref()
            .map(|team| json!({"team": {"key": {"eqIgnoreCase": team.0}}}))
            .into_iter()
            .collect()
    }

    /// The narrowing to the issues under `project`.
    fn under(project: &ProjectFilter) -> Option<Value> {
        match project {
            ProjectFilter::Orphans => Some(json!({"parent": {"null": true}})),
            ProjectFilter::Is(id) => Some(json!({"parent": {"id": {"eq": id.0}}})),
            ProjectFilter::Any => None,
        }
    }

    /// [`TaskSource::get_project`](onetaskgraph_plugin_api::TaskSource::get_project): any issue,
    /// read as a plan.
    pub(crate) async fn plan_project(&self, id: &NativeId) -> Result<Option<Project>, SourceError> {
        let Some((task, _, _)) = self.plan_issue(id).await? else {
            return Ok(None);
        };
        Ok((kind_of(&task)? != IssueKind::Document).then(|| as_project(task)))
    }

    /// [`TaskSource::query_projects`](onetaskgraph_plugin_api::TaskSource::query_projects): the
    /// issues marked as plans.
    pub(crate) async fn plan_projects(
        &self,
        query: &ProjectQuery,
        page: &PageRequest,
    ) -> Result<Page<Project>, SourceError> {
        let mut parts = self.plan_team();
        parts.extend(slot_phrase(ItemKind::Project.marker()));
        parts.extend(Self::label_parts(&query.labels));
        if !query.statuses.is_empty() {
            parts.extend(self.status_narrowing(ItemKind::Task, &query.statuses));
        }
        let listed = self.plan_page(Self::narrowed(parts), page).await?;
        read_as(listed, |task| {
            Ok(marked_project(task)?.filter(|project| {
                (query.statuses.is_empty() || query.statuses.contains(&project.status.category))
                    && query.text.as_ref().is_none_or(|text| {
                        super::text_holds(&project.title, project.content.as_deref(), text)
                    })
            }))
        })
    }

    /// The plans copied from `origin`.
    pub(crate) async fn plan_projects_by_origin(
        &self,
        origin: &str,
        page: &PageRequest,
    ) -> Result<Page<Project>, SourceError> {
        let mut parts = self.plan_team();
        parts.extend(slot_phrase(origin));
        let listed = self.plan_page(Self::narrowed(parts), page).await?;
        read_as(listed, |task| {
            Ok(marked_project(task)?.filter(|project| copied_from(&project.metadata, origin)))
        })
    }

    /// The tasks of `query`: sub-issues of the plan it names, never a plan or a document.
    pub(crate) async fn plan_tasks(
        &self,
        query: &TaskQuery,
        page: &PageRequest,
    ) -> Result<Page<Task>, SourceError> {
        let listed = self.plan_page(self.plan_task_filter(query)?, page).await?;
        Self::plan_task_rows(query, listed)
    }

    /// What `listed`, a page of the issues [`Self::plan_task_filter`] narrows to, holds of
    /// `query`'s tasks: never a plan or a document.
    pub(crate) fn plan_task_rows(
        query: &TaskQuery,
        listed: Page<Task>,
    ) -> Result<Page<Task>, SourceError> {
        read_as(listed, |task| {
            Ok(
                (kind_of(&task)? == IssueKind::Task && Self::confirms(query, &task))
                    .then(|| as_task(task)),
            )
        })
    }

    /// The `issues(filter:)` a listing of `query`'s tasks sends.
    pub(crate) fn plan_task_filter(&self, query: &TaskQuery) -> Result<Value, SourceError> {
        let mut narrowed = query.clone();
        let under = Self::under(&query.project);
        narrowed.project = ProjectFilter::Any;
        let mut parts = match self.issue_filter(&narrowed)? {
            Value::Object(only) if only.contains_key("and") => {
                only["and"].as_array().cloned().unwrap_or_default()
            }
            other => vec![other],
        };
        // A plan's sub-issues are wherever its team is, so a listing of one plan is not narrowed
        // to the configured team.
        if matches!(query.project, ProjectFilter::Is(_)) {
            parts.retain(|part| part.get("team").is_none());
        }
        parts.extend(under);
        parts.retain(|part| part.as_object().is_none_or(|part| !part.is_empty()));
        Ok(Self::narrowed(parts))
    }

    /// [`TaskSource::get_document`](onetaskgraph_plugin_api::TaskSource::get_document).
    pub(crate) async fn plan_document(
        &self,
        id: &NativeId,
    ) -> Result<Option<Document>, SourceError> {
        match self.plan_issue(id).await? {
            Some((task, _, _)) => as_document(task),
            None => Ok(None),
        }
    }

    /// [`TaskSource::query_documents`](onetaskgraph_plugin_api::TaskSource::query_documents).
    pub(crate) async fn plan_documents(
        &self,
        query: &DocumentQuery,
        page: &PageRequest,
    ) -> Result<Page<Document>, SourceError> {
        let mut parts = Vec::new();
        match Self::under(&query.project) {
            Some(under) if matches!(query.project, ProjectFilter::Is(_)) => parts.push(under),
            under => {
                parts.extend(self.plan_team());
                parts.extend(under);
            }
        }
        // Every document's slot names the key, and the parsed slot then tells it from an issue
        // whose prose does.
        parts.extend(slot_phrase(TitleTemplate::METADATA_KEY));
        let listed = self.plan_page(Self::narrowed(parts), page).await?;
        read_as(listed, |task| {
            Ok(as_document(task)?.filter(|document| {
                documents_match(document, &query.labels)
                    && query.text.as_ref().is_none_or(|text| {
                        super::text_holds(&document.title, document.content.as_deref(), text)
                    })
            }))
        })
    }

    /// The documents copied from `origin`.
    pub(crate) async fn plan_documents_by_origin(
        &self,
        origin: &str,
        page: &PageRequest,
    ) -> Result<Page<Document>, SourceError> {
        let mut parts = self.plan_team();
        parts.extend(slot_phrase(origin));
        // Every document's slot names the key, and the parsed slot then tells it from an issue
        // whose prose does.
        parts.extend(slot_phrase(TitleTemplate::METADATA_KEY));
        let listed = self.plan_page(Self::narrowed(parts), page).await?;
        read_as(listed, |task| {
            Ok(as_document(task)?.filter(|document| copied_from(&document.metadata, origin)))
        })
    }

    /// [`TaskSource::write_project`](onetaskgraph_plugin_api::TaskSource::write_project): a plan
    /// issue created in the configured team and project, or the one named rewritten — keeping an
    /// adopted issue's own title and text, with the plan's content in its collapsed block.
    pub(crate) async fn write_plan(
        &self,
        write: &ItemWrite<Project>,
    ) -> Result<NativeId, SourceError> {
        let asked = write.item.metadata.get(ADOPTED_KEY) == Some(&Value::Bool(true));
        let Some(target) = &write.target else {
            if asked {
                return Err(SourceError::Refused {
                    message: format!(
                        "source {} adopts only an issue it holds, and was given none; nothing \
                         was written; next: name the issue with `--into`",
                        self.name
                    ),
                });
            }
            let task = project_task(&write.item, &write.item.id);
            let placement = self.new_plan()?;
            return at(
                placement,
                self.write_task_plain(&ItemWrite {
                    target: None,
                    item: task,
                    depends_on: write.depends_on.clone(),
                }),
            )
            .await;
        };
        let Some((held, placement, _)) = self.plan_issue(target).await? else {
            return Err(self
                .unseen(super::teams::Unseen::Issue, "--into", &target.0)
                .await);
        };
        let adopted = asked || held.metadata.get(ADOPTED_KEY) == Some(&Value::Bool(true));
        if asked
            && held.metadata.contains_key(TaskQuery::ORIGIN_KEY)
            && held.metadata.get(TaskQuery::ORIGIN_KEY)
                != write.item.metadata.get(TaskQuery::ORIGIN_KEY)
        {
            return Err(SourceError::Refused {
                message: format!(
                    "source {} cannot adopt the issue {} into this plan: it already holds the \
                     plan copied from {}; nothing was written; next: copy into another issue, \
                     or with no `--into` to create one",
                    self.name,
                    target.0,
                    held.metadata[TaskQuery::ORIGIN_KEY]
                ),
            });
        }
        let mut task = project_task(&write.item, target);
        if adopted {
            task.title = held.title.clone();
            let own = if held.metadata.get(ADOPTED_KEY) == Some(&Value::Bool(true)) {
                held.content
                    .as_deref()
                    .and_then(|text| split_adopted(text).0)
            } else {
                held.content.clone()
            };
            task.content = adopted_text(own.as_deref(), write.item.content.as_deref());
            task.metadata
                .insert(ADOPTED_KEY.to_owned(), Value::Bool(true));
            // A person's issue keeps its own labels.
            task.labels = held.labels.clone();
        }
        let rewrite = ItemWrite {
            target: Some(target.clone()),
            item: task,
            depends_on: write.depends_on.clone(),
        };
        let written = at(placement, self.write_task_plain(&rewrite));
        // The adopting write is the one write `write_items: own` lets reach a person's issue:
        // after it the issue carries the adoption key, which every later write reads.
        if asked {
            super::write_scope::adopting(target.0.clone(), written).await
        } else {
            written.await
        }
    }

    /// The write a task of a plan is: a sub-issue of its plan issue, in that issue's team.
    pub(crate) async fn write_plan_task(
        &self,
        write: &ItemWrite<Task>,
    ) -> Result<NativeId, SourceError> {
        let placement = self.placement_for(write.item.project.as_ref()).await?;
        at(placement, self.write_task_plain(&task_of_plan(write))).await
    }

    /// The task a document's sub-issue is written as, at its plan's placement: titled through the
    /// title template the write states, else the one the issue it is written over holds, else
    /// its own title alone. One that is not a title template refuses the write before anything
    /// is sent.
    pub(crate) async fn plan_document_write(
        &self,
        write: &ItemWrite<Document>,
    ) -> Result<(ItemWrite<Task>, Placement), SourceError> {
        let refused = |rule: String| SourceError::Refused {
            message: format!(
                "source {} cannot title the document {:?}: {rule}; nothing was written; next: \
                 state one line of text with exactly one `{{{{ title }}}}`",
                self.name, write.item.title
            ),
        };
        let stated = TitleTemplate::from_metadata(&write.item.metadata).map_err(refused)?;
        let placement = self.placement_for(write.item.project.as_ref()).await?;
        let titled = match (stated, &write.target) {
            (Some(stated), _) => stated,
            (None, Some(target)) => {
                let held = self.plan_issue(target).await?;
                TitleTemplate::of_write(
                    &write.item.metadata,
                    held.as_ref().map(|(task, _, _)| &task.metadata),
                )
                .map_err(refused)?
            }
            (None, None) => TitleTemplate::plain(),
        };
        Ok((
            ItemWrite {
                target: write.target.clone(),
                item: document_task(&write.item, &titled),
                depends_on: Vec::new(),
            },
            placement,
        ))
    }

    /// The document `id` with its slot changed by `change` and its text by `compose`, in one
    /// `issueUpdate` carrying the description, and the title beside it when the one its title
    /// template makes is not the issue's own; nothing is sent when neither differs. Answered as
    /// it then reads, or `None` when Linear holds no such document.
    async fn document_rewritten(
        &self,
        id: &NativeId,
        rewrite: impl AsyncFnOnce(
            Option<String>,
            &mut std::collections::BTreeMap<String, Value>,
        ) -> Result<Option<String>, SourceError>,
    ) -> Result<Option<Document>, SourceError> {
        let Some((task, description)) = self.issue_held(id, Read::ForWrite).await? else {
            return Ok(None);
        };
        let Some(held) = title_template(&task.id, &task.metadata)? else {
            return Ok(None);
        };
        let (_, mut slot) = metadata_description(description.clone())?;
        let rewritten = rewrite(description.clone(), &mut slot).await?;
        let titled = TitleTemplate::of_write(&slot, Some(&task.metadata)).map_err(|rule| {
            SourceError::Refused {
                message: format!("{rule}; nothing was written to issue {}", task.id.0),
            }
        })?;
        let title = titled.issue_title(held.reported(&task.title));
        let title = (title != task.title).then_some(title);
        if title.is_none() && rewritten == description {
            return as_document(task);
        }
        let issue = self
            .write_issue_text(&task.id, title.as_deref(), rewritten.as_deref())
            .await?;
        as_document(map_task(
            &issue,
            &self.name,
            &self.statuses,
            self.spelling(),
            self.assignees,
        )?)
    }

    /// One metadata key of a document held as an issue; see [`Self::document_rewritten`].
    pub(crate) async fn set_plan_document_metadata(
        &self,
        id: &NativeId,
        key: &MetadataKey,
        value: &Value,
    ) -> Result<Option<Document>, SourceError> {
        self.document_rewritten(id, async |description, slot| {
            // A slot already holding the value stays as it is spelled, unless in a spelling this
            // source no longer writes.
            if slot.get(key.as_str()) == Some(value) && !superseded(description.as_deref())? {
                return Ok(description);
            }
            slot.insert(key.as_str().to_owned(), value.clone());
            reslotted(description.as_deref(), slot)
        })
        .await
    }

    /// The rendering of a document held as an issue, with its title template when the rendering
    /// states one and its assets uploaded and linked when it carries them; see
    /// [`Self::document_rewritten`].
    pub(crate) async fn set_plan_document_rendering(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &Value,
        assets: Option<&onetaskgraph_plugin_api::AssetWrite>,
        titled: Option<&TitleTemplate>,
    ) -> Result<Option<onetaskgraph_plugin_api::AssetsWritten>, SourceError> {
        let mut served = content.to_owned();
        let written = self
            .document_rewritten(id, async |_, slot| {
                slot.insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
                if let Some(titled) = titled {
                    titled.record(slot);
                }
                if let Some(assets) = assets {
                    self.hold_issue_upload(Some(id), None).await?;
                    let uploads = self.upload_assets(assets).await?;
                    served =
                        onetaskgraph_plugin_api::serve_asset_references(content, slot, &uploads);
                }
                Self::described(Some(&served), slot)
            })
            .await?;
        Ok(
            written.map(|document| onetaskgraph_plugin_api::AssetsWritten {
                id: document.id,
                content: Some(served),
            }),
        )
    }

    /// See [`TaskSource::record_document_titles`](onetaskgraph_plugin_api::TaskSource::record_document_titles):
    /// every issue a listing of this source's documents reaches, open and closed, whose title
    /// `title` fits and whose slot records no title template, sent one `issueUpdate` carrying
    /// its description with that one entry added.
    pub(crate) async fn record_titles(
        &self,
        title: &TitleTemplate,
        except: &[NativeId],
        dry_run: bool,
    ) -> Result<StoredFormMigration, SourceError> {
        let mut migration = StoredFormMigration::default();
        let (before, after) = title.label();
        let mut parts = self.plan_team();
        // Linear folds case here; the template's own exact match then decides each.
        for text in [before.trim(), after.trim()] {
            if !text.is_empty() {
                parts.push(json!({"title": {"containsIgnoreCase": text}}));
            }
        }
        let filter = Self::narrowed(parts);
        let mut cursor: Option<String> = None;
        loop {
            let data = self
                .send(
                    ISSUES,
                    json!({"first": MAX_PAGE_SIZE, "after": cursor, "filter": filter}),
                )
                .await?;
            let listed = connection(&data, "issues", |node| {
                Ok((
                    super::backend_id(node, "id")?.to_owned(),
                    super::str_at(node, "title")?.to_owned(),
                    super::optional_string(node, "description")?,
                ))
            })?;
            for (id, shown, description) in listed.items {
                if title.title_within(&shown).is_none() {
                    continue;
                }
                let id = NativeId(id);
                let recorded = async {
                    let (_, mut slot) = metadata_description(description.clone())?;
                    if title_template(&id, &slot)?.is_some() {
                        return Ok(false);
                    }
                    if except.contains(&id) {
                        return Ok(true);
                    }
                    title.record(&mut slot);
                    let rewritten = reslotted(description.as_deref(), &slot)?;
                    if !dry_run {
                        self.write_description_alone(&id, rewritten.as_deref())
                            .await?;
                    }
                    Ok::<_, SourceError>(true)
                }
                .await;
                let item = MigratedItem::titled_document(id.clone(), shown);
                match recorded {
                    Ok(false) => migration.current += 1,
                    Ok(true) if except.contains(&id) => {}
                    Ok(true) => migration.rewritten.push(item),
                    Err(error) => migration
                        .failed
                        .push(MigrationFailure::new(item, error.to_string())),
                }
            }
            match listed.next {
                Some(next) => cursor = Some(next.0),
                None => return Ok(migration),
            }
        }
    }

    /// Refuse a write naming by hand the reserved key this source keeps itself: the adoption key
    /// `project copy --into` writes.
    pub(crate) fn adoption_key_refused(&self, key: &MetadataKey) -> Option<SourceError> {
        let kept_by = match key.as_str() {
            ADOPTED_KEY => "`project copy --into`",
            _ => return None,
        };
        Some(SourceError::Refused {
            message: format!(
                "the metadata key {key} is this product's own, kept by {kept_by}; nothing was \
                 written; next: choose a key outside the onetaskgraph. namespace",
                key = key.as_str()
            ),
        })
    }

    /// Refuse the title template set by hand on `held`, an issue this source holds as a task or
    /// a plan: the entry makes an issue a document, which one key of its metadata does not decide.
    pub(crate) fn title_key_refused(&self, key: &MetadataKey, held: &Task) -> Option<SourceError> {
        (self.issue_plans() && key.as_str() == TitleTemplate::METADATA_KEY).then(|| {
            SourceError::Refused {
                message: format!(
                    "{} makes an issue a document, and {} is not one; nothing was written; next: \
                     record it with `sources migrate --document-title`",
                    TitleTemplate::METADATA_KEY,
                    held.id
                ),
            }
        })
    }
}

/// `write`, a task's, with no title template among its metadata.
pub(crate) fn task_of_plan(write: &ItemWrite<Task>) -> ItemWrite<Task> {
    let mut write = write.clone();
    untitled(&mut write.item.metadata);
    write
}

/// Whether an item holding `metadata` was copied from `origin`.
fn copied_from(metadata: &std::collections::BTreeMap<String, Value>, origin: &str) -> bool {
    metadata.get(TaskQuery::ORIGIN_KEY).and_then(Value::as_str) == Some(origin)
}

/// Whether `document` satisfies `labels`: a document carries none, as a Linear document carries
/// none.
fn documents_match(document: &Document, labels: &LabelFilter) -> bool {
    let carries = |name: &String| document.labels.iter().any(|label| &label.name == name);
    (labels.any_of.is_empty() || labels.any_of.iter().any(carries))
        && labels.all_of.iter().all(carries)
        && !labels.none_of.iter().any(carries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_adopted_issues_text_splits_at_its_block_and_composes_back() {
        let text =
            adopted_text(Some("A person's own words."), Some("The plan.\n\n## Goal")).unwrap();
        assert_eq!(
            text,
            "A person's own words.\n\n<details>\n<summary>onetaskgraph plan</summary>\n\nThe plan.\n\n## Goal\n\n</details>"
        );
        assert_eq!(
            split_adopted(&text),
            (
                Some("A person's own words.".to_owned()),
                Some("The plan.\n\n## Goal".to_owned())
            )
        );
        let alone = adopted_text(None, Some("Only the plan.")).unwrap();
        assert_eq!(
            split_adopted(&alone),
            (None, Some("Only the plan.".to_owned()))
        );
        assert_eq!(
            split_adopted("No block here."),
            (Some("No block here.".to_owned()), None)
        );
    }
}
