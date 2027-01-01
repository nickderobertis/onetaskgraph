//! Recording and checking attestations: the engine's half of [`crate::attestation`].
//!
//! Recording one is one read of the item — what its digest is computed over, and the version
//! `if_version` is held to — then one narrow metadata write of the whole
//! `onetaskgraph.attestations` entry, through the same seam `metadata set` writes through, so
//! a public write is screened exactly as that one is. A document's write takes the read rather
//! than reading again. Checking one is the read alone. A task's or a project's own forward
//! edges are read beside it. Version 3 reads only destination-local endpoint identities,
//! reusing the member listing for a project check.
//! Versions 1 and 2 retain their frozen lineage and withheld-root lookup behavior.

use onetaskgraph_plugin_api::{
    DependencyEdge, Document, ItemKind, MetadataKey, MetadataMatch, MetadataRecord, Repository,
    SourceName, Task,
};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

use super::copy::{Level, forward_edges};
use super::delivery::source_failed;
use super::dependents::could_not_answer;
use super::reading::Asking;
use super::{
    Engine, EngineError, Filters, Paging, ProjectReading, ProjectRequest, ProjectSelector,
    TaskRequest,
};
use crate::GlobalId;
use crate::attestation::{
    Attestation, AttestationCheck, AttestationKind, AttestationLabel, AttestationNote, Attested,
    Authored, AuthoredEdge, FarEnd, GraphIdentity, IMAGE_BOUND_DIGEST, Images,
    ProjectAttestationBatch, ProjectAttestationCheck, ProjectRecordCheck, TaskAttestationCheck,
    TaskCheckFilter, TaskContentDigest, VISIBLE_GRAPH_DIGEST, bound_digest_at, check_bound,
    content_digest, digest_beside, now, record_of, records,
};
use crate::cache::plans::KnownDigest;
use crate::config::SourceVisibility;
use crate::resolve::ResolvedSource;
use crate::template::Sha256Digest;

/// One attestation to record.
#[derive(Debug, Clone, PartialEq)]
pub struct AttestRequest {
    /// The item to record it on.
    pub id: GlobalId,
    /// Its kind: a record of this kind the item already holds is replaced.
    pub kind: AttestationKind,
    /// Who attests, as the caller labels them.
    pub by: AttestationLabel,
    /// The fingerprint of the bar the content is cleared against.
    pub bar: AttestationLabel,
    /// Caller-owned metadata keys to leave out of the digest.
    pub excludes: Vec<MetadataKey>,
    /// What the attester adds, if anything.
    pub note: Option<AttestationNote>,
    /// Record it only while the item is at this version: the read it is composed from is
    /// refused, writing nothing, when it answers another.
    pub if_version: Option<String>,
}

/// Which released dependency identity a read needs.
#[derive(Clone)]
enum Identity {
    Visible,
    Legacy,
    Recorded(AttestationKind),
    RecordedMany(Vec<AttestationKind>),
}

/// What a task, a project or a document holds that the digest reads.
pub(super) struct Held {
    title: String,
    content: Option<String>,
    repositories: Vec<Repository>,
    metadata: std::collections::BTreeMap<String, Value>,
    version: Option<String>,
}

pub(super) enum GraphEdges {
    Resolved(Vec<AuthoredEdge>),
    Ambiguous,
}

/// What one check or one copy holds of the far ends its reviews' dependency edges name: every
/// item the operation has already read, seeded as it reads them, and every endpoint it has
/// fetched since — each by its source, its kind and its id there, so one is reused only as
/// exactly that item. A miss is fetched once, in a batch where the source reads several tasks
/// together, and held for the rest of the operation; nothing outlives it.
#[derive(Default)]
pub(super) struct Endpoints {
    /// The forward edges and the images a reading already holds of each item.
    read: HashMap<(ItemKind, GlobalId), (Vec<DependencyEdge>, Images)>,
    held: HashMap<(ItemKind, GlobalId), Endpoint>,
}

/// One far end, as the operation found it.
#[derive(Clone)]
enum Endpoint {
    /// No configured source is named by its id.
    Unconfigured,
    /// Its source holds no such item.
    Missing,
    /// Its metadata, as read.
    Held(std::collections::BTreeMap<String, Value>),
}

impl Endpoints {
    /// Hold `metadata` as what the item `id` of `kind` was read with.
    pub(super) fn seed(
        &mut self,
        kind: ItemKind,
        id: &GlobalId,
        metadata: &std::collections::BTreeMap<String, Value>,
    ) {
        self.held
            .insert((kind, id.clone()), Endpoint::Held(metadata.clone()));
    }
}

/// Whether digest `version` names dependency endpoints by their destination-local graph
/// identities: version 3, and version 4, which is version 3 binding images too.
fn visible_graph(version: u32) -> bool {
    version == VISIBLE_GRAPH_DIGEST || version == IMAGE_BOUND_DIGEST
}

/// The qualified id an edge out of `near` names its far end by, when it names a configured
/// item at all: an opaque far end, or one spelled with no source, names none.
fn far_id(near: &SourceName, edge: &DependencyEdge) -> Option<GlobalId> {
    if edge.to.designator().is_some() {
        return None;
    }
    let spelled = if edge.to.is_native() {
        format!("{near}:{}", edge.to.id())
    } else {
        edge.to.id().to_owned()
    };
    spelled.parse().ok()
}

/// One item as the digest needs it: a task or a project with its own forward edges, or a
/// document — which has none, and whose write takes this read rather than reading again.
pub(super) enum Read {
    /// A task or a project.
    Work {
        held: Held,
        edges: GraphEdges,
        legacy_edges: Vec<AuthoredEdge>,
        images: Images,
    },
    /// A document, as it was read, with the images it holds.
    Document(Document, Images),
}

impl Read {
    pub(super) fn metadata(&self) -> &std::collections::BTreeMap<String, Value> {
        match self {
            Self::Work { held, .. } => &held.metadata,
            Self::Document(document, _) => &document.metadata,
        }
    }

    fn version(&self) -> Option<&str> {
        match self {
            Self::Work { held, .. } => held.version.as_deref(),
            Self::Document(document, _) => document.version.as_deref(),
        }
    }

