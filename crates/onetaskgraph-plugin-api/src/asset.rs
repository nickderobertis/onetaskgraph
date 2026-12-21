//! Assets — images and other files: the one Markdown convention that references one, the shapes
//! a source reads and writes them in, and the record a hosted source keeps of what it uploaded.
//!
//! # The convention
//!
//! In a task's or a document's content, an image asset is referenced by a Markdown image whose
//! target is `./<name>` — `![<alt>](./<name>)` — where `<name>` is an [`AssetName`] ending,
//! case-insensitively, in `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp` or `.svg`; and any other file
//! asset by an ordinary Markdown link whose target is `./<name>` — `[<text>](./<name>)` — where
//! `<name>` ends in any other extension (`./report.html`). An [`AssetName`] is a bare file name
//! with no `/`, no `\` and no `..`, and an extension after a non-empty stem. Nothing else is an
//! asset reference: every other link, absolute or relative, an image or a link whose target has
//! a directory or no `./`, an image of a file that is not an image, and a plain link to an image
//! name — `[x](./<name>.png)` — is left exactly as written.
//!
//! **A link to a file is a reference only where the record holds an asset of that name.** A
//! person's content has always been free to link a relative `./notes.txt`, and it still is: a
//! write given no asset of that name, from a record holding none, leaves the link exactly as
//! written and asks for nothing — only an image reference must be given or held. Only an image outside code is a reference: one
//! whose `!` is escaped with a backslash, and image syntax inside an inline code span or a
//! fenced or indented code block — as CommonMark decides what is code — is text like any
//! other, so a record whose only image syntax is of those kinds holds no asset. [`asset_references`] is the one reader of the
//! convention and [`rewrite_asset_references`] the one writer, so the engine and every plugin
//! agree about which text is a reference.
//!
//! # What crosses the seam
//!
//! A record's assets are read as [`Asset`]s — name, SHA-256, content type and, for a source
//! that keeps them on this machine, the path holding the bytes — and their bytes one asset at
//! a time. They are written as an [`AssetWrite`] beside the record's own write: one
//! [`AssetPayload`] per asset the content references, and the destination record's existing
//! [`AssetUploads`] when it has one. A payload whose SHA-256 equals the one recorded there
//! carries no bytes, because the destination already serves exactly those.

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;

use base64::Engine as _;
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{MetadataKey, NativeId, SourceError};

/// The extensions an image asset may end in, lower-cased, each with the content type it is
/// stored and served as.
const EXTENSIONS: [(&str, AssetContentType); 6] = [
    ("png", AssetContentType::Png),
    ("jpg", AssetContentType::Jpeg),
    ("jpeg", AssetContentType::Jpeg),
    ("gif", AssetContentType::Gif),
    ("webp", AssetContentType::Webp),
    ("svg", AssetContentType::Svg),
];

/// The extensions of the files that are not images whose content type is named, lower-cased;
/// a file of any other extension is [`AssetContentType::OctetStream`].
const FILE_EXTENSIONS: [(&str, AssetContentType); 10] = [
    ("html", AssetContentType::Html),
    ("htm", AssetContentType::Html),
    ("txt", AssetContentType::PlainText),
    ("log", AssetContentType::PlainText),
    ("md", AssetContentType::Markdown),
    ("csv", AssetContentType::Csv),
    ("json", AssetContentType::Json),
    ("pdf", AssetContentType::Pdf),
    ("zip", AssetContentType::Zip),
    ("xml", AssetContentType::Xml),
];

/// The prefix an asset reference's target carries before the name.
const REFERENCE_PREFIX: &str = "./";

/// One asset's name: a bare file name with an extension after a non-empty stem.
///
/// Validated wherever one is built, deserialized included: non-empty, no `/`, no `\`, no
/// `..`, no whitespace, control character or parenthesis — none of which a bare Markdown link
/// target can hold — and an extension after a non-empty stem. A name ending, case-insensitively,
/// in `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp` or `.svg` is an image ([`Self::is_image`]); any
/// other is a file. The name is kept exactly as written, case
/// included: it is the text a reference names and the file name a source stores the bytes
/// under.
#[derive(
    Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(try_from = "String", into = "String")]
pub struct AssetName(String);

impl AssetName {
    /// One name, once it is established that it is one.
    ///
    /// # Errors
    ///
    /// A message naming the name and what is wrong with it, and what to write instead.
    pub fn new(name: impl Into<String>) -> Result<Self, String> {
        let name = name.into();
        let refuse = |why: &str| {
            Err(format!(
                "the asset name {name:?} {why}; an asset is a bare file name with an \
                 extension, such as an image ending in .png, .jpg, .jpeg, .gif, .webp or .svg, \
                 or a file such as report.html"
            ))
        };
        if name.is_empty() {
            return refuse("is empty");
        }
        if name.contains('/') || name.contains('\\') {
            return refuse("has a directory in it");
        }
        if name.contains("..") {
            return refuse("contains `..`");
        }
        if name
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
        {
            return refuse("contains whitespace or a control character");
        }
        if name.contains(['(', ')', '<', '>']) {
            return refuse("contains a parenthesis or an angle bracket");
        }
        if content_type_of(&name).is_none() {
            return refuse("has no extension after a non-empty stem");
        }
        Ok(Self(name))
    }

