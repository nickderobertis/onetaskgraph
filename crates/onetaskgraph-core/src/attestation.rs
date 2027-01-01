//! Content-keyed attestations: a record that someone cleared a task's, a project's or a
//! document's authored content against a bar, which goes void the moment that content or the
//! bar it was cleared against moves.
//!
//! This module is the one declaration of the shapes — [`Attestation`], [`AttestationCheck`],
//! [`ProjectAttestationCheck`] and [`Attested`] — that the command line answers with and both
//! SDKs are generated from, and of the digest a record is keyed on. The verbs that record and
//! check one are the engine's ([`crate::Engine::attest`] and its siblings).
//!
//! # The record
//!
//! An item holds its attestations under the reserved metadata key
//! [`MetadataKey::ATTESTATIONS_KEY`] (`onetaskgraph.attestations`): a JSON object mapping an
//! attestation kind to the one record of that kind, so recording a kind again replaces it:
//!
//! ```json
//! {"design-approval": {"kind": "design-approval", "by": "<attester label>",
//!   "at": "<RFC 3339>", "content_digest": "sha256:<hex>", "digest_version": 4,
//!   "bar": "<fingerprint>", "note": "<optional text>", "excludes": ["<caller key>", "…"]}}
//! ```
//!
//! `note` is left out when none was given, `excludes` when it is empty, and `digest_version`
//! when it is `1`, so a record of version 1 reads back and serialises again byte for byte.
//!
//! # The digest
//!
//! `content_digest` is computed by the store, never handed to it: `sha256:` and the lowercase
//! hex SHA-256 of the canonical JSON (keys sorted at every depth, no insignificant whitespace)
//! of the item's **authored content**. `digest_version` says which document it is taken
//! over; a check computes the digest under the version the record names, and only that one.
//!
//! - **Version 1** ([`RAW_DIGEST`], the record naming none): `content` is the body as it is
//!   stored, byte for byte. Every release before `digest_version` existed wrote this, and
//!   [`content_digest`], [`TaskContentDigest`] and `task digest` answer it still and always will:
//!   a caller recording it beside a decision — onepipeline's settlements among them — keeps
//!   reading the same bytes for the same item.
//! - **Version 2** ([`CANONICAL_DIGEST`], [`canonical_content_digest`]): `content` is the body's
//!   canonical Markdown form ([`canonical::canonical_markdown`]), or `null` for an item with no
//!   body. This version retains the lineage-root dependency identity described below.
//! - **Version 3** ([`VISIBLE_GRAPH_DIGEST`]): the same canonical content, but dependencies
//!   name endpoints by their random destination-local [`GRAPH_IDENTITY_KEY`] when present,
//!   otherwise by their visible qualified IDs (or opaque tracker designators and IDs). Only
//!   endpoint metadata is read, reusing a project check's member listing; no lineage or private
//!   correspondence is consulted. The document adds `digest_version: 3`; an identity is
//!   spelled `id:<NUL>graph:<UUID>` (NUL is U+0000) at the released `AuthoredEdge` boundary,
//!   a spelling no valid destination ID can carry.
//! - **Version 4** ([`IMAGE_BOUND_DIGEST`]): version 3's document, binding every local image
//!   the body references (`![alt](./<name>)`) by its content. The document adds
//!   `digest_version: 4` and `assets: {"<name>": "sha256:<hex>"}`, each referenced image's
//!   SHA-256 — `null` for one the item holds no bytes of — taken from the local bytes, or on a
//!   hosted copy from its `onetaskgraph.assets` record (`{name: {sha256, url}}`), whose served
//!   URLs the canonical content reads as the `./<name>` each serves, so a source and its copy
//!   digest alike ([`Images`]). New attestations, document approvals and copies rebinding valid
//!   reviews write this version. A copy first checks its source record under that record's
//!   version, then binds it to the actual destination content, remapped graph and uploaded
//!   images — only where every uploaded image's SHA-256 is the one reviewed. Absent and void
//!   reviews never gain clearance.
//!
//! A record of version 1, 2 or 3 over an item whose content references a local image checks
//! `void`, `images-unbound` ([`VoidReason::ImagesUnbound`]), whatever its digest says: none of
//! them read an image's bytes, so the item must be reviewed again. Over an item referencing no
//! local image each checks exactly as it always did.
//!
//! A record naming any other version checks `void`, `content-moved`; a release predating the
//! field reads a version-2 record as version 1 and answers the same, so neither ever reads valid
//! by mistake.
//!
//! The canonical form **keeps**, exactly: every word and character of prose after whitespace
//! runs collapse, image alt text included; which text is emphasized, strong or struck through;
//! every link's and image's destination and title; every inline code span and every code block
//! byte for byte, with its info string; heading levels; the kind, order, nesting and start
//! number of lists and their items; block quotes; tables, their rows and their cells; thematic
//! breaks; and HTML blocks and inline HTML, compared after each backslash escape of an ASCII
//! punctuation character is undone.
//!
//! It **erases**: the bullet character; blank lines between blocks and the tight or loose
//! spacing they make; the fence character and length, and whether a code block with no info
//! string is indented or fenced; the emphasis delimiter; where an emphasis, strong or struck
//! span is closed and reopened while the same text keeps the same styling — a span split at
//! each line break, or around an inline code span, which carries no style; soft line breaks and
//! wrapping; a backslash escape that leaves the same character; a table delimiter row's dashes;
//! the line breaks ending the body; and a link labelled with its own `http(s)` address — the
//! scheme a bare domain is linked under and the percent-encoding of the label's non-ASCII
//! characters aside — against that address as an autolink or as plain text — and whether images
//! standing alone on their lines share one paragraph or are set apart, as Linear sets each apart.
//!
//! A relabel is not presentation: a bare address stored as a link under an issue's identifier
//! or a document's title replaces the address's characters with other words, and voids a record
//! checked directly against it. A copy carries a review across one instead, comparing the source's
//! form with the stored body's read with each such link to an address the source held bare as that
//! address (`canonical::canonical_markdown_relabelled`, `section_links::linear_titled`), and re-keys
//! it over the content the destination stored. Nor is Linear's
//! editor shortcut `>>> <summary>` … `>>>`, which the loopback Linear stores as a `+++` section:
//! in CommonMark the one is nested block quotes and the other paragraphs, and no copy sends it —
//! a copy writes a collapsible block as its `+++` section directly
//! ([`ExpandableForm::Linear`](crate::expandable_blocks::ExpandableForm::Linear)), which the Linear
//! source reads back as the block it was written from. Nor is Linear's escaping of an ordered
//! item's number on a line straight after a list item's text (`3\. `): CommonMark parses the sent
//! text as a second, ordered list starting at 3 and the stored text as the item's own words, so
//! the two differ in list structure and a record over one checks `void` over the other.
//!
//! Released digest algorithms are frozen; changing canonical Markdown requires another version.
//!
//! All versions hold:
//!
//! - `title` and `content`, as above;
//! - `answers_digest`: the `answers_digest` of the item's `onetaskgraph.template` entry — the
//!   hash of the answers it was rendered from — or `null` for an item rendered from none;
//! - `repositories`, sorted;
//! - `depends_on`: the item's own forward dependency edges. Versions 1 and 2 use each `[<edge kind>, <far end's
//!   kind>, <far end>]` sorted, where the far end is named by its lineage root: the qualified
//!   id the far end records at `onetaskgraph.lineage`, else at `onetaskgraph.origin`, else its
//!   own, for an item copied from nowhere. A copy files the far end under another id and
//!   records where it came from and the root that came from, so every copy of one far end
//!   names one root without any copy between them being read — or being there at all — while
//!   two items sharing a title never do. A copy out of a source declared private into one that
//!   is not records neither, so as not to name that source: where any source is declared
//!   private, a root in a source that is not — a far end recording none, or the item a far
//!   end records, which is read once for the root it records in turn — is named instead by the
//!   root of the one item of a source declared private whose `onetaskgraph.copies` link names
//!   it: the item it was copied from.
//!   So an edge to `authoring:a` and its copy's edge to `plans:I_x`, where `authoring:a` links
//!   to `plans:I_x`, are both `[<kind>, "task", "lineage:authoring:a"]`. No link, two links,
//!   or a private source that cannot be asked leave the far end its own id, exactly as before.
//!   Every edge whose far end no copy made is spelled as it always was, so a record taken over
//!   one reads the same in every release since attestations landed. A document has none;
//! - `metadata`: every caller-owned metadata key and its value, but those the record
//!   `excludes`.
//!
//! Nothing else is in it: not the status, priority, labels, location, id or version — nor, before
//! version 4, any asset —
//! not any key of the reserved `onetaskgraph.` namespace — the attestations included — so an
//! item's attestation is not voided by recording another, and a copy, which carries every
//! member above and re-keys only what is left out, carries a record that stays true of its
//! copy.
//!
//! The attestation is deliberately policy-free: the store records and checks, and says
//! nothing about who may attest or which kinds anything requires. Recording one on exactly the
//! content a person read, and revoking it, is [`approval`]'s protocol over the same record.

