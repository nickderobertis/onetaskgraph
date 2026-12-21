//! `Engine::screen`: where each of a caller's planned writes would land and whether the public
//! boundary would refuse it, decided before anything is written.
//!
//! A task is placed by the very routing a copy places it by ([`Engine::placement_of`]), and a
//! write landing anywhere not declared private is put to the same `write_policy` sanitisation,
//! over the same exposure, that its write would be — its body after the link rewriting the copy
//! makes first. What a screen reads is configuration, the items it is named in sources whose
//! requests spend nothing — a folder of Markdown — and the host's write-policy commands. It reads
//! no item of a source that counts its requests and no destination's live visibility, and a
//! write whose body holds no address reads no board at all; one whose body may hold one makes
//! exactly the reads that copy's rewriting makes: the locations and ids of the sources declared
//! private, and the counterparts its references name. So does one whose title or metadata may
//! name a private record, which is refused as its copy refuses it.
//!
//! These declarations are the contract's one source: a consumer imports them from this crate
//! rather than restating them. They are engine types, not schema roots — no command line
//! serialises them — so they leave the schema bundle and both SDKs as they were.

use onetaskgraph_plugin_api::{CommentBody, SourceName};

use super::super::boundary::{
    Classified, DeclaredTerm, Exposure, SanitizeSurface, WriteVerdict, located,
};
use super::{
    CopyItems, CopyRequest, CopyScope, CopyWrites, Engine, EngineError, Level, Planned, Read,
    StatusPolicy, Target, carried_assets, exposure_of, forward_edges, lineage_of, note_private,
    sections,
};
use crate::GlobalId;
use crate::config::SourceVisibility;
use crate::resolve::ResolvedSource;

/// The writes a caller plans, to be screened before any of them is made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenRequest {
    /// The configured source the planned tasks are copied to — a source name, never a
    /// qualified id. Its routes place each task as a copy into it would.
    pub destination: SourceName,
    /// The planned writes, in the order the report answers them.
    pub writes: Vec<PlannedWrite>,
}

/// One planned write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlannedWrite {
    /// A task, a global id in a configured source, copied to `destination`.
    Task {
        /// The task, by its qualified id in the source it is read from.
        item: GlobalId,
    },
    /// A comment with this body written on an existing item.
    Comment {
        /// The item it is written on, by its qualified id where it is held.
        on: GlobalId,
        /// Its body. A `String` rather than a [`CommentBody`] because the consumer the
        /// contract was stated for builds it as one; an empty body is refused by the screen as
        /// its write refuses it.
        // llmlint: ignore[invalid_states_unrepresentable] The contract fixes this field as `String`: a consumer in another repository builds against it, and the screen refuses an empty body as `CommentBody::new` does.
        body: String,
        /// The author it names, where the write names one — judged as `task comment add`
        /// judges the author it is given; `None` adds nothing.
        author: Option<String>,
    },
}

/// What a screen answers: one entry per planned write, in request order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenReport {
    /// One entry per planned write, in request order.
    pub writes: Vec<ScreenedWrite>,
}

/// What a screen found of one planned write.
// llmlint: ignore[invalid_states_unrepresentable] The contract `of-visibility-routing` builds against states these four fields exactly, `lands_on` an `Option` beside the verdict; `Engine::screen` is the one constructor and sets `lands_on` and `visibility` to `None` exactly when the verdict is `Unplaceable`, which `tests/e2e/screen.rs` and `routed_counterpart.rs` assert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenedWrite {
    /// The request entry's position.
    pub index: usize,
    /// The source it lands on — `None` only when `verdict` is [`ScreenVerdict::Unplaceable`].
    pub lands_on: Option<SourceName>,
    /// Who `lands_on` is declared readable by, as configured.
    pub visibility: Option<SourceVisibility>,
    /// Whether its write would be admitted.
    pub verdict: ScreenVerdict,
}

/// Whether one planned write would be admitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenVerdict {
    /// The boundary admits it where it lands.
    Admitted,
    /// The caller's write policy refuses what it would write.
    Refused(BoundaryRefusal),
    /// The routes and the boundary's safety rule leave it nowhere to go: a private item with no
    /// source declared private to land on — exactly a write a copy refuses for its placement.
    Unplaceable {
        /// Why, as the copy's own refusal says it.
        reason: String,
    },
}

/// Why the write policy refused one planned write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundaryRefusal {
    /// Where in what it would write the policy stopped.
    pub surface: RefusedSurface,
    /// Each private term the policy's declared terms name in the refused content — empty when
    /// the policy cannot list its terms. Private output: it reaches this caller alone.
    pub terms: Vec<String>,
    /// The policy's neutral reason, as the write's own refusal gives it.
    pub reason: String,
}