    /// The name, as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The content type its extension stores and serves it as.
    #[must_use]
    pub fn content_type(&self) -> AssetContentType {
        content_type_of(&self.0).expect("an `AssetName` has an extension after a non-empty stem")
    }

    /// Whether it names an image — one ending in an image extension — referenced as
    /// `![alt](./<name>)`, rather than a file referenced as `[text](./<name>)`.
    #[must_use]
    pub fn is_image(&self) -> bool {
        self.content_type().is_image()
    }
}

impl fmt::Display for AssetName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl TryFrom<String> for AssetName {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<AssetName> for String {
    fn from(value: AssetName) -> Self {
        value.0
    }
}

/// The content type of a name's extension, when it has one after a non-empty stem: an image
/// type for an image extension, a named file type for one [`FILE_EXTENSIONS`] names, and
/// [`AssetContentType::OctetStream`] for any other.
fn content_type_of(name: &str) -> Option<AssetContentType> {
    let (stem, extension) = name.rsplit_once('.')?;
    if stem.is_empty() || extension.is_empty() {
        return None;
    }
    Some(
        EXTENSIONS
            .iter()
            .chain(FILE_EXTENSIONS.iter())
            .find(|(accepted, _)| extension.eq_ignore_ascii_case(accepted))
            .map_or(AssetContentType::OctetStream, |(_, content_type)| {
                *content_type
            }),
    )
}

/// The content type an asset is stored and served as, decided by its name's extension alone:
/// one of the six image types, or the type of a file that is not an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum AssetContentType {
    /// `.png`.
    #[serde(rename = "image/png")]
    Png,
    /// `.jpg` and `.jpeg`.
    #[serde(rename = "image/jpeg")]
    Jpeg,
    /// `.gif`.
    #[serde(rename = "image/gif")]
    Gif,
    /// `.webp`.
    #[serde(rename = "image/webp")]
    Webp,
    /// `.svg`. Its bytes are stored and sent exactly as given, with nothing sanitized,
    /// sniffed or rewritten, as for every other type.
    #[serde(rename = "image/svg+xml")]
    Svg,
    /// `.html` and `.htm`, a file that is not an image, as every type below is.
    #[serde(rename = "text/html")]
    Html,
    /// `.txt` and `.log`.
    #[serde(rename = "text/plain")]
    PlainText,
    /// `.md`.
    #[serde(rename = "text/markdown")]
    Markdown,
    /// `.csv`.
    #[serde(rename = "text/csv")]
    Csv,
    /// `.json`.
    #[serde(rename = "application/json")]
    Json,
    /// `.pdf`.
    #[serde(rename = "application/pdf")]
    Pdf,
    /// `.zip`.
    #[serde(rename = "application/zip")]
    Zip,
    /// `.xml`.
    #[serde(rename = "application/xml")]
    Xml,
    /// A file of any other extension.
    #[serde(rename = "application/octet-stream")]
    OctetStream,
}

impl AssetContentType {
    /// The media type, as it is serialized.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Svg => "image/svg+xml",
            Self::Html => "text/html",
            Self::PlainText => "text/plain",
            Self::Markdown => "text/markdown",
            Self::Csv => "text/csv",
            Self::Json => "application/json",
            Self::Pdf => "application/pdf",
            Self::Zip => "application/zip",
            Self::Xml => "application/xml",
            Self::OctetStream => "application/octet-stream",
        }
    }

    /// Whether it is one of the six image types.
    #[must_use]
    pub fn is_image(self) -> bool {
        matches!(
            self,
            Self::Png | Self::Jpeg | Self::Gif | Self::Webp | Self::Svg
        )
    }
}

