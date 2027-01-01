//! One reading of a project: everything a launch and its review checks read of a plan, taken at
//! one moment.
//!
//! [`Engine::read_project`] asks the source for what may have moved since this host last read the
//! project, and takes the rest from what it held ([`crate::cache::plans`]); a source with no such
//! read is asked with the separate reads every other verb makes. Either way the reading holds
//! what those reads answer. [`Engine::held_project`] answers the last one without asking, and
//! [`Engine::check_reading`] holds reviews to one.
//!
//! What is held is held only while the source's cache is on. A source of this machine's own — a
//! folder of Markdown — is never copied: what this host holds of it is the folder itself.

use std::collections::{BTreeMap, BTreeSet};

use onetaskgraph_plugin_api::{
    DependencyEdge, DependencyEndpoint, DependencyKind, Document, DocumentComment, ItemKind,
    MetadataRecord, NativeId, PageRequest, Project, SourceError, SourceName, Task, WholeOf,
    WholeProject,
};

use super::copy::{Level, forward_edges};
use super::delivery::source_failed;
use super::{Engine, EngineError, Qualified, QualifiedEdge, designators, qualify_endpoint};
use crate::GlobalId;
use crate::attestation::approval_comment::ApprovalComment;
use crate::attestation::{AttestationKind, IMAGE_BOUND_DIGEST, Images, records};
use crate::cache::SourceCache;
use crate::cache::plans::{HeldKey, HeldPlan, HeldRecorded, KnownDigest};
use crate::plan::Unanswered;
use crate::resolve::ResolvedSource;
use crate::template::Sha256Digest;

/// A project as its source holds it at one moment.
///
/// Every record's `version` is absent: a source's change token needs lists this read leaves out.
#[derive(Debug, Clone)]
pub struct ProjectReading {
    /// The project itself.
    pub project: Qualified<Project>,
    /// Every task filed under it, in the source's order.
    pub tasks: Vec<Qualified<Task>>,
    /// Each task's own forward edges, and the project's, by its id.
    pub dependencies: BTreeMap<GlobalId, Vec<DependencyEdge>>,
    /// Every document filed under it, in the source's order.
    pub documents: Vec<Qualified<Document>>,
    /// What a private source could not say of a task, by the task's id: a launch holds that
    /// task back.
    pub unanswered: BTreeMap<GlobalId, Vec<Unanswered>>,
    /// Each item's edges with both ends qualified, what a private source records among them.
    edges: BTreeMap<GlobalId, Vec<QualifiedEdge>>,
    pub(super) comments: BTreeMap<GlobalId, Vec<DocumentComment>>,
    pub(super) images: BTreeMap<GlobalId, Images>,
    pub(super) digests: BTreeMap<GlobalId, Vec<KnownDigest>>,
    /// What adding a comment to each document compares it with.
    pub(super) marks: BTreeMap<GlobalId, serde_json::Value>,
}

impl ProjectReading {
    /// A task's edges with both ends qualified, as
    /// [`Engine::task_dependencies`] answers them: its own, then those a private source records
    /// for it. The project's own for the project's id, and none for any other.
    #[must_use]
    pub fn edges_of(&self, task: &GlobalId) -> Vec<QualifiedEdge> {
        self.edges.get(task).cloned().unwrap_or_default()
    }

    /// Every kind a record here is attested or approved under.
    #[must_use]
    pub fn attestation_kinds(&self) -> BTreeSet<AttestationKind> {
        std::iter::once(&self.project.item.metadata)
            .chain(self.tasks.iter().map(|task| &task.item.metadata))
            .chain(
                self.documents
                    .iter()
                    .map(|document| &document.item.metadata),
            )
            .flat_map(|metadata| records(metadata).into_keys())
            .filter_map(|kind| AttestationKind::new(kind).ok())
            .chain(
                self.comments
                    .values()
                    .flatten()
                    .filter_map(|comment| ApprovalComment::read(&comment.comment.body))
                    .map(|record| record.kind),
            )
            .collect()
    }

    /// The digest an approval of this document is recorded under, or `None` for a document this
    /// project does not hold.
    #[must_use]
    pub fn document_digest(&self, document: &GlobalId) -> Option<Sha256Digest> {
        let held = self.documents.iter().find(|held| held.id == *document)?;
        let read = super::attestation::Read::Document(
            held.item.clone(),
            self.images.get(document).cloned().unwrap_or_default(),
        );
        read.known_digest(
            IMAGE_BOUND_DIGEST,
            &[],
            self.digests.get(document).map_or(&[], Vec::as_slice),
        )
        .map(|known| known.digest)
    }

