//! A document approval kept as one comment on a hosted copy: how that comment is spelled, and
//! how a reader takes the record back out of it.
//!
//! A GitHub board and Linear can make no write conditional on what was read, so an approval is
//! never written into a document's body there (see [`super::approval`]): it is one comment per
//! document and kind, kept where the source keeps its documents' comments, which `record` adds and later edits in place and `undo` deletes. The
//! body is never written, so an edit made at the moment of approval is never overwritten — the
//! comment names the content digest it approved, and a check holds that digest to the content
//! as it then reads.
//!
//! # The comment
//!
//! One line is visible — `✅ <label> approved by <name> · <d Mon YYYY, HH:MM> UTC` — and every
//! other field sits in a collapsed block, written in the destination's own collapsible form by
//! [`ExpandableForm::written`]: `<details>` on GitHub, a `+++` section on Linear. `<name>` is
//! whom the approval was made for when that was somebody else, and who made it otherwise; a
//! `user:<login>` label is shown as its bare login, any other as it is, and never as a mention.
//! The fenced `json onetaskgraph-approval` block inside is the record and the only part a reader
//! parses: [`ApprovalComment::read`].
//!
//! # What a reader trusts
//!
//! A comment counts only when it carries that block for the kind asked about and the identity
//! the source's own credential writes as wrote it
//! ([`DocumentComment::written_by`](onetaskgraph_plugin_api::DocumentComment::written_by)). A block
//! in anybody else's comment is text.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::approval::ApprovalNote;
use super::{Attestation, AttestationKind, AttestationLabel, AttestationNote, stamp};
use crate::GlobalId;
use crate::expandable_blocks::ExpandableForm;
use crate::template::Sha256Digest;

/// The info string of the fenced block that holds the record.
pub const BLOCK_INFO: &str = "json onetaskgraph-approval";

/// The version of the record this build writes and reads, which is the only one there is: it
/// serialises as `1` and reads back from nothing else, so a record of another version is not
/// one this build can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SchemaOne;

impl Serialize for SchemaOne {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(1)
    }
}

impl<'de> Deserialize<'de> for SchemaOne {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u32::deserialize(deserializer)? {
            1 => Ok(Self),
            other => Err(serde::de::Error::custom(format!(
                "approval record schema {other} is not 1"
            ))),
        }
    }
}

/// The summary of the collapsed block every field but the visible line sits in.
const SUMMARY: &str = "Approval details";

/// The record one approval comment carries, in the order its block spells it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalComment {
    /// The record's version, `1`.
    pub schema: SchemaOne,
    /// The kind of attestation.
    pub kind: AttestationKind,
    /// The noun the visible line approves: the `--label` given, or the kind.
    pub label: AttestationLabel,
    /// The digest of the document's content when it was approved.
    pub content_digest: Sha256Digest,
    /// Which digest `content_digest` is, as [`Attestation::digest_version`] says: left out when
    /// it is `1`, so a comment an earlier release wrote, naming none, reads back as version 1
    /// and renders again byte for byte.
    #[serde(
        default = "super::raw_digest",
        skip_serializing_if = "super::is_raw_digest"
    )]
    pub digest_version: u32,
    /// The bar the content was cleared against.
    pub bar: AttestationLabel,
    /// The document approved, by qualified id.
    pub board_copy: GlobalId,
    /// Who approved.
    pub actor: AttestationLabel,
    /// Whom they approved for, or `null`.
    pub on_behalf_of: Option<AttestationLabel>,
    /// When it was recorded, to the second.
    #[serde(with = "seconds")]
    pub at: DateTime<Utc>,
}

/// `at` spelled as every record of this product spells an instant: RFC 3339, to the second,
/// in UTC with `Z`.
mod seconds {
    use chrono::{DateTime, Utc};
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(
        at: &DateTime<Utc>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&super::stamp(*at))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<DateTime<Utc>, D::Error> {
        let text = String::deserialize(deserializer)?;
        DateTime::parse_from_rfc3339(&text)
            .map(|at| at.with_timezone(&Utc))
            .map_err(serde::de::Error::custom)
    }
}

impl ApprovalComment {
    /// The comment's body, as a destination of plugin kind `kind` keeps it: the authored form
    /// for a folder of Markdown and a GitHub board, and each destination's own collapsible form
    /// where it has one.
    #[must_use]
    pub fn body(&self, kind: &str) -> String {
        let authored = self.authored();
        match ExpandableForm::for_kind(kind) {
            Some(form) => form.written(&authored),
            None => authored,
        }
    }