/// Whether `digest` is a SHA-256 as this contract spells one: 64 lowercase hex digits.
#[must_use]
pub fn is_sha256(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The lowercase hex SHA-256 of `bytes`: what [`Asset::sha256`], [`AssetPayload::sha256`] and
/// [`AssetUpload::sha256`] hold.
#[must_use]
pub fn asset_sha256(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        // Writing to a `String` never fails.
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// One asset a record holds, as a read reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Asset {
    /// Its name, which the record's content references as `./<name>`.
    pub name: AssetName,
    /// The lowercase hex SHA-256 of its bytes.
    // llmlint: ignore[invalid_states_unrepresentable] This member's JSON shape — a lowercase hex string — is the asset contract `docs/plugin-protocol.md` §4.9a states, and plugins in other crates and other languages read and write it as exactly that. The digest is computed by `asset_sha256` wherever it is made, and every source that receives bytes refuses them unless they hash to it before storing anything; a recorded one is checked as a digest where `AssetUploads::read` reads it.
    pub sha256: String,
    /// The content type its extension gives it.
    // llmlint: ignore[invalid_states_unrepresentable] `show --json` prints `content_type` beside the name, as the README states, and a source only ever builds an `Asset` from `AssetName::content_type`; nothing receives one from outside to trust, so there is no boundary a contradictory pair could enter through.
    pub content_type: AssetContentType,
    /// The absolute path holding its bytes on this machine, for a source that keeps them
    /// here; `null` for a hosted source.
    // llmlint: ignore[invalid_states_unrepresentable] This member is an absolute path string or null in what `show --json` prints, as the README states. Only a source reports it, from the path it wrote the bytes to — local-md's canonicalized record path joined with the asset's validated name — and nothing reads it back to decide anything.
    pub path: Option<String>,
}

/// One asset a create or an update carries to a destination.
///
/// `bytes` is base64 over the out-of-process protocol and the raw bytes in process. It is
/// absent exactly when the destination's existing [`AssetUploads`] records this name with
/// this `sha256`: the destination already serves those bytes, so nothing is sent again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AssetPayload {
    /// Its name, which the record's content references as `./<name>`.
    pub name: AssetName,
    /// The lowercase hex SHA-256 of its bytes.
    // llmlint: ignore[invalid_states_unrepresentable] This member's JSON shape — a lowercase hex string — is the asset contract `docs/plugin-protocol.md` §4.9a states, and plugins in other crates and other languages read and write it as exactly that. The digest is computed by `asset_sha256` wherever it is made, and every source that receives bytes refuses them unless they hash to it before storing anything; a recorded one is checked as a digest where `AssetUploads::read` reads it.
    pub sha256: String,
    /// The content type its extension gives it.
    // llmlint: ignore[invalid_states_unrepresentable] The contract `docs/plugin-protocol.md` §4.9a states carries the content type beside the name on the wire, for a plugin that does not derive it; every source receiving a payload refuses one whose type is not its name's through `AssetPayload::checked` before storing anything, and `AssetPayload::of` is the one constructor that derives it.
    pub content_type: AssetContentType,
    /// Its bytes, or absent when the destination already records them by `sha256`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "base64_out",
        deserialize_with = "base64_in"
    )]
    // Described as the string it is when present: absent is the reuse, and `null` is refused.
    #[schemars(with = "String", extend("contentEncoding" = "base64"))]
    pub bytes: Option<Vec<u8>>,
}

impl AssetPayload {
    /// Refuse a payload whose content type is not the one its name's extension gives it, or
    /// whose bytes, when it carries them, do not hash to its digest — the check every source
    /// receiving one makes before it stores anything.
    ///
    /// # Errors
    ///
    /// [`SourceError::Refused`] naming the asset and what disagrees.
    pub fn checked(&self) -> Result<(), SourceError> {
        if self.content_type != self.name.content_type() {
            return Err(SourceError::Refused {
                message: format!(
                    "the asset {} is sent as {}, which is not the content type its name gives \
                     it, {}",
                    self.name,
                    self.content_type.as_str(),
                    self.name.content_type().as_str()
                ),
            });
        }
        if !is_sha256(&self.sha256) {
            return Err(SourceError::Refused {
                message: format!(
                    "the asset {} carries the sha256 {:?}, which is not a lowercase hex SHA-256",
                    self.name, self.sha256
                ),
            });
        }
        if let Some(bytes) = &self.bytes
            && asset_sha256(bytes) != self.sha256
        {
            return Err(SourceError::Refused {
                message: format!(
                    "the asset {}'s bytes do not hash to the sha256 {} it carries; next: send \
                     the bytes that digest names",
                    self.name, self.sha256
                ),
            });
        }
        Ok(())
    }

    /// A payload carrying `bytes`, its digest and content type taken from them and from the
    /// name.
    #[must_use]
    pub fn of(name: AssetName, bytes: Vec<u8>) -> Self {
        Self {
            sha256: asset_sha256(&bytes),
            content_type: name.content_type(),
            name,
            bytes: Some(bytes),
        }
    }
}

// llmlint: ignore[suppressions_justified] serde's `serialize_with` hands the field by
// reference to the field's own type, so the signature is fixed by serde rather than chosen.
#[allow(clippy::ref_option)]
fn base64_out<S: Serializer>(bytes: &Option<Vec<u8>>, serializer: S) -> Result<S::Ok, S::Error> {
    match bytes {
        Some(bytes) => {
            serializer.serialize_str(&base64::engine::general_purpose::STANDARD.encode(bytes))
        }
        None => serializer.serialize_none(),
    }
}

/// Present bytes are a base64 string; only an absent member — `#[serde(default)]` — is reuse,
/// so an explicit `null` is refused rather than read as one.
fn base64_in<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<u8>>, D::Error> {
    let encoded = String::deserialize(deserializer)?;
    base64::engine::general_purpose::STANDARD
        .decode(encoded.as_bytes())
        .map(Some)
        .map_err(|error| serde::de::Error::custom(format!("asset bytes are not base64: {error}")))
}