    /// Of `plan`, as the source called `source` names its records.
    pub(super) fn of(source: &SourceName, plan: HeldPlan) -> Self {
        fn qualified<T>(source: &SourceName, held: BTreeMap<NativeId, T>) -> BTreeMap<GlobalId, T> {
            held.into_iter()
                .map(|(id, held)| (GlobalId::new(source.clone(), id), held))
                .collect()
        }
        let HeldPlan {
            whole,
            images,
            mut edges,
            mut unanswered,
            recorded,
            digests,
        } = plan;
        // Only of a task the project still holds: what was recorded may be older than the rest.
        for (id, recorded) in recorded.into_iter().flatten() {
            if let Some(edges) = edges.get_mut(&id) {
                edges.extend(recorded.edges);
                if !recorded.unanswered.is_empty() {
                    unanswered
                        .entry(id)
                        .or_default()
                        .extend(recorded.unanswered);
                }
            }
        }
        Self {
            project: Qualified {
                id: GlobalId::new(source.clone(), whole.project.id.clone()),
                item: whole.project,
                projected: None,
            },
            tasks: whole
                .tasks
                .into_iter()
                .map(|task| Qualified {
                    id: GlobalId::new(source.clone(), task.id.clone()),
                    item: task,
                    projected: None,
                })
                .collect(),
            documents: whole
                .documents
                .into_iter()
                .map(|document| Qualified {
                    id: GlobalId::new(source.clone(), document.id.clone()),
                    item: document,
                    projected: None,
                })
                .collect(),
            dependencies: qualified(source, whole.edges),
            comments: qualified(source, whole.comments),
            marks: qualified(source, whole.marks),
            unanswered: qualified(source, unanswered),
            edges: qualified(source, edges),
            images: qualified(source, images),
            digests: qualified(source, digests),
        }
    }
}

/// Which sources declared private one reading asks what they record of its tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asking {
    /// Every one that may record an edge the project's own source does not hold.
    EverySource,
    /// None: what the reading is for does not turn on it.
    NoPrivateSource,
}

/// A record of a plan that holds image assets, and where its asset list is read.
fn assets_of(whole: &WholeProject) -> impl Iterator<Item = (MetadataRecord, Record<'_>)> {
    whole
        .tasks
        .iter()
        .map(|task| {
            (
                MetadataRecord::Task,
                (&task.id, &task.content, &task.metadata),
            )
        })
        .chain(whole.documents.iter().map(|document| {
            (
                MetadataRecord::Document,
                (&document.id, &document.content, &document.metadata),
            )
        }))
}

/// A record's id, body and metadata.
type Record<'a> = (
    &'a NativeId,
    &'a Option<String>,
    &'a BTreeMap<String, serde_json::Value>,
);

impl Engine {
    /// Read `project` whole, as its source holds it now. How little is fetched is the store's
    /// affair: on a GitHub board whose cache is on, one request when nothing moved since this
    /// host last read it.
    ///
    /// A project whose members lie in other sources is read as the one project it is; each
    /// member is a project to read on its own.
    ///
    /// # Errors
    ///
    /// [`EngineError::UnknownSource`] for a source nothing configures,
    /// [`EngineError::NoSuchProject`] when the project is not there, and the source's own
    /// failure of any read: a reading is whole or it is none.
    pub async fn read_project(&self, project: &GlobalId) -> Result<ProjectReading, EngineError> {
        self.read_asking(project, Asking::EverySource).await
    }

    /// [`read_project`](Self::read_project), asking of the sources declared private what
    /// `asking` says.
    pub(super) async fn read_asking(
        &self,
        project: &GlobalId,
        asking: Asking,
    ) -> Result<ProjectReading, EngineError> {
        let source = self.built(&project.source)?;
        let held = self
            .holding(&project.source)
            .and_then(|(cache, scope)| cache.held_plan(scope, &project.native));
        let whole = source
            .source()
            .read_whole_project(
                WholeOf::Project(&project.native),
                held.as_ref().map(|held| &held.whole),
            )
            .await
            .map_err(|error| source_failed(source, error))?;
        let whole = match whole {
            Some(whole) => whole,
            None => Box::pin(self.read_separately(source, project)).await?,
        };
        self.reading(source, whole, held, asking).await
    }

