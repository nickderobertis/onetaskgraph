//! What an approval's write is held under, taken before the read it is decided on and kept
//! until the write is confirmed: the guarantee each backend gives, decided in one place.
//!
//! - A source that offers an exclusive hold on a record
//!   ([`TaskSource::hold_item`](onetaskgraph_plugin_api::TaskSource::hold_item)) gives a true
//!   conditional write. A folder of Markdown holds the lock file beside the document, in any
//!   process, across the read, the comparison and the atomic replace; an in-memory source
//!   compares and writes under its own mutex.
//! - A GitHub board and Linear take no precondition on a write. What they get is
//!   [`HOSTED`], the one place that answer is given.
//! - Any other source — a plugin spoken to over stdio among them — is refused before anything
//!   is read for the write.

use std::fs::File;
use std::path::PathBuf;
use std::time::Duration;

use onetaskgraph_plugin_api::{MetadataRecord, SourceError};
use sha2::{Digest, Sha256};

use super::delivery::source_failed;
use super::metadata::WriteHold;
use super::{Engine, EngineError};
use crate::GlobalId;
use crate::attestation::AttestationKind;
use crate::attestation::approval::ApprovalError;
use crate::resolve::ResolvedSource;

/// What a hosted backend with no write precondition is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hosted {
    /// The write is made under a lock every approval on this host takes, after a read made
    /// immediately before it, and confirmed against the approved digest afterwards. These
    /// backends keep a document's metadata in its body, so the write sends the body that read
    /// found: a change made in the tracker, or from another host, in the one request between
    /// that read and the write is written over. That is the residual race.
    NarrowedRace,
    /// The write is refused, nothing read for it and nothing written.
    #[allow(
        dead_code,
        reason = "the other answer to the one open question this seam exists for: whether a \
                  hosted backend's residual race is accepted or its approvals are refused"
    )]
    Refused,
}

/// **The seam.** What a GitHub board and Linear get, pending the owner's decision between
/// accepting their residual race and refusing approvals there: change this one value.
pub(super) const HOSTED: Hosted = Hosted::NarrowedRace;

// llmlint: ignore-block[code_lands_in_the_domain_that_owns_it] These two names are the seam this module exists for: which backends are given `HOSTED` while their owner decides between the two answers. A plugin declaring this for itself is a new member of the plugin contract, which rebuilds and re-tests every plugin and is that contract's owner's to add once the answer is settled.
/// The plugins whose backend is hosted and takes no precondition on a write.
const HOSTED_PLUGINS: [&str; 2] = ["github-projects", "linear"];
// llmlint: ignore-end[code_lands_in_the_domain_that_owns_it]

/// How long an approval waits for another on this host to let go of a hosted document.
const PATIENCE: Duration = Duration::from_secs(60);

/// The hold one approval's write is made under, released when it is dropped.
pub(super) struct ApprovalHold<'a> {
    source: &'a ResolvedSource,
    id: &'a GlobalId,
    held: Held,
}

enum Held {
    /// The source's own exclusive hold on the document.
    Source,
    /// This host's lock for a document its backend cannot hold, let go when this is dropped.
    Host { _lock: HostLock },
}

impl ApprovalHold<'_> {
    /// What this hold makes of the write made under it.
    pub(super) const fn write_hold(&self) -> WriteHold {
        match self.held {
            Held::Source => WriteHold::SourceConditional,
            Held::Host { .. } => WriteHold::HostRechecked,
        }
    }
}

impl Drop for ApprovalHold<'_> {
    fn drop(&mut self) {
        if let Held::Source = self.held {
            self.source
                .source()
                .release_item(MetadataRecord::Document, &self.id.native);
        }
    }
}