/// What a hosted source uploaded for one asset of one record: the bytes' SHA-256 and the URL
/// it serves them at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AssetUpload {
    /// The lowercase hex SHA-256 of the bytes uploaded.
    // llmlint: ignore[invalid_states_unrepresentable] This member's JSON shape — a lowercase hex string — is the asset contract `docs/plugin-protocol.md` §4.9a states, and plugins in other crates and other languages read and write it as exactly that. The digest is computed by `asset_sha256` wherever it is made, and every source that receives bytes refuses them unless they hash to it before storing anything; a recorded one is checked as a digest where `AssetUploads::read` reads it.
    pub sha256: String,
    /// Where the destination serves them.
    // llmlint: ignore[invalid_states_unrepresentable] `onetaskgraph.assets` is `{"sha256": <hex>, "url": <string>}` in the contract `docs/plugin-protocol.md` §4.9a states. A URL is whatever the destination serves the bytes at — its own scheme, as `in-memory://` shows — so no narrower type says more than a string; nothing here dereferences one.
    pub url: String,
}

/// The value of [`MetadataKey::ASSETS_KEY`] on a destination record: what its hosted source
/// uploaded, by asset name.
///
/// Written by the hosted plugin in the same write that lands the record, and read back by the
/// next copy onto it: an asset whose SHA-256 equals the one recorded here reuses the recorded
/// URL and is not uploaded again.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct AssetUploads(pub BTreeMap<AssetName, AssetUpload>);

impl AssetUploads {
    /// What `metadata` records under [`MetadataKey::ASSETS_KEY`], or `None` when it records
    /// nothing there.
    ///
    /// # Errors
    ///
    /// A message naming the key when what it holds is not this shape.
    pub fn read(metadata: &BTreeMap<String, Value>) -> Result<Option<Self>, String> {
        let Some(value) = metadata.get(MetadataKey::ASSETS_KEY) else {
            return Ok(None);
        };
        let uploads: Self = serde_json::from_value(value.clone()).map_err(|error| {
            format!(
                "{} holds {value}, which is not an object of asset names to \
                 {{\"sha256\", \"url\"}}: {error}",
                MetadataKey::ASSETS_KEY
            )
        })?;
        if let Some((name, upload)) = uploads
            .0
            .iter()
            .find(|(_, upload)| !is_sha256(&upload.sha256) || upload.url.is_empty())
        {
            return Err(format!(
                "{} records {name} with sha256 {:?} and url {:?}; a record is a lowercase hex \
                 SHA-256 and a non-empty url",
                MetadataKey::ASSETS_KEY,
                upload.sha256,
                upload.url
            ));
        }
        Ok(Some(uploads))
    }

    /// The value this record is written under [`MetadataKey::ASSETS_KEY`] as.
    #[must_use]
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).expect("an asset record is plain JSON")
    }

    /// The URL recorded for `name`, when it was recorded with exactly `sha256`.
    #[must_use]
    pub fn reusable(&self, name: &AssetName, sha256: &str) -> Option<&str> {
        self.0
            .get(name)
            .filter(|upload| upload.sha256 == sha256)
            .map(|upload| upload.url.as_str())
    }
}

/// The assets a create or an update of one task or document carries.
///
/// Over the out-of-process protocol its two members sit in the write's `params` beside
/// `write` — `docs/plugin-protocol.md` §4.9 — and in process it is the argument the asset
/// writes of [`TaskSource`](crate::TaskSource) take beside the record's own write. One type for
/// both, so the two cannot disagree.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct AssetWrite {
    /// One payload per asset the record's content references, in the order it first
    /// references them — the record's whole asset set once the write lands, so an asset the
    /// destination holds and this does not name is removed.
    pub assets: Vec<AssetPayload>,
    /// The destination record's existing [`MetadataKey::ASSETS_KEY`], when it has one.
    // Described as the object it is when present: absent is no record, and `null` is refused.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_object"
    )]
    #[schemars(with = "AssetUploads")]
    pub recorded_assets: Option<AssetUploads>,
}

/// A record that, when present, is one: absent reads as `None` through `#[serde(default)]`, and
/// an explicit `null` is refused as the shape the contract does not have.
fn present_object<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<AssetUploads>, D::Error> {
    AssetUploads::deserialize(deserializer).map(Some)
}

/// What an asset-carrying write answers with: where the record now is, and the content the
/// destination stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(transform = content_required)]
pub struct AssetsWritten {
    /// The id the destination holds the record under.
    pub id: NativeId,
    /// The content as stored — each `./<name>` reference pointed at where the destination
    /// serves that asset, for a source that serves them at a URL; unchanged for one that keeps
    /// them beside the record.
    // Required and nullable, as docs/plugin-protocol.md §4.9a states it: an answer that leaves
    // it out says nothing about what landed, so it is malformed rather than read as `null`.
    #[serde(deserialize_with = "present_content")]
    pub content: Option<String>,
}

