//! Recording, undoing and reading an approval kept as one comment on a hosted document: the
//! engine's half of [`crate::attestation::approval_comment`], reached through
//! [`super::approval_hold`] for a source that keeps document comments.
//!
//! A record reads the document and decides on its key exactly as the in-body record does, then
//! reads every comment of the document — every page — and keeps the ones its own credential
//! wrote that carry a record of the kind. None: it adds one. One: it edits that comment in
//! place, so its id stays. More: it refuses as [`EngineError::ApprovalAmbiguous`], writing
//! nothing. An undo deletes every one of them once one is under the request's key. The
//! document's body and metadata are never written.

use onetaskgraph_plugin_api::{CommentBody, DocumentComment, NativeId, PageRequest, WrittenBy};

use super::boundary::{Exposure, Held};
use super::comment::rewritten_body;
use super::delivery::source_failed;
use super::{Engine, EngineError};
use crate::GlobalId;
use crate::attestation::approval::{
    ApprovalError, ApprovalKey, ApprovalRecorded, ApprovalWrite, DocumentApproval,
    DocumentApprovalRequest,
};
use crate::attestation::approval_comment::{ApprovalComment, SchemaOne};
use crate::attestation::{Attestation, AttestationKind, AttestationLabel, IMAGE_BOUND_DIGEST, now};
use crate::resolve::ResolvedSource;

/// The most comments one page of a document's comments is asked for.
const PAGE: u32 = 100;

/// One approval comment of a kind its source's own credential wrote, as it was read.
struct Found {
    id: NativeId,
    record: ApprovalComment,
}

impl Engine {
    /// Record the approval `request` names as the one comment of `kind` on its document.
    pub(super) async fn record_in_comment(
        &self,
        source: &ResolvedSource,
        request: &DocumentApprovalRequest,
        kind: &AttestationKind,
        bar: &AttestationLabel,
        label: Option<&AttestationLabel>,
    ) -> Result<ApprovalRecorded, ApprovalError> {
        let id = &request.board_copy;
        let document = self.approved_document(source, id).await?;
        let content_digest = self.approval_digest(source, &document).await?;
        let current = ApprovalKey::of(kind, bar, &content_digest);
        if current != request.key {
            return Ok(ApprovalRecorded::Stale(DocumentApproval {
                board_copy: id.clone(),
                key: current,
            }));
        }
        let held = self.approval_comments(source, id, kind).await?;
        let existing = match held.as_slice() {
            [] => None,
            [one] => Some(one.id.clone()),
            several => return Err(ambiguous(id, kind, several).into()),
        };
        let record = ApprovalComment {
            schema: SchemaOne,
            kind: kind.clone(),
            label: match label {
                Some(label) => label.clone(),
                None => AttestationLabel::new("--label", kind.as_str())
                    .map_err(|error| refused(source, error.to_string()))?,
            },
            content_digest,
            digest_version: IMAGE_BOUND_DIGEST,
            bar: bar.clone(),
            board_copy: id.clone(),
            actor: request.actor.clone(),
            on_behalf_of: request.on_behalf_of.clone(),
            at: now(),
        };
        let body = self
            .admitted_body(source, id, &record.body(source.kind()))
            .await?;
        // The write policy may have replaced a term in what the comment says — the label, who
        // approved — and what lands is what it passed. It may not move what the approval is of:
        // a body whose record no longer reads, or names another kind, content, bar or document,
        // is refused before it is written.
        let sent = ApprovalComment::read(body.as_str())
            .filter(|sent| {
                sent.kind == record.kind
                    && sent.content_digest == record.content_digest
                    && sent.digest_version == record.digest_version
                    && sent.bar == record.bar
                    && sent.board_copy == record.board_copy
            })
            .ok_or_else(|| {
                refused(
                    source,
                    format!(
                        "the write policy rewrote what the {kind} approval of {id} is of, so it \
                         was not written; next: approve under a bar, kind and label the policy \
                         passes unchanged"
                    ),
                )
            })?;
        let written = match &existing {
            None => source
                .source()
                .add_document_comment(&id.native, &body)
                .await
                .map_err(|error| source_failed(source, error))?
                .ok_or_else(|| EngineError::NoSuchDocument { id: id.to_string() })?,
            Some(comment) => source
                .source()
                .edit_document_comment(&id.native, comment, &body)
                .await
                .map_err(|error| source_failed(source, error))?
                .ok_or_else(|| unconfirmed(id, kind, ApprovalWrite::Recorded))?,
        };
        // What the source answers it holds is the record sent, field for field: `at` read back
        // to the second is the instant written, so the whole record compares.
        let holds = trusted(&written, kind).is_some_and(|read| {
            read == sent && ApprovalKey::of_record(&read.attestation()) == request.key
        }) && existing
            .as_ref()
            .is_none_or(|comment| *comment == written.comment.id);
        if !holds {
            return Err(unconfirmed(id, kind, ApprovalWrite::Recorded));
        }
        // The body was never written, so a document that reads otherwise now was changed by
        // somebody else while the comment was on its way: the comment stands and checks void.
        let after = self.approved_document(source, id).await?;
        if self.approval_digest(source, &after).await? != record.content_digest {
            return Err(ApprovalError::Overtaken {
                id: id.clone(),
                kind: kind.clone(),
            });
        }
        Ok(ApprovalRecorded::Recorded(request.approval()))
    }