use std::collections::BTreeMap;

use chrono::{DateTime, SecondsFormat, SubsecRound as _, Utc};
use onetaskgraph_plugin_api::{
    DependencyEdge, DependencyKind, Designator, ItemKind, MetadataKey, Repository, SourceName,
    StatusCategory,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::GlobalId;
use crate::template::Sha256Digest;

pub mod approval;
pub mod approval_comment;
pub mod canonical;

/// The digest version of the raw body: what a record naming no `digest_version` was taken under.
pub const RAW_DIGEST: u32 = 1;

/// The frozen version-2 digest, with canonical Markdown and lineage-root edges.
pub const CANONICAL_DIGEST: u32 = 2;

/// Canonical content with dependency endpoints named by destination-local graph identities.
/// No lineage or private-source lookup participates in this version.
pub const VISIBLE_GRAPH_DIGEST: u32 = 3;

/// Version 3's document with every local image its body references bound by content: the
/// document adds `assets`, each referenced image's name to `sha256:<hex>` of its bytes, and a
/// body's served image URLs are read as the `./<name>` each serves. What this release records.
pub const IMAGE_BOUND_DIGEST: u32 = 4;

/// What a version-4 digest reads of an item's images beside its body: where a hosted copy serves
/// each one — so a served URL reads as the `./<name>` reference it was copied from, and a source
/// and its copy digest alike — and the content digest of each image the item holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Images {
    /// Each served URL, to the name of the image served there.
    served: BTreeMap<String, String>,
    /// Each image the item holds, by name, to the lowercase hex SHA-256 of its bytes.
    held: BTreeMap<String, String>,
}

impl Images {
    /// The images an item recording `metadata` holds: what its
    /// [`MetadataKey::ASSETS_KEY`] records it serves, then `listed` — what its source holds of
    /// it, by name and SHA-256 — over that. A record whose assets entry is not the shape the
    /// contract states records nothing served.
    #[must_use]
    pub fn of<'a>(
        metadata: &BTreeMap<String, Value>,
        listed: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        let mut images = Self::default();
        if let Ok(Some(uploads)) = onetaskgraph_plugin_api::AssetUploads::read(metadata) {
            for (name, upload) in uploads.0 {
                images
                    .served
                    .insert(upload.url.clone(), name.as_str().to_owned());
                images
                    .held
                    .insert(name.as_str().to_owned(), upload.sha256.clone());
            }
        }
        for (name, sha256) in listed {
            images.held.insert(name.to_owned(), sha256.to_owned());
        }
        images
    }

    /// These images, with every one `other` holds and these do not: what a copy lands, whose
    /// own record of what it uploaded says which bytes it serves, and whose every other image is
    /// the very bytes the copy carries.
    #[must_use]
    pub fn or(mut self, other: &Self) -> Self {
        for (name, sha256) in &other.held {
            self.held
                .entry(name.clone())
                .or_insert_with(|| sha256.clone());
        }
        self
    }

    /// The SHA-256 held for the image `name`, when one is.
    #[must_use]
    pub fn sha256(&self, name: &str) -> Option<&str> {
        self.held.get(name).map(String::as_str)
    }

    /// `canonical`, a body's canonical form, with each image served at a URL these images
    /// record read as the `./<name>` it serves.
    fn bound(&self, canonical: &Value) -> Value {
        let mut bound = canonical.clone();
        if self.served.is_empty() {
            return bound;
        }
        if let Value::Array(tokens) = &mut bound {
            for token in tokens {
                if let Value::Array(parts) = token
                    && parts.first().and_then(Value::as_str) == Some("image")
                    && let Some(Value::String(destination)) = parts.get_mut(1)
                    && let Some(name) = self.served.get(destination.as_str())
                {
                    *destination = format!("./{name}");
                }
            }
        }
        bound
    }

    /// The local images `bound` — a canonical form read through [`Images::bound`] — references,
    /// each once, by name.
    fn referenced(bound: &Value) -> Vec<String> {
        let mut names = Vec::new();
        for token in bound.as_array().into_iter().flatten() {
            if token.get(0).and_then(Value::as_str) == Some("image")
                && let Some(name) = token
                    .get(1)
                    .and_then(Value::as_str)
                    .and_then(|destination| destination.strip_prefix("./"))
                && onetaskgraph_plugin_api::AssetName::new(name).is_ok_and(|name| name.is_image())
                && !names.iter().any(|held: &String| held == name)
            {
                names.push(name.to_owned());
            }
        }
        names
    }

    /// The local images `content` references, read through these images: what a version-4
    /// digest binds, and what a record of an earlier version cannot speak for.
    #[must_use]
    pub fn references(&self, content: Option<&str>) -> Vec<String> {
        content.map_or_else(Vec::new, |content| {
            Self::referenced(&self.bound(&canonical::canonical_markdown(content)))
        })
    }

    /// Whether every image `content` references holds the same bytes here as in `other`: the
    /// one condition under which a review of one is a review of the other's images.
    #[must_use]
    pub fn agree(&self, other: &Self, content: Option<&str>) -> bool {
        self.references(content)
            .iter()
            .all(|name| self.sha256(name).is_some() && self.sha256(name) == other.sha256(name))
    }
}

/// The visible-ID fallback for a version-3 endpoint carrying no graph identity.
#[must_use]
pub fn visible_edge(near: &SourceName, edge: &DependencyEdge) -> AuthoredEdge {
    let end = if let Some(designator) = edge.to.designator() {
        FarEnd::Opaque {
            designator: designator.clone(),
            id: edge.to.id().to_owned(),
        }
    } else if edge.to.is_native() {
        FarEnd::Id(format!("{near}:{}", edge.to.id()))
    } else {
        FarEnd::Id(edge.to.id().to_owned())
    };
    AuthoredEdge {
        kind: edge.kind,
        far: edge.to.kind,
        end,
    }
}

/// Public, destination-local identity assigned independently to every newly copied item.
pub const GRAPH_IDENTITY_KEY: &str = "onetaskgraph.graph_identity";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "uuid::Uuid", into = "uuid::Uuid")]
pub(crate) struct GraphIdentity(uuid::Uuid);

impl GraphIdentity {
    pub(crate) fn fresh() -> Self {
        use std::hash::{BuildHasher, Hasher};
        // Match create attempts' entropy source without adding another RNG dependency.
        // Every identity has fresh random hasher keys; no source information is hashed.
        let mut bytes = [0u8; 16];
        for (index, chunk) in bytes.chunks_mut(8).enumerate() {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_usize(index);
            hasher.write_u128(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |since| since.as_nanos()),
            );
            chunk.copy_from_slice(&hasher.finish().to_le_bytes());
        }
        Self(uuid::Builder::from_random_bytes(bytes).into_uuid())
    }
}

impl TryFrom<uuid::Uuid> for GraphIdentity {
    type Error = String;
    fn try_from(value: uuid::Uuid) -> Result<Self, Self::Error> {
        if value.get_version_num() == 4 && value.get_variant() == uuid::Variant::RFC4122 {
            Ok(Self(value))
        } else {
            Err("graph identity must be a random version-4 UUID".to_owned())
        }
    }
}

impl From<GraphIdentity> for uuid::Uuid {
    fn from(value: GraphIdentity) -> Self {
        value.0
    }
}

pub(crate) fn graph_identity(
    metadata: &BTreeMap<String, Value>,
) -> Result<Option<GraphIdentity>, String> {
    metadata
        .get(GRAPH_IDENTITY_KEY)
        .map(|value| {
            serde_json::from_value(value.clone())
                .map_err(|error| format!("invalid {GRAPH_IDENTITY_KEY}: {error}"))
        })
        .transpose()
}

pub(crate) fn identified_edge(
    near: &SourceName,
    edge: &onetaskgraph_plugin_api::DependencyEdge,
    identity: Option<GraphIdentity>,
) -> AuthoredEdge {
    let mut authored = visible_edge(near, edge);
    if let Some(identity) = identity {
        // llmlint: ignore[invalid_states_unrepresentable] The released public digest_at accepts AuthoredEdge/FarEnd, so this is its encoding boundary: GraphIdentity stays validated until here. Adding a FarEnd variant breaks exhaustive Rust callers in a fix release. The NUL tag cannot be a validated destination ID, and version 3's document discriminator separates older digest spellings.
        authored.end = FarEnd::Id(format!("\0graph:{}", identity.0));
    }
    authored
}

pub(crate) fn names_identity(edge: &AuthoredEdge, identity: GraphIdentity) -> bool {
    matches!(&edge.end, FarEnd::Id(value) if *value == format!("\0graph:{}", identity.0))
}

const fn raw_digest() -> u32 {
    RAW_DIGEST
}