/// A `content` that may be `null` and may not be absent.
///
/// Serde reads an absent `Option` member as `None` of its own accord; naming a deserializer
/// takes that away, so an answer that leaves the member out is refused.
fn present_content<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(deserializer)
}

/// Mark `content` required in [`AssetsWritten`]'s schema.
///
/// `#[schemars(required)]` on an `Option` member drops `null` from its type, which would
/// declare the `null` the protocol allows invalid; required-and-nullable is what the member
/// is, so it is added to the list after the members are described.
fn content_required(schema: &mut schemars::Schema) {
    if let Some(serde_json::Value::Array(required)) = schema.get_mut("required") {
        required.push(serde_json::Value::from("content"));
    }
}

/// One asset reference in a content: where its target sits and the name it names.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reference {
    /// The byte range of the target — `./<name>` — inside the content.
    target: std::ops::Range<usize>,
    /// The name it references.
    name: AssetName,
}

/// The byte ranges of `content` that are code: every code span, and every code block, fenced
/// or indented, fences included — read as CommonMark reads them, in whatever container they
/// sit.
fn code(content: &str) -> Vec<std::ops::Range<usize>> {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    Parser::new_ext(content, Options::empty())
        .into_offset_iter()
        .filter_map(|(event, range)| match event {
            Event::Code(_) | Event::Start(Tag::CodeBlock(_)) => Some(range),
            _ => None,
        })
        .collect()
}

/// Whether the byte at `at` is escaped: preceded by an odd number of backslashes.
fn escaped(content: &str, at: usize) -> bool {
    content.as_bytes()[..at]
        .iter()
        .rev()
        .take_while(|byte| **byte == b'\\')
        .count()
        % 2
        == 1
}

/// Whether `rest`, what follows an image's target, closes the image on its own line as
/// CommonMark does: blanks, then an optional title in `"…"`, `'…'` or `(…)`, then blanks and
/// `)`. Anything else after the target makes the syntax no image at all.
fn closes_image(rest: &str) -> bool {
    let blank = |character: char| character == ' ' || character == '\t';
    let after = rest.trim_start_matches(blank);
    let after = match after.chars().next() {
        Some(')') => return true,
        Some(open @ ('"' | '\'' | '(')) if after.len() < rest.len() => {
            let close = if open == '(' { ')' } else { open };
            let title = &after[1..];
            let mut end = None;
            let mut previous_escape = false;
            for (at, character) in title.char_indices() {
                if character == '\n' || (open == '(' && character == '(' && !previous_escape) {
                    return false;
                }
                if character == close && !previous_escape {
                    end = Some(at);
                    break;
                }
                previous_escape = character == '\\' && !previous_escape;
            }
            let Some(end) = end else {
                return false;
            };
            &title[end + close.len_utf8()..]
        }
        _ => return false,
    };
    after.trim_start_matches(blank).starts_with(')')
}

/// Every asset reference in `content`, in order, duplicates included: each image of an image
/// name, and each link to a file name.
///
/// An image or a link whose opening is escaped, or whose opening or target sits inside code, is
/// not one. Content holding no `](./`, which is most of it, is not parsed.
fn references(content: &str) -> Vec<Reference> {
    let mut found = Vec::new();
    if !content.contains("](./") {
        return found;
    }
    let code = code(content);
    let in_code = |at: usize| code.iter().any(|range| range.contains(&at));
    let mut from = 0;
    while let Some(at) = content[from..].find('[') {
        let bracket = from + at;
        from = bracket + 1;
        // An image's `!` before its `[`, which an image reference opens with and a file link
        // does not.
        let image = bracket > 0 && content.as_bytes()[bracket - 1] == b'!';
        let start = if image { bracket - 1 } else { bracket };
        if escaped(content, start) || in_code(start) {
            continue;
        }
        let Some(alt_end) = content[from..].find(']').map(|end| from + end) else {
            break;
        };
        if content[from..alt_end].contains('\n') {
            continue;
        }
        let open = alt_end + 1;
        if content.as_bytes().get(open) != Some(&b'(') {
            continue;
        }
        let target_start = open + 1;
        let target_end = content[target_start..]
            .find(|character: char| character == ')' || character.is_whitespace())
            .map_or(content.len(), |end| target_start + end);
        if target_end >= content.len() {
            continue;
        }
        let closes = closes_image(&content[target_end..]);
        let target = &content[target_start..target_end];
        if in_code(target_start) {
            continue;
        }
        if let (true, Some(name)) = (closes, target.strip_prefix(REFERENCE_PREFIX))
            && let Ok(name) = AssetName::new(name)
            && name.is_image() == image
        {
            found.push(Reference {
                target: target_start..target_end,
                name,
            });
            from = target_end;
        }
    }
    found
}

