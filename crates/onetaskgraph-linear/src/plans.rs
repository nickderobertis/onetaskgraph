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
//! - **Its tasks are its sub-issues**, which carry no marker, and **a document is a sub-issue whose
//!   title begins [`DESIGN_TITLE_PREFIX`]** and carries no kind marker — the title is the
//!   discriminator, read first, exactly as the board reads it.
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
    NativeId, Page, PageRequest, Project, ProjectFilter, ProjectQuery, SourceError, Task,
    TaskQuery,
};
use serde_json::{Value, json};

use super::{ISSUE, ISSUES, LinearSource, MAX_PAGE_SIZE, connection, map_task, slot_phrase};

/// What a document's issue title begins with, as `github-projects` spells it.
pub const DESIGN_TITLE_PREFIX: &str = "DESIGN: ";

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
    /// titled `DESIGN: <title>`.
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

/// The kind `task` — an issue as a task read reads it — is: a title beginning the design prefix
/// first, then the project marker, and everything else a task.
pub(crate) fn kind_of(task: &Task) -> IssueKind {
    kind_by(&task.title, &task.metadata)
}

/// [`kind_of`] an issue titled `title` whose slot holds `metadata`.
pub(crate) fn kind_by(
    title: &str,
    metadata: &std::collections::BTreeMap<String, Value>,
) -> IssueKind {
    if title.starts_with(DESIGN_TITLE_PREFIX) {
        IssueKind::Document
    } else if metadata.get(ItemKind::METADATA_KEY).and_then(Value::as_str)
        == Some(ItemKind::Project.marker())
    {
        IssueKind::Project
    } else {
        IssueKind::Task
    }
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

/// The issue `task` read as a document, or `None` when its title does not begin the design
/// prefix.
pub(crate) fn as_document(task: Task) -> Option<Document> {
    let title = task.title.strip_prefix(DESIGN_TITLE_PREFIX)?.to_owned();
    let mut metadata = task.metadata;
    metadata.remove(ItemKind::METADATA_KEY);
    metadata.remove(ADOPTED_KEY);
    Some(Document {
        version: task.version,
        id: task.id,
        title,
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
    })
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

/// `document`, the task its sub-issue is written as: its title behind the design prefix and no
/// kind marker, because nothing may point at a document.
pub(crate) fn document_task(document: &Document) -> Task {
    let mut metadata = document.metadata.clone();
    metadata.remove(ItemKind::METADATA_KEY);
    Task {
        version: None,
        id: document.id.clone(),
        key: None,
        title: format!("{DESIGN_TITLE_PREFIX}{}", document.title),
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
        Ok(self
            .plan_issue(id)
            .await?
            .filter(|(task, _, _)| kind_of(task) != IssueKind::Document)
            .map(|(task, _, _)| as_project(task)))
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
        Ok(Page {
            items: listed
                .items
                .into_iter()
                .filter(|task| kind_of(task) == IssueKind::Project)
                .map(as_project)
                .filter(|project| {
                    (query.statuses.is_empty() || query.statuses.contains(&project.status.category))
                        && query.text.as_ref().is_none_or(|text| {
                            super::text_holds(&project.title, project.content.as_deref(), text)
                        })
                })
                .collect(),
            next: listed.next,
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
        Ok(Page {
            items: listed
                .items
                .into_iter()
                .filter(|task| kind_of(task) == IssueKind::Project)
                .map(as_project)
                .filter(|project| {
                    project
                        .metadata
                        .get(TaskQuery::ORIGIN_KEY)
                        .and_then(Value::as_str)
                        == Some(origin)
                })
                .collect(),
            next: listed.next,
        })
    }

    /// The tasks of `query`: sub-issues of the plan it names, never a plan or a document.
    pub(crate) async fn plan_tasks(
        &self,
        query: &TaskQuery,
        page: &PageRequest,
    ) -> Result<Page<Task>, SourceError> {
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
        let listed = self.plan_page(Self::narrowed(parts), page).await?;
        Ok(Page {
            items: listed
                .items
                .into_iter()
                .filter(|task| kind_of(task) == IssueKind::Task)
                .filter(|task| Self::confirms(query, task))
                .map(as_task)
                .collect(),
            next: listed.next,
        })
    }

    /// [`TaskSource::get_document`](onetaskgraph_plugin_api::TaskSource::get_document).
    pub(crate) async fn plan_document(
        &self,
        id: &NativeId,
    ) -> Result<Option<Document>, SourceError> {
        Ok(self
            .plan_issue(id)
            .await?
            .and_then(|(task, _, _)| as_document(task)))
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
        parts.push(json!({"title": {"containsIgnoreCase": DESIGN_TITLE_PREFIX.trim_end()}}));
        let listed = self.plan_page(Self::narrowed(parts), page).await?;
        Ok(Page {
            items: listed
                .items
                .into_iter()
                .filter_map(as_document)
                .filter(|document| {
                    documents_match(document, &query.labels)
                        && query.text.as_ref().is_none_or(|text| {
                            super::text_holds(&document.title, document.content.as_deref(), text)
                        })
                })
                .collect(),
            next: listed.next,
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
        parts.push(json!({"title": {"containsIgnoreCase": DESIGN_TITLE_PREFIX.trim_end()}}));
        let listed = self.plan_page(Self::narrowed(parts), page).await?;
        Ok(Page {
            items: listed
                .items
                .into_iter()
                .filter_map(as_document)
                .filter(|document| {
                    document
                        .metadata
                        .get(TaskQuery::ORIGIN_KEY)
                        .and_then(Value::as_str)
                        == Some(origin)
                })
                .collect(),
            next: listed.next,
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
        at(placement, self.write_task_plain(write)).await
    }

    /// The task a document's sub-issue is written as, at its plan's placement.
    pub(crate) async fn plan_document_write(
        &self,
        write: &ItemWrite<Document>,
    ) -> Result<(ItemWrite<Task>, Placement), SourceError> {
        let placement = self.placement_for(write.item.project.as_ref()).await?;
        Ok((
            ItemWrite {
                target: write.target.clone(),
                item: document_task(&write.item),
                depends_on: Vec::new(),
            },
            placement,
        ))
    }

    /// Refuse a write naming by hand a reserved key this source keeps itself: the adoption key
    /// `project copy --into` writes, and the ownership key `write_items: own` writes.
    pub(crate) fn adoption_key_refused(&self, key: &MetadataKey) -> Option<SourceError> {
        let kept_by = match key.as_str() {
            ADOPTED_KEY => "`project copy --into`",
            super::write_scope::OWNED_KEY => "a source configured with `write_items: own`",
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
