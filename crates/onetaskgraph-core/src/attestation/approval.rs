//! Document approval: the protocol a caller drives to record, and later revoke, one kind of
//! attestation on exactly the document content a person read.
//!
//! An attestation is keyed on content, and [`crate::Engine::attest`] records one on whatever the
//! document holds when it runs. An approval is a decision about what a person *saw*, so it takes
//! three steps, each one verb of the command line and one method of the engine:
//!
//! 1. **snapshot** — [`crate::Engine::document_approval_snapshot`] answers
//!    [`DocumentApproval`], `{board_copy, key}`, writing nothing. The [`ApprovalKey`] binds the
//!    document's content digest (the one the module above defines, with no key excluded), the
//!    attestation kind and the bar.
//! 2. **record** — [`crate::Engine::record_document_approval`] takes [`DocumentApprovalRequest`],
//!    the snapshot beside who approved, computes the key again and records the attestation only
//!    when it is still the key the person was shown. Otherwise it answers the current key and
//!    writes nothing, so the caller can show the document again.
//! 3. **undo** — [`crate::Engine::undo_document_approval`] takes the same request and removes
//!    the record of that kind only when it is the one the key names. The key is computed from
//!    the *record* — its kind, its bar and the digest it stored — never from what the document
//!    or the bar are now, so a document or a bar that moved since cannot stand in the way of
//!    revoking it; a record under any other key is a different approval and is left alone.
//!
//! # The key
//!
//! `v1:` and 64 lowercase hex digits: the SHA-256 of the canonical JSON of
//! `{"bar", "content_digest", "kind"}`. It is opaque: a caller stores it and hands it back, and
//! never parses it or computes one. A later version of the key takes another prefix, and a key
//! of a version this build does not write is refused rather than compared.
//!
//! # The record
//!
//! The attestation an approval records is an ordinary [`Attestation`] of the kind given, which
//! every reader of attestations reads as it reads any other: `by` is the request's `actor`,
//! `bar` the bar, `excludes` empty, and `note` the JSON text of [`ApprovalNote`],
//! `{"actor": …, "on_behalf_of": …|null}`, so both identities read back by machine.
//!
//! # What a concurrent change comes to
//!
//! Both writes are held to the read the decision was made on, and what holds them is the
//! backend's own — taken before that read and kept until the write is confirmed:
//!
//! - **A folder of Markdown** holds an exclusive lock on the lock file beside the document, in
//!   any process, across the read, the comparison and the replacement of the file, which is
//!   written whole beside it and renamed over it. Every document write this store makes takes
//!   that lock. A program that edits the file without it is seen up to the last comparison.
//! - **An `in-memory` source** compares the document with the one read and writes it as one
//!   step under its own lock, refusing with nothing written when it is another.
//! - **A GitHub board and Linear** take no precondition on a write and keep a document's
//!   metadata in its body, so a write into the body made on any earlier read would send that
//!   read's body and write over a change made since. Their approval is therefore never written
//!   into the document: it is a comment — on the board's issue, or on the project a Linear
//!   document is filed in — which `record` adds, `undo` deletes with every other of its kind,
//!   and `document attestation check` reads the newest of. On a board the update that adds it
//!   answers whether the document is still the one the key was made of, and one that is not has
//!   the comment taken back — [`super::approval_comment`] states the comment, and which comments
//!   a reader trusts.
//! - **Any other source**, a plugin spoken to over stdio among them, keeps no document comments
//!   and is refused as [`ApprovalError::Unconditional`] before anything is written.
//!
//! A document that moved after the deciding read — an edit, or another approval — is refused
//! as [`ApprovalError::Moved`] with nothing written. A record whose content digest is not the
//! digest of the document as the write left it is answered as [`ApprovalError::Overtaken`],
//! never as recorded, and is void as it stands.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Attestation, AttestationInputError, AttestationKind, AttestationLabel, canonical};
use crate::GlobalId;
use crate::template::Sha256Digest;

/// What an [`ApprovalKey`] this build writes starts with.
const KEY_VERSION: &str = "v1:";

/// The key of one approval: which content, of which kind, against which bar. Opaque to a
/// caller, which stores it and hands it back.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ApprovalKey(String);

