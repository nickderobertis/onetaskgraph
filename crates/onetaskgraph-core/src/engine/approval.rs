//! Snapshotting, recording and undoing a document approval: the engine's half of
//! [`crate::attestation::approval`], which states the protocol and what a concurrent change
//! comes to.
//!
//! A snapshot is one read. A record and an undo each take the document's hold first
//! ([`super::approval_hold`], which says what each backend's hold guarantees), then read the
//! document they are decided on and, when they write, read it once more immediately before the
//! narrow metadata write of the whole `onetaskgraph.attestations` entry [`Engine::attest`]
//! makes — admitted on the first read and screened exactly as that one is. The document the
//! source answers the write with is what each is confirmed against, and the hold is let go
//! only after that. A source that keeps document comments has its approval kept as one comment
//! instead, never in the body: [`super::approval_comment`].

use onetaskgraph_plugin_api::{Document, MetadataKey, MetadataRecord};
use serde_json::Value;

use super::approval_hold::{ApprovalHold, Approving};
use super::delivery::source_failed;
use super::metadata::{HeldWrite, WriteHold, unmoved};
use super::{Engine, EngineError};
use crate::GlobalId;
use crate::attestation::approval::{
    ApprovalError, ApprovalKey, ApprovalNote, ApprovalRecorded, ApprovalWrite, DocumentApproval,
    DocumentApprovalRequest,
};
use crate::attestation::{
    Attestation, AttestationKind, AttestationLabel, AttestationNote, IMAGE_BOUND_DIGEST, now,
    record_of, records,
};
use crate::resolve::ResolvedSource;
use crate::template::Sha256Digest;

impl Engine {
    /// The approval key of one document as it stands, for `kind` against `bar`, nothing
    /// written. Where the document's source keeps a cache, its whole plan is read and held — as
    /// [`read_project`](Self::read_project) reads it — with what the key was made of beside it.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::UnknownSource`] for a source nothing configures,
    /// [`EngineError::NoDocuments`] for a source holding none,
    /// [`EngineError::NoSuchDocument`] when the document is not there, and
    /// [`EngineError::SourceFailed`] when the read fails.
    pub async fn document_approval_snapshot(
        &self,
        id: &GlobalId,
        kind: &AttestationKind,
        bar: &AttestationLabel,
    ) -> Result<DocumentApproval, EngineError> {
        let source = self.built(&id.source)?;
        if !source.source().capabilities().documents.is_native() {
            return Err(EngineError::NoDocuments {
                name: source.name().to_string(),
                kind: source.kind().to_owned(),
            });
        }
        if self.holding(&id.source).is_some() {
            // A plan that cannot be read whole — one task of it malformed, say — is no reason
            // to refuse a document that can, so what failed is left to the document's own read.
            if let Ok(Some(reading)) = Box::pin(self.read_project_of(id)).await
                && let Some(key) = self.key_from(&reading, id, kind, bar)
            {
                return Ok(key);
            }
        }
        let document = self.approved_document(source, id).await?;
        let digest = self.approval_digest(source, &document).await?;
        let key = ApprovalKey::of(kind, bar, &digest);
        self.hold_key(id, &key, digest, None);
        // Filed in a project this host holds nothing of, by a source that reads one only by its
        // own id: held now that the document has said which.
        if self.holding(&id.source).is_some()
            && let Some(project) = document.project
        {
            let project = GlobalId::new(id.source.clone(), project);
            if let Ok(reading) = Box::pin(self.read_project(&project)).await
                && let Some(key) = self.key_from(&reading, id, kind, bar)
            {
                return Ok(key);
            }
        }
        Ok(DocumentApproval {
            board_copy: id.clone(),
            key,
        })
    }

    /// [`document_approval_snapshot`](Self::document_approval_snapshot) of a document this host
    /// holds at `content_digest`, asking its source nothing; of any other, that snapshot itself,
    /// which reads the document.
    ///
    /// # Errors
    ///
    /// As [`document_approval_snapshot`](Self::document_approval_snapshot).
    pub async fn document_approval_snapshot_at(
        &self,
        id: &GlobalId,
        kind: &AttestationKind,
        bar: &AttestationLabel,
        content_digest: &Sha256Digest,
    ) -> Result<DocumentApproval, EngineError> {
        self.built(&id.source)?;
        let held = self
            .holding(&id.source)
            .and_then(|(cache, scope)| cache.held_plan(scope, &cache.plan_of(scope, &id.native)?));
        if let Some(held) = held {
            let reading = super::ProjectReading::of(&id.source, held);
            if reading.document_digest(id).as_ref() == Some(content_digest)
                && let Some(key) = self.key_from(&reading, id, kind, bar)
            {
                return Ok(key);
            }
        }
        self.document_approval_snapshot(id, kind, bar).await
    }