/// The assets `content` references, each once, in the order it first references them: every
/// image reference, and every link to a file name — which is a reference only where the record
/// holds an asset of that name (see the module documentation), so a caller requiring each to be
/// given or held requires it of the images alone.
#[must_use]
pub fn asset_references(content: &str) -> Vec<AssetName> {
    let mut names: Vec<AssetName> = Vec::new();
    for reference in references(content) {
        if !names.contains(&reference.name) {
            names.push(reference.name);
        }
    }
    names
}

/// `content` with the target of each reference to an asset `served` names replaced by the URL
/// it maps to, and every other byte as it was.
#[must_use]
pub fn rewrite_asset_references(content: &str, served: &BTreeMap<AssetName, String>) -> String {
    let mut rewritten = String::with_capacity(content.len());
    let mut copied = 0;
    for reference in references(content) {
        if let Some(url) = served.get(&reference.name) {
            rewritten.push_str(&content[copied..reference.target.start]);
            rewritten.push_str(url);
            copied = reference.target.end;
        }
    }
    rewritten.push_str(&content[copied..]);
    rewritten
}

/// Point a record's asset references at where a hosted source serves them, and record what it
/// uploaded: the one way a plugin that declares assets `native` and serves them at a URL
/// finishes the record it is about to write.
///
/// `content` is rewritten by [`rewrite_asset_references`] over `uploads`, and `metadata` gains
/// `uploads` under [`MetadataKey::ASSETS_KEY`] — or loses that key, when `uploads` is empty,
/// so a record that holds no asset records nothing about assets. When `metadata` records a template rendering
/// under [`MetadataKey::TEMPLATE_KEY`] whose `body_digest` is still the digest of `content`,
/// that entry's `body_digest` is re-recorded as the digest of the rewritten content and its
/// `template`, `digest` and `answers_digest` are carried as they were — the rule a copy that
/// rewrites references follows (README, "Creating and regenerating from a template"). Any other
/// entry, a hand edit the rendering no longer vouches for included, is carried verbatim.
#[must_use]
pub fn serve_asset_references(
    content: &str,
    metadata: &mut BTreeMap<String, Value>,
    uploads: &AssetUploads,
) -> String {
    let served = uploads
        .0
        .iter()
        .map(|(name, upload)| (name.clone(), upload.url.clone()))
        .collect();
    let rewritten = rewrite_asset_references(content, &served);
    if rewritten != content
        && let Some(Value::Object(entry)) = metadata.get_mut(MetadataKey::TEMPLATE_KEY)
        && entry.get("body_digest").and_then(Value::as_str) == Some(&body_digest(content))
    {
        entry.insert(
            "body_digest".to_owned(),
            Value::String(body_digest(&rewritten)),
        );
    }
    if uploads.0.is_empty() {
        metadata.remove(MetadataKey::ASSETS_KEY);
    } else {
        metadata.insert(MetadataKey::ASSETS_KEY.to_owned(), uploads.to_value());
    }
    rewritten
}

/// `sha256:` and the lowercase hex SHA-256 of `content`: what a rendering's `body_digest`
/// records.
#[must_use]
pub fn body_digest(content: &str) -> String {
    format!("sha256:{}", asset_sha256(content.as_bytes()))
}

/// The refusal a source that keeps no assets answers an asset write with.
///
/// Spelled once beside [`unwritable`](crate::unwritable), for that function's reason: every
/// source without assets refuses in the same words, and the engine's own refusal of a copy
/// into one names the source, the record and the asset before any source is asked.
#[must_use]
pub fn assetless(kind: &str) -> SourceError {
    SourceError::Refused {
        message: format!("the {kind} plugin cannot store image assets"),
    }
}