    /// The version-1 digest, over the raw body: what `task digest` answers.
    pub(super) fn digest(&self, excludes: &[MetadataKey]) -> Sha256Digest {
        content_digest(&self.authored_at(crate::attestation::RAW_DIGEST), excludes)
    }

    /// The digest under `version`, or `None` for one this release does not implement — and for
    /// a graph-identity version over endpoints two of which carry one identity.
    pub(super) fn digest_at(&self, version: u32, excludes: &[MetadataKey]) -> Option<Sha256Digest> {
        if visible_graph(version) && self.ambiguous() {
            return None;
        }
        bound_digest_at(version, &self.authored_at(version), excludes, self.images())
    }

    /// [`digest_at`](Self::digest_at), taken from `known` where one was already taken of this
    /// very body beside everything else it covers as it stands.
    pub(super) fn known_digest(
        &self,
        version: u32,
        excludes: &[MetadataKey],
        known: &[KnownDigest],
    ) -> Option<KnownDigest> {
        if visible_graph(version) && self.ambiguous() {
            return None;
        }
        let beside = digest_beside(version, &self.authored_at(version), excludes, self.images());
        let taken = known.iter().find(|taken| {
            taken.version == version && taken.excludes == excludes && taken.beside == beside
        });
        match taken {
            Some(taken) => Some(taken.clone()),
            None => Some(KnownDigest {
                version,
                excludes: excludes.to_vec(),
                beside,
                digest: self.digest_at(version, excludes)?,
            }),
        }
    }

    /// The images the item holds, and where it serves them.
    fn images(&self) -> &Images {
        match self {
            Self::Work { images, .. } | Self::Document(_, images) => images,
        }
    }

    /// Whether the item's content references a local image, which a record predating image
    /// binding cannot speak for.
    pub(super) fn references_images(&self) -> bool {
        let content = match self {
            Self::Work { held, .. } => held.content.as_deref(),
            Self::Document(document, _) => document.content.as_deref(),
        };
        !self.images().references(content).is_empty()
    }

    fn ambiguous(&self) -> bool {
        matches!(
            self,
            Self::Work {
                edges: GraphEdges::Ambiguous,
                ..
            }
        )
    }

    fn authored_at(&self, version: u32) -> Authored<'_> {
        match self {
            Self::Work {
                held,
                edges,
                legacy_edges,
                ..
            } => Authored {
                title: &held.title,
                content: held.content.as_deref(),
                repositories: &held.repositories,
                metadata: &held.metadata,
                depends_on: if visible_graph(version) {
                    match edges {
                        GraphEdges::Resolved(edges) => edges.clone(),
                        GraphEdges::Ambiguous => Vec::new(),
                    }
                } else {
                    legacy_edges.clone()
                },
            },
            Self::Document(document, _) => Authored {
                title: &document.title,
                content: document.content.as_deref(),
                repositories: &document.repositories,
                metadata: &document.metadata,
                depends_on: Vec::new(),
            },
        }
    }
}

impl Engine {
    /// Record one attestation on one task, project or document, replacing the record of its
    /// kind the item holds; every other kind's record is left as it was.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::UnknownSource`] for a source nothing configures,
    /// [`EngineError::MetadataNotWritable`] for one with no write side,
    /// [`EngineError::NoSuchTask`], [`EngineError::NoSuchProject`] or
    /// [`EngineError::NoSuchDocument`] when the item is not there,
    /// [`EngineError::VersionMoved`] when `if_version` is not the version the item is at, and
    /// every refusal a narrow metadata write can answer — the public boundary's among them.
    pub async fn attest(
        &self,
        record: MetadataRecord,
        request: &AttestRequest,
    ) -> Result<Attested, EngineError> {
        let id = &request.id;
        let source = self.metadata_writable(id, record)?;
        let mut read = self
            .read_authored(source, record, id, Identity::Visible)
            .await?;
        if let Some(expected) = &request.if_version {
            let at = read.version().unwrap_or_default().to_owned();
            if source.source().order_versions(&at, expected) != Some(std::cmp::Ordering::Equal) {
                return Err(EngineError::VersionMoved {
                    id: id.to_string(),
                    expected: expected.clone(),
                    held: Box::new(crate::cache::WriteResult {
                        version: Some(at.clone()),
                        parts: None,
                        status: None,
                        priority: None,
                    }),
                    found: at,
                });
            }
        }
        // Held to its version first, so a stale one is refused before anything is written. A
        // write that sanitises the task as stored would otherwise replace the very text the
        // digest is taken over, leaving the record void the moment it lands: that is done
        // first, and the task read again as it then stands.
        if record == MetadataRecord::Task && self.sanitise_stored_task(source, id).await? {
            read = self
                .read_authored(source, record, id, Identity::Visible)
                .await?;
        }
        let mut excludes = request.excludes.clone();
        excludes.sort();
        excludes.dedup();
        let attestation = Attestation {
            kind: request.kind.clone(),
            by: request.by.clone(),
            at: now(),
            content_digest: read
                .digest_at(IMAGE_BOUND_DIGEST, &excludes)
                .ok_or_else(|| {
                    source_failed(
                        source,
                        onetaskgraph_plugin_api::SourceError::Malformed {
                            message: "multiple dependency endpoints carry one graph identity"
                                .to_owned(),
                        },
                    )
                })?,
            digest_version: IMAGE_BOUND_DIGEST,
            bar: request.bar.clone(),
            note: request.note.clone(),
            excludes,
        };
        let mut entries: serde_json::Map<String, Value> =
            records(read.metadata()).into_iter().collect();
        entries.insert(request.kind.as_str().to_owned(), attestation.to_value());
        let key = MetadataKey::attestations();
        let value = Value::Object(entries);
        let set = match read {
            Read::Document(document, _) => {
                self.set_read_document_metadata(source, id, &key, &value, &document)
                    .await?
            }
            Read::Work { .. } if record == MetadataRecord::Project => {
                self.set_project_metadata(id, &key, &value).await?
            }
            Read::Work { .. } => self.set_task_metadata(id, &key, &value).await?,
        };
        // The record is what the source holds after the write — screening may have rewritten
        // a label on its way — and a write answering a record of another kind, or none this
        // product can read, is the source misanswering.
        let mut held = std::collections::BTreeMap::new();
        held.insert(MetadataKey::ATTESTATIONS_KEY.to_owned(), set.value);
        let record = record_of(&held, &request.kind)
            // Screening may rewrite a label — who attested, the bar, the note — and nothing
            // else: every other member must read back as it was written.
            .filter(|held| {
                held.content_digest == attestation.content_digest
                    && held.digest_version == attestation.digest_version
                    && held.at == attestation.at
                    && held.excludes == attestation.excludes
            })
            .ok_or_else(|| {
                source_failed(
                    source,
                    onetaskgraph_plugin_api::SourceError::Malformed {
                        message: format!(
                            "the record {id} it answered the write with does not hold the {} \
                             attestation it was just written",
                            request.kind
                        ),
                    },
                )
            })?;
        Ok(Attested {
            id: id.clone(),
            record,
        })
    }

