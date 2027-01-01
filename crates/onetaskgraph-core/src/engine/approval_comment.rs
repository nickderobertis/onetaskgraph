//! Recording, undoing and reading an approval kept as one comment on a hosted document: the
//! engine's half of [`crate::attestation::approval_comment`], reached through
//! [`super::approval_hold`] for a source that keeps document comments.
//!
//! **On a source whose update can say what it landed on — a GitHub board — an approval is one
//! update.** Whatever made the key the person was given kept what it was made of on this host —
//! the document's digest and its mark — so a record adds the comment at once, and the update's own
//! answer says whether the document is still the one the person read. One that is not has the
//! comment taken back, and its current key answered, as a record that had read it first would
//! have. Any other source — Linear — and a key this host holds nothing under has the document
//! read and decided on first, exactly as the in-body record is.
//!
//! **The newest counts.** Approving again adds a comment and leaves the earlier ones, and every
//! reader takes the newest its own credential wrote of a kind. An undo deletes every one of the
//! kind, once one is under the request's key, so none is left to count. The document's body and
//! metadata are never written.

use chrono::{DateTime, Utc};
use onetaskgraph_plugin_api::{
    CommentBody, DocumentComment, NativeId, PageRequest, SeenComment, SeenDocument, WrittenBy,
};

use super::boundary::{Classified, Exposure, Held};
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
use crate::config::SourceVisibility;
use crate::resolve::ResolvedSource;
use crate::template::Sha256Digest;

/// The most comments one page of a document's comments is asked for.
const PAGE: u32 = 100;

/// One approval comment of a kind its source's own credential wrote, as it was read.
struct Found {
    id: NativeId,
    record: ApprovalComment,
    /// When its source says it was written.
    written: Option<DateTime<Utc>>,
}

impl Found {
    /// `comment`, when it is one of `kind` for the document `id`.
    fn of(comment: &DocumentComment, id: &GlobalId, kind: &AttestationKind) -> Option<Self> {
        let record = trusted(comment, kind).filter(|record| record.board_copy == *id)?;
        Some(Self {
            id: comment.comment.id.clone(),
            record,
            written: comment.comment.created_at,
        })
    }
}

/// What an approval comment is admitted by.
enum Admission {
    /// The document as its source holds it now, read where the boundary needs to know.
    Read,
    /// What this host holds says the document is this private.
    Held(Classified),
}

