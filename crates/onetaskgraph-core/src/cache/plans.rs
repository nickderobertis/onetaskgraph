//! What this host holds of a whole project, and of the documents somebody was asked to approve.
//!
//! **A plan** is one project as [`Engine::read_project`](crate::Engine::read_project) last read
//! it whole, every body included. It is never served as what the source holds now: it is handed
//! to the next read, which takes from it each body its source says is unchanged, and it is what
//! [`Engine::held_project`](crate::Engine::held_project) answers to a caller that asked for
//! exactly that. Beside it, one small file per document says which project's plan holds it.
//!
//! **A key** is what one approval key was made of: the document's content digest and its mark —
//! [`WholeProject::marks`]. The digest proves itself, because it must make the same key again.
//!
//! All of it lives in the source's cache directory, in `plans-v1/`, and only while that
//! source's cache is on. Every file is named for, and holds, the configuration that read it
//! ([`scope`]), since how a board's option reads is that configuration's to say: a file another
//! configuration, another release or another remote left is a miss.
//!
//! **A plan's file is one line of JSON, then every body as it is.** A plan is a megabyte of
//! Markdown, and a person waits for it to be read: as plain bytes it costs a copy, where as
//! JSON strings it would be unescaped character by character. It is not flushed to the disk
//! before it is put in place, because recording an approval rewrites it while a person waits and
//! a busy disk takes a third of a second over it; its [`checksum`] is what tells a file a host
//! stopped half way through from a whole one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use onetaskgraph_plugin_api::{MetadataKey, NativeId, SourceName, WholeProject};
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{SourceCache, digest};
use crate::attestation::Images;
use crate::attestation::approval::ApprovalKey;
use crate::engine::QualifiedEdge;
use crate::plan::Unanswered;
use crate::template::Sha256Digest;

/// The schema of every file here, and the suffix of the directory they live in.
pub(crate) const PLAN_SCHEMA: u32 = 1;

/// One project as this host last read it whole.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct HeldPlan {
    /// What the source answered.
    pub(crate) whole: WholeProject,
    /// The images each task and document holds, as a digest binds them.
    pub(crate) images: BTreeMap<NativeId, Images>,
    /// Each task's and the project's own edges with both ends qualified.
    pub(crate) edges: BTreeMap<NativeId, Vec<QualifiedEdge>>,
    /// What could not be said of an item's own edges.
    pub(crate) unanswered: BTreeMap<NativeId, Vec<Unanswered>>,
    /// What the sources declared private recorded of each task when they were last asked:
    /// `None` while none has been, as after a check of its reviews, which needs nothing of them.
    pub(crate) recorded: Option<BTreeMap<NativeId, HeldRecorded>>,
    /// The digests already taken of each record's body as it is held here.
    pub(crate) digests: BTreeMap<NativeId, Vec<KnownDigest>>,
}

/// What the sources declared private record of one task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct HeldRecorded {
    /// The edges they record for it, both ends qualified.
    pub(crate) edges: Vec<QualifiedEdge>,
    /// Each of them that could not be asked.
    pub(crate) unanswered: Vec<Unanswered>,
}

/// A content digest already taken of one record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct KnownDigest {
    /// The digest version it was taken under.
    pub(crate) version: u32,
    /// The metadata keys it left out.
    pub(crate) excludes: Vec<MetadataKey>,
    /// A digest of everything it covers but the body: it stands while this and the body do.
    pub(crate) beside: Sha256Digest,
    /// The digest.
    pub(crate) digest: Sha256Digest,
}

/// What one approval key was made of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct HeldKey {
    /// The document's content digest.
    pub(crate) digest: Sha256Digest,
    /// Its mark, when the read that made the key gave one.
    pub(crate) mark: Option<Value>,
}

/// Which project's plan holds one document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
struct PlanOf {
    project: NativeId,
}

/// A file here: what it holds, and what a reader holds it to.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Filed<T> {
    schema: u32,
    remote: String,
    scope: String,
    /// What it is of: a project's id, a document's id or an approval key.
    of: String,
    /// The length in bytes of each body after this line, in the order [`bodies`] gives them;
    /// `null` for a record with none.
    bodies: Vec<Option<usize>>,
    /// The [`checksum`] of everything after this line.
    sum: u64,
    held: T,
}