    /// The frozen version-1 digest of one task's authored content, with caller-owned metadata
    /// keys in `excludes` left out. Current attestations use version 3. Reads the task and its
    /// own forward edges; nothing is written.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::UnknownSource`] for a source nothing configures,
    /// [`EngineError::NoSuchTask`] when the task is not there, and
    /// [`EngineError::SourceFailed`] when a read fails.
    pub async fn task_content_digest(
        &self,
        id: &GlobalId,
        excludes: &[MetadataKey],
    ) -> Result<TaskContentDigest, EngineError> {
        let source = self.built(&id.source)?;
        let read = self
            .read_authored(source, MetadataRecord::Task, id, Identity::Legacy)
            .await?;
        let mut excludes = excludes.to_vec();
        excludes.sort();
        excludes.dedup();
        Ok(TaskContentDigest {
            id: id.clone(),
            content_digest: read.digest(&excludes),
            excludes,
        })
    }

    /// Check one kind of attestation on one task, project or document: `valid` when its
    /// record's content is the item's and — when `bar` is given — its bar is `bar`.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::UnknownSource`] for a source nothing configures,
    /// [`EngineError::NoDocuments`] for a document of a source holding none,
    /// [`EngineError::NoSuchTask`], [`EngineError::NoSuchProject`] or
    /// [`EngineError::NoSuchDocument`] when the item is not there, and
    /// [`EngineError::SourceFailed`] when a read fails.
    pub async fn check_attestation(
        &self,
        record: MetadataRecord,
        id: &GlobalId,
        kind: &AttestationKind,
        bar: Option<&AttestationLabel>,
    ) -> Result<AttestationCheck, EngineError> {
        let source = self.built(&id.source)?;
        if record == MetadataRecord::Document
            && !source.source().capabilities().documents.is_native()
        {
            return Err(EngineError::NoDocuments {
                name: source.name().to_string(),
                kind: source.kind().to_owned(),
            });
        }
        let read = self
            .read_authored(source, record, id, Identity::Recorded(kind.clone()))
            .await?;
        // An approval a hosted document holds is a comment on it, never in its body, and
        // answers before any record its body holds.
        let commented =
            if record == MetadataRecord::Document && source.source().keeps_document_comments() {
                self.comment_record(source, id, kind).await?
            } else {
                None
            };
        Ok(check_bound(
            kind,
            commented.or_else(|| record_of(read.metadata(), kind)),
            |version, excludes| read.digest_at(version, excludes),
            read.references_images(),
            bar,
        ))
    }

    /// Check one kind of attestation on every task filed under one project, in the order the
    /// source lists them.
    ///
    /// # Errors
    ///
    /// As [`check_attestation`](Self::check_attestation), and
    /// [`EngineError::SourceRefused`] when the project's tasks cannot be listed whole.
    pub async fn check_project_attestations(
        &self,
        project: &GlobalId,
        kind: &AttestationKind,
        bar: Option<&AttestationLabel>,
    ) -> Result<ProjectAttestationCheck, EngineError> {
        self.check_project_attestations_filtered(project, kind, bar, &TaskCheckFilter::default())
            .await
    }

    /// [`check_project_attestations`](Self::check_project_attestations), answering only the
    /// tasks `filter` keeps, in the order the source lists them. A task its status leaves out is
    /// not read for its record at all; one its check state leaves out is checked and dropped.
    ///
    /// # Errors
    ///
    /// As [`check_project_attestations`](Self::check_project_attestations).
    pub async fn check_project_attestations_filtered(
        &self,
        project: &GlobalId,
        kind: &AttestationKind,
        bar: Option<&AttestationLabel>,
        filter: &TaskCheckFilter,
    ) -> Result<ProjectAttestationCheck, EngineError> {
        let source = self.built(&project.source)?;
        let held = source
            .source()
            .get_project(&project.native)
            .await
            .map_err(|error| source_failed(source, error))?
            .ok_or_else(|| EngineError::NoSuchProject {
                id: project.to_string(),
            })?;
        let listed = self
            .project_member_tasks(project, "for an attestation check")
            .await?;
        let mut identities = HashMap::new();
        let needs_identities = listed.iter().any(|task| {
            filter.keeps_status(task.item.status.category)
                && record_of(&task.item.metadata, kind)
                    .is_some_and(|record| visible_graph(record.digest_version))
        });
        if needs_identities {
            for task in &listed {
                identities.insert(
                    (ItemKind::Task, task.id.clone()),
                    crate::attestation::graph_identity(&task.item.metadata).map_err(|message| {
                        source_failed(
                            source,
                            onetaskgraph_plugin_api::SourceError::Malformed { message },
                        )
                    })?,
                );
            }
        }
        let mut endpoints = Endpoints::default();
        endpoints.seed(ItemKind::Project, project, &held.metadata);
        for task in &listed {
            endpoints.seed(ItemKind::Task, &task.id, &task.item.metadata);
        }
        let mut tasks = Vec::with_capacity(listed.len());
        for task in listed {
            if !filter.keeps_status(task.item.status.category) {
                continue;
            }
            let read = self
                .authored_from(
                    source,
                    &task.id,
                    ItemKind::Task,
                    Held {
                        title: task.item.title,
                        content: task.item.content,
                        repositories: task.item.repositories,
                        metadata: task.item.metadata,
                        version: task.item.version,
                    },
                    Identity::Recorded(kind.clone()),
                    (&mut identities, &mut endpoints),
                )
                .await?;
            let checked = check_bound(
                kind,
                record_of(read.metadata(), kind),
                |version, excludes| read.digest_at(version, excludes),
                read.references_images(),
                bar,
            );
            if filter.keeps_state(checked.state) {
                tasks.push(TaskAttestationCheck {
                    id: task.id,
                    check: checked,
                });
            }
        }
        Ok(ProjectAttestationCheck {
            project: project.clone(),
            kind: kind.clone(),
            tasks,
        })
    }