/// Whether `version` is [`RAW_DIGEST`], which a record leaves unwritten.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` hands the field by reference"
)]
const fn is_raw_digest(version: &u32) -> bool {
    *version == RAW_DIGEST
}

/// What an attestation kind, an attester label or a bar fingerprint may be: a non-empty string
/// of at most this many characters with no line break, so a record reads back on one line.
pub const MAX_LABEL: usize = 200;

/// Why an attestation could not be composed from what a caller gave.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{field} {problem}")]
pub struct AttestationInputError {
    /// Which input: `--kind`, `--by`, `--bar`, `--exclude` or `--note`.
    pub field: &'static str,
    /// What is wrong with it.
    pub problem: String,
}

/// One kind of attestation, such as `plan-review` or `design-approval`: one to 200 letters,
/// digits, `.`, `_` or `-`.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(try_from = "String", into = "String")]
pub struct AttestationKind(String);

impl AttestationKind {
    /// One kind, once it is established it is one.
    ///
    /// # Errors
    ///
    /// [`AttestationInputError`] naming `--kind` for an empty kind, one longer than
    /// [`MAX_LABEL`], or one holding anything but letters, digits, `.`, `_` and `-`.
    pub fn new(kind: impl Into<String>) -> Result<Self, AttestationInputError> {
        let kind = kind.into();
        let problem = if kind.is_empty() {
            Some("is empty; name the kind, such as `design-approval`".to_owned())
        } else if kind.chars().count() > MAX_LABEL {
            Some(format!("is longer than {MAX_LABEL} characters"))
        } else if !kind
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character))
        {
            Some(format!(
                "{kind:?} holds a character that is not a letter, a digit, `.`, `_` or `-`"
            ))
        } else {
            None
        };
        match problem {
            Some(problem) => Err(AttestationInputError {
                field: "--kind",
                problem,
            }),
            None => Ok(Self(kind)),
        }
    }

    /// The kind as it is spelled.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for AttestationKind {
    type Error = AttestationInputError;

    fn try_from(kind: String) -> Result<Self, Self::Error> {
        Self::new(kind)
    }
}

impl From<AttestationKind> for String {
    fn from(kind: AttestationKind) -> Self {
        kind.0
    }
}

impl std::fmt::Display for AttestationKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Who attested, or the fingerprint of a bar: one line of one to 200 characters, not blank.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
pub struct AttestationLabel(String);

impl AttestationLabel {
    /// One label, once it is established it is one; `field` is the flag it came from, which a
    /// refusal names.
    ///
    /// # Errors
    ///
    /// [`AttestationInputError`] naming `field` for a blank label, one longer than
    /// [`MAX_LABEL`], or one holding a line break.
    pub fn new(
        field: &'static str,
        value: impl Into<String>,
    ) -> Result<Self, AttestationInputError> {
        let value = value.into();
        let problem = if value.trim().is_empty() {
            Some("is empty".to_owned())
        } else if value.chars().count() > MAX_LABEL {
            Some(format!("is longer than {MAX_LABEL} characters"))
        } else if value.contains(['\n', '\r']) {
            Some("holds a line break".to_owned())
        } else {
            None
        };
        match problem {
            Some(problem) => Err(AttestationInputError { field, problem }),
            None => Ok(Self(value)),
        }
    }

    /// The label as it is spelled.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for AttestationLabel {
    type Error = AttestationInputError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new("label", value)
    }
}

impl From<AttestationLabel> for String {
    fn from(label: AttestationLabel) -> Self {
        label.0
    }
}

impl std::fmt::Display for AttestationLabel {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

/// What an attester adds: text of any length and any number of lines, not blank.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
pub struct AttestationNote(String);

impl AttestationNote {
    /// One note, once it is established it is not blank.
    ///
    /// # Errors
    ///
    /// [`AttestationInputError`] naming `--note` for a blank one.
    pub fn new(value: impl Into<String>) -> Result<Self, AttestationInputError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(AttestationInputError {
                field: "--note",
                problem: "is empty".to_owned(),
            });
        }
        Ok(Self(value))
    }

    /// The note as it is written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for AttestationNote {
    type Error = AttestationInputError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<AttestationNote> for String {
    fn from(note: AttestationNote) -> Self {
        note.0
    }
}

/// One attestation: who cleared the item's authored content, when, which content and against
/// which bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Attestation {
    /// The kind of attestation this is; the key it is held under.
    pub kind: AttestationKind,
    /// Who attested, as the caller labels them.
    pub by: AttestationLabel,
    /// When it was recorded, in RFC 3339 to the second.
    pub at: DateTime<Utc>,
    /// The digest of the item's authored content when it was recorded, computed by the store
    /// (see the module's documentation).
    pub content_digest: Sha256Digest,
    /// Which digest `content_digest` is: `1` over the raw body, the version a record naming none
    /// is; `2` over canonical Markdown with lineage-root edges; `3` over canonical Markdown
    /// with destination-visible endpoint IDs, without private-source reads; or `4`, what this
    /// release records: version 3 with every local image the body references bound by the
    /// SHA-256 of its bytes. Left out when it is `1`.
    #[serde(default = "raw_digest", skip_serializing_if = "is_raw_digest")]
    #[schemars(!skip_serializing_if)]
    pub digest_version: u32,
    /// The fingerprint of the bar the content was cleared against, as the caller gave it.
    pub bar: AttestationLabel,
    /// What the attester added, when they added anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<AttestationNote>,
    /// The caller-owned metadata keys left out of `content_digest`, sorted; empty when none
    /// were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(!skip_serializing_if)]
    pub excludes: Vec<MetadataKey>,
}

/// What a check of one kind of attestation found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AttestationState {
    /// A record of the kind is there, the item's authored content is the content it cleared,
    /// and the bar asked about, when one was, is the bar it cleared it against.
    Valid,
    /// A record of the kind is there and no longer holds: `reason` says why.
    Void,
    /// The item holds no record of the kind.
    Absent,
}

/// Why a record of an attestation no longer holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum VoidReason {
    /// The item's authored content is not the content the record cleared.
    ContentMoved,
    /// The bar asked about is not the bar the record cleared the content against.
    BarMoved,
    /// The record predates image binding — its digest version is 1, 2 or 3, which read an
    /// image's reference and never its bytes — and the item's content references a local
    /// image: the record cannot say which image was reviewed, so the item must be reviewed
    /// again.
    ImagesUnbound,
}

impl VoidReason {
    /// What the reason means, and what to do about it, for a person reading a check.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::ContentMoved => {
                "the content is not the content the review cleared; review it again"
            }
            Self::BarMoved => "the bar is not the bar the review cleared the content against",
            Self::ImagesUnbound => {
                "the review predates image binding and cannot say which image it approved; \
                 the document must be reviewed again"
            }
        }
    }
}

/// What `attestation check` answers: one kind on one item.
///
/// Every member is always written, `reason` and `record` as `null` when they have nothing to
/// say.
// llmlint: ignore-block[invalid_states_unrepresentable] The task fixes this answer's JSON literally as `{"kind", "state", "reason": null|…, "record": {…}|null}`, four flat members every one always written, and both SDKs and the orchestrators gating on it read that shape; an enum carrying each state's fields would serialise differently. The one constructor, `check` below, only ever builds the three consistent combinations, and `a_check_says_content_before_bar` pins each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AttestationCheck {
    /// The kind asked about.
    pub kind: AttestationKind,
    /// What the check found.
    pub state: AttestationState,
    /// Why the record is void: `null` unless `state` is `void`.
    pub reason: Option<VoidReason>,
    /// The record of the kind the item holds, or `null` when it holds none.
    pub record: Option<Attestation>,
}
// llmlint: ignore-end[invalid_states_unrepresentable]

impl Attestation {
    /// The record as the item's metadata holds it.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let text = |text: &str| Value::String(text.to_owned());
        let mut record = Map::new();
        record.insert("kind".to_owned(), text(self.kind.as_str()));
        record.insert("by".to_owned(), text(self.by.as_str()));
        record.insert("at".to_owned(), Value::String(stamp(self.at)));
        record.insert(
            "content_digest".to_owned(),
            text(self.content_digest.as_str()),
        );
        if !is_raw_digest(&self.digest_version) {
            record.insert(
                "digest_version".to_owned(),
                Value::from(self.digest_version),
            );
        }
        record.insert("bar".to_owned(), text(self.bar.as_str()));
        if let Some(note) = &self.note {
            record.insert("note".to_owned(), text(note.as_str()));
        }
        if !self.excludes.is_empty() {
            record.insert(
                "excludes".to_owned(),
                Value::Array(self.excludes.iter().map(|key| text(key.as_str())).collect()),
            );
        }
        Value::Object(record)
    }
}

impl AttestationCheck {
    /// Whether the record holds.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.state == AttestationState::Valid
    }
}