/// What names the configuration that reads a source: its name and everything it is configured
/// with, as one digest.
pub(crate) fn scope(name: &SourceName, config: &Value) -> String {
    digest(&format!("{name}\n{config}"))
}

/// A number that is another for nearly any other `bytes`: enough to tell a torn file, and no
/// guard against a forged one. Taken a word at a time, because it is taken of a whole plan on
/// every read of one.
fn checksum(bytes: &[u8]) -> u64 {
    let mut words = bytes.chunks_exact(8);
    let mut sum = bytes.len() as u64;
    let mut take = |word: u64| {
        sum = (sum ^ word)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .rotate_left(29);
    };
    for word in &mut words {
        take(u64::from_le_bytes(
            word.try_into().expect("eight bytes at a time"),
        ));
    }
    let mut last = [0; 8];
    last[..words.remainder().len()].copy_from_slice(words.remainder());
    take(u64::from_le_bytes(last));
    sum
}

/// Every record's body, in the order they are filed.
fn bodies(whole: &mut WholeProject) -> impl Iterator<Item = &mut Option<String>> {
    std::iter::once(&mut whole.project.content)
        .chain(whole.tasks.iter_mut().map(|task| &mut task.content))
        .chain(
            whole
                .documents
                .iter_mut()
                .map(|document| &mut document.content),
        )
}

/// The kinds of file, by what its name starts with.
#[derive(Clone, Copy)]
enum Kind {
    Plan,
    PlanOf,
    Key,
}

impl Kind {
    const ALL: [Self; 3] = [Self::Plan, Self::PlanOf, Self::Key];

    const fn prefix(self) -> &'static str {
        match self {
            Self::Plan => "plan-",
            Self::PlanOf => "document-",
            Self::Key => "key-",
        }
    }
}

fn directory(dir: &Path) -> PathBuf {
    dir.join(format!("plans-v{PLAN_SCHEMA}"))
}

impl SourceCache {
    fn plan_path(&self, kind: Kind, scope: &str, of: &str) -> PathBuf {
        let name = digest(&format!("{}\n{scope}\n{of}", self.remote));
        directory(&self.dir).join(format!("{}{name}", kind.prefix()))
    }

    /// What is filed for `of`, with the bytes after its first line.
    fn filed<T: DeserializeOwned>(
        &self,
        kind: Kind,
        scope: &str,
        of: &str,
    ) -> Option<(Filed<T>, Vec<u8>)> {
        let mut line = self.read_file(&self.plan_path(kind, scope, of))?;
        let end = line.iter().position(|byte| *byte == b'\n')?;
        let rest = line.split_off(end + 1);
        let filed: Filed<T> = serde_json::from_slice(&line).ok()?;
        (filed.schema == PLAN_SCHEMA
            && filed.remote == self.remote
            && filed.scope == scope
            && filed.of == of
            && filed.sum == checksum(&rest))
        .then_some((filed, rest))
    }

    /// File `held` whole. As with every entry of this cache, what cannot be written is taken
    /// out of service rather than failing the read or the write that had it to keep.
    fn file<T: Serialize>(
        &self,
        kind: Kind,
        scope: &str,
        of: &str,
        held: T,
        bodies: &[Option<String>],
    ) {
        let path = self.plan_path(kind, scope, of);
        let mut text = Vec::new();
        for body in bodies.iter().flatten() {
            text.extend_from_slice(body.as_bytes());
        }
        let filed = Filed {
            schema: PLAN_SCHEMA,
            remote: self.remote.clone(),
            scope: scope.to_owned(),
            of: of.to_owned(),
            bodies: bodies
                .iter()
                .map(|body| body.as_ref().map(String::len))
                .collect(),
            sum: checksum(&text),
            held,
        };
        let written = serde_json::to_vec(&filed)
            .map_err(std::io::Error::from)
            .and_then(|mut bytes| {
                bytes.push(b'\n');
                bytes.extend_from_slice(&text);
                self.replace(&path, &bytes, false)
            });
        if written.is_err() {
            let _ = self.retire(&path);
        }
    }