    /// Check a project's own record, its tasks and its documents for all requirements.
    /// Listings and document comments are read once across kinds. Forward edges and lineage
    /// use the same reads and digest semantics as the individual checks.
    ///
    /// # Errors
    ///
    /// As [`check_project_attestations_filtered`](Self::check_project_attestations_filtered)
    /// and [`check_attestation`](Self::check_attestation).
    pub async fn check_project_attestations_batch(
        &self,
        project: &GlobalId,
        requirements: &[crate::attestation::AttestationRequirement],
        tasks: &TaskCheckFilter,
        document_metadata: &[MetadataMatch],
    ) -> Result<ProjectAttestationBatch, EngineError> {
        // No digest covers an edge only a private source records, so none is asked about one.
        let reading = Box::pin(self.read_asking(project, Asking::NoPrivateSource)).await?;
        Box::pin(self.check_reading(&reading, requirements, tasks, document_metadata)).await
    }

    /// What [`check_project_attestations_batch`](Self::check_project_attestations_batch)
    /// answers, taken from `reading`. The source is asked only about a dependency that lies
    /// outside it.
    ///
    /// # Errors
    ///
    /// [`EngineError::UnknownSource`] for a source nothing configures, and
    /// [`EngineError::SourceFailed`] for a far end that cannot be read, and for a record of the
    /// reading that does not say what it must.
    pub async fn check_reading(
        &self,
        reading: &ProjectReading,
        requirements: &[crate::attestation::AttestationRequirement],
        tasks: &TaskCheckFilter,
        document_metadata: &[MetadataMatch],
    ) -> Result<ProjectAttestationBatch, EngineError> {
        let project = &reading.project.id;
        let source = self.built(&project.source)?;
        let item = &reading.project.item;
        let checked = |task: &Task| tasks.keeps_status(task.status.category);
        let needs_identities = std::iter::once(&item.metadata)
            .chain(
                reading
                    .tasks
                    .iter()
                    .filter(|task| checked(&task.item))
                    .map(|task| &task.item.metadata),
            )
            .any(|metadata| {
                requirements.iter().any(|requirement| {
                    record_of(metadata, &requirement.kind)
                        .is_some_and(|record| visible_graph(record.digest_version))
                })
            });
        let mut identities = HashMap::new();
        let mut endpoints = Endpoints::default();
        for (kind, id, metadata) in reading
            .tasks
            .iter()
            .map(|task| (ItemKind::Task, &task.id, &task.item.metadata))
            .chain(std::iter::once((
                ItemKind::Project,
                project,
                &item.metadata,
            )))
        {
            if needs_identities {
                let identity = crate::attestation::graph_identity(metadata).map_err(|message| {
                    source_failed(
                        source,
                        onetaskgraph_plugin_api::SourceError::Malformed { message },
                    )
                })?;
                identities.insert((kind, id.clone()), identity);
            }
            endpoints.seed(kind, id, metadata);
            endpoints.read.insert(
                (kind, id.clone()),
                (
                    reading.dependencies.get(id).cloned().unwrap_or_default(),
                    reading.images.get(id).cloned().unwrap_or_default(),
                ),
            );
        }
        let identity = Identity::RecordedMany(
            requirements
                .iter()
                .map(|requirement| requirement.kind.clone())
                .collect(),
        );
        let mut answers = Answers {
            reading,
            requirements,
            entries: Vec::new(),
            taken: std::collections::BTreeMap::new(),
        };
        let read = self
            .authored_from(
                source,
                project,
                ItemKind::Project,
                Held {
                    title: item.title.clone(),
                    content: item.content.clone(),
                    repositories: item.repositories.clone(),
                    metadata: item.metadata.clone(),
                    version: None,
                },
                identity.clone(),
                (&mut identities, &mut endpoints),
            )
            .await?;
        answers.check(project, MetadataRecord::Project, &read, |_| None, |_| true);
        for task in reading.tasks.iter().filter(|task| checked(&task.item)) {
            let read = self
                .authored_from(
                    source,
                    &task.id,
                    ItemKind::Task,
                    Held {
                        title: task.item.title.clone(),
                        content: task.item.content.clone(),
                        repositories: task.item.repositories.clone(),
                        metadata: task.item.metadata.clone(),
                        version: None,
                    },
                    identity.clone(),
                    (&mut identities, &mut endpoints),
                )
                .await?;
            answers.check(
                &task.id,
                MetadataRecord::Task,
                &read,
                |_| None,
                |state| tasks.keeps_state(state),
            );
        }
        for document in reading.documents.iter().filter(|document| {
            document_metadata
                .iter()
                .all(|wanted| wanted.holds(&document.item.metadata))
        }) {
            let read = Read::Document(
                document.item.clone(),
                reading
                    .images
                    .get(&document.id)
                    .cloned()
                    .unwrap_or_default(),
            );
            let comments = reading
                .comments
                .get(&document.id)
                .map_or(&[][..], Vec::as_slice);
            answers.check(
                &document.id,
                MetadataRecord::Document,
                &read,
                |kind| Self::read_comment_record(&document.id, kind, comments),
                |_| true,
            );
        }
        let Answers { entries, taken, .. } = answers;
        if !taken.is_empty() {
            self.keep_digests(reading, taken);
        }
        Ok(ProjectAttestationBatch {
            project: project.clone(),
            entries,
        })
    }

    /// `document` as the digest reads it, with the images it holds.
    pub(super) async fn document_read(
        &self,
        source: &ResolvedSource,
        document: Document,
    ) -> Result<Read, EngineError> {
        let images = self
            .images_of(
                source,
                &document.id,
                Some(MetadataRecord::Document),
                document.content.as_deref(),
                &document.metadata,
            )
            .await?;
        Ok(Read::Document(document, images))
    }