/// One task's entry in a project's check: the task's qualified id beside what its check found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TaskAttestationCheck {
    /// The task, by qualified id.
    pub id: GlobalId,
    /// What its check found.
    #[serde(flatten)]
    pub check: AttestationCheck,
}

/// What `project attestation check --tasks` answers: one entry per task filed under the
/// project, in the order the source lists them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectAttestationCheck {
    /// The project, by qualified id.
    pub project: GlobalId,
    /// The kind asked about.
    pub kind: AttestationKind,
    /// One entry per task.
    pub tasks: Vec<TaskAttestationCheck>,
}

impl ProjectAttestationCheck {
    /// Whether every task's record holds — a project with no task included.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.tasks.iter().all(|task| task.check.is_valid())
    }
}

/// One kind to check, with its own optional bar.
#[derive(Debug, Clone)]
pub struct AttestationRequirement {
    /// The attestation kind.
    pub kind: AttestationKind,
    /// Require this bar when supplied.
    pub bar: Option<AttestationLabel>,
}

/// The record whose attestation a whole-project check answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AttestationRecord {
    /// The project itself.
    Project,
    /// A task filed under the project.
    Task,
    /// A document of the project.
    Document,
}

impl From<onetaskgraph_plugin_api::MetadataRecord> for AttestationRecord {
    fn from(record: onetaskgraph_plugin_api::MetadataRecord) -> Self {
        use onetaskgraph_plugin_api::MetadataRecord;
        match record {
            MetadataRecord::Project => Self::Project,
            MetadataRecord::Task => Self::Task,
            MetadataRecord::Document => Self::Document,
        }
    }
}

/// One entry in a whole-project check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectRecordCheck {
    /// The qualified item id.
    pub id: GlobalId,
    /// Which record was checked.
    pub record: AttestationRecord,
    /// The kind asked about.
    pub kind: AttestationKind,
    /// What the check found.
    pub state: AttestationState,
    /// Why the record is void; null for other states.
    pub reason: Option<VoidReason>,
    /// The held attestation, omitted when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attestation: Option<Attestation>,
}

impl ProjectRecordCheck {
    pub(crate) fn new(
        id: GlobalId,
        record: onetaskgraph_plugin_api::MetadataRecord,
        check: AttestationCheck,
    ) -> Self {
        Self {
            id,
            record: record.into(),
            kind: check.kind,
            state: check.state,
            reason: check.reason,
            attestation: check.record,
        }
    }
}

/// A project, its selected tasks and its selected documents, across all requested kinds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectAttestationBatch {
    /// The project checked.
    pub project: GlobalId,
    /// Item-major, then requirement order. Task state filters apply to each kind's answer.
    pub entries: Vec<ProjectRecordCheck>,
}

impl ProjectAttestationBatch {
    /// Whether every included answer is valid.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.entries
            .iter()
            .all(|entry| entry.state == AttestationState::Valid)
    }
}

/// Which tasks `project attestation check --tasks` keeps: `--status`, `--not-status` and
/// `--state`. Each list left empty keeps every task; a task is kept when it passes all three.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskCheckFilter {
    /// The status categories a kept task is at — any one of them. Empty keeps every category.
    pub statuses: Vec<StatusCategory>,
    /// The status categories a kept task is at none of.
    pub not_statuses: Vec<StatusCategory>,
    /// The check states a kept task answers — any one of them. Empty keeps every state.
    pub states: Vec<AttestationState>,
}

impl TaskCheckFilter {
    /// Whether a task at `category` can be kept, before its record is read.
    #[must_use]
    pub fn keeps_status(&self, category: StatusCategory) -> bool {
        (self.statuses.is_empty() || self.statuses.contains(&category))
            && !self.not_statuses.contains(&category)
    }

    /// Whether a task whose check answered `state` is kept.
    #[must_use]
    pub fn keeps_state(&self, state: AttestationState) -> bool {
        self.states.is_empty() || self.states.contains(&state)
    }
}

/// What `task digest` answers: the version-1 digest of one task's authored content, the one a
/// `digest_version` 1 attestation records as its `content_digest` for the same content and the
/// same `excludes`, the same bytes in every release; a record this release writes is version 4.
///
/// A caller holding a settlement, a review or any other decision taken against a task's
/// content records this, and a later read of it says whether the content is still the one the
/// decision was taken against, without reaching into the attestation record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TaskContentDigest {
    /// The task, by qualified id.
    pub id: GlobalId,
    /// `sha256:<hex>` over the task's title, content, repositories, caller-owned metadata
    /// not excluded and forward dependency edges.
    pub content_digest: Sha256Digest,
    /// The caller-owned metadata keys left out of it, sorted and without repeats.
    pub excludes: Vec<MetadataKey>,
}

/// What `attest` answers: the record it wrote, on the item it wrote it to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Attested {
    /// The item, by qualified id.
    pub id: GlobalId,
    /// The record as the source holds it after the write.
    pub record: Attestation,
}

/// One far end of an edge, as the digest names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FarEnd {
    /// By its lineage root: the qualified id that roots its chain of copies, as it records it —
    /// its own, for an item copied from nowhere — so it reads the same from every copy of it.
    Lineage(GlobalId),
    /// By its spelling, for a far end no configured source can be asked about.
    Id(String),
    /// By the tracker its designator names and its id there, for an opaque far end: the same
    /// id in another tracker is another item.
    Opaque {
        /// The tracker the endpoint's designator names.
        designator: Designator,
        /// Its id in that tracker.
        id: String,
    },
}

/// One of an item's own forward dependency edges, as the digest reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthoredEdge {
    /// What the edge means.
    pub kind: DependencyKind,
    /// What its far end is.
    pub far: ItemKind,
    /// Its far end.
    pub end: FarEnd,
}

impl AuthoredEdge {
    /// The edge as the digest spells it: `[<edge kind>, <far end's kind>, "lineage:…" | "id:…" |
    /// "opaque:<designator>:<id>"]` — a designator holds no `:`, so the last reads one way.
    fn spelled(&self) -> [String; 3] {
        let kind = match self.kind {
            DependencyKind::Blocks => "blocks",
            DependencyKind::Related => "related",
        };
        let far = match self.far {
            ItemKind::Task => "task",
            ItemKind::Project => "project",
        };
        let end = match &self.end {
            FarEnd::Lineage(root) => format!("lineage:{root}"),
            FarEnd::Id(id) => format!("id:{id}"),
            FarEnd::Opaque { designator, id } => format!("opaque:{designator}:{id}"),
        };
        [kind.to_owned(), far.to_owned(), end]
    }
}

/// The item's authored content, as the digest reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Authored<'a> {
    /// Its title.
    pub title: &'a str,
    /// Its body.
    pub content: Option<&'a str>,
    /// Its repositories.
    pub repositories: &'a [Repository],
    /// Its whole metadata, as a read answers it: the caller's keys are taken from it, and the
    /// `onetaskgraph.template` entry's `answers_digest`.
    pub metadata: &'a BTreeMap<String, Value>,
    /// Its own forward dependency edges.
    pub depends_on: Vec<AuthoredEdge>,
}

/// The version-1 digest of `authored`, over its raw body, leaving out the caller-owned metadata
/// keys `excludes` names. It answers the same bytes for the same item in every release.
#[must_use]
pub fn content_digest(authored: &Authored<'_>, excludes: &[MetadataKey]) -> Sha256Digest {
    digest_over(
        authored,
        excludes,
        json!(authored.content),
        DigestDocument::Legacy,
    )
}

/// The version-2 digest of `authored`, over its body's canonical Markdown form, leaving out the
/// caller-owned metadata keys `excludes` names.
#[must_use]
pub fn canonical_content_digest(authored: &Authored<'_>, excludes: &[MetadataKey]) -> Sha256Digest {
    let content = authored
        .content
        .map_or(Value::Null, canonical::canonical_markdown);
    digest_over(authored, excludes, content, DigestDocument::Legacy)
}

/// The digest of `authored` under digest `version`, or `None` for a version this release does
/// not implement.
#[must_use]
pub fn digest_at(
    version: u32,
    authored: &Authored<'_>,
    excludes: &[MetadataKey],
) -> Option<Sha256Digest> {
    match version {
        RAW_DIGEST => Some(content_digest(authored, excludes)),
        CANONICAL_DIGEST => Some(canonical_content_digest(authored, excludes)),
        VISIBLE_GRAPH_DIGEST => Some(visible_content_digest_reusing(
            authored, excludes, &mut None,
        )),
        IMAGE_BOUND_DIGEST => Some(image_bound_digest_reusing(
            authored,
            excludes,
            &Images::default(),
            &mut None,
        )),
        _ => None,
    }
}