/// Where in a write the policy stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusedSurface {
    /// Prose: a body, a comment.
    Text,
    /// A path the write names or stores.
    Paths,
    /// A title, a label, metadata, an author or another short field.
    Metadata,
    /// An identifier a diagnostic of the write would print.
    Locators,
}

impl From<SanitizeSurface> for RefusedSurface {
    fn from(surface: SanitizeSurface) -> Self {
        match surface {
            SanitizeSurface::Text => Self::Text,
            SanitizeSurface::Path => Self::Paths,
            SanitizeSurface::Metadata => Self::Metadata,
            SanitizeSurface::Locators => Self::Locators,
        }
    }
}

impl Engine {
    /// Where each of `request`'s planned writes would land, and whether the public boundary
    /// would refuse it — before any is made.
    ///
    /// A task is placed as a copy to `request.destination` places it, by its own repositories
    /// and classification; a private one its routes send nowhere declared private is
    /// [`ScreenVerdict::Unplaceable`]. A comment lands where the item it is written on is held.
    /// A write landing on a source not declared private is put, while the boundary is active, to
    /// the same `write_policy` check, over the same exposure, its write would be — a task's body
    /// after the link rewriting its copy makes first, reading what that rewriting reads; one landing on
    /// a source declared private is admitted here, its backend's agreement being the write's own
    /// check, and so is whether the item a comment is written on is itself private.
    ///
    /// # Errors
    ///
    /// [`EngineError`] when `request.destination` or a source a write names is not configured
    /// or cannot be written, when a comment's body is empty, when a task names nothing, when a task's source counts its
    /// requests — [`EngineError::ScreenReadsRemote`], since a screen reads no remote item — and
    /// when the policy cannot decide, which is never a pass.
    pub async fn screen(&self, request: &ScreenRequest) -> Result<ScreenReport, EngineError> {
        self.writable(&request.destination)?;
        let copy = CopyRequest {
            items: CopyItems(super::Named::Ids(Vec::new())),
            scope: CopyScope::Tasks,
            status_policy: StatusPolicy::Source,
            destination: request.destination.clone(),
            match_by: None,
            target_task: None,
            into: None,
            recreate: false,
            create: false,
            dry_run: true,
            comments: false,
            no_link: true,
            expect: None,
            statuses: Vec::new(),
            conditions: Default::default(),
        };
        // The tasks named together are one copied set, as a copy of them would be: a body's
        // reference to another of them is rewritten to where that one lands.
        let mut running = super::Running {
            carries_work: true,
            resolvable: request
                .writes
                .iter()
                .filter_map(|write| match write {
                    PlannedWrite::Task { item } => Some(item.clone()),
                    PlannedWrite::Comment { .. } => None,
                })
                .collect(),
            ..super::Running::default()
        };
        let mut terms = None;
        let mut writes = Vec::with_capacity(request.writes.len());
        for (index, write) in request.writes.iter().enumerate() {
            let (lands_on, verdict) = match write {
                PlannedWrite::Task { item } => {
                    let source = self.readable(&item.source)?;
                    if !matches!(source.source().metering().await, Ok(None)) {
                        return Err(EngineError::ScreenReadsRemote {
                            item: item.to_string(),
                        });
                    }
                    let read = self.read(Level::Task, item).await?;
                    let (classification, placement) =
                        self.placement_of(&copy, &read, &mut running).await?;
                    let to = placement.destination;
                    if let Err(refusal) =
                        self.refuse_private_landing(&to, &item.to_string(), classification)
                    {
                        writes.push(ScreenedWrite {
                            index,
                            lands_on: None,
                            visibility: None,
                            verdict: ScreenVerdict::Unplaceable {
                                reason: refusal.to_string(),
                            },
                        });
                        continue;
                    }
                    let destination = self.writable(&to)?;
                    let mut planned = self
                        .screened_plan(source, read, to.clone(), classification)
                        .await?;
                    // A title or carried metadata value naming a private record is refused as
                    // its copy refuses it, before the body is prepared.
                    if let Some(refusal) =
                        self.private_field_refusal(&planned, &mut running).await?
                    {
                        let EngineError::BoundaryRefused { reason, .. } = refusal else {
                            return Err(refusal);
                        };
                        writes.push(ScreenedWrite {
                            index,
                            visibility: Some(self.declared(&to)),
                            lands_on: Some(to),
                            verdict: ScreenVerdict::Refused(BoundaryRefusal {
                                surface: RefusedSurface::Metadata,
                                terms: Vec::new(),
                                reason,
                            }),
                        });
                        continue;
                    }
                    // The body a copy screens is the one it writes: its private addresses taken
                    // out and its references pointed where they land, by the copy's own steps.
                    self.prepare_public_body(&mut planned, &mut running).await?;
                    let copied = running.resolvable.clone();
                    self.rewrite_references(
                        std::slice::from_mut(&mut planned),
                        &copied,
                        running.carries_work,
                        &mut running.references,
                        None,
                    )
                    .await?;
                    note_private(&mut running, &planned);
                    let exposure =
                        exposure_of(&planned, |far| self.withholds(&to, far, &running.private));
                    let verdict = self
                        .verdict_of(destination, &item.to_string(), exposure, &mut terms)
                        .await?;
                    (to, verdict)
                }
                PlannedWrite::Comment { on, body, author } => {
                    let destination = self.writable(&on.source)?;
                    // A body no source takes as a comment is refused as its write refuses it,
                    // rather than judged as though it could be written.
                    let body = CommentBody::new(body.clone()).map_err(|error| {
                        EngineError::SourceFailed {
                            name: on.source.to_string(),
                            error,
                        }
                    })?;
                    let exposure = Exposure::text(body.as_str())
                        .and(Exposure::metadata(author.iter().cloned()));
                    let verdict = self
                        .verdict_of(destination, &on.to_string(), exposure, &mut terms)
                        .await?;
                    (on.source.clone(), verdict)
                }
            };
            writes.push(ScreenedWrite {
                index,
                visibility: Some(self.declared(&lands_on)),
                lands_on: Some(lands_on),
                verdict,
            });
        }
        Ok(ScreenReport { writes })
    }