    /// The images the item `id` of `source` holds, as a version-4 digest binds them: what its
    /// metadata records it serves, and — only when its content references a local image that
    /// record does not name — what the source holds of it, by its own asset read. An item
    /// referencing none, and a project (`record` `None`), which holds no assets, cost no read.
    ///
    /// # Errors
    ///
    /// [`EngineError::SourceFailed`] when the source could not list the item's assets.
    pub(super) async fn images_of(
        &self,
        source: &ResolvedSource,
        id: &onetaskgraph_plugin_api::NativeId,
        record: Option<MetadataRecord>,
        content: Option<&str>,
        metadata: &std::collections::BTreeMap<String, Value>,
    ) -> Result<Images, EngineError> {
        let recorded = Images::of(metadata, []);
        let unrecorded = content.is_some_and(|content| {
            onetaskgraph_plugin_api::asset_references(content)
                .iter()
                .any(|name| name.is_image() && recorded.sha256(name.as_str()).is_none())
        });
        let listed = match record {
            Some(MetadataRecord::Task) if unrecorded => source.source().task_assets(id).await,
            Some(MetadataRecord::Document) if unrecorded => {
                source.source().document_assets(id).await
            }
            _ => return Ok(recorded),
        }
        .map_err(|error| source_failed(source, error))?;
        Ok(Images::of(
            metadata,
            listed
                .iter()
                .map(|asset| (asset.name.as_str(), asset.sha256.as_str())),
        ))
    }

    /// Read the item `id` names and its own forward edges, as the digest reads them.
    async fn read_authored(
        &self,
        source: &ResolvedSource,
        record: MetadataRecord,
        id: &GlobalId,
        identity: Identity,
    ) -> Result<Read, EngineError> {
        let missing = || match record {
            MetadataRecord::Task => EngineError::NoSuchTask { id: id.to_string() },
            MetadataRecord::Project => EngineError::NoSuchProject { id: id.to_string() },
            MetadataRecord::Document => EngineError::NoSuchDocument { id: id.to_string() },
        };
        let (kind, authoring) = match record {
            MetadataRecord::Task => {
                let task = source
                    .source()
                    .get_task(&id.native)
                    .await
                    .map_err(|error| source_failed(source, error))?
                    .ok_or_else(missing)?;
                (
                    ItemKind::Task,
                    Held {
                        title: task.title,
                        content: task.content,
                        repositories: task.repositories,
                        metadata: task.metadata,
                        version: task.version,
                    },
                )
            }
            MetadataRecord::Project => {
                let project = source
                    .source()
                    .get_project(&id.native)
                    .await
                    .map_err(|error| source_failed(source, error))?
                    .ok_or_else(missing)?;
                (
                    ItemKind::Project,
                    Held {
                        title: project.title,
                        content: project.content,
                        repositories: project.repositories,
                        metadata: project.metadata,
                        version: project.version,
                    },
                )
            }
            MetadataRecord::Document => {
                let document = source
                    .source()
                    .get_document(&id.native)
                    .await
                    .map_err(|error| source_failed(source, error))?
                    .ok_or_else(missing)?;
                return self.document_read(source, document).await;
            }
        };
        self.authored_from(
            source,
            id,
            kind,
            authoring,
            identity,
            (&mut HashMap::new(), &mut Endpoints::default()),
        )
        .await
    }

    /// `authoring`, with its forward edges read and each far end named.
    async fn authored_from(
        &self,
        source: &ResolvedSource,
        id: &GlobalId,
        kind: ItemKind,
        authoring: Held,
        identity: Identity,
        (identities, endpoints): (
            &mut HashMap<(ItemKind, GlobalId), Option<GraphIdentity>>,
            &mut Endpoints,
        ),
    ) -> Result<Read, EngineError> {
        let level = match kind {
            ItemKind::Task => Level::Task,
            ItemKind::Project => Level::Project,
        };
        let versions = match &identity {
            Identity::Visible => vec![IMAGE_BOUND_DIGEST],
            Identity::Legacy => vec![crate::attestation::RAW_DIGEST],
            Identity::Recorded(kind) => {
                vec![record_of(&authoring.metadata, kind).map_or(0, |record| record.digest_version)]
            }
            Identity::RecordedMany(kinds) => kinds
                .iter()
                .filter_map(|kind| {
                    record_of(&authoring.metadata, kind).map(|record| record.digest_version)
                })
                .collect(),
        };
        let legacy = versions.iter().any(|version| {
            matches!(
                *version,
                crate::attestation::RAW_DIGEST | crate::attestation::CANONICAL_DIGEST
            )
        });
        let visible = versions.iter().any(|version| visible_graph(*version));
        let mut edges = Vec::new();
        let mut legacy_edges = Vec::new();
        let given = endpoints.read.remove(&(kind, id.clone()));
        let (forward, held_images) = match given {
            Some((edges, images)) => (edges, Some(images)),
            None => (forward_edges(source, &id.native, level).await?, None),
        };
        if visible || legacy {
            self.fetch_endpoints(source.name(), &forward, endpoints)
                .await;
        }
        for edge in forward {
            if visible {
                edges.push(
                    self.graph_edge(source.name(), &edge, identities, endpoints)
                        .await?,
                );
            }
            if legacy {
                legacy_edges.push(self.edge_entry(source.name(), &edge, endpoints).await?);
            }
        }
        let mut seen = BTreeSet::new();
        let duplicates: BTreeSet<_> = identities
            .values()
            .flatten()
            .copied()
            .filter(|identity| !seen.insert(*identity))
            .collect();
        let ambiguous = duplicates.iter().any(|identity| {
            edges
                .iter()
                .any(|edge| crate::attestation::names_identity(edge, *identity))
        });
        let images = match held_images {
            Some(images) => images,
            None => {
                self.images_of(
                    source,
                    &id.native,
                    (kind == ItemKind::Task).then_some(MetadataRecord::Task),
                    authoring.content.as_deref(),
                    &authoring.metadata,
                )
                .await?
            }
        };
        Ok(Read::Work {
            images,
            held: authoring,
            edges: if ambiguous {
                GraphEdges::Ambiguous
            } else {
                GraphEdges::Resolved(edges)
            },
            legacy_edges,
        })
    }