/// Written by hand rather than derived, for the reason [`Sha256Digest`]'s is: the schema states
/// the form a key takes, so both SDKs' models refuse any other.
impl JsonSchema for ApprovalKey {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ApprovalKey".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "An opaque approval key: `v1:` and 64 lowercase hex digits. Store \
                            it and hand it back; never parse it or compute one.",
            "type": "string",
            "pattern": "^v1:[0-9a-f]{64}$",
        })
    }
}

impl ApprovalKey {
    /// The key of content digesting to `content_digest`, cleared as `kind` against `bar`.
    #[must_use]
    pub fn of(
        kind: &AttestationKind,
        bar: &AttestationLabel,
        content_digest: &Sha256Digest,
    ) -> Self {
        let bound = json!({
            "kind": kind.as_str(),
            "bar": bar.as_str(),
            "content_digest": content_digest.as_str(),
        });
        let digest = Sha256Digest::of(canonical(&bound).as_bytes());
        let hex = digest.as_str().trim_start_matches("sha256:");
        Self(format!("{KEY_VERSION}{hex}"))
    }

    /// The key the record `attestation` was recorded under: its own kind, bar and stored
    /// digest, whatever its document and the caller's bar are now.
    #[must_use]
    pub fn of_record(attestation: &Attestation) -> Self {
        Self::of(
            &attestation.kind,
            &attestation.bar,
            &attestation.content_digest,
        )
    }

    /// The key `text` spells.
    ///
    /// # Errors
    ///
    /// [`AttestationInputError`] naming `key` for anything but `v1:` and 64 lowercase hex
    /// digits — a key of another version among them.
    pub fn parse(text: impl Into<String>) -> Result<Self, AttestationInputError> {
        let text = text.into();
        let hex = text.strip_prefix(KEY_VERSION).unwrap_or_default();
        if hex.len() == 64
            && hex
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            Ok(Self(text))
        } else {
            Err(AttestationInputError {
                field: "key",
                problem: "is not an approval key this build reads; pass the `key` a `document \
                          approval snapshot` answered, unchanged"
                    .to_owned(),
            })
        }
    }

    /// The key as it is spelled.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ApprovalKey {
    type Error = AttestationInputError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(text)
    }
}

impl From<ApprovalKey> for String {
    fn from(key: ApprovalKey) -> Self {
        key.0
    }
}

impl std::fmt::Display for ApprovalKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

/// What `document approval snapshot`, `record` and `undo` each answer: one document and one
/// key.
///
/// From `snapshot` the key is the document's as it stands. From `record` it is the key the
/// request carried when the approval was recorded, and the document's current key — a
/// different one — when it was not, nothing having been written. From `undo` it is the key
/// the request carried, once no record under it is left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentApproval {
    /// The document, by qualified id.
    pub board_copy: GlobalId,
    /// The approval key.
    pub key: ApprovalKey,
}

/// What `document approval record` and `undo` read: the snapshot a person
/// was shown, and who approved it.
///
/// Every member is held to its type when it is read, and a member this shape does not name
/// is refused: [`DocumentApprovalRequest::parse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentApprovalRequest {
    /// The document, by qualified id, as the snapshot named it.
    pub board_copy: GlobalId,
    /// The key the snapshot answered.
    pub key: ApprovalKey,
    /// Who approved, as the caller labels them: one line, not blank. Recorded as the
    /// attestation's `by`.
    pub actor: AttestationLabel,
    /// Whom `actor` approved for, when that is somebody else: one line, not blank, or `null`.
    #[serde(default)]
    pub on_behalf_of: Option<AttestationLabel>,
}

/// A request as it arrives, every member still text, so each is refused by its own name.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestText {
    board_copy: String,
    key: String,
    actor: String,
    #[serde(default)]
    on_behalf_of: Option<String>,
}

impl RequestText {
    /// The members of a JSON object, and of nothing else: a derived struct also reads a
    /// positional array, which no request is.
    fn of_object<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let members = serde_json::Map::<String, serde_json::Value>::deserialize(deserializer)?;
        Self::deserialize(serde_json::Value::Object(members)).map_err(serde::de::Error::custom)
    }
}