    /// The key of the document `id` as `reading` holds it, held with what it was made of — or
    /// `None` when `reading` does not hold the document.
    fn key_from(
        &self,
        reading: &super::ProjectReading,
        id: &GlobalId,
        kind: &AttestationKind,
        bar: &AttestationLabel,
    ) -> Option<DocumentApproval> {
        let digest = reading.document_digest(id)?;
        let key = ApprovalKey::of(kind, bar, &digest);
        self.hold_key(id, &key, digest, reading.marks.get(id).cloned());
        Some(DocumentApproval {
            board_copy: id.clone(),
            key,
        })
    }

    /// Record the attestation of `kind` against `bar` on the document `request` names, only
    /// while the document's key is still the one `request` carries.
    ///
    /// # Errors
    ///
    /// Every refusal [`Engine::attest`] can answer for a document, [`ApprovalError::Moved`]
    /// when the document changed after it was read — nothing is written —
    /// [`ApprovalError::Overtaken`] when the document the write left is not the one that was
    /// read, and [`ApprovalError::Unconfirmed`] when the source's answer to the write does not
    /// hold the record under the key.
    pub async fn record_document_approval(
        &self,
        request: &DocumentApprovalRequest,
        kind: &AttestationKind,
        bar: &AttestationLabel,
    ) -> Result<ApprovalRecorded, ApprovalError> {
        self.record_labelled_document_approval(request, kind, bar, None)
            .await
    }

    /// [`record_document_approval`](Self::record_document_approval), naming the approval
    /// `label` where it is kept as a comment — the noun of the one line a person sees, the
    /// kind when `None`. A record kept in the document's metadata carries no label.
    ///
    /// # Errors
    ///
    /// As [`record_document_approval`](Self::record_document_approval).
    pub async fn record_labelled_document_approval(
        &self,
        request: &DocumentApprovalRequest,
        kind: &AttestationKind,
        bar: &AttestationLabel,
        label: Option<&AttestationLabel>,
    ) -> Result<ApprovalRecorded, ApprovalError> {
        let id = &request.board_copy;
        let source = self.metadata_writable(id, MetadataRecord::Document)?;
        // Held before the read the write is decided on, and until the write is confirmed.
        let hold = match self.approval_hold(source, id, kind).await? {
            Approving::InBody(hold) => hold,
            Approving::InComment(_held) => {
                return self
                    .record_in_comment(source, request, kind, bar, label)
                    .await;
            }
        };
        let document = self.approved_document(source, id).await?;
        let current = ApprovalKey::of(kind, bar, &self.approval_digest(source, &document).await?);
        if current != request.key {
            return Ok(ApprovalRecorded::Stale(DocumentApproval {
                board_copy: id.clone(),
                key: current,
            }));
        }
        let note = ApprovalNote {
            actor: request.actor.clone(),
            on_behalf_of: request.on_behalf_of.clone(),
        };
        let attestation = Attestation {
            kind: kind.clone(),
            by: request.actor.clone(),
            at: now(),
            content_digest: self.approval_digest(source, &document).await?,
            digest_version: IMAGE_BOUND_DIGEST,
            bar: bar.clone(),
            // An actor is never blank, so neither is the note naming them.
            note: AttestationNote::new(note.text()).ok(),
            excludes: Vec::new(),
        };
        let mut entries: serde_json::Map<String, Value> =
            records(&document.metadata).into_iter().collect();
        entries.insert(kind.as_str().to_owned(), attestation.to_value());
        let left = self
            .approval_write(source, &hold, id, kind, &Value::Object(entries), &document)
            .await?;
        // Screening may rewrite a label on its way to the source, so the record is held to the
        // key rather than to every member: a record under another key is one `undo` could not
        // find again.
        let held = record_of(&left.metadata, kind).filter(|held| {
            held.content_digest == attestation.content_digest
                && held.digest_version == attestation.digest_version
                && ApprovalKey::of_record(held) == request.key
        });
        if held.is_none() {
            return Err(ApprovalError::Unconfirmed {
                id: id.clone(),
                kind: kind.clone(),
                what: ApprovalWrite::Recorded,
            });
        }
        if self.approval_digest(source, &left).await? != attestation.content_digest {
            return Err(ApprovalError::Overtaken {
                id: id.clone(),
                kind: kind.clone(),
            });
        }
        Ok(ApprovalRecorded::Recorded(request.approval()))
    }