    /// Version 3 reads only the endpoint itself, reusing members already listed by a project check.
    pub(super) async fn graph_edge(
        &self,
        near: &SourceName,
        edge: &DependencyEdge,
        identities: &mut HashMap<(ItemKind, GlobalId), Option<GraphIdentity>>,
        endpoints: &mut Endpoints,
    ) -> Result<AuthoredEdge, EngineError> {
        let Some(id) = far_id(near, edge) else {
            return Ok(crate::attestation::visible_edge(near, edge));
        };
        let key = (edge.to.kind, id.clone());
        let identity = if let Some(identity) = identities.get(&key) {
            *identity
        } else {
            let metadata = match self.endpoint(edge.to.kind, &id, endpoints).await? {
                Endpoint::Held(metadata) => Some(metadata),
                Endpoint::Unconfigured | Endpoint::Missing => None,
            };
            let identity = metadata
                .as_ref()
                .map(crate::attestation::graph_identity)
                .transpose()
                .map_err(|message| EngineError::SourceFailed {
                    name: id.source.to_string(),
                    error: onetaskgraph_plugin_api::SourceError::Malformed { message },
                })?
                .flatten();
            identities.insert(key, identity);
            identity
        };
        Ok(crate::attestation::identified_edge(near, edge, identity))
    }

    /// One edge as the digest names it: its kind, its far end's kind, and its far end by its
    /// lineage root — see [`lineage_root`](Self::lineage_root).
    pub(super) async fn edge_entry(
        &self,
        near: &SourceName,
        edge: &DependencyEdge,
        endpoints: &mut Endpoints,
    ) -> Result<AuthoredEdge, EngineError> {
        let entry = |end: FarEnd| AuthoredEdge {
            kind: edge.kind,
            far: edge.to.kind,
            end,
        };
        if let Some(designator) = edge.to.designator() {
            // An opaque far end names no configured source this read can follow: it is named by
            // its tracker and its id there, since the same id in another tracker is another item.
            return Ok(entry(FarEnd::Opaque {
                designator: designator.clone(),
                id: edge.to.id().to_owned(),
            }));
        }
        let start = if edge.to.is_native() {
            format!("{near}:{}", edge.to.id())
        } else {
            edge.to.id().to_owned()
        };
        Ok(entry(
            self.lineage_root(&start, edge.to.kind, endpoints).await?,
        ))
    }

    /// The item `start` names, by the root of the chain of copies it is one of — what it
    /// records at [`GlobalId::LINEAGE_KEY`], else at [`GlobalId::ORIGIN_KEY`], else its own id:
    /// the one id every copy of it, however many hops away, records or is.
    ///
    /// One read of the far end itself and nothing past it, so no item between it and its root
    /// has to be there: a copy deleted between two others leaves the root, and every record
    /// over an edge to it, as they were. Two items sharing a title never share a root. An id
    /// this configuration names no source for, and an item its source does not hold, are named
    /// by that id: the edge still names it, so it is still the same edge.
    ///
    /// # Errors
    ///
    /// [`EngineError::SourceFailed`], with the source answering it, for a lineage or an origin
    /// that is not a qualified id — it has no root every copy would agree on, so none is
    /// guessed — and for a far end's source failing to answer; and the refusal a configured
    /// source that cannot be built answers with.
    async fn lineage_root(
        &self,
        start: &str,
        kind: ItemKind,
        endpoints: &mut Endpoints,
    ) -> Result<FarEnd, EngineError> {
        let Ok(id) = start.parse::<GlobalId>() else {
            // An edge spelled with no source is named as it is spelled.
            return Ok(FarEnd::Id(start.to_owned()));
        };
        let metadata = match self.endpoint(kind, &id, endpoints).await? {
            Endpoint::Held(metadata) => metadata,
            Endpoint::Unconfigured | Endpoint::Missing => return Ok(FarEnd::Lineage(id)),
        };
        let root = match recorded_root(&metadata, start) {
            Some(Ok(root)) => Root::Recorded(root),
            Some(Err(error)) => return Err(source_failed(self.built(&id.source)?, error)),
            None => Root::Read(id),
        };
        let fallback = root.id().clone();
        Ok(FarEnd::Lineage(
            self.withheld_root(root, kind, endpoints)
                .await?
                .unwrap_or(fallback),
        ))
    }

    /// The far end `id` of `kind` as this operation holds it, fetched by itself on a miss — once:
    /// what it found is held for the rest of the operation, a source holding no such item and
    /// an id no configured source is named by included.
    ///
    /// # Errors
    ///
    /// [`EngineError::SourceFailed`] for the far end's source failing to answer, and the
    /// refusal a configured source that cannot be built answers with.
    async fn endpoint(
        &self,
        kind: ItemKind,
        id: &GlobalId,
        endpoints: &mut Endpoints,
    ) -> Result<Endpoint, EngineError> {
        let key = (kind, id.clone());
        if let Some(held) = endpoints.held.get(&key) {
            return Ok(held.clone());
        }
        let found = match self.built(&id.source) {
            Ok(far) => match kind {
                ItemKind::Task => far
                    .source()
                    .get_task(&id.native)
                    .await
                    .map_err(|error| source_failed(far, error))?
                    .map(|task| task.metadata),
                ItemKind::Project => far
                    .source()
                    .get_project(&id.native)
                    .await
                    .map_err(|error| source_failed(far, error))?
                    .map(|project| project.metadata),
            }
            .map_or(Endpoint::Missing, Endpoint::Held),
            Err(EngineError::UnknownSource { .. }) => Endpoint::Unconfigured,
            Err(error) => return Err(error),
        };
        endpoints.held.insert(key, found.clone());
        Ok(found)
    }