    /// Delete every approval comment of `kind` on the document `request` names, once one is
    /// under the request's key; a document holding none is already undone.
    pub(super) async fn undo_in_comment(
        &self,
        source: &ResolvedSource,
        request: &DocumentApprovalRequest,
        kind: &AttestationKind,
    ) -> Result<DocumentApproval, ApprovalError> {
        let id = &request.board_copy;
        self.approved_document(source, id).await?;
        let held = self.approval_comments(source, id, kind).await?;
        if held.is_empty() {
            return Ok(request.approval());
        }
        let named = held
            .iter()
            .any(|held| ApprovalKey::of_record(&held.record.attestation()) == request.key);
        if !named {
            return Err(ApprovalError::Superseded {
                id: id.clone(),
                kind: kind.clone(),
            });
        }
        for held in &held {
            // A comment already gone is undone too — its delete answers nothing, which is not a
            // failure — because what is confirmed below is what is left.
            source
                .source()
                .delete_document_comment(&id.native, &held.id)
                .await
                .map_err(|error| source_failed(source, error))?;
        }
        if !self.approval_comments(source, id, kind).await?.is_empty() {
            return Err(unconfirmed(id, kind, ApprovalWrite::Undone));
        }
        Ok(request.approval())
    }

    /// The record of `kind` a source keeping document comments holds for `id` as a comment,
    /// when it holds exactly one — `None` when it holds none.
    ///
    /// # Errors
    ///
    /// [`EngineError::ApprovalAmbiguous`] for more than one, and the source's own failure to
    /// list them.
    pub(super) async fn comment_record(
        &self,
        source: &ResolvedSource,
        id: &GlobalId,
        kind: &AttestationKind,
    ) -> Result<Option<Attestation>, EngineError> {
        let held = self.approval_comments(source, id, kind).await?;
        match held.as_slice() {
            [] => Ok(None),
            [one] => Ok(Some(one.record.attestation())),
            several => Err(ambiguous(id, kind, several)),
        }
    }

    /// Interpret an already read collection exactly as the single-document check does.
    pub(super) fn read_comment_record(
        id: &GlobalId,
        kind: &AttestationKind,
        comments: &[DocumentComment],
    ) -> Result<Option<Attestation>, EngineError> {
        let held: Vec<Found> = comments
            .iter()
            .filter_map(|comment| {
                trusted(comment, kind)
                    .filter(|record| record.board_copy == *id)
                    .map(|record| Found {
                        id: comment.comment.id.clone(),
                        record,
                    })
            })
            .collect();
        match held.as_slice() {
            [] => Ok(None),
            [one] => Ok(Some(one.record.attestation())),
            several => Err(ambiguous(id, kind, several)),
        }
    }

    /// Every comment on the document `id` its source's own credential wrote carrying a record
    /// of `kind` for that document, across every page, in the order read.
    async fn approval_comments(
        &self,
        source: &ResolvedSource,
        id: &GlobalId,
        kind: &AttestationKind,
    ) -> Result<Vec<Found>, EngineError> {
        let mut held = Vec::new();
        let mut page = PageRequest {
            cursor: None,
            limit: PAGE,
        };
        loop {
            let read = source
                .source()
                .document_comments(&id.native, &page)
                .await
                .map_err(|error| source_failed(source, error))?
                .ok_or_else(|| EngineError::NoSuchDocument { id: id.to_string() })?;
            for comment in &read.items {
                if let Some(record) =
                    trusted(comment, kind).filter(|record| record.board_copy == *id)
                {
                    held.push(Found {
                        id: comment.comment.id.clone(),
                        record,
                    });
                }
            }
            match read.next {
                Some(next) => page.cursor = Some(next),
                None => return Ok(held),
            }
        }
    }

    /// `body`, admitted to the document `id` as every write to it is, and rewritten as the
    /// write policy rewrites it.
    async fn admitted_body(
        &self,
        source: &ResolvedSource,
        id: &GlobalId,
        body: &str,
    ) -> Result<CommentBody, EngineError> {
        let rewrite = self
            .admit_existing(
                source,
                &id.to_string(),
                &id.native,
                Held::Document,
                &Exposure::text(body),
            )
            .await?;
        let body = CommentBody::new(body).map_err(|error| source_failed(source, error))?;
        rewritten_body(source, &rewrite, &body)
    }
}

/// The record of `kind` `comment` carries, when its source's own credential wrote it.
fn trusted(comment: &DocumentComment, kind: &AttestationKind) -> Option<ApprovalComment> {
    if comment.written_by != WrittenBy::ThisSource {
        return None;
    }
    ApprovalComment::read(&comment.comment.body).filter(|record| record.kind == *kind)
}

fn ambiguous(id: &GlobalId, kind: &AttestationKind, held: &[Found]) -> EngineError {
    EngineError::ApprovalAmbiguous {
        id: id.clone(),
        kind: kind.clone(),
        comments: held.iter().map(|held| held.id.clone()).collect(),
    }
}

fn unconfirmed(id: &GlobalId, kind: &AttestationKind, what: ApprovalWrite) -> ApprovalError {
    ApprovalError::Unconfirmed {
        id: id.clone(),
        kind: kind.clone(),
        what,
    }
}

fn refused(source: &ResolvedSource, message: String) -> EngineError {
    source_failed(
        source,
        onetaskgraph_plugin_api::SourceError::Refused { message },
    )
}