    /// The comment in the authored form, `<details>` and all.
    #[must_use]
    pub fn authored(&self) -> String {
        let recorded_by = match &self.on_behalf_of {
            Some(principal) => format!(
                "{} on behalf of {}",
                code(self.actor.as_str()),
                code(principal.as_str())
            ),
            None => code(self.actor.as_str()),
        };
        let record = serde_json::to_string(self).expect("an approval record serialises");
        format!(
            "✅ {label} approved by {name} · {when} UTC\n\
             \n\
             <details>\n\
             <summary>{SUMMARY}</summary>\n\
             \n\
             - Approved content: {digest}\n\
             - Approved on: {copy}\n\
             - Recorded by: {recorded_by}\n\
             - Review bar: {bar}\n\
             - Editing the document after this approval stops it counting; approve it again to \
             record the new version.\n\
             \n\
             ```{BLOCK_INFO}\n\
             {record}\n\
             ```\n\
             \n\
             </details>\n",
            label = literal(self.label.as_str()),
            name = literal(shown_name(
                self.on_behalf_of.as_ref().unwrap_or(&self.actor)
            )),
            when = self.at.format("%-d %b %Y, %H:%M"),
            digest = code(self.content_digest.as_str()),
            copy = code(&self.board_copy.to_string()),
            bar = code(self.bar.as_str()),
        )
    }

    /// The record `body` carries, when it carries one this build reads: the first fenced
    /// [`BLOCK_INFO`] block whose JSON is a record of [`SchemaOne`]. Anything else — no block, a
    /// block that does not parse, another version — is `None`, read as text.
    #[must_use]
    pub fn read(body: &str) -> Option<Self> {
        let mut lines = body.lines();
        while let Some(line) = lines.next() {
            if line.trim_end().strip_prefix("```") != Some(BLOCK_INFO) {
                continue;
            }
            // The block ends at its closing fence; one the body never closes is no record.
            let mut json = Vec::new();
            for line in lines.by_ref() {
                if line.trim_end() == "```" {
                    return serde_json::from_str::<Self>(&json.join("\n")).ok();
                }
                json.push(line);
            }
            return None;
        }
        None
    }

    /// The attestation this comment stands for, as `document attestation check` holds it to
    /// the document: `by` the actor, its note both identities, nothing excluded.
    #[must_use]
    pub fn attestation(&self) -> Attestation {
        let note = ApprovalNote {
            actor: self.actor.clone(),
            on_behalf_of: self.on_behalf_of.clone(),
        };
        Attestation {
            kind: self.kind.clone(),
            by: self.actor.clone(),
            at: self.at,
            content_digest: self.content_digest.clone(),
            digest_version: self.digest_version,
            bar: self.bar.clone(),
            // An actor is never blank, so neither is the note naming them.
            note: AttestationNote::new(note.text()).ok(),
            excludes: Vec::new(),
        }
    }
}

/// How the visible line names `label`: a `user:<login>` label as its bare login, never as a
/// mention, and any other as it is.
fn shown_name(label: &AttestationLabel) -> &str {
    label
        .as_str()
        .strip_prefix("user:")
        .filter(|login| !login.trim().is_empty())
        .unwrap_or_else(|| label.as_str())
}