    /// Fetch, together, every task far end of `edges` out of `near` this operation does not
    /// hold yet, where its source holds two or more of them: one
    /// [`get_task_details`](onetaskgraph_plugin_api::TaskSource::get_task_details) per source,
    /// which a source that can read several tasks in one request answers in one. A lone miss,
    /// a project far end, and a task whose batched answer failed are left to
    /// [`endpoint`](Self::endpoint), which reads it by itself and reports its own failure.
    pub(super) async fn fetch_endpoints(
        &self,
        near: &SourceName,
        edges: &[DependencyEdge],
        endpoints: &mut Endpoints,
    ) {
        let mut wanted: Vec<(SourceName, Vec<onetaskgraph_plugin_api::NativeId>)> = Vec::new();
        for edge in edges {
            if edge.to.kind != ItemKind::Task {
                continue;
            }
            let Some(id) = far_id(near, edge) else {
                continue;
            };
            if endpoints.held.contains_key(&(ItemKind::Task, id.clone())) {
                continue;
            }
            match wanted.iter_mut().find(|(source, _)| *source == id.source) {
                Some((_, ids)) if !ids.contains(&id.native) => ids.push(id.native),
                Some(_) => {}
                None => wanted.push((id.source, vec![id.native])),
            }
        }
        for (name, ids) in wanted {
            if ids.len() < 2 {
                continue;
            }
            let Ok(far) = self.built(&name) else {
                continue;
            };
            let answers = far.source().get_task_details(&ids, None).await;
            if answers.len() != ids.len() {
                continue;
            }
            for (native, answer) in ids.into_iter().zip(answers) {
                let found = match answer {
                    Ok(Some(read)) => Endpoint::Held(read.task.metadata),
                    Ok(None) => Endpoint::Missing,
                    Err(_) => continue,
                };
                endpoints
                    .held
                    .insert((ItemKind::Task, GlobalId::new(name.clone(), native)), found);
            }
        }
    }

    /// The root of the chain of copies a copy out of a source declared private leads back to,
    /// where `root` is such a copy — `None` where it is not one, or where which item it was
    /// copied from cannot be told.
    ///
    /// A copy out of a source declared private into one that is not records no origin naming
    /// it (journey 89): its provenance stays on the private side, as the
    /// [`MetadataKey::COPIES_KEY`] link the private item records to it. So an item that records
    /// no root of its own and sits in a source not declared private may be such a copy, and its
    /// root is found where its correspondence is kept: the one item of a source declared private
    /// whose link to `root`'s source names `root`, by that item's own root. Asked only of a
    /// configured source declared private other than `root`'s own, and only when `root`'s own
    /// source is configured and is not declared private — so a store declaring nothing private
    /// sends exactly the requests it did, and a private far end costs none. A source declared
    /// private that could not be asked (its credential absent, unreachable, rate limited) is
    /// passed over, and two items linking to `root` are not a confident answer: either leaves
    /// `root` naming itself, which can void a record but never makes one read `valid`.
    ///
    /// A [`Root::Recorded`] — what the far end records — is read once first, because a copy out
    /// of an item that was itself copied out of a source declared private records that item as
    /// its origin and hands on no lineage naming the private source: what it records is then
    /// the root, and nothing past it is read. A [`Root::Read`] was read already.
    ///
    /// # Errors
    ///
    /// [`EngineError::SourceFailed`] for `root`'s source or a private source failing otherwise,
    /// and for `root` or the item found recording a lineage or an origin that is not a
    /// qualified id.
    async fn withheld_root(
        &self,
        root: Root,
        kind: ItemKind,
        endpoints: &mut Endpoints,
    ) -> Result<Option<GlobalId>, EngineError> {
        let (root, read) = match root {
            Root::Read(id) => (id, true),
            Root::Recorded(id) => (id, false),
        };
        if !self
            .sources
            .iter()
            .any(|source| source.name() == &root.source)
            || self.declared(&root.source) == SourceVisibility::Private
        {
            return Ok(None);
        }
        let private: Vec<SourceName> = self
            .sources
            .iter()
            .map(|source| source.name().clone())
            .filter(|name| name != &root.source && self.declared(name) == SourceVisibility::Private)
            .collect();
        if private.is_empty() {
            return Ok(None);
        }
        if !read {
            // A root a copy recorded, read for the root it records in turn: a copy out of an
            // item that was itself copied out of a source declared private hands on no
            // lineage naming that source, so its copy records this item as its root.
            let far = self.built(&root.source)?;
            let metadata = match self.endpoint(kind, &root, endpoints).await? {
                Endpoint::Held(metadata) => Some(metadata),
                Endpoint::Unconfigured | Endpoint::Missing => None,
            };
            match metadata
                .as_ref()
                .and_then(|held| recorded_root(held, &root.to_string()))
            {
                Some(Ok(recorded)) => return Ok(Some(recorded)),
                Some(Err(error)) => return Err(source_failed(far, error)),
                None => {}
            }
        }
        let mut found = Linked::Nothing;
        for source in private {
            let linked = match kind {
                ItemKind::Task => self.tasks_linking(&source, &root).await,
                ItemKind::Project => self.projects_linking(&source, &root).await,
            };
            found = match linked {
                Ok(linked) => found.and(linked),
                Err(EngineError::SourceFailed { name, error })
                    if name == source.as_str() && could_not_answer(&error) =>
                {
                    found
                }
                Err(error) => return Err(error),
            };
            if matches!(found, Linked::Several) {
                return Ok(None);
            }
        }
        let Linked::One(private, metadata) = found else {
            return Ok(None);
        };
        match recorded_root(&metadata, &private.to_string()) {
            Some(Ok(lineage)) => Ok(Some(lineage)),
            Some(Err(error)) => Err(EngineError::SourceFailed {
                name: private.source.to_string(),
                error,
            }),
            None => Ok(Some(private)),
        }
    }

    /// The tasks of `source` whose [`MetadataKey::COPIES_KEY`] link names `copy`, through the
    /// engine's own task query, which narrows a source that cannot apply the predicate itself
    /// and fills a page before it says more follow — so its first page answers: one with more
    /// to come already holds a page of links, which is several.
    async fn tasks_linking(
        &self,
        source: &SourceName,
        copy: &GlobalId,
    ) -> Result<Linked, EngineError> {
        let wanted = MetadataMatch::new(
            MetadataKey::COPIES_KEY,
            vec![copy.source.to_string()],
            copy.to_string(),
        )
        .expect("the key, a source name and a qualified id are never empty");
        let request = TaskRequest {
            sources: vec![source.clone()],
            filters: Filters::default(),
            project: ProjectSelector::Any,
            priorities: Vec::new(),
            commented_since: None,
            metadata: vec![wanted],
            origin: None,
            projected: Vec::new(),
            include_members: false,
            paging: Paging {
                limit: super::copy::PROJECT_PAGE,
                token: None,
            },
        };
        let response = self.tasks(&request).await?;
        if let Some(failure) = response.errors.into_iter().next() {
            return Err(EngineError::SourceFailed {
                name: failure.source.to_string(),
                error: failure.error,
            });
        }
        Ok(response
            .items
            .into_iter()
            .filter(|task| links(&task.item.metadata, copy))
            .fold(Linked::Nothing, |found, task| {
                found.and(Linked::One(task.id, task.item.metadata))
            }))
    }