    /// Remove the record of `kind` the document `request` names holds, when it is the one
    /// `request`'s key names; a document holding no record of the kind is already undone.
    /// Every other kind's record, and every other key, is left as it was.
    ///
    /// # Errors
    ///
    /// Every refusal a narrow metadata write of a document can answer,
    /// [`ApprovalError::Superseded`] when the record of the kind is under another key — or is
    /// one this product cannot read — which is left standing, [`ApprovalError::Moved`] when
    /// the document changed after it was read — nothing is written — and
    /// [`ApprovalError::Unconfirmed`] when the source's answer to the write still holds a
    /// record of the kind or holds another kind's otherwise than it was read.
    pub async fn undo_document_approval(
        &self,
        request: &DocumentApprovalRequest,
        kind: &AttestationKind,
    ) -> Result<DocumentApproval, ApprovalError> {
        let id = &request.board_copy;
        let source = self.metadata_writable(id, MetadataRecord::Document)?;
        // Held before the read the write is decided on, and until the write is confirmed.
        let hold = match self.approval_hold(source, id, kind).await? {
            Approving::InBody(hold) => hold,
            Approving::InComment(_held) => {
                return self.undo_in_comment(source, request, kind).await;
            }
        };
        let document = self.approved_document(source, id).await?;
        let mut entries = records(&document.metadata);
        if !entries.contains_key(kind.as_str()) {
            return Ok(request.approval());
        }
        let named = record_of(&document.metadata, kind)
            .is_some_and(|held| ApprovalKey::of_record(&held) == request.key);
        if !named {
            return Err(ApprovalError::Superseded {
                id: id.clone(),
                kind: kind.clone(),
            });
        }
        entries.remove(kind.as_str());
        let kept: serde_json::Map<String, Value> = entries.into_iter().collect();
        let left = self
            .approval_write(
                source,
                &hold,
                id,
                kind,
                &Value::Object(kept.clone()),
                &document,
            )
            .await?;
        let after: serde_json::Map<String, Value> = records(&left.metadata).into_iter().collect();
        if after != kept {
            return Err(ApprovalError::Unconfirmed {
                id: id.clone(),
                kind: kind.clone(),
                what: ApprovalWrite::Undone,
            });
        }
        Ok(request.approval())
    }

    /// Write the whole attestations entry of the document `read` was read as, under `hold`,
    /// answering the document as the write left it.
    ///
    /// Admitted and screened as [`Engine::attest`]'s write is, then read once more, immediately
    /// before the write, and refused as moved when that read is not `read`. A source holding
    /// the document then checks it and writes it as one step; one that cannot is left to read
    /// it itself as the first half of its write, so a change it finds there is kept.
    async fn approval_write(
        &self,
        source: &ResolvedSource,
        hold: &ApprovalHold<'_>,
        id: &GlobalId,
        kind: &AttestationKind,
        entry: &Value,
        read: &Document,
    ) -> Result<Document, ApprovalError> {
        let moved = || ApprovalError::Moved {
            id: id.clone(),
            kind: kind.clone(),
        };
        let written = self
            .write_held_document_entry(
                source,
                id,
                &MetadataKey::attestations(),
                entry,
                HeldWrite {
                    read,
                    hold: hold.write_hold(),
                },
            )
            .await;
        match written {
            Ok(Some(left)) => Ok(left),
            Ok(None) => Err(moved()),
            // A source that checks and writes as one step refuses a document that moved: it
            // is told from any other failure by what the document reads as now.
            Err(failed) if hold.write_hold() == WriteHold::SourceConditional => {
                match source.source().get_document(&id.native).await {
                    Ok(Some(now)) if !unmoved(source, read, &now) => Err(moved()),
                    _ => Err(failed.into()),
                }
            }
            Err(failed) => Err(failed.into()),
        }
    }

    /// The document `id` names, as an approval reads it.
    pub(super) async fn approved_document(
        &self,
        source: &ResolvedSource,
        id: &GlobalId,
    ) -> Result<Document, EngineError> {
        source
            .source()
            .get_document(&id.native)
            .await
            .map_err(|error| source_failed(source, error))?
            .ok_or_else(|| EngineError::NoSuchDocument { id: id.to_string() })
    }

    /// The digest an approval records for `document`, with no key excluded: the version-4
    /// digest, over its body's canonical form and the bytes of every local image it references.
    ///
    /// # Errors
    ///
    /// [`EngineError::SourceFailed`] when the source could not list the document's assets.
    pub(super) async fn approval_digest(
        &self,
        source: &ResolvedSource,
        document: &Document,
    ) -> Result<crate::template::Sha256Digest, EngineError> {
        let read = self.document_read(source, document.clone()).await?;
        Ok(read
            .digest_at(IMAGE_BOUND_DIGEST, &[])
            .expect("a document has no edges, so its version-4 digest is always taken"))
    }
}