/// Read through [`RequestText`] rather than derived, so the schema above describes the typed
/// members while every way of reading one refuses a member by its name.
impl<'de> Deserialize<'de> for DocumentApprovalRequest {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = RequestText::of_object(deserializer)?;
        Self::try_from(text).map_err(serde::de::Error::custom)
    }
}

impl TryFrom<RequestText> for DocumentApprovalRequest {
    type Error = AttestationInputError;

    fn try_from(text: RequestText) -> Result<Self, Self::Error> {
        let board_copy =
            text.board_copy
                .parse::<GlobalId>()
                .map_err(|error| AttestationInputError {
                    field: "board_copy",
                    problem: format!("is not a qualified document id: {error}"),
                })?;
        Ok(Self {
            board_copy,
            key: ApprovalKey::parse(text.key)?,
            actor: AttestationLabel::new("actor", text.actor)?,
            on_behalf_of: text
                .on_behalf_of
                .map(|label| AttestationLabel::new("on_behalf_of", label))
                .transpose()?,
        })
    }
}

impl DocumentApprovalRequest {
    /// The request `text` — the JSON a caller sent — spells.
    ///
    /// # Errors
    ///
    /// [`AttestationInputError`] naming the member at fault — `board_copy`, `key`, `actor` or
    /// `on_behalf_of` — or `the request` for text that is not a JSON object of exactly
    /// those members.
    pub fn parse(text: &str) -> Result<Self, AttestationInputError> {
        // Read as text first, so a member's refusal names that member rather than a column.
        let mut json = serde_json::Deserializer::from_str(text);
        let read = RequestText::of_object(&mut json)
            .and_then(|read| json.end().map(|()| read))
            .map_err(|error| AttestationInputError {
                field: "the request",
                problem: format!(
                    "is not a JSON object of `board_copy`, `key`, `actor` and `on_behalf_of`: \
                     {error}"
                ),
            })?;
        Self::try_from(read)
    }

    /// The snapshot this request carries.
    #[must_use]
    pub fn approval(&self) -> DocumentApproval {
        DocumentApproval {
            board_copy: self.board_copy.clone(),
            key: self.key.clone(),
        }
    }
}

/// What an approval's attestation carries as its `note`, as JSON text: both identities, so a
/// reader of the record tells who acted from whom they acted for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalNote {
    /// Who approved; the attestation's `by`.
    pub actor: AttestationLabel,
    /// Whom they approved for, or `null`.
    pub on_behalf_of: Option<AttestationLabel>,
}

impl ApprovalNote {
    /// The note `attestation` carries, when it is one an approval recorded.
    #[must_use]
    pub fn of(attestation: &Attestation) -> Option<Self> {
        let note = attestation.note.as_ref()?;
        serde_json::from_str(note.as_str()).ok()
    }

    /// The note as the record holds it.
    #[must_use]
    pub fn text(&self) -> String {
        json!({"actor": self.actor.as_str(),
               "on_behalf_of": self.on_behalf_of.as_ref().map(AttestationLabel::as_str)})
        .to_string()
    }
}

/// What recording an approval came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalRecorded {
    /// The document was still the one the key names, and the attestation was written.
    Recorded(DocumentApproval),
    /// The document or the bar is not what the key names: nothing was written, and this is
    /// the document's key now.
    Stale(DocumentApproval),
}

impl ApprovalRecorded {
    /// The answer either way: the document and the key it is at.
    #[must_use]
    pub fn approval(&self) -> &DocumentApproval {
        match self {
            Self::Recorded(approval) | Self::Stale(approval) => approval,
        }
    }
}

/// Which of the protocol's two writes was made: the one `record` makes or the one `undo` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalWrite {
    /// The attestation was written.
    Recorded,
    /// The attestation was removed.
    Undone,
}

impl std::fmt::Display for ApprovalWrite {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Recorded => "recorded",
            Self::Undone => "undone",
        })
    }
}