/// The refusal a source that stores image assets alone answers an asset that is not an image
/// with, naming it, before anything is written.
#[must_use]
pub fn images_only(kind: &str, name: &AssetName) -> SourceError {
    SourceError::Refused {
        message: format!(
            "the {kind} plugin stores image assets only, and {name} is not an image ({}); \
             nothing was written; next: copy it to a source that stores files, such as a folder \
             of Markdown or a Linear source, or attach an image instead",
            name.content_type().as_str()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(name: &str) -> AssetName {
        AssetName::new(name).expect("a valid name")
    }

    #[test]
    fn only_a_dot_slash_image_of_an_accepted_bare_name_is_a_reference() {
        let content = "![a](./one.png) ![b](https://example.invalid/x.png) \
                       ![c](./img/two.png) ![d](../three.png) ![e](four.png) \
                       [f](./five.png) [g](./notes.txt) ![h](./six.JpEg \"title\") \
                       ![i](./one.png) ![j](./seven.txt) ![k](./eight.gif";
        // `[g](./notes.txt)` is a link to a file name, which is a reference; `![j](./seven.txt)`
        // is an image of one, which is not, as `[f](./five.png)` is a link to an image name.
        assert_eq!(
            asset_references(content),
            vec![name("one.png"), name("notes.txt"), name("six.JpEg")]
        );
    }

    #[test]
    fn a_link_to_a_file_name_is_a_reference_and_rewritten_as_an_image_is() {
        let content = "[report](./report.html \"t\") \\[x](./escaped.html) `[c](./code.html)` \
                       [dir](./a/b.html) [far](https://h/r.html) [r2](./report.html)";
        assert_eq!(asset_references(content), vec![name("report.html")]);
        let served = BTreeMap::from([(name("report.html"), "https://h/r".to_owned())]);
        assert_eq!(
            rewrite_asset_references(content, &served),
            content.replace("(./report.html", "(https://h/r")
        );
        assert!(!name("report.html").is_image());
        assert!(name("shot.png").is_image());
    }

    #[test]
    fn only_a_title_may_sit_between_the_target_and_the_closing_parenthesis() {
        let content = "![a](./a.png  ) ![b](./b.png \"t\") ![c](./c.png 't' ) \
                       ![d](./d.png (t)) ![e](./e.png \"t \\\" t\")\n\
                       ![x](./x.png arbitrary text) ![y](./y.png \"unterminated)\n\
                       ![z](./z.png \"t\" more) ![w](./w.png (a(b))) ![v](./v.png\t'open)";
        assert_eq!(
            asset_references(content),
            vec![
                name("a.png"),
                name("b.png"),
                name("c.png"),
                name("d.png"),
                name("e.png")
            ]
        );
    }

    #[test]
    fn an_escaped_image_and_image_syntax_inside_code_are_not_references() {
        let content = "\\![escaped](./a.png) `![span](./b.png)` ``![x](./c.png)``\n\
                       \n```\n![fenced](./d.png)\n```\n\n~~~md\n![tilde](./e.png)\n~~~\n\n    \
                       ![indented](./f.png)\n\n- item\n\n  ```\n  ![listed](./g.png)\n  ```\n\n\
                       > ```\n> ![quoted](./h.png)\n> ```\n\n![real](./real.png) \\\\![after](./i.png)\n\
                       ![a`](./j.png)`";
        assert_eq!(
            asset_references(content),
            vec![name("real.png"), name("i.png")]
        );
        let served = BTreeMap::from([
            (name("a.png"), "https://h/a".to_owned()),
            (name("d.png"), "https://h/d".to_owned()),
            (name("real.png"), "https://h/real".to_owned()),
        ]);
        assert_eq!(
            rewrite_asset_references(content, &served),
            content.replace("(./real.png)", "(https://h/real)")
        );
        assert!(
            asset_references("```\n![a](./a.png)\n").is_empty(),
            "unclosed fence"
        );
        assert_eq!(
            asset_references("    text\n![a](./a.png)"),
            vec![name("a.png")]
        );
        assert_eq!(
            asset_references("para\n    ![a](./a.png)"),
            vec![name("a.png")]
        );
    }

    #[test]
    fn a_rewrite_touches_the_targets_it_maps_and_nothing_else() {
        let content = "see ![a](./one.png) and ![b](./two.webp \"t\") and [c](./one.png)";
        let served = BTreeMap::from([(name("one.png"), "https://h/1".to_owned())]);
        assert_eq!(
            rewrite_asset_references(content, &served),
            "see ![a](https://h/1) and ![b](./two.webp \"t\") and [c](./one.png)"
        );
    }

    #[test]
    fn names_are_refused_by_what_is_wrong_with_them() {
        for bad in [
            "",
            "a/b.png",
            "a\\b.png",
            "..png",
            "a..b.png",
            "a b.png",
            ".png",
            "noextension",
            "trailing.",
        ] {
            assert!(AssetName::new(bad).is_err(), "{bad:?} was accepted");
        }
        // A file that is not an image is a name too, typed by its extension.
        for (accepted, media) in [
            ("report.html", "text/html"),
            ("R.HTM", "text/html"),
            ("a.txt", "text/plain"),
            ("data.csv", "text/csv"),
            ("notes.md", "text/markdown"),
            ("a.json", "application/json"),
            ("a.pdf", "application/pdf"),
            ("trace.bin", "application/octet-stream"),
        ] {
            assert_eq!(name(accepted).content_type().as_str(), media);
            assert!(!name(accepted).is_image(), "{accepted}");
        }
        assert_eq!(name("X.PNG").content_type(), AssetContentType::Png);
        assert_eq!(name("x.JpEg").content_type(), AssetContentType::Jpeg);
        assert_eq!(name("x.jpg").content_type(), AssetContentType::Jpeg);
        assert_eq!(name("x.gif").content_type(), AssetContentType::Gif);
        assert_eq!(name("x.webp").content_type(), AssetContentType::Webp);
    }

    #[test]
    fn an_svg_name_is_accepted_in_any_case_and_served_as_svg_xml() {
        for accepted in ["diagram.svg", "Diagram.SVG", "d.SvG"] {
            assert_eq!(name(accepted).content_type(), AssetContentType::Svg);
            assert_eq!(name(accepted).as_str(), accepted);
        }
        assert_eq!(AssetContentType::Svg.as_str(), "image/svg+xml");
        assert_eq!(
            serde_json::to_value(AssetContentType::Svg).expect("serializes"),
            "image/svg+xml"
        );
        assert_eq!(
            serde_json::from_value::<AssetContentType>(serde_json::json!("image/svg+xml"))
                .expect("deserializes"),
            AssetContentType::Svg
        );
        for bad in [".svg", ".SVG", "a/b.svg", "a\\b.svg", "..svg", "a..b.svg"] {
            let refusal = AssetName::new(bad).expect_err(bad);
            assert!(
                refusal.contains(".png, .jpg, .jpeg, .gif, .webp or .svg"),
                "{refusal}"
            );
        }
        assert_eq!(
            name("x.svgz").content_type(),
            AssetContentType::OctetStream,
            "an extension that is not an image's is a file"
        );
        // Every type accepted before keeps its content type.
        for (accepted, media) in [
            ("a.png", "image/png"),
            ("a.jpg", "image/jpeg"),
            ("a.jpeg", "image/jpeg"),
            ("a.gif", "image/gif"),
            ("a.webp", "image/webp"),
        ] {
            assert_eq!(name(accepted).content_type().as_str(), media);
        }
    }

    #[test]
    fn bytes_cross_as_base64_and_are_omitted_when_absent() {
        let payload = AssetPayload::of(name("a.png"), vec![0, 1, 2, 255]);
        let value = serde_json::to_value(&payload).expect("serializes");
        assert_eq!(value["bytes"], "AAEC/w==");
        let back: AssetPayload = serde_json::from_value(value).expect("deserializes");
        assert_eq!(back, payload);
        let reused = AssetPayload {
            bytes: None,
            ..payload
        };
        let value = serde_json::to_value(&reused).expect("serializes");
        assert!(value.get("bytes").is_none());
    }

    #[test]
    fn a_written_answer_must_carry_content_and_it_may_be_null() {
        for content in [Some("![a](https://h/a.png)".to_owned()), None] {
            let written = AssetsWritten {
                id: NativeId::from("D-1"),
                content,
            };
            let value = serde_json::to_value(&written).expect("serializes");
            assert!(value.get("content").is_some(), "{value}");
            let back: AssetsWritten = serde_json::from_value(value).expect("deserializes");
            assert_eq!(back, written);
        }
        let missing = serde_json::from_value::<AssetsWritten>(serde_json::json!({"id": "D-1"}))
            .expect_err("an answer without content is refused");
        assert!(missing.to_string().contains("content"), "{missing}");

        let schema = serde_json::to_value(schemars::schema_for!(AssetsWritten)).expect("a schema");
        assert_eq!(schema["required"], serde_json::json!(["id", "content"]));
        assert_eq!(
            schema["properties"]["content"]["type"],
            serde_json::json!(["string", "null"])
        );
    }

    #[test]
    fn a_record_whose_digest_is_not_one_is_refused_where_it_is_read() {
        let metadata = BTreeMap::from([(
            MetadataKey::ASSETS_KEY.to_owned(),
            serde_json::json!({"a.png": {"sha256": "not hex", "url": "https://h/a"}}),
        )]);
        let refused = AssetUploads::read(&metadata).expect_err("refused");
        assert!(
            refused.contains("a.png") && refused.contains("not hex"),
            "{refused}"
        );
        assert!(is_sha256(&asset_sha256(b"x")));
        assert!(!is_sha256(&asset_sha256(b"x").to_uppercase()));
    }

    #[test]
    fn serving_restamps_a_rendering_that_still_matches_and_leaves_a_hand_edit_alone() {
        let content = "![a](./one.png)";
        let uploads = AssetUploads(BTreeMap::from([(
            name("one.png"),
            AssetUpload {
                sha256: "00".to_owned(),
                url: "https://h/1".to_owned(),
            },
        )]));
        let entry = |digest: String| {
            serde_json::json!({
                "template": "t", "digest": "sha256:aa", "body_digest": digest,
                "answers_digest": "sha256:bb"
            })
        };
        let mut metadata = BTreeMap::from([(
            MetadataKey::TEMPLATE_KEY.to_owned(),
            entry(body_digest(content)),
        )]);
        let rewritten = serve_asset_references(content, &mut metadata, &uploads);
        assert_eq!(rewritten, "![a](https://h/1)");
        assert_eq!(
            metadata[MetadataKey::TEMPLATE_KEY],
            entry(body_digest(&rewritten))
        );
        assert_eq!(metadata[MetadataKey::ASSETS_KEY], uploads.to_value());

        let mut edited = BTreeMap::from([(
            MetadataKey::TEMPLATE_KEY.to_owned(),
            entry("sha256:00".to_owned()),
        )]);
        let _ = serve_asset_references(content, &mut edited, &uploads);
        assert_eq!(
            edited[MetadataKey::TEMPLATE_KEY],
            entry("sha256:00".to_owned())
        );
    }
}