impl Engine {
    /// Take the hold an approval of `id` is read, written and confirmed under.
    ///
    /// # Errors
    ///
    /// [`ApprovalError::Unconditional`] for a source that can make no write conditional and
    /// whose race is not accepted, [`EngineError::NoSuchDocument`] for a document the source
    /// does not hold, and the source's own failure to take the hold.
    pub(super) async fn approval_hold<'a>(
        &self,
        source: &'a ResolvedSource,
        id: &'a GlobalId,
        kind: &AttestationKind,
    ) -> Result<ApprovalHold<'a>, ApprovalError> {
        let held = source
            .source()
            .hold_item(MetadataRecord::Document, &id.native)
            .map_err(|error| source_failed(source, error))?;
        if held {
            return Ok(ApprovalHold {
                source,
                id,
                held: Held::Source,
            });
        }
        if HOSTED_PLUGINS.contains(&source.kind()) && HOSTED == Hosted::NarrowedRace {
            let lock = HostLock::take(source, id).await?;
            return Ok(ApprovalHold {
                source,
                id,
                held: Held::Host { _lock: lock },
            });
        }
        // A source that holds records answers `false` for one it does not hold at all.
        if source
            .source()
            .get_document(&id.native)
            .await
            .map_err(|error| source_failed(source, error))?
            .is_none()
        {
            return Err(EngineError::NoSuchDocument { id: id.to_string() }.into());
        }
        Err(ApprovalError::Unconditional {
            id: id.clone(),
            kind: kind.clone(),
            store: format!("source {} ({})", source.name(), source.kind()),
        })
    }
}

/// A kernel lock on a file in this host's temporary directory, named by a digest of the
/// document it stands for and nothing else: it holds no word of anybody's work. It excludes
/// every approval of that document made on this host, in any process, and nothing on another.
struct HostLock {
    file: File,
    path: PathBuf,
}

impl HostLock {
    async fn take(source: &ResolvedSource, id: &GlobalId) -> Result<Self, EngineError> {
        let named = format!("{}\n{}\n{}", source.kind(), source.name(), id.native);
        let digest: String = Sha256::digest(named.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let path = std::env::temp_dir().join(format!("onetaskgraph-approval-{digest}.lock"));
        let failed = |problem: String| {
            source_failed(
                source,
                SourceError::Unavailable {
                    message: format!(
                        "could not lock {} for the approval of {id}: {problem}",
                        path.display()
                    ),
                },
            )
        };
        let started = std::time::Instant::now();
        loop {
            let file = File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
                .map_err(|error| failed(error.to_string()))?;
            match file.try_lock() {
                // A holder unlinks the file as it lets go, so one locked after that is a file
                // the path no longer names, and the next approval would lock another.
                Ok(()) if still_named(&file, &path) => {
                    return Ok(Self { file, path });
                }
                Ok(()) | Err(std::fs::TryLockError::WouldBlock) => {}
                // No journey reaches this: it is the kernel refusing a lock on a file this just
                // opened, which nothing a test controls produces. It answers as the open above
                // does, which the approval journeys drive to a failure that writes nothing.
                Err(std::fs::TryLockError::Error(error)) => return Err(failed(error.to_string())),
            }
            // No journey waits this out: it would hold a test for the whole of `PATIENCE`.
            // The wait it ends is driven by the journeys in which two approvals take turns.
            if started.elapsed() > PATIENCE {
                return Err(failed(
                    "another approval on this host still holds it".to_owned(),
                ));
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

impl Drop for HostLock {
    fn drop(&mut self) {
        // Unlinked while still locked, so nobody takes a file the path no longer names. Where
        // an open file cannot be told from the one at its path it is left in place, empty.
        if cfg!(unix) {
            let _ = std::fs::remove_file(&self.path);
        }
        let _ = self.file.unlock();
    }
}

/// Whether `path` still names the open `file`.
#[cfg(unix)]
fn still_named(file: &File, path: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (file.metadata(), std::fs::metadata(path)) {
        (Ok(open), Ok(named)) => open.dev() == named.dev() && open.ino() == named.ino(),
        _ => false,
    }
}

/// Whether `path` still names the open `file`: always, where the file is never unlinked.
#[cfg(not(unix))]
fn still_named(_file: &File, _path: &std::path::Path) -> bool {
    true
}