    /// The project as this host last read it, asking its source nothing: true then, perhaps not
    /// now. `None` where this host holds no whole reading of it — a source whose cache is off
    /// holds none — while a folder of Markdown is held by this host as it is, and is read.
    ///
    /// # Errors
    ///
    /// [`EngineError::UnknownSource`] for a source nothing configures, and a folder's own
    /// failure to be read.
    pub async fn held_project(
        &self,
        project: &GlobalId,
    ) -> Result<Option<ProjectReading>, EngineError> {
        let source = self.built(&project.source)?;
        if let Some((cache, scope)) = self.holding(&project.source) {
            return Ok(cache
                .held_plan(scope, &project.native)
                // Read for its reviews alone, it does not say what a private source records.
                .filter(|held| held.recorded.is_some())
                .map(|held| ProjectReading::of(&project.source, held)));
        }
        if source.kind() != "local-md" {
            return Ok(None);
        }
        match self.read_project(project).await {
            Ok(reading) => Ok(Some(reading)),
            Err(EngineError::NoSuchProject { .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Read whole the project the document `document` is filed in — in the same one request as
    /// [`read_project`](Self::read_project) where its source can. `None` when it is filed in
    /// none, or its source cannot say by such a read.
    pub(super) async fn read_project_of(
        &self,
        document: &GlobalId,
    ) -> Result<Option<ProjectReading>, EngineError> {
        let source = self.built(&document.source)?;
        let held = self.holding(&document.source).and_then(|(cache, scope)| {
            cache.held_plan(scope, &cache.plan_of(scope, &document.native)?)
        });
        // A document this host holds a plan for is asked after as a member of that plan; one
        // since filed elsewhere is not among what that answers, and is then asked after itself.
        let of = match &held {
            Some(held) => WholeOf::Project(&held.whole.project.id),
            None => WholeOf::Document(&document.native),
        };
        let whole = source
            .source()
            .read_whole_project(of, held.as_ref().map(|held| &held.whole))
            .await
            .map_err(|error| source_failed(source, error))?;
        match whole {
            Some(whole) => Ok(Some(
                self.reading(source, whole, held, Asking::EverySource)
                    .await?,
            )),
            None => Ok(None),
        }
    }

    /// The cache `source` holds plans in, and the scope it holds them under, when its cache is
    /// on.
    pub(super) fn holding(&self, source: &SourceName) -> Option<(&SourceCache, &str)> {
        let cache = self.cache_of(source)?;
        Some((cache, self.scopes.get(source).map_or("", String::as_str)))
    }

    /// `whole`, with what only the engine can answer of it, held for the next read of it.
    async fn reading(
        &self,
        source: &ResolvedSource,
        whole: WholeProject,
        held: Option<HeldPlan>,
        asking: Asking,
    ) -> Result<ProjectReading, EngineError> {
        let name = source.name();
        let (images, digests) = self.carried(source, &whole, held.as_ref()).await?;
        let mut edges = BTreeMap::new();
        let mut unanswered = BTreeMap::new();
        for (id, own) in &whole.edges {
            let mut qualified = Vec::with_capacity(own.len());
            // One per item, because it names each tracker nothing here is configured as once.
            let mut resolving = designators::Resolving::default();
            for edge in own {
                // A far end its own source could not be asked about keeps the edge out, and is
                // what the item's answer is missing.
                if let Some(to) = self.resolve_endpoint(edge.to.clone(), &mut resolving).await {
                    qualified.push(QualifiedEdge {
                        from: qualify_endpoint(name, edge.from.clone()),
                        to: qualify_endpoint(name, to),
                        kind: edge.kind,
                    });
                }
            }
            if let Some(failure) = resolving.failed.pop() {
                return Err(EngineError::SourceFailed {
                    name: failure.source.to_string(),
                    error: failure.error,
                });
            }
            edges.insert(id.clone(), qualified);
            if !resolving.unanswered.is_empty() {
                unanswered.insert(id.clone(), resolving.unanswered);
            }
        }
        let recorded = self.recorded(name, &whole, held.as_ref(), asking).await?;
        let plan = HeldPlan {
            whole,
            images,
            edges,
            unanswered,
            recorded,
            digests,
        };
        if let Some((cache, scope)) = self.holding(name)
            && held.as_ref() != Some(&plan)
        {
            cache.hold_plan(scope, plan.clone());
        }
        Ok(ProjectReading::of(name, plan))
    }

    /// What the sources declared private record of each task of `whole` a copy may have kept an
    /// edge of on their side — asked now, or what `held` last learned of them.
    async fn recorded(
        &self,
        name: &SourceName,
        whole: &WholeProject,
        held: Option<&HeldPlan>,
        asking: Asking,
    ) -> Result<Option<BTreeMap<NativeId, HeldRecorded>>, EngineError> {
        let asked_of: Vec<GlobalId> = whole
            .tasks
            .iter()
            .filter(|task| self.reads_recorded_for(name, task))
            .map(|task| GlobalId::new(name.clone(), task.id.clone()))
            .collect();
        if asked_of.is_empty() || self.recording_sources(name).is_empty() {
            return Ok(Some(BTreeMap::new()));
        }
        if asking == Asking::NoPrivateSource {
            return Ok(held.and_then(|held| held.recorded.clone()));
        }
        let answers = self.recorded_for_each(name, &asked_of).await?;
        let end = |id: &GlobalId| {
            DependencyEndpoint::new(id.to_string(), ItemKind::Task)
                .expect("a qualified id is a valid endpoint")
        };
        Ok(Some(
            asked_of
                .into_iter()
                .zip(answers)
                .map(|(near, answer)| {
                    let edges = answer
                        .prerequisites
                        .iter()
                        .map(|far| QualifiedEdge {
                            from: qualify_endpoint(name, end(&near)),
                            to: qualify_endpoint(name, end(far)),
                            kind: DependencyKind::Blocks,
                        })
                        .collect();
                    let unanswered = answer
                        .unanswered
                        .into_iter()
                        .map(Unanswered::Source)
                        .collect();
                    (near.native, HeldRecorded { edges, unanswered })
                })
                .collect(),
        ))
    }

    /// The images of every record of `whole`, and the digests already taken of each: those of
    /// `held` for a record whose body is the one held, and otherwise read, and none.
    async fn carried(
        &self,
        source: &ResolvedSource,
        whole: &WholeProject,
        held: Option<&HeldPlan>,
    ) -> Result<
        (
            BTreeMap<NativeId, Images>,
            BTreeMap<NativeId, Vec<KnownDigest>>,
        ),
        EngineError,
    > {
        let known: BTreeMap<&NativeId, Record<'_>> = held
            .iter()
            .flat_map(|held| assets_of(&held.whole))
            .map(|(_, record)| (record.0, record))
            .collect();
        let mut images = BTreeMap::new();
        let mut digests = BTreeMap::new();
        let mut keep = |id: &NativeId| {
            if let Some(taken) = held.and_then(|held| held.digests.get(id)) {
                digests.insert(id.clone(), taken.clone());
            }
        };
        if held.is_some_and(|held| held.whole.project.content == whole.project.content) {
            keep(&whole.project.id);
        }
        for (kind, record @ (id, content, metadata)) in assets_of(whole) {
            let was = known.get(id);
            if was.is_some_and(|was| was.1 == content) {
                keep(id);
            }
            let carried = held
                .filter(|_| was == Some(&record))
                .and_then(|held| held.images.get(id));
            let found = match carried {
                Some(carried) => carried.clone(),
                None => {
                    self.images_of(source, id, Some(kind), content.as_deref(), metadata)
                        .await?
                }
            };
            images.insert(id.clone(), found);
        }
        Ok((images, digests))
    }

    /// Keep `digests`, newly taken of `reading`'s records, where this host holds that reading.
    pub(super) fn keep_digests(
        &self,
        reading: &ProjectReading,
        digests: BTreeMap<GlobalId, Vec<KnownDigest>>,
    ) {
        let project = &reading.project;
        let Some((cache, scope)) = self.holding(&project.id.source) else {
            return;
        };
        let Some(mut held) = cache.held_plan(scope, &project.id.native) else {
            return;
        };
        let bodies: BTreeMap<&NativeId, &Option<String>> =
            std::iter::once((&project.id.native, &project.item.content))
                .chain(
                    reading
                        .tasks
                        .iter()
                        .map(|task| (&task.id.native, &task.item.content)),
                )
                .chain(
                    reading
                        .documents
                        .iter()
                        .map(|document| (&document.id.native, &document.item.content)),
                )
                .collect();
        let was = held.digests.clone();
        for (id, content) in std::iter::once((&held.whole.project.id, &held.whole.project.content))
            .chain(assets_of(&held.whole).map(|(_, (id, content, _))| (id, content)))
        {
            // Another process may have read the project since: a digest is kept only beside the
            // very body it was taken of.
            let of = GlobalId::new(project.id.source.clone(), id.clone());
            if bodies.get(id) == Some(&content)
                && let Some(taken) = digests.get(&of)
            {
                held.digests.insert(id.clone(), taken.clone());
            }
        }
        if held.digests != was {
            cache.hold_plan(scope, held);
        }
    }

    /// Change what this host holds of the comments on `document`, when it holds its plan: what
    /// recording an approval there, or undoing one, leaves it holding.
    pub(super) fn recommented(
        &self,
        document: &GlobalId,
        change: impl FnOnce(&mut Vec<DocumentComment>),
    ) {
        let Some((cache, scope)) = self.holding(&document.source) else {
            return;
        };
        let Some(mut held) = cache
            .plan_of(scope, &document.native)
            .and_then(|project| cache.held_plan(scope, &project))
        else {
            return;
        };
        if let Some(comments) = held.whole.comments.get_mut(&document.native) {
            change(comments);
            cache.hold_plan(scope, held);
        }
    }

    /// Hold what `key`, given for `document`, was made of.
    pub(super) fn hold_key(
        &self,
        document: &GlobalId,
        key: &crate::attestation::approval::ApprovalKey,
        digest: Sha256Digest,
        mark: Option<serde_json::Value>,
    ) {
        if let Some((cache, scope)) = self.holding(&document.source) {
            cache.hold_key(scope, &document.native, key, &HeldKey { digest, mark });
        }
    }

    /// `project` by the separate reads every other verb makes.
    async fn read_separately(
        &self,
        source: &ResolvedSource,
        project: &GlobalId,
    ) -> Result<WholeProject, EngineError> {
        let failed = |error| source_failed(source, error);
        let mut held = source
            .source()
            .get_project(&project.native)
            .await
            .map_err(failed)?
            .ok_or_else(|| EngineError::NoSuchProject {
                id: project.to_string(),
            })?;
        held.version = None;
        let tasks: Vec<Task> = self
            .project_member_tasks(project, "as one reading")
            .await?
            .into_iter()
            .map(|task| Task {
                version: None,
                ..task.item
            })
            .collect();
        let documents: Vec<Document> = self
            .project_documents(project)
            .await?
            .into_iter()
            .map(|document| Document {
                version: None,
                ..document.item
            })
            .collect();
        let mut edges = BTreeMap::new();
        edges.insert(
            held.id.clone(),
            forward_edges(source, &held.id, Level::Project).await?,
        );
        for task in &tasks {
            edges.insert(
                task.id.clone(),
                forward_edges(source, &task.id, Level::Task).await?,
            );
        }
        let comments = self.every_document_comment(source, &documents).await?;
        Ok(WholeProject {
            project: held,
            tasks,
            documents,
            edges,
            comments,
            marks: BTreeMap::new(),
            context: serde_json::Value::Null,
        })
    }

    /// Every comment on each of `documents`, a page of every one still unfinished at a time.
    async fn every_document_comment(
        &self,
        source: &ResolvedSource,
        documents: &[Document],
    ) -> Result<BTreeMap<NativeId, Vec<DocumentComment>>, EngineError> {
        let mut comments: BTreeMap<NativeId, Vec<DocumentComment>> = documents
            .iter()
            .map(|document| (document.id.clone(), Vec::new()))
            .collect();
        if !source.source().keeps_document_comments() {
            return Ok(comments);
        }
        let failed = |error| source_failed(source, error);
        let mut pending: Vec<(NativeId, PageRequest)> = documents
            .iter()
            .map(|document| {
                (
                    document.id.clone(),
                    PageRequest {
                        cursor: None,
                        limit: 100,
                    },
                )
            })
            .collect();
        while !pending.is_empty() {
            let answers = source
                .source()
                .document_comments_many(&pending)
                .await
                .map_err(failed)?;
            if answers.len() != pending.len() {
                return Err(failed(SourceError::Malformed {
                    message: "batched document comments did not answer every input".into(),
                }));
            }
            let mut next = Vec::new();
            for ((id, page), answer) in pending.into_iter().zip(answers) {
                let answer = answer.ok_or_else(|| EngineError::NoSuchDocument {
                    id: GlobalId::new(source.name().clone(), id.clone()).to_string(),
                })?;
                super::fetch::fits(answer.items.len(), page.limit).map_err(failed)?;
                super::fetch::unrepeated(
                    answer.next.as_ref(),
                    page.cursor.as_ref(),
                    "document comments for an attestation check",
                )
                .map_err(failed)?;
                comments.entry(id.clone()).or_default().extend(answer.items);
                if answer.next.is_some() {
                    next.push((
                        id,
                        PageRequest {
                            cursor: answer.next,
                            limit: page.limit,
                        },
                    ));
                }
            }
            pending = next;
        }
        Ok(comments)
    }
}