impl Engine {
    /// Record the approval `request` names as one more comment of `kind` on its document.
    ///
    /// Where this host holds what the request's key was made of, and the source's update can
    /// answer whether the document is still the one the person read, the document is not read.
    pub(super) async fn record_in_comment(
        &self,
        source: &ResolvedSource,
        request: &DocumentApprovalRequest,
        kind: &AttestationKind,
        bar: &AttestationLabel,
        label: Option<&AttestationLabel>,
    ) -> Result<ApprovalRecorded, ApprovalError> {
        let id = &request.board_copy;
        // A held digest proves itself: it is the one the person was shown exactly when it makes
        // the key they were given.
        let held = self
            .holding(&id.source)
            .and_then(|(cache, scope)| cache.held_key(scope, &id.native, &request.key))
            .filter(|held| ApprovalKey::of(kind, bar, &held.digest) == request.key);
        if let Some(held) = held
            && let Some(rewrite) = self.admitted_unread(source, id).await?
        {
            let record = comment_of(source, request, kind, bar, label, held.digest)?;
            let body = self.composed(source, id, &record, rewrite).await?;
            if let Some(recorded) = self
                .record_seen(source, request, &record, &body, held.mark.as_ref())
                .await?
            {
                return Ok(recorded);
            }
        }
        let document = self.approved_document(source, id).await?;
        let content_digest = self.approval_digest(source, &document).await?;
        let current = ApprovalKey::of(kind, bar, &content_digest);
        if current != request.key {
            self.hold_key(id, &current, content_digest, None);
            return Ok(ApprovalRecorded::Stale(DocumentApproval {
                board_copy: id.clone(),
                key: current,
            }));
        }
        let record = comment_of(source, request, kind, bar, label, content_digest)?;
        let body = self.composed(source, id, &record, Admission::Read).await?;
        if let Some(recorded) = self
            .record_seen(source, request, &record, &body, None)
            .await?
        {
            return Ok(recorded);
        }
        let written = source
            .source()
            .add_document_comment(&id.native, &body)
            .await
            .map_err(|error| source_failed(source, error))?
            .ok_or_else(|| EngineError::NoSuchDocument { id: id.to_string() })?;
        if !confirmed(&request.key, &body, kind, &written) {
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
        self.recommented(id, |comments| comments.push(written));
        Ok(ApprovalRecorded::Recorded(request.approval()))
    }

    /// Add `body`, the comment `record` was composed as, by one update, and hold the document
    /// that update's own answer shows to the one the record is of: one that is another has the
    /// comment taken back, and its current key answered. `None`, nothing written, for a source
    /// with no such update.
    async fn record_seen(
        &self,
        source: &ResolvedSource,
        request: &DocumentApprovalRequest,
        record: &ApprovalComment,
        body: &CommentBody,
        mark: Option<&serde_json::Value>,
    ) -> Result<Option<ApprovalRecorded>, ApprovalError> {
        let id = &request.board_copy;
        let Some(SeenComment { comment, document }) = source
            .source()
            .add_document_comment_seen(&id.native, body, mark)
            .await
            .map_err(|error| source_failed(source, error))?
        else {
            return Ok(None);
        };
        let now = match document {
            SeenDocument::Unmoved => None,
            SeenDocument::Whole(document) => Some(*document),
            // An edit that was put back reads as it did, and is still what was approved.
            SeenDocument::Moved => Some(self.approved_document(source, id).await?),
        };
        if let Some(now) = now {
            let digest = self.approval_digest(source, &now).await?;
            if digest != record.content_digest {
                source
                    .source()
                    .delete_document_comment(&id.native, &comment.comment.id)
                    .await
                    .map_err(|error| source_failed(source, error))?;
                let key = ApprovalKey::of(&record.kind, &record.bar, &digest);
                self.hold_key(id, &key, digest, None);
                return Ok(Some(ApprovalRecorded::Stale(DocumentApproval {
                    board_copy: id.clone(),
                    key,
                })));
            }
        }
        if !confirmed(&request.key, body, &record.kind, &comment) {
            return Err(unconfirmed(id, &record.kind, ApprovalWrite::Recorded));
        }
        self.recommented(id, |comments| comments.push(comment));
        Ok(Some(ApprovalRecorded::Recorded(request.approval())))
    }

    /// How an approval comment on `id` is screened without reading the document, or `None` where
    /// only a read can say: while the boundary is active, a destination not declared private
    /// takes the classification its plan gives the document here, and this host may hold none.
    async fn admitted_unread(
        &self,
        source: &ResolvedSource,
        id: &GlobalId,
    ) -> Result<Option<Admission>, EngineError> {
        if !self.boundary_active() || self.declared(source.name()) == SourceVisibility::Private {
            return Ok(Some(Admission::Read));
        }
        let Some(held) = self
            .holding(&id.source)
            .and_then(|(cache, scope)| cache.held_plan(scope, &cache.plan_of(scope, &id.native)?))
        else {
            return Ok(None);
        };
        let whole = held.whole;
        if !whole.documents.iter().any(|held| held.id == id.native) {
            return Ok(None);
        }
        // A document is as private as anything its project holds.
        let mut classified = self
            .classify_why(whole.project.classification, &whole.project.repositories)
            .await;
        for (declared, repositories) in whole
            .tasks
            .iter()
            .map(|task| (task.classification, &task.repositories))
            .chain(
                whole
                    .documents
                    .iter()
                    .map(|document| (document.classification, &document.repositories)),
            )
        {
            classified = classified.strictest(self.classify_why(declared, repositories).await);
        }
        Ok(Some(Admission::Held(classified)))
    }

    /// `record` as the comment that is sent: admitted to its document as every write to it is,
    /// and rewritten as the write policy rewrites it.
    async fn composed(
        &self,
        source: &ResolvedSource,
        id: &GlobalId,
        record: &ApprovalComment,
        admission: Admission,
    ) -> Result<CommentBody, EngineError> {
        let text = record.body(source.kind());
        let (named, exposure) = (id.to_string(), Exposure::text(&text));
        let rewrite = match admission {
            Admission::Read => {
                self.admit_existing(source, &named, &id.native, Held::Document, &exposure)
                    .await?
            }
            Admission::Held(classified) => {
                self.admit_classified(source, &named, &id.native, classified, &exposure)
                    .await?
            }
        };
        let body = CommentBody::new(&text).map_err(|error| source_failed(source, error))?;
        let body = rewritten_body(source, &rewrite, &body)?;
        // The write policy may have replaced a term in what the comment says — the label, who
        // approved — and what lands is what it passed. It may not move what the approval is of:
        // a body whose record no longer reads, or names another kind, content, bar or document,
        // is refused before it is written.
        let kept = ApprovalComment::read(body.as_str()).is_some_and(|sent| {
            sent.kind == record.kind
                && sent.content_digest == record.content_digest
                && sent.digest_version == record.digest_version
                && sent.bar == record.bar
                && sent.board_copy == record.board_copy
        });
        if kept {
            return Ok(body);
        }
        Err(refused(
            source,
            format!(
                "the write policy rewrote what the {} approval of {id} is of, so it was not \
                 written; next: approve under a bar, kind and label the policy passes unchanged",
                record.kind
            ),
        ))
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
            self.recommented(id, |comments| {
                comments.retain(|comment| trusted(comment, kind).is_none());
            });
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
        self.recommented(id, |comments| {
            comments.retain(|comment| !held.iter().any(|held| held.id == comment.comment.id));
        });
        Ok(request.approval())
    }

    /// The newest record of `kind` a source keeping document comments holds for `id` as a
    /// comment — `None` when it holds none.
    ///
    /// # Errors
    ///
    /// The source's own failure to list them.
    pub(super) async fn comment_record(
        &self,
        source: &ResolvedSource,
        id: &GlobalId,
        kind: &AttestationKind,
    ) -> Result<Option<Attestation>, EngineError> {
        Ok(newest(self.approval_comments(source, id, kind).await?))
    }

    /// Interpret an already read collection exactly as the single-document check does.
    pub(super) fn read_comment_record(
        id: &GlobalId,
        kind: &AttestationKind,
        comments: &[DocumentComment],
    ) -> Option<Attestation> {
        newest(
            comments
                .iter()
                .filter_map(|comment| Found::of(comment, id, kind))
                .collect(),
        )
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
            held.extend(
                read.items
                    .iter()
                    .filter_map(|comment| Found::of(comment, id, kind)),
            );
            match read.next {
                Some(next) => page.cursor = Some(next),
                None => return Ok(held),
            }
        }
    }
}