/// Why an approval was not recorded or not undone, beyond what the write itself can refuse.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ApprovalError {
    /// The read or the write failed, or was refused, as any metadata write can be.
    #[error(transparent)]
    Engine(#[from] crate::EngineError),
    /// The document changed between the read the write was decided on and the read made
    /// immediately before sending it: nothing was written.
    #[error(
        "{id} changed after it was read for its {kind} approval, so nothing was written\n\
         next: take `document approval snapshot` again and decide on the document as it now \
         reads."
    )]
    Moved {
        /// The document, by qualified id.
        id: GlobalId,
        /// The kind of attestation.
        kind: AttestationKind,
    },
    /// What the write left is not the content that was approved: the record was written and
    /// does not hold.
    #[error(
        "{id} changed while its {kind} approval was being written: the content the write left \
         is not the content that was read, so the record is void\n\
         next: take `document approval snapshot` again and have the document approved as it \
         now reads."
    )]
    Overtaken {
        /// The document, by qualified id.
        id: GlobalId,
        /// The kind of attestation.
        kind: AttestationKind,
    },
    /// The document holds a record of the kind that is not the one the key names.
    #[error(
        "{id} holds a {kind} approval other than the one this key names, so it was left as it \
         is\n\
         next: undo it with the key it was recorded under, or leave it standing."
    )]
    Superseded {
        /// The document, by qualified id.
        id: GlobalId,
        /// The kind of attestation.
        kind: AttestationKind,
    },
    /// The document's source cannot condition a write on what was read: nothing was written.
    #[error(
        "{id} is held by {store}, which cannot make a write conditional on the document it \
         read, so its {kind} approval was not written\n\
         next: approve it where it is held in a folder of Markdown, or record it with \
         `document attest`, which makes no such promise."
    )]
    Unconditional {
        /// The document, by qualified id.
        id: GlobalId,
        /// The kind of attestation.
        kind: AttestationKind,
        /// The source, as its configuration names it and its plugin.
        store: String,
    },
    /// The source answered the write with a document that does not hold what was written.
    #[error(
        "{id} did not read back as written after its {kind} approval was {what}, so the write \
         cannot be confirmed\n\
         next: check it with `document attestation check {id} --kind {kind}`, then run this \
         again."
    )]
    Unconfirmed {
        /// The document, by qualified id.
        id: GlobalId,
        /// The kind of attestation.
        kind: AttestationKind,
        /// Which of the two writes it was.
        what: ApprovalWrite,
    },
}

impl ApprovalError {
    /// The kind a caller branches on for each refusal that is this protocol's own, in the
    /// order the variants are declared.
    pub const KINDS: [&'static str; 5] = [
        "approval-moved",
        "approval-overtaken",
        "approval-superseded",
        "approval-unconditional",
        "approval-unconfirmed",
    ];