    /// The project `project` as this host last read it whole.
    pub(crate) fn held_plan(&self, scope: &str, project: &NativeId) -> Option<HeldPlan> {
        let (filed, rest) = self.filed::<HeldPlan>(Kind::Plan, scope, project.as_str())?;
        let mut plan = filed.held;
        let mut lengths = filed.bodies.into_iter();
        let mut at = 0;
        for body in bodies(&mut plan.whole) {
            if let Some(length) = lengths.next()? {
                let end = at + length;
                *body = Some(std::str::from_utf8(rest.get(at..end)?).ok()?.to_owned());
                at = end;
            }
        }
        (at == rest.len() && lengths.next().is_none() && plan.whole.project.id == *project)
            .then_some(plan)
    }

    /// Hold `plan` in place of whatever this host held of its project.
    pub(crate) fn hold_plan(&self, scope: &str, mut plan: HeldPlan) {
        let taken: Vec<Option<String>> = bodies(&mut plan.whole).map(Option::take).collect();
        let project = plan.whole.project.id.clone();
        for document in &plan.whole.documents {
            if self.plan_of(scope, &document.id).as_ref() != Some(&project) {
                self.file(
                    Kind::PlanOf,
                    scope,
                    document.id.as_str(),
                    PlanOf {
                        project: project.clone(),
                    },
                    &[],
                );
            }
        }
        self.file(Kind::Plan, scope, project.as_str(), plan, &taken);
    }

    /// The project whose held plan last held the document `document`.
    pub(crate) fn plan_of(&self, scope: &str, document: &NativeId) -> Option<NativeId> {
        self.filed::<PlanOf>(Kind::PlanOf, scope, document.as_str())
            .map(|(filed, _)| filed.held.project)
    }

    /// Hold what `key`, given for `document`, was made of.
    pub(crate) fn hold_key(
        &self,
        scope: &str,
        document: &NativeId,
        key: &ApprovalKey,
        held: &HeldKey,
    ) {
        if self.held_key(scope, document, key).as_ref() != Some(held) {
            self.file(Kind::Key, scope, &key_of(document, key), held, &[]);
        }
    }

    /// What `key`, given for `document`, was made of.
    pub(crate) fn held_key(
        &self,
        scope: &str,
        document: &NativeId,
        key: &ApprovalKey,
    ) -> Option<HeldKey> {
        self.filed::<HeldKey>(Kind::Key, scope, &key_of(document, key))
            .map(|(filed, _)| filed.held)
    }
}

/// What a key's file is of: one content under one bar makes one key whatever holds it, so the
/// document it was given for is named beside it.
fn key_of(document: &NativeId, key: &ApprovalKey) -> String {
    format!("{key} {document}")
}

/// Remove every file here this store wrote for `remote`, staging files included.
pub(super) fn empty_plans(dir: &Path, remote: &str) -> std::io::Result<()> {
    let listed = match std::fs::read_dir(directory(dir)) {
        Ok(listed) => listed,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for file in listed {
        let path = file?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // A file that no longer reads is reclaimed with the rest when its name is one only this
        // store gives; another remote's says so, and stays.
        let another = || {
            std::fs::read(&path).ok().is_some_and(|bytes| {
                let line = bytes
                    .split(|byte| *byte == b'\n')
                    .next()
                    .unwrap_or_default();
                serde_json::from_slice::<Value>(line)
                    .ok()
                    .and_then(|line| Some(line.get("remote")?.as_str()? != remote))
                    .unwrap_or(false)
            })
        };
        let filed = Kind::ALL.iter().any(|kind| {
            name.strip_prefix(kind.prefix())
                .is_some_and(onetaskgraph_plugin_api::is_sha256)
        });
        if name.starts_with(&format!(".staged-{remote}-")) || (filed && !another()) {
            match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
    }
    Ok(())
}

/// The JSON Schema of each file's first line, which `tests/cache.rs` holds [`PLAN_SCHEMA`] to.
pub(super) fn plan_shapes() -> Value {
    serde_json::json!({
        "plan": schemars::schema_for!(Filed<HeldPlan>),
        "document": schemars::schema_for!(Filed<PlanOf>),
        "key": schemars::schema_for!(Filed<HeldKey>),
    })
}