/// [`digest_at`], binding `images` — the images the item holds, and where a copy serves them —
/// under version 4, which [`digest_at`] reads as an item holding none.
#[must_use]
pub fn bound_digest_at(
    version: u32,
    authored: &Authored<'_>,
    excludes: &[MetadataKey],
    images: &Images,
) -> Option<Sha256Digest> {
    digest_at_reusing(version, authored, excludes, &mut None, images)
}

/// [`digest_at`], taking the body's canonical form from `canonical` when it holds one and
/// leaving it there when it did not: a caller digesting one body under several records, or
/// twice, parses it once. `canonical` is to hold nothing or `authored.content`'s canonical form.
pub(crate) fn digest_at_reusing(
    version: u32,
    authored: &Authored<'_>,
    excludes: &[MetadataKey],
    canonical: &mut Option<Value>,
    images: &Images,
) -> Option<Sha256Digest> {
    match version {
        CANONICAL_DIGEST => Some(canonical_content_digest_reusing(
            authored, excludes, canonical,
        )),
        VISIBLE_GRAPH_DIGEST => Some(visible_content_digest_reusing(
            authored, excludes, canonical,
        )),
        IMAGE_BOUND_DIGEST => Some(image_bound_digest_reusing(
            authored, excludes, images, canonical,
        )),
        _ => digest_at(version, authored, excludes),
    }
}

/// The version-4 digest of `authored` holding `images`, reusing `canonical` as
/// [`digest_at_reusing`] does: version 3's document, its content read through
/// [`Images::bound`], with `assets` naming each local image it references by the SHA-256 of
/// its bytes — `null` for one the item holds no bytes for — and `digest_version: 4`.
pub(crate) fn image_bound_digest_reusing(
    authored: &Authored<'_>,
    excludes: &[MetadataKey],
    images: &Images,
    canonical: &mut Option<Value>,
) -> Sha256Digest {
    let content = images.bound(canonical.get_or_insert_with(|| {
        authored
            .content
            .map_or(Value::Null, canonical::canonical_markdown)
    }));
    let assets: Map<String, Value> = Images::referenced(&content)
        .into_iter()
        .map(|name| {
            let held = images.sha256(&name).map_or(Value::Null, |sha256| {
                Value::String(format!("sha256:{sha256}"))
            });
            (name, held)
        })
        .collect();
    digest_over(
        authored,
        excludes,
        content,
        DigestDocument::ImageBound(assets),
    )
}

/// [`canonical_content_digest`], reusing `canonical` as [`digest_at_reusing`] does.
pub(crate) fn canonical_content_digest_reusing(
    authored: &Authored<'_>,
    excludes: &[MetadataKey],
    canonical: &mut Option<Value>,
) -> Sha256Digest {
    let content = canonical
        .get_or_insert_with(|| {
            authored
                .content
                .map_or(Value::Null, canonical::canonical_markdown)
        })
        .clone();
    digest_over(authored, excludes, content, DigestDocument::Legacy)
}

/// The version-3 document is disjoint from both frozen legacy documents, even without edges.
pub(crate) fn visible_content_digest_reusing(
    authored: &Authored<'_>,
    excludes: &[MetadataKey],
    canonical: &mut Option<Value>,
) -> Sha256Digest {
    let content = canonical
        .get_or_insert_with(|| {
            authored
                .content
                .map_or(Value::Null, canonical::canonical_markdown)
        })
        .clone();
    digest_over(authored, excludes, content, DigestDocument::VisibleGraph)
}

/// A digest of everything [`bound_digest_at`] reads of an item but its body, under `version`:
/// while it and the body stand, so does the digest taken of them.
pub(crate) fn digest_beside(
    version: u32,
    authored: &Authored<'_>,
    excludes: &[MetadataKey],
    images: &Images,
) -> Sha256Digest {
    digest_over(
        authored,
        excludes,
        json!([version, images]),
        DigestDocument::VisibleGraph,
    )
}

enum DigestDocument {
    Legacy,
    VisibleGraph,
    ImageBound(Map<String, Value>),
}