/// `text` as it is to read in the visible line, literally: every character Markdown or a
/// tracker could take as formatting, a link, an HTML tag or a mention — `@` among them — is
/// escaped with a backslash, so a label or a name says what it says and notifies nobody.
fn literal(text: &str) -> String {
    const SPECIAL: &[char] = &[
        '\\', '`', '*', '_', '[', ']', '(', ')', '<', '>', '#', '!', '|', '~', '@', '&',
    ];
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if SPECIAL.contains(&character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// `text` as one code span, fenced by more backticks than it holds in a row.
fn code(text: &str) -> String {
    let longest = text
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    if longest == 0 {
        return format!("`{text}`");
    }
    let fence = "`".repeat(longest + 1);
    format!("{fence} {text} {fence}")
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone as _;

    use super::*;

    fn label(text: &str) -> AttestationLabel {
        AttestationLabel::new("label", text).expect("a label")
    }

    fn approval(on_behalf_of: Option<&str>) -> ApprovalComment {
        ApprovalComment {
            schema: SchemaOne,
            kind: AttestationKind::new("design-approval").expect("a kind"),
            label: label("Design"),
            content_digest: Sha256Digest::of(b"content"),
            digest_version: super::super::CANONICAL_DIGEST,
            bar: label("bar-1"),
            board_copy: "board:D-1".parse().expect("an id"),
            actor: label("user:ada"),
            on_behalf_of: on_behalf_of.map(label),
            at: Utc.with_ymd_and_hms(2026, 12, 9, 14, 2, 0).unwrap(),
        }
    }

    #[test]
    fn one_line_is_visible_and_names_the_principal_by_login() {
        let body = approval(None).authored();
        assert_eq!(
            body.lines().next(),
            Some("✅ Design approved by ada · 9 Dec 2026, 14:02 UTC")
        );
        let body = approval(Some("grace")).authored();
        assert!(body.starts_with("✅ Design approved by grace · "), "{body}");
        assert!(body.contains("- Recorded by: `user:ada` on behalf of `grace`"));
        assert!(!body.contains('@'), "nobody is mentioned: {body}");
    }

    #[test]
    fn the_record_reads_back_from_either_form_and_nothing_else_is_one() {
        let written = approval(Some("grace"));
        for kind in ["github-projects", "linear", "local-md", "subprocess"] {
            assert_eq!(
                ApprovalComment::read(&written.body(kind)),
                Some(written.clone())
            );
        }
        assert!(
            written
                .body("linear")
                .starts_with("✅ Design approved by grace")
        );
        assert!(written.body("linear").contains("+++ Approval details"));
        assert_eq!(ApprovalComment::read("Looks good to me."), None);
        let other = written.authored().replace("\"schema\":1", "\"schema\":2");
        assert_eq!(ApprovalComment::read(&other), None);
        let broken = written.authored().replace("\"kind\"", "\"kinds\"");
        assert_eq!(ApprovalComment::read(&broken), None);
        let authored = written.authored();
        let unclosed = &authored[..authored.rfind("```").expect("a closing fence")];
        assert!(unclosed.contains(BLOCK_INFO), "{unclosed}");
        assert_eq!(ApprovalComment::read(unclosed), None);
    }

    /// A comment as the release before `digest_version` wrote it, byte for byte.
    const VERSION_ONE: &str = "✅ Design approved by grace · 9 Dec 2026, 14:02 UTC\n\
        \n\
        <details>\n\
        <summary>Approval details</summary>\n\
        \n\
        - Approved content: `sha256:ed7002b439e9ac845f22357d822bac1444730fbdb6016d3ec9432297b9ec9f73`\n\
        - Approved on: `board:D-1`\n\
        - Recorded by: `user:ada` on behalf of `grace`\n\
        - Review bar: `bar-1`\n\
        - Editing the document after this approval stops it counting; approve it again to record \
        the new version.\n\
        \n\
        ```json onetaskgraph-approval\n\
        {\"schema\":1,\"kind\":\"design-approval\",\"label\":\"Design\",\
        \"content_digest\":\"sha256:ed7002b439e9ac845f22357d822bac1444730fbdb6016d3ec9432297b9ec9f73\",\
        \"bar\":\"bar-1\",\"board_copy\":\"board:D-1\",\"actor\":\"user:ada\",\
        \"on_behalf_of\":\"grace\",\"at\":\"2026-12-09T14:02:00Z\"}\n\
        ```\n\
        \n\
        </details>\n";

    #[test]
    fn a_record_names_its_digest_version_and_an_earlier_one_reads_as_version_one() {
        let written = approval(Some("grace"));
        assert_eq!(written.digest_version, 2);
        assert!(
            written
                .authored()
                .contains("\"content_digest\":\"sha256:ed7002b439e9ac845f22357d822bac1444730fbdb6016d3ec9432297b9ec9f73\",\"digest_version\":2,"),
            "{}",
            written.authored()
        );
        for kind in ["github-projects", "linear"] {
            let read = ApprovalComment::read(&written.body(kind)).expect("a record");
            assert_eq!(read.digest_version, 2, "{kind}");
            assert_eq!(read.attestation().digest_version, 2, "{kind}");
        }
        let earlier = ApprovalComment::read(VERSION_ONE).expect("an earlier release's record");
        assert_eq!(earlier.digest_version, 1);
        assert_eq!(earlier.attestation().digest_version, 1);
        assert_eq!(
            earlier,
            ApprovalComment {
                digest_version: 1,
                ..written
            }
        );
        assert_eq!(
            earlier.authored(),
            VERSION_ONE,
            "it renders again byte for byte"
        );
        assert!(!earlier.authored().contains("digest_version"));
        let linear = earlier.body("linear");
        assert!(!linear.contains("digest_version"), "{linear}");
        assert_eq!(ApprovalComment::read(&linear), Some(earlier));
    }

    #[test]
    fn the_visible_line_says_a_label_and_a_name_literally() {
        let mut written = approval(None);
        written.label = label("[Design](https://example.com) *now*");
        written.actor = label("user:@ada_b");
        assert_eq!(
            written.authored().lines().next(),
            Some(
                "✅ \\[Design\\]\\(https://example.com\\) \\*now\\* approved by \\@ada\\_b · \
                 9 Dec 2026, 14:02 UTC"
            )
        );
        assert_eq!(ApprovalComment::read(&written.authored()), Some(written));
    }

    #[test]
    fn a_value_holding_backticks_is_still_one_code_span() {
        assert_eq!(code("a`b"), "`` a`b ``");
        assert_eq!(code("plain"), "`plain`");
    }
}