    /// The projects of `source` whose [`MetadataKey::COPIES_KEY`] link names `copy`: a project
    /// query has no metadata predicate, so the source's projects are listed one page at a time
    /// and narrowed here, as far as a second link.
    async fn projects_linking(
        &self,
        source: &SourceName,
        copy: &GlobalId,
    ) -> Result<Linked, EngineError> {
        let mut request = ProjectRequest {
            sources: vec![source.clone()],
            filters: Filters::default(),
            paging: Paging {
                limit: super::copy::PROJECT_PAGE,
                token: None,
            },
        };
        let mut found = Linked::Nothing;
        loop {
            let response = self.projects(&request).await?;
            if let Some(failure) = response.errors.into_iter().next() {
                return Err(EngineError::SourceFailed {
                    name: failure.source.to_string(),
                    error: failure.error,
                });
            }
            for project in response.items {
                if links(&project.item.metadata, copy) {
                    found = found.and(Linked::One(project.id, project.item.metadata));
                }
            }
            match response.next {
                Some(token) if !matches!(found, Linked::Several) => {
                    request.paging.token = Some(token);
                }
                _ => return Ok(found),
            }
        }
    }
}

/// The entries one check of a reading answers, and the digests it took to answer them.
struct Answers<'a> {
    reading: &'a ProjectReading,
    requirements: &'a [crate::attestation::AttestationRequirement],
    entries: Vec<ProjectRecordCheck>,
    /// Every digest of each record something new was digested of.
    taken: std::collections::BTreeMap<GlobalId, Vec<KnownDigest>>,
}

impl Answers<'_> {
    /// Hold `read`, the record `id`, to every requirement, keeping the entries `keeps` keeps.
    /// `commented` is the record a document's comments hold of a kind, which answers before one
    /// in its body.
    fn check(
        &mut self,
        id: &GlobalId,
        record: MetadataRecord,
        read: &Read,
        commented: impl Fn(&AttestationKind) -> Option<Attestation>,
        keeps: impl Fn(crate::attestation::AttestationState) -> bool,
    ) {
        let mut known = self.reading.digests.get(id).cloned().unwrap_or_default();
        let mut taken_anew = false;
        for requirement in self.requirements {
            let held = commented(&requirement.kind)
                .or_else(|| record_of(read.metadata(), &requirement.kind));
            // Only a record predating image binding is asked whether its item references one.
            let images = held.as_ref().is_some_and(|held| {
                crate::attestation::predates_images(held.digest_version) && read.references_images()
            });
            let checked = check_bound(
                &requirement.kind,
                held,
                |version, excludes| {
                    let taken = read.known_digest(version, excludes, &known)?;
                    let digest = taken.digest.clone();
                    if !known.contains(&taken) {
                        known.retain(|was| {
                            (was.version, &was.excludes) != (version, &taken.excludes)
                        });
                        known.push(taken);
                        taken_anew = true;
                    }
                    Some(digest)
                },
                images,
                requirement.bar.as_ref(),
            );
            if keeps(checked.state) {
                self.entries
                    .push(ProjectRecordCheck::new(id.clone(), record, checked));
            }
        }
        if taken_anew {
            self.taken.insert(id.clone(), known);
        }
    }
}

/// What the sources declared private hold that links to a copy.
enum Linked {
    Nothing,
    /// One item, with its metadata, which says what its root is.
    One(GlobalId, std::collections::BTreeMap<String, Value>),
    /// More than one, which is no confident answer.
    Several,
}

impl Linked {
    /// What `self` and `other` hold together.
    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Nothing, held) | (held, Self::Nothing) => held,
            _ => Self::Several,
        }
    }
}

/// The root of a far end's chain of copies, as [`Engine::lineage_root`] first finds it.
enum Root {
    /// The far end itself, read already and recording no root.
    Read(GlobalId),
    /// The root the far end records, not read yet.
    Recorded(GlobalId),
}

impl Root {
    fn id(&self) -> &GlobalId {
        match self {
            Self::Read(id) | Self::Recorded(id) => id,
        }
    }
}

/// Whether `metadata`'s [`MetadataKey::COPIES_KEY`] link to `copy`'s source names `copy`.
fn links(metadata: &std::collections::BTreeMap<String, Value>, copy: &GlobalId) -> bool {
    metadata
        .get(MetadataKey::COPIES_KEY)
        .and_then(|links| links.get(copy.source.as_str()))
        .and_then(Value::as_str)
        == Some(copy.to_string().as_str())
}

/// The root an item recording `metadata` names for its chain of copies — its
/// [`GlobalId::LINEAGE_KEY`], else its [`GlobalId::ORIGIN_KEY`] — `None` when it records
/// neither, where the item is its own root; and a refusal naming `item` when what it records
/// is not a qualified id, which has no root every copy would agree on.
fn recorded_root(
    metadata: &std::collections::BTreeMap<String, Value>,
    item: &str,
) -> Option<Result<GlobalId, onetaskgraph_plugin_api::SourceError>> {
    [GlobalId::LINEAGE_KEY, GlobalId::ORIGIN_KEY]
        .into_iter()
        .find_map(|key| metadata.get(key).map(|recorded| (key, recorded)))
        .map(
            |(key, recorded)| match recorded.as_str().map(str::parse::<GlobalId>) {
                Some(Ok(root)) => Ok(root),
                _ => Err(onetaskgraph_plugin_api::SourceError::Malformed {
                    message: format!(
                        "{item} records the {key} {recorded}, which is not a qualified id, so \
                         the dependency on it cannot be named for an attestation"
                    ),
                }),
            },
        )
}