    /// One task read for a screen, planned as a copy creating it at `to` would plan it — with
    /// nothing read of `to`, so as a create.
    async fn screened_plan(
        &self,
        source: &ResolvedSource,
        read: Read,
        to: SourceName,
        classification: Classified,
    ) -> Result<Planned, EngineError> {
        let Read {
            source: id, item, ..
        } = read;
        let withheld = self.withholds_provenance(&id.source, &to);
        let lineage = (!withheld)
            .then(|| lineage_of(&item))
            .flatten()
            .filter(|root| {
                root.as_str() != Some(id.to_string().as_str())
                    && root
                        .as_str()
                        .and_then(|root| root.parse::<GlobalId>().ok())
                        .is_none_or(|root| !self.withholds_provenance(&root.source, &to))
            });
        let assets = carried_assets(source, &id, &item).await?;
        let edges = forward_edges(source, &id.native, item.level()).await?;
        Ok(Planned {
            graph_identity: None,
            review_edges: None,
            attestations: Vec::new(),
            status_policy: StatusPolicy::Source,
            writes: CopyWrites::default(),
            source: id,
            source_status: item.status().cloned(),
            item,
            edges,
            target: Target::Create,
            held: None,
            to,
            placed: None,
            assets,
            classification,
            withheld,
            lineage,
            carried: None,
            comment_plan: None,
            skipped: false,
            status_condition: None,
            priority_condition: None,
            assignee_condition: None,
            assignees: None,
            intent: None,
            relist: false,
            links: None,
            pending: Vec::new(),
            comment_links: Vec::new(),
            comment_sections: sections::SectionCounts::default(),
            rewrite: super::Rewrite::default(),
        })
    }

    /// The verdict on one write of `exposure` to `destination`, named `item`: admitted where it
    /// lands somewhere declared private or the boundary is inactive, and otherwise as the
    /// caller's policy answers the very sanitisation its write would be put to.
    async fn verdict_of(
        &self,
        destination: &ResolvedSource,
        item: &str,
        exposure: Exposure,
        terms: &mut Option<Option<Vec<DeclaredTerm>>>,
    ) -> Result<ScreenVerdict, EngineError> {
        if !self.boundary_active() || self.declared(destination.name()) == SourceVisibility::Private
        {
            return Ok(ScreenVerdict::Admitted);
        }
        let exposure = located(destination, item, exposure);
        let answer = self.screen_exposure(&exposure).await;
        if answer.verdict == WriteVerdict::Pass {
            return Ok(ScreenVerdict::Admitted);
        }
        let reason = match super::super::boundary::refusal(destination, item, &exposure, &answer) {
            EngineError::BoundaryRefused { reason, .. } => reason,
            unavailable => return Err(unavailable),
        };
        let (surface, terms) = self.refused_at(&exposure, &answer, terms).await;
        Ok(ScreenVerdict::Refused(BoundaryRefusal {
            surface: surface.into(),
            terms,
            reason,
        }))
    }
}