    /// The kind a caller branches on, one of [`Self::KINDS`] — or, for a failure of the read
    /// or the write itself, that failure, which keeps the kind it has for every other verb.
    ///
    /// # Errors
    ///
    /// The engine's own failure, when this is one.
    pub const fn kind(&self) -> Result<&'static str, &crate::EngineError> {
        match self {
            Self::Engine(failed) => Err(failed),
            Self::Moved { .. } => Ok(Self::KINDS[0]),
            Self::Overtaken { .. } => Ok(Self::KINDS[1]),
            Self::Superseded { .. } => Ok(Self::KINDS[2]),
            Self::Unconditional { .. } => Ok(Self::KINDS[3]),
            Self::Unconfirmed { .. } => Ok(Self::KINDS[4]),
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::*;

    fn kind() -> AttestationKind {
        AttestationKind::new("design-approval").expect("a kind")
    }

    fn bar(text: &str) -> AttestationLabel {
        AttestationLabel::new("--bar", text).expect("a bar")
    }

    #[test]
    fn a_key_moves_with_each_thing_it_binds_and_reads_back_from_its_record() {
        let digest = Sha256Digest::of(b"content");
        let key = ApprovalKey::of(&kind(), &bar("bar-1"), &digest);
        assert_eq!(
            ApprovalKey::parse(key.as_str()).as_ref(),
            Ok(&key),
            "a key reads back as it is spelled"
        );
        assert_ne!(key, ApprovalKey::of(&kind(), &bar("bar-2"), &digest));
        assert_ne!(
            key,
            ApprovalKey::of(&kind(), &bar("bar-1"), &Sha256Digest::of(b"other"))
        );
        let other = AttestationKind::new("plan-review").expect("a kind");
        assert_ne!(key, ApprovalKey::of(&other, &bar("bar-1"), &digest));
        let record = Attestation {
            kind: kind(),
            by: AttestationLabel::new("actor", "ada").expect("a label"),
            at: DateTime::UNIX_EPOCH,
            content_digest: digest,
            digest_version: super::super::CANONICAL_DIGEST,
            bar: bar("bar-1"),
            note: None,
            excludes: Vec::new(),
        };
        assert_eq!(ApprovalKey::of_record(&record), key);
    }

    #[test]
    fn a_key_of_any_other_form_is_refused_by_name() {
        let hex = "a".repeat(64);
        for text in [
            String::new(),
            hex.clone(),
            format!("v2:{hex}"),
            format!("v1:{}", "A".repeat(64)),
            format!("v1:{hex}0"),
            format!("sha256:{hex}"),
        ] {
            assert_eq!(
                ApprovalKey::parse(text.clone()).unwrap_err().field,
                "key",
                "{text}"
            );
        }
    }

    #[test]
    fn a_request_names_the_member_it_refuses() {
        let key = format!("v1:{}", "0".repeat(64));
        let parsed = DocumentApprovalRequest::parse(&format!(
            r#"{{"board_copy":"board:D1","key":"{key}","actor":"ada","on_behalf_of":null}}"#
        ))
        .expect("a request");
        assert_eq!(parsed.actor.as_str(), "ada");
        assert_eq!(parsed.on_behalf_of, None);
        assert_eq!(parsed.approval().key.as_str(), key);
        let field = |text: String| DocumentApprovalRequest::parse(&text).unwrap_err().field;
        let with = |member: &str, value: &str| {
            let mut request = json!({"board_copy": "board:D1", "key": key, "actor": "ada",
                "on_behalf_of": "grace"});
            request[member] = serde_json::from_str(value).expect("JSON");
            request.to_string()
        };
        assert_eq!(field(with("board_copy", r#""unqualified""#)), "board_copy");
        assert_eq!(field(with("key", r#""v1:short""#)), "key");
        assert_eq!(field(with("actor", r#""  ""#)), "actor");
        assert_eq!(field(with("on_behalf_of", r#""""#)), "on_behalf_of");
        assert_eq!(field(with("on_behalf_of", r#""a\nb""#)), "on_behalf_of");
        assert_eq!(field(with("actor", "7")), "the request");
        assert_eq!(field(with("approved", "true")), "the request");
        assert_eq!(field("[]".to_owned()), "the request");
        // Its members in order as an array, by either way of reading one, and text after it.
        let positional = json!(["board:D1", key, "ada", null]);
        assert_eq!(field(positional.to_string()), "the request");
        assert!(serde_json::from_value::<DocumentApprovalRequest>(positional).is_err());
        assert_eq!(
            field(format!("{} {{}}", with("actor", r#""ada""#))),
            "the request"
        );
        assert_eq!(
            field(r#"{"board_copy":"board:D1","actor":"ada"}"#.to_owned()),
            "the request"
        );
    }

    #[test]
    fn a_note_reads_back_both_identities_and_no_other_note_is_one() {
        let note = ApprovalNote {
            actor: AttestationLabel::new("actor", "ada").expect("a label"),
            on_behalf_of: Some(AttestationLabel::new("on_behalf_of", "grace").expect("a label")),
        };
        let mut record = Attestation {
            kind: kind(),
            by: note.actor.clone(),
            at: DateTime::UNIX_EPOCH,
            content_digest: Sha256Digest::of(b"x"),
            digest_version: super::super::CANONICAL_DIGEST,
            bar: bar("bar-1"),
            note: Some(super::super::AttestationNote::new(note.text()).expect("a note")),
            excludes: Vec::new(),
        };
        assert_eq!(ApprovalNote::of(&record), Some(note));
        record.note = Some(super::super::AttestationNote::new("approved").expect("a note"));
        assert_eq!(ApprovalNote::of(&record), None);
    }
}