/// The record of `kind` `comment` carries, when its source's own credential wrote it.
fn trusted(comment: &DocumentComment, kind: &AttestationKind) -> Option<ApprovalComment> {
    if comment.written_by != WrittenBy::ThisSource {
        return None;
    }
    ApprovalComment::read(&comment.comment.body).filter(|record| record.kind == *kind)
}

/// The newest of `held`: the one its source says was written last, and of two written in one
/// instant the later listed.
fn newest(held: Vec<Found>) -> Option<Attestation> {
    held.into_iter()
        .enumerate()
        .max_by_key(|(at, found)| (found.written, *at))
        .map(|(_, found)| found.record.attestation())
}

/// The record `request` is recorded as, of a document of `content_digest`.
fn comment_of(
    source: &ResolvedSource,
    request: &DocumentApprovalRequest,
    kind: &AttestationKind,
    bar: &AttestationLabel,
    label: Option<&AttestationLabel>,
    content_digest: Sha256Digest,
) -> Result<ApprovalComment, EngineError> {
    Ok(ApprovalComment {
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
        board_copy: request.board_copy.clone(),
        actor: request.actor.clone(),
        on_behalf_of: request.on_behalf_of.clone(),
        at: now(),
    })
}

/// Whether what the source answers it holds is the comment sent, field for field — `at` read
/// back to the second is the instant written, so the whole record compares — and under `key`.
fn confirmed(
    key: &ApprovalKey,
    sent: &CommentBody,
    kind: &AttestationKind,
    written: &DocumentComment,
) -> bool {
    trusted(written, kind).is_some_and(|read| {
        Some(&read) == ApprovalComment::read(sent.as_str()).as_ref()
            && ApprovalKey::of_record(&read.attestation()) == *key
    })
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