/// The authored document, with a discriminator only for version 3. Legacy documents are frozen.
fn digest_over(
    authored: &Authored<'_>,
    excludes: &[MetadataKey],
    content: Value,
    document_kind: DigestDocument,
) -> Sha256Digest {
    let metadata: Map<String, Value> = authored
        .metadata
        .iter()
        .filter(|(key, _)| MetadataKey::new(key.as_str()).is_ok())
        .filter(|(key, _)| {
            !excludes
                .iter()
                .any(|excluded| excluded.as_str() == key.as_str())
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let answers = authored
        .metadata
        .get(MetadataKey::TEMPLATE_KEY)
        .and_then(|entry| entry.get("answers_digest"))
        .cloned()
        .unwrap_or(Value::Null);
    let mut repositories: Vec<&str> = authored
        .repositories
        .iter()
        .map(Repository::as_str)
        .collect();
    repositories.sort_unstable();
    let mut edges: Vec<[String; 3]> = authored
        .depends_on
        .iter()
        .map(AuthoredEdge::spelled)
        .collect();
    edges.sort();
    edges.dedup();
    let mut document = json!({
        "title": authored.title,
        "content": content,
        "answers_digest": answers,
        "repositories": repositories,
        "depends_on": edges,
        "metadata": metadata,
    });
    match document_kind {
        DigestDocument::Legacy => {}
        DigestDocument::VisibleGraph => {
            document["digest_version"] = json!(VISIBLE_GRAPH_DIGEST);
        }
        DigestDocument::ImageBound(assets) => {
            document["digest_version"] = json!(IMAGE_BOUND_DIGEST);
            document["assets"] = Value::Object(assets);
        }
    }
    Sha256Digest::of(canonical(&document).as_bytes())
}

/// `value` as canonical JSON: keys sorted at every depth, no insignificant whitespace.
fn canonical(value: &Value) -> String {
    match value {
        Value::Object(entries) => {
            let sorted: BTreeMap<&String, &Value> = entries.iter().collect();
            let inner: Vec<String> = sorted
                .into_iter()
                .map(|(key, entry)| format!("{}:{}", Value::String(key.clone()), canonical(entry)))
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        Value::Array(entries) => {
            let inner: Vec<String> = entries.iter().map(canonical).collect();
            format!("[{}]", inner.join(","))
        }
        scalar => scalar.to_string(),
    }
}

/// Every entry of the attestations `metadata` holds, by kind, as it is held — readable or not,
/// so a write replacing one kind keeps every other exactly as it was — and none when it holds no
/// attestations entry. [`record_of`] is what reads one as a record.
#[must_use]
pub fn records(metadata: &BTreeMap<String, Value>) -> BTreeMap<String, Value> {
    match metadata.get(MetadataKey::ATTESTATIONS_KEY) {
        Some(Value::Object(entries)) => entries
            .iter()
            .map(|(kind, record)| (kind.clone(), record.clone()))
            .collect(),
        _ => BTreeMap::new(),
    }
}

/// The record of `kind` that `metadata` holds, when it holds one this product can read.
#[must_use]
pub fn record_of(
    metadata: &BTreeMap<String, Value>,
    kind: &AttestationKind,
) -> Option<Attestation> {
    records(metadata)
        .get(kind.as_str())
        .and_then(|record| decoded(kind.as_str(), record))
}

/// The one reading of a stored record held under `kind`: a JSON object of the record's named
/// members whose own `kind` is `kind`, and nothing else. Serde would also read a positional
/// array as the struct; a stored record is an object, so an array is no record — it checks
/// non-valid wherever it is checked, and a copy never re-keys it into a valid one.
pub(crate) fn decoded(kind: &str, value: &Value) -> Option<Attestation> {
    if !value.is_object() {
        return None;
    }
    serde_json::from_value::<Attestation>(value.clone())
        .ok()
        .filter(|record| record.kind.as_str() == kind)
}

/// Hold `record` to the item's current `digest` under the digest version the record names and,
/// when one is asked about, to `bar`. `digest` answers `None` for a version this release does
/// not implement, which checks `void`, `content-moved`.
#[must_use]
pub fn check(
    kind: &AttestationKind,
    record: Option<Attestation>,
    digest: impl FnOnce(u32, &[MetadataKey]) -> Option<Sha256Digest>,
    bar: Option<&AttestationLabel>,
) -> AttestationCheck {
    check_bound(kind, record, digest, false, bar)
}

/// [`check`], of an item whose content references a local image when `images` is: a record of
/// digest version 1, 2 or 3 then checks `void`, `images-unbound`, whatever its digest says,
/// because none of them read an image's bytes.
#[must_use]
pub fn check_bound(
    kind: &AttestationKind,
    record: Option<Attestation>,
    digest: impl FnOnce(u32, &[MetadataKey]) -> Option<Sha256Digest>,
    images: bool,
    bar: Option<&AttestationLabel>,
) -> AttestationCheck {
    let Some(record) = record else {
        return AttestationCheck {
            kind: kind.clone(),
            state: AttestationState::Absent,
            reason: None,
            record: None,
        };
    };
    let reason = if images && predates_images(record.digest_version) {
        Some(VoidReason::ImagesUnbound)
    } else if digest(record.digest_version, &record.excludes).as_ref()
        != Some(&record.content_digest)
    {
        Some(VoidReason::ContentMoved)
    } else if bar.is_some_and(|bar| *bar != record.bar) {
        Some(VoidReason::BarMoved)
    } else {
        None
    };
    AttestationCheck {
        kind: kind.clone(),
        state: if reason.is_some() {
            AttestationState::Void
        } else {
            AttestationState::Valid
        },
        reason,
        record: Some(record),
    }
}

/// Whether a record of digest `version` predates image binding: versions 1 to 3.
#[must_use]
pub const fn predates_images(version: u32) -> bool {
    version >= RAW_DIGEST && version <= VISIBLE_GRAPH_DIGEST
}

/// The instant a record is recorded at: now, to the second.
#[must_use]
pub fn now() -> DateTime<Utc> {
    Utc::now().trunc_subsecs(0)
}

fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn authored(metadata: &BTreeMap<String, Value>) -> Authored<'_> {
        Authored {
            title: "T",
            content: Some("body"),
            repositories: &[],
            metadata,
            depends_on: vec![AuthoredEdge {
                kind: DependencyKind::Blocks,
                far: ItemKind::Task,
                end: FarEnd::Lineage("src:1".parse().expect("a qualified id")),
            }],
        }
    }

    fn key(key: &str) -> MetadataKey {
        MetadataKey::new(key).expect("a caller key")
    }

    #[test]
    fn the_digest_reads_caller_keys_and_answers_and_never_reserved_ones() {
        let mut metadata = BTreeMap::new();
        metadata.insert("myapp.size".to_owned(), json!(3));
        let first = content_digest(&authored(&metadata), &[]);

        // A reserved key — the attestations themselves among them — never moves it.
        metadata.insert(MetadataKey::ATTESTATIONS_KEY.to_owned(), json!({"a": 1}));
        metadata.insert("onetaskgraph.origin".to_owned(), json!("x:1"));
        assert_eq!(content_digest(&authored(&metadata), &[]), first);

        // The answers digest of the provenance entry does, and nothing else of the entry.
        metadata.insert(
            MetadataKey::TEMPLATE_KEY.to_owned(),
            json!({"answers_digest": "sha256:a", "body_digest": "sha256:b"}),
        );
        let answered = content_digest(&authored(&metadata), &[]);
        assert_ne!(answered, first);
        metadata.insert(
            MetadataKey::TEMPLATE_KEY.to_owned(),
            json!({"answers_digest": "sha256:a", "body_digest": "sha256:c"}),
        );
        assert_eq!(content_digest(&authored(&metadata), &[]), answered);

        // A caller key moves it, unless it is excluded.
        metadata.insert("myapp.size".to_owned(), json!(4));
        assert_ne!(content_digest(&authored(&metadata), &[]), answered);
        let mut without = metadata.clone();
        without.remove("myapp.size");
        assert_eq!(
            content_digest(&authored(&metadata), &[key("myapp.size")]),
            content_digest(&authored(&without), &[])
        );

        // An edge to another far end moves it.
        let mut moved = authored(&metadata);
        moved.depends_on[0].end = FarEnd::Id("src:9".into());
        assert_ne!(
            content_digest(&moved, &[]),
            content_digest(&authored(&metadata), &[])
        );
    }

    fn record(kind: &AttestationKind) -> Attestation {
        Attestation {
            kind: kind.clone(),
            by: AttestationLabel::new("--by", "ada").expect("a label"),
            at: DateTime::UNIX_EPOCH,
            content_digest: Sha256Digest::of(b"x"),
            digest_version: CANONICAL_DIGEST,
            bar: AttestationLabel::new("--bar", "bar-1").expect("a label"),
            note: None,
            excludes: Vec::new(),
        }
    }

    /// The three kinds of item a record is held on, each with what it holds beside its body: a
    /// task and a project an edge, a document none.
    const KINDS: [MetadataRecordKind; 3] = [
        MetadataRecordKind::Task,
        MetadataRecordKind::Project,
        MetadataRecordKind::Document,
    ];

    #[derive(Debug, Clone, Copy)]
    enum MetadataRecordKind {
        Task,
        Project,
        Document,
    }

    fn item<'a>(
        kind: MetadataRecordKind,
        body: &'a str,
        metadata: &'a BTreeMap<String, Value>,
    ) -> Authored<'a> {
        let edge = |far| AuthoredEdge {
            kind: DependencyKind::Blocks,
            far,
            end: FarEnd::Lineage("authoring:other".parse().expect("a qualified id")),
        };
        Authored {
            title: "Copied plan reviews survive a tracker's rewrites",
            content: Some(body),
            repositories: &[],
            metadata,
            depends_on: match kind {
                MetadataRecordKind::Task => vec![edge(ItemKind::Task)],
                MetadataRecordKind::Project => vec![edge(ItemKind::Project)],
                MetadataRecordKind::Document => Vec::new(),
            },
        }
    }

    /// A version-2 record taken over `original`, held to `now` as `attestation check` holds it.
    fn checked(kind: MetadataRecordKind, original: &str, now: &str) -> AttestationCheck {
        let metadata = BTreeMap::new();
        let attested = AttestationKind::new("plan-review").expect("a kind");
        let recorded = Attestation {
            content_digest: canonical_content_digest(&item(kind, original, &metadata), &[]),
            ..record(&attested)
        };
        check(
            &attested,
            Some(recorded),
            |version, excludes| digest_at(version, &item(kind, now, &metadata), excludes),
            None,
        )
    }

    /// A sample of `fixtures/linear_rewrites.json`: one rewrite the loopback Linear applies.
    struct LinearRewrite {
        name: String,
        sent: String,
        stored: String,
        /// Whether the rewrite loses something the digest covers, so a review rightly ends.
        voids_review: bool,
    }

    /// Every sample as the loopback stores it: the engine's e2e suite holds the file to the
    /// double, both ways.
    fn linear_rewrites() -> Vec<LinearRewrite> {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("attestation/fixtures/linear_rewrites.json"))
                .expect("the rewrites fixture is JSON");
        cases
            .into_iter()
            .map(|case| {
                let text = |key: &str| case[key].as_str().expect("a string").to_owned();
                LinearRewrite {
                    name: text("rewrite"),
                    sent: text("sent"),
                    stored: text("stored"),
                    voids_review: case
                        .get("voids_review")
                        .is_some_and(|voids| voids.as_bool().expect("`voids_review` is a boolean")),
                }
            })
            .collect()
    }

    /// The plan-shaped corpus, each body beside the loopback Linear's stored form of it.
    const CORPUS: [(&str, &str, &str); 4] = [
        (
            "task",
            include_str!("attestation/fixtures/task.md"),
            include_str!("attestation/fixtures/task.linear.md"),
        ),
        (
            "project",
            include_str!("attestation/fixtures/project.md"),
            include_str!("attestation/fixtures/project.linear.md"),
        ),
        (
            "document",
            include_str!("attestation/fixtures/document.md"),
            include_str!("attestation/fixtures/document.linear.md"),
        ),
        (
            "runbook",
            include_str!("attestation/fixtures/runbook.md"),
            include_str!("attestation/fixtures/runbook.linear.md"),
        ),
    ];

    #[test]
    fn a_record_stays_valid_across_every_rewrite_that_keeps_what_the_digest_covers() {
        let rewrites: Vec<LinearRewrite> = linear_rewrites()
            .into_iter()
            .filter(|rewrite| !rewrite.voids_review)
            .collect();
        let measured = rewrites
            .iter()
            .filter(|rewrite| rewrite.name.starts_with("measured "))
            .count();
        assert_eq!(measured, 7, "the seven measured rewrites are each a sample");
        assert!(
            rewrites
                .iter()
                .any(|rewrite| rewrite.name == "all of them together")
        );
        let cases = rewrites
            .iter()
            .map(|rewrite| {
                (
                    rewrite.name.as_str(),
                    rewrite.sent.as_str(),
                    rewrite.stored.as_str(),
                )
            })
            .chain(CORPUS);
        for (name, sent, stored) in cases {
            assert_ne!(sent, stored, "{name}: the sample is rewritten");
            for kind in KINDS {
                let held = checked(kind, sent, stored);
                assert_eq!(
                    (held.state, held.reason),
                    (AttestationState::Valid, None),
                    "{kind:?} {name}: {sent:?} against {stored:?}"
                );
                // And raw, the same rewrite moves the version-1 digest: it is presentation the
                // canonical form erases, not bytes that happened to be equal.
                let metadata = BTreeMap::new();
                assert_ne!(
                    content_digest(&item(kind, sent, &metadata), &[]),
                    content_digest(&item(kind, stored, &metadata), &[]),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn a_record_is_void_after_a_rewrite_that_drops_a_links_title() {
        let lossy: Vec<LinearRewrite> = linear_rewrites()
            .into_iter()
            .filter(|rewrite| rewrite.voids_review)
            .collect();
        let names: Vec<&str> = lossy.iter().map(|rewrite| rewrite.name.as_str()).collect();
        assert_eq!(names, ["a titled link's title dropped"]);
        for LinearRewrite {
            name, sent, stored, ..
        } in &lossy
        {
            for kind in KINDS {
                let held = checked(kind, sent, stored);
                assert_eq!(
                    (held.state, held.reason),
                    (AttestationState::Void, Some(VoidReason::ContentMoved)),
                    "{kind:?} {name}: {sent:?} against {stored:?}"
                );
            }
        }
    }

    #[test]
    fn a_record_stays_valid_across_each_other_presentation_change_the_form_erases() {
        for (change, original, now) in [
            ("a `+` bullet", "- one\n- two\n", "+ one\n+ two\n"),
            (
                "a tight list made loose",
                "- one\n- two\n  - nested\n",
                "- one\n\n- two\n\n  - nested\n",
            ),
            (
                "an `_` emphasis delimiter",
                "A *word* here.",
                "A _word_ here.",
            ),
            (
                "a paragraph re-wrapped",
                "One two three\nfour five six.",
                "One two\nthree four five\nsix.",
            ),
            (
                "a backslash escape leaving the same character",
                "Price: 5 dollars! See #3.",
                "Price: 5 dollars\\! See \\#3.",
            ),
            (
                "an indented code block written fenced",
                "Before.\n\n    let x = 1;\n      indented();\n\nAfter.",
                "Before.\n\n```\nlet x = 1;\n  indented();\n```\n\nAfter.",
            ),
            (
                "a table delimiter row's dash count",
                "| A | B |\n| --- | :--- |\n| x | y |",
                "| A | B |\n| - | :------ |\n| x | y |",
            ),
            (
                "an autolink as a link labelled with its own destination",
                "See <https://example.com/a> now.",
                "See [https://example.com/a](https://example.com/a) now.",
            ),
            (
                "a bare non-ASCII address as a link labelled with itself",
                "See https://example.com/日本語-é now.",
                "See [https://example.com/日本語-é](https://example.com/%E6%97%A5%E6%9C%AC%E8%AA%9E-%C3%A9) now.",
            ),
        ] {
            for kind in KINDS {
                let held = checked(kind, original, now);
                assert_eq!(
                    (held.state, held.reason),
                    (AttestationState::Valid, None),
                    "{kind:?}: {change}"
                );
            }
        }
    }

    /// One body holding every property the form keeps, which each case below changes once.
    const KEPT: &str = "\
# Title

## Section

Some prose with a word here.

![alt text](https://example.com/i.png \"image title\")

See [a link](https://example.com/l \"link title\") and `code` inline.

```rust
let x = 1;
```

Then:

    indented code

- a
- b
- c
  - nested

3. three
4. four

- [ ] open task
- [x] done task

Two lines
softly broken.

> quoted paragraph

| H |
| - |
| cell |

---

<div>
<!-- a comment [x] -->
</div>

Some <span>inline</span> HTML.

https://linear.app/w/issue/TES2-1 and https://linear.app/w/document/design-abc
";

    #[test]
    fn a_record_is_void_after_one_change_to_any_property_the_form_keeps() {
        for (change, from, to) in [
            ("a word of prose", "a word here", "a term here"),
            ("an image's alt text", "alt text", "alt words"),
            ("a word made strong", "a word here", "a **word** here"),
            ("a word emphasized", "a word here", "a *word* here"),
            ("a word struck through", "a word here", "a ~~word~~ here"),
            ("a link destination", "example.com/l", "example.com/m"),
            ("a link title", "link title", "link name"),
            (
                "an image destination",
                "example.com/i.png",
                "example.com/j.png",
            ),
            ("an image title", "image title", "image name"),
            ("a byte of an inline code span", "`code`", "`code `"),
            (
                "a byte of a fenced block's code",
                "let x = 1;",
                "let x =  1;",
            ),
            ("a fenced block's info string", "```rust", "```text"),
            (
                "a byte of an indented code block",
                "    indented code",
                "    indented-code",
            ),
            ("a heading level", "## Section", "### Section"),
            (
                "a bullet list made ordered",
                "- a\n- b\n- c\n  - nested",
                "1. a\n2. b\n3. c\n   - nested",
            ),
            (
                "an ordered list's start number",
                "3. three\n4. four",
                "5. three\n6. four",
            ),
            ("two list items swapped", "- a\n- b\n", "- b\n- a\n"),
            ("an item moved one nesting level", "  - nested", "- nested"),
            (
                "a paragraph moved into a block quote",
                "Some prose with a word here.",
                "> Some prose with a word here.",
            ),
            (
                "a paragraph moved out of a block quote",
                "> quoted paragraph",
                "quoted paragraph",
            ),
            ("a table cell's text", "| cell |", "| cells |"),
            ("a table row added", "| cell |", "| cell |\n| another |"),
            ("a thematic break removed", "---\n\n", ""),
            ("a byte of an HTML block", "<div>", "<div >"),
            (
                "a task's checkbox ticked",
                "- [ ] open task",
                "- [x] open task",
            ),
            (
                "a hard line break where a space was",
                "Some prose with",
                "Some prose\\\nwith",
            ),
            (
                "a soft line break made hard",
                "Two lines\nsoftly",
                "Two lines  \nsoftly",
            ),
            (
                "a bracket inside an HTML comment",
                "comment [x]",
                "comment [y]",
            ),
            ("a byte of inline HTML", "<span>", "<span >"),
            (
                "a bare Linear issue address relabelled under its identifier",
                "https://linear.app/w/issue/TES2-1",
                "[TES2-1](https://linear.app/w/issue/TES2-1)",
            ),
            (
                "a bare Linear document address relabelled under its title",
                "https://linear.app/w/document/design-abc",
                "[The design](https://linear.app/w/document/design-abc)",
            ),
        ] {
            assert_eq!(
                KEPT.matches(from).count(),
                1,
                "{change}: {from:?} is in the body once"
            );
            let changed = KEPT.replace(from, to);
            for kind in KINDS {
                let held = checked(kind, KEPT, &changed);
                assert_eq!(
                    (held.state, held.reason),
                    (AttestationState::Void, Some(VoidReason::ContentMoved)),
                    "{kind:?}: {change}"
                );
            }
        }
        for kind in KINDS {
            assert!(checked(kind, KEPT, KEPT).is_valid(), "{kind:?}");
        }
    }

    /// Linear escaping an ordered item's number on the line after a list item's text is not
    /// presentation: CommonMark reads the sent text as a second list, ordered from 3, and the
    /// stored text as the item's own words, so the record goes void — as it does when the
    /// ordered list's start number moves.
    #[test]
    fn linear_s_lazy_ordered_item_rewrite_changes_the_list_and_voids_a_record() {
        let sent = "* a list item whose text wraps onto\n3. a lazy line\n* the next list item";
        for now in [
            // As the loopback Linear stores it.
            "* a list item whose text wraps onto\n  3\\. a lazy line\n* the next list item",
            "* a list item whose text wraps onto\n4. a lazy line\n* the next list item",
        ] {
            for kind in KINDS {
                assert_eq!(
                    checked(kind, sent, now).reason,
                    Some(VoidReason::ContentMoved),
                    "{kind:?}: {now:?}"
                );
            }
        }
        // While the escaped spelling, rewritten again only in presentation, still holds.
        let escaped = "* a list item whose text wraps onto\n  3\\. a lazy line";
        let respelled = "- a list item whose text wraps onto\n3\\. a lazy line";
        assert!(checked(KINDS[0], escaped, respelled).is_valid());
    }

    #[test]
    fn a_copy_reads_an_address_linear_labelled_by_what_it_reported_as_the_bare_address_sent() {
        let sent = "See https://linear.app/w/issue/TES2-7, https://linear.app/w/document/d-1a2b \
                    and https://linear.app/w/project/p-3c4d.";
        // What the copy wrote there, by address: the document's and the project's titles.
        let titles = BTreeMap::from([
            (
                "https://linear.app/w/document/d-1a2b".to_owned(),
                "Reference design".to_owned(),
            ),
            (
                "https://linear.app/w/project/p-3c4d".to_owned(),
                "Launch".to_owned(),
            ),
        ]);
        let reads = |stored: &str, titles: &BTreeMap<String, String>| {
            canonical::canonical_markdown_relabelled(stored, &|destination, label| {
                crate::section_links::linear_titled(destination, label, sent, titles)
            }) == canonical::canonical_markdown(sent)
        };
        let titled = "See [TES2-7](https://linear.app/w/issue/TES2-7), \
                      [Reference design](https://linear.app/w/document/d-1a2b) \
                      and [Launch](https://linear.app/w/project/p-3c4d).";
        assert!(
            reads(titled, &titles),
            "each address under what the destination reported it by says what was sent"
        );
        for (stored, why) in [
            (
                "See [TES2-8](https://linear.app/w/issue/TES2-7), \
                 [Reference design](https://linear.app/w/document/d-1a2b) \
                 and [Launch](https://linear.app/w/project/p-3c4d).",
                "an issue under another identifier",
            ),
            (
                "See [TES2-7](https://linear.app/w/issue/TES2-7), \
                 [Anything at all](https://linear.app/w/document/d-1a2b) \
                 and [Launch](https://linear.app/w/project/p-3c4d).",
                "a document under a label that is not its reported title",
            ),
            (
                "See [TES2-7](https://linear.app/w/issue/TES2-7), \
                 [Reference design](https://linear.app/w/document/d-1a2b) \
                 and [Ship it now](https://linear.app/w/project/p-3c4d).",
                "a project under a label that is not its reported title",
            ),
            (
                "See [TES2-7](https://linear.app/w/issue/TES2-7), \
                 [Reference design](https://linear.app/w/document/other) \
                 and [Launch](https://linear.app/w/project/p-3c4d).",
                "a document the body did not name",
            ),
            (
                "See [TES2-7](https://linear.app/w/issue/TES2-7), \
                 [Reference design](https://linear.app/w/document/d-1a2b) \
                 and [Launch](https://linear.app/w/project/p-3c4d). \
                 [Launch](https://linear.app/w/project/p-3c4d)",
                "a link added beside the addresses",
            ),
        ] {
            assert!(!reads(stored, &titles), "{why}");
        }
        assert!(
            !reads(titled, &BTreeMap::new()),
            "a document or project whose title the copy does not hold is not taken on its label"
        );
        let elsewhere = "See https://example.com/doc.";
        assert_ne!(
            canonical::canonical_markdown_relabelled(
                "See [Doc](https://example.com/doc).",
                &|destination, label| {
                    crate::section_links::linear_titled(destination, label, elsewhere, &titles)
                },
            ),
            canonical::canonical_markdown(elsewhere),
            "an address that is not Linear's is a link of its own"
        );
        assert_ne!(
            canonical::canonical_markdown(titled),
            canonical::canonical_markdown(sent),
            "the form a digest is taken over keeps a label as a link"
        );
    }

    /// The version-2 digest of each corpus body, as a task, pinned: a change to the form, or to
    /// the parser beneath it, that moves any of them is a version 3, not an edit of version 2.
    #[test]
    fn the_canonical_digests_of_the_corpus_are_pinned() {
        let metadata = BTreeMap::new();
        let pinned = [
            (
                "task",
                "sha256:376e5c8b663a5b9452b725f59a96d87ea190c11c8872c23d72a5ca7dac4a5ffd",
            ),
            (
                "project",
                "sha256:23fa80f69c347fa16bf6ff9af4f68a086c5cf5881b71111dda11adaf7d394fc0",
            ),
            (
                "document",
                "sha256:f006cc0fb3b9f955cd34faf102cebbc9ce096d9cb2f1c81fac51c89f0c5120e9",
            ),
            (
                "runbook",
                "sha256:9fdb17b0ee73354b6238e04e43dd82fa243c72cfb6cbb14de1ade7f755eeb011",
            ),
        ];
        for ((name, sent, stored), (pinned_name, digest)) in CORPUS.into_iter().zip(pinned) {
            assert_eq!(name, pinned_name);
            for body in [sent, stored] {
                assert_eq!(
                    canonical_content_digest(&item(MetadataRecordKind::Task, body, &metadata), &[])
                        .as_str(),
                    digest,
                    "{name}"
                );
            }
        }
        let empty = Authored {
            content: None,
            ..item(MetadataRecordKind::Document, "", &metadata)
        };
        assert_eq!(
            canonical_content_digest(&empty, &[]).as_str(),
            "sha256:8609d91c4662f4fc2e73593934827a12b2d7a91c084a05c89f8180373a061e3f",
            "a body-less item's content is `null`"
        );
        assert_eq!(
            canonical_content_digest(&empty, &[]),
            content_digest(&empty, &[]),
            "the two documents agree on an item with no body"
        );
    }

    #[test]
    fn a_record_checks_under_the_version_it_names_and_no_other() {
        let metadata = BTreeMap::new();
        let attested = AttestationKind::new("plan-review").expect("a kind");
        let kind = MetadataRecordKind::Task;
        let raw = Attestation {
            content_digest: content_digest(&item(kind, "- one\n", &metadata), &[]),
            digest_version: RAW_DIGEST,
            ..record(&attested)
        };
        let against = |record: &Attestation, body: &str| {
            check(
                &attested,
                Some(record.clone()),
                |version, excludes| digest_at(version, &item(kind, body, &metadata), excludes),
                None,
            )
        };
        assert!(against(&raw, "- one\n").is_valid());
        // Held to the raw body, a bullet character moves it.
        assert_eq!(
            against(&raw, "* one\n").reason,
            Some(VoidReason::ContentMoved)
        );
        // A version this release does not implement never reads valid.
        let unknown = Attestation {
            digest_version: 999,
            ..raw.clone()
        };
        assert_eq!(
            against(&unknown, "- one\n").reason,
            Some(VoidReason::ContentMoved)
        );
        // A version-1 record writes no `digest_version`, and reads back as version 1.
        let value = raw.to_value();
        assert!(value.get("digest_version").is_none(), "{value}");
        let read: Attestation = serde_json::from_value(value.clone()).expect("a record");
        assert_eq!(read.digest_version, RAW_DIGEST);
        assert_eq!(serde_json::to_value(&read).expect("JSON"), value);
        let canonical = record(&attested);
        assert_eq!(canonical.to_value()["digest_version"], 2);
    }

    #[test]
    fn a_check_says_content_before_bar() {
        let kind = AttestationKind::new("design-approval").expect("a kind");
        let held = || Some(Sha256Digest::of(b"x"));
        let bar = |text: &str| AttestationLabel::new("--bar", text).expect("a bar");
        let valid = check(
            &kind,
            Some(record(&kind)),
            |_, _| held(),
            Some(&bar("bar-1")),
        );
        assert_eq!((valid.state, valid.reason), (AttestationState::Valid, None));
        let other = check(
            &kind,
            Some(record(&kind)),
            |_, _| held(),
            Some(&bar("bar-2")),
        );
        assert_eq!(other.reason, Some(VoidReason::BarMoved));
        let moved = check(
            &kind,
            Some(record(&kind)),
            |_, _| Some(Sha256Digest::of(b"y")),
            Some(&bar("bar-2")),
        );
        assert_eq!(moved.reason, Some(VoidReason::ContentMoved));
        let absent = check(&kind, None, |_, _| unreachable!(), None);
        assert_eq!(
            (absent.state, absent.record),
            (AttestationState::Absent, None)
        );
    }

    #[test]
    fn a_record_reads_back_as_it_serialises() {
        let kind = AttestationKind::new("plan-review").expect("a kind");
        let noted = Attestation {
            note: Some(AttestationNote::new("n").expect("a note")),
            excludes: vec![key("myapp.k")],
            ..record(&kind)
        };
        assert_eq!(
            noted.to_value(),
            serde_json::to_value(&noted).expect("JSON")
        );
        let bare = record(&kind);
        assert_eq!(bare.to_value(), serde_json::to_value(&bare).expect("JSON"));
        assert!(bare.to_value().get("note").is_none());
        assert_eq!(bare.to_value()["at"], "1970-01-01T00:00:00Z");
        let mut held = BTreeMap::new();
        held.insert(
            MetadataKey::ATTESTATIONS_KEY.to_owned(),
            json!({"plan-review": noted.to_value(), "other": {"kind": "other"}}),
        );
        assert_eq!(record_of(&held, &kind), Some(noted));
        let other = AttestationKind::new("other").expect("a kind");
        assert_eq!(
            record_of(&held, &other),
            None,
            "an unreadable record is passed over"
        );
    }

    #[test]
    fn a_kind_and_a_label_are_refused_by_their_flag() {
        assert!(AttestationKind::new("plan-review").is_ok());
        assert_eq!(AttestationKind::new("").unwrap_err().field, "--kind");
        assert!(AttestationKind::new("two words").is_err());
        assert_eq!(
            AttestationLabel::new("--by", "a\nb").unwrap_err().field,
            "--by"
        );
        assert_eq!(
            AttestationLabel::new("--bar", " ").unwrap_err().field,
            "--bar"
        );
        assert!(AttestationNote::new("a\nb").is_ok());
        assert_eq!(AttestationNote::new("").unwrap_err().field, "--note");
        assert_eq!(stamp(DateTime::UNIX_EPOCH), "1970-01-01T00:00:00Z");
    }
}
