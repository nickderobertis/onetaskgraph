//! `task attest`, `project attest` and `document attest`, the `attestation check` verbs and
//! `document approval`: the flags, the renderings and the exit codes. Composing, recording and checking a record
//! are the engine's ([`onetaskgraph_core::Engine::attest`] and its siblings), so a Rust caller
//! and this binary cannot do them differently.

use std::io::Write;

use onetaskgraph_core::attestation::approval::{
    ApprovalError, DocumentApproval, DocumentApprovalRequest,
};
use onetaskgraph_core::attestation::{
    AttestationCheck, AttestationKind, AttestationLabel, AttestationNote, AttestationState,
    Attested, ProjectAttestationCheck, TaskCheckFilter, TaskContentDigest,
};
use onetaskgraph_core::{AttestRequest, Failure, Loaded, OutputFormat, Sha256Digest};
use onetaskgraph_plugin_api::{MetadataKey, MetadataRecord};

use crate::cli::{
    ApprovalCommand, AttestArgs, AttestationCheckArgs, ProjectAttestationCheckArgs, TaskDigestArgs,
};
use crate::{EXIT_OK, emit, engine, json, qualified, rendering, sanitized, write_failed};

/// The check ran and answered a record that is not valid — `void` or `absent` — so a script
/// gating on it can tell that from a check that could not run (exit `1`).
pub(crate) const EXIT_NOT_VALID: u8 = 3;

/// `<task|project|document> attest`: record the attestation, then write the record — under
/// `--json`, `{id, record}`.
pub(crate) async fn attest(
    out: &mut impl Write,
    loaded: &Loaded,
    record: MetadataRecord,
    args: &AttestArgs,
) -> Result<u8, Failure> {
    let request = AttestRequest {
        id: qualified(&args.id)?,
        kind: kind(&args.kind)?,
        by: AttestationLabel::new("--by", args.by.as_str()).map_err(refused)?,
        bar: AttestationLabel::new("--bar", args.bar.as_str()).map_err(refused)?,
        excludes: excludes(&args.exclude)?,
        note: args
            .note
            .as_deref()
            .map(AttestationNote::new)
            .transpose()
            .map_err(refused)?,
        if_version: args.if_version.clone(),
    };
    let engine = engine(loaded);
    let attested = engine
        .attest(record, &request)
        .await
        .map_err(|error| write_failed(&engine, &error))?;
    let rendered = rendering(loaded, &attested, recorded, "the attestation")?;
    emit(out, rendered.trim_end(), "the attestation")?;
    Ok(EXIT_OK)
}

/// `task attestation check` and `document attestation check`.
pub(crate) async fn check(
    out: &mut impl Write,
    loaded: &Loaded,
    record: MetadataRecord,
    args: &AttestationCheckArgs,
) -> Result<u8, Failure> {
    let id = qualified(&args.id)?;
    let kind = kind(&args.kind)?;
    let bar = bar(args.bar.as_deref())?;
    let checked = engine(loaded)
        .check_attestation(record, &id, &kind, bar.as_ref())
        .await
        .map_err(|error| Failure::from(&error))?;
    let rendered = rendering(loaded, &checked, checked_text, "the attestation check")?;
    emit(out, rendered.trim_end(), "the attestation check")?;
    Ok(exit(checked.is_valid()))
}

/// `project attestation check`: the project's own record, or with `--tasks` every task's.
pub(crate) async fn check_project(
    out: &mut impl Write,
    loaded: &Loaded,
    args: &ProjectAttestationCheckArgs,
) -> Result<u8, Failure> {
    if !args.tasks {
        return check(out, loaded, MetadataRecord::Project, &args.check).await;
    }
    let id = qualified(&args.check.id)?;
    let kind = kind(&args.check.kind)?;
    let bar = bar(args.check.bar.as_deref())?;
    let filter = TaskCheckFilter {
        statuses: args.status.iter().map(|status| status.category()).collect(),
        not_statuses: args
            .not_status
            .iter()
            .map(|status| status.category())
            .collect(),
        states: args.state.iter().map(|&state| state.into()).collect(),
    };
    let checked = engine(loaded)
        .check_project_attestations_filtered(&id, &kind, bar.as_ref(), &filter)
        .await
        .map_err(|error| Failure::from(&error))?;
    let rendered = rendering(loaded, &checked, tasks_text, "the attestation check")?;
    emit(out, rendered.trim_end(), "the attestation check")?;
    Ok(exit(checked.is_valid()))
}

/// `project attestation check-all`.
pub(crate) async fn check_project_batch(
    out: &mut impl Write,
    loaded: &Loaded,
    args: &crate::cli::ProjectAttestationBatchArgs,
) -> Result<u8, Failure> {
    use onetaskgraph_core::attestation::{AttestationRequirement, ProjectAttestationBatch};
    let id = qualified(&args.id)?;
    let requirements = args
        .requirements
        .iter()
        .map(|value| {
            let (name, wanted) = value
                .split_once('=')
                .map_or((value.as_str(), None), |(kind, bar)| (kind, Some(bar)));
            Ok(AttestationRequirement {
                kind: kind(name)?,
                bar: bar(wanted)?,
            })
        })
        .collect::<Result<Vec<_>, Failure>>()?;
    let filter = TaskCheckFilter {
        statuses: args.status.iter().map(|status| status.category()).collect(),
        not_statuses: args
            .not_status
            .iter()
            .map(|status| status.category())
            .collect(),
        states: args.state.iter().map(|&state| state.into()).collect(),
    };
    let checked = engine(loaded)
        .check_project_attestations_batch(&id, &requirements, &filter, &args.metadata)
        .await
        .map_err(|error| Failure::from(&error))?;
    let text = |checked: &ProjectAttestationBatch| {
        checked
            .entries
            .iter()
            .map(|entry| {
                format!(
                    "{}\t{:?}\t{}\t{:?}\t{:?}",
                    entry.id, entry.record, entry.kind, entry.state, entry.reason
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let rendered = rendering(loaded, &checked, text, "the batched attestation check")?;
    emit(out, rendered.trim_end(), "the batched attestation check")?;
    Ok(exit(checked.is_valid()))
}

/// `task digest`: the digest an attestation would record, read on its own — under `--json`,
/// `{id, content_digest, excludes}`.
pub(crate) async fn digest(
    out: &mut impl Write,
    loaded: &Loaded,
    args: &TaskDigestArgs,
) -> Result<u8, Failure> {
    let id = qualified(&args.id)?;
    let excludes = excludes(&args.exclude)?;
    let digest = engine(loaded)
        .task_content_digest(&id, &excludes)
        .await
        .map_err(|error| Failure::from(&error))?;
    let rendered = rendering(
        loaded,
        &digest,
        |digest: &TaskContentDigest| format!("{}: {}", digest.id, digest.content_digest),
        "the content digest",
    )?;
    emit(out, rendered.trim_end(), "the content digest")?;
    Ok(EXIT_OK)
}

/// `document approval snapshot`, `record` and `undo`: the three steps of the protocol
/// [`onetaskgraph_core::attestation::approval`] states, each answering one
/// [`DocumentApproval`]. `record` and `undo` speak JSON both ways whatever the output format,
/// since what they read is JSON and what they answer is handed back to them.
pub(crate) async fn approval(
    out: &mut impl Write,
    loaded: &Loaded,
    command: &ApprovalCommand,
) -> Result<u8, Failure> {
    let label = |bar: &str| AttestationLabel::new("--bar", bar).map_err(refused);
    let rendered = match command {
        ApprovalCommand::Snapshot(args) => {
            let id = qualified(&args.id)?;
            let (kind, bar) = (kind(&args.bound.kind)?, label(&args.bound.bar)?);
            let digest = args
                .content_digest
                .as_deref()
                .map(Sha256Digest::parse)
                .transpose()
                .map_err(|error| {
                    Failure::decided(
                        "invalid-approval",
                        format!(
                            "--content-digest: {error}\nnext: pass the digest the document was \
                             read at, or leave the flag out to have it read"
                        ),
                    )
                })?;
            let engine = engine(loaded);
            let snapshot = match &digest {
                Some(digest) => {
                    engine
                        .document_approval_snapshot_at(&id, &kind, &bar, digest)
                        .await
                }
                None => engine.document_approval_snapshot(&id, &kind, &bar).await,
            }
            .map_err(|error| Failure::from(&error))?;
            let text =
                |approval: &DocumentApproval| format!("{}\t{}", approval.board_copy, approval.key);
            rendering(loaded, &snapshot, text, "the approval snapshot")?
        }
        ApprovalCommand::Record(args) => {
            let (kind, bar) = (kind(&args.bound.kind)?, label(&args.bound.bar)?);
            let noun = args
                .label
                .as_deref()
                .map(|noun| AttestationLabel::new("--label", noun))
                .transpose()
                .map_err(refused)?;
            let request = approval_request(&args.input)?;
            let engine = engine(loaded);
            let recorded = engine
                .record_labelled_document_approval(&request, &kind, &bar, noun.as_ref())
                .await
                .map_err(|error| approval_failed(&engine, &error))?;
            answered(recorded.approval())?
        }
        ApprovalCommand::Undo(args) => {
            let kind = kind(&args.kind)?;
            let request = approval_request(&args.input)?;
            let engine = engine(loaded);
            let undone = engine
                .undo_document_approval(&request, &kind)
                .await
                .map_err(|error| approval_failed(&engine, &error))?;
            answered(&undone)?
        }
    };
    emit(out, rendered.trim_end(), "the approval")?;
    Ok(EXIT_OK)
}

/// One answer of the protocol, as the JSON its caller hands back.
fn answered(approval: &DocumentApproval) -> Result<String, Failure> {
    sanitized(json(approval, "the approval")?, OutputFormat::Json)
}

/// The request at `path`, or on standard input for `-`, each member held to its type before
/// anything is read from a source.
fn approval_request(path: &std::path::Path) -> Result<DocumentApprovalRequest, Failure> {
    let next = "next: pass one JSON object — {\"board_copy\": ID, \"key\": KEY, \"actor\": LABEL, \
                \"on_behalf_of\": LABEL or null} — with the `board_copy` and `key` a `document \
                approval snapshot` answered.";
    let unread = |error: std::io::Error| {
        Failure::decided(
            "invalid-approval",
            format!(
                "could not read the approval from {}: {error}\n{next}",
                if path.as_os_str() == "-" {
                    "standard input".to_owned()
                } else {
                    format!("--input {}", path.display())
                }
            ),
        )
    };
    let text = if path.as_os_str() == "-" {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin().lock(), &mut text).map_err(unread)?;
        text
    } else {
        std::fs::read_to_string(path).map_err(unread)?
    };
    DocumentApprovalRequest::parse(&text)
        .map_err(|error| Failure::decided("invalid-approval", format!("{error}\n{next}")))
}

/// The failure an approval's write came to: the write's own, or the protocol's by its kind.
fn approval_failed(engine: &onetaskgraph_core::Engine, error: &ApprovalError) -> Failure {
    match error.kind() {
        Ok(kind) => Failure::decided(kind, error.to_string()),
        Err(failed) => write_failed(engine, failed),
    }
}

/// Each `--exclude` key, refused by name when it is not one.
fn excludes(keys: &[String]) -> Result<Vec<MetadataKey>, Failure> {
    keys.iter()
        .map(|key| {
            MetadataKey::new(key.as_str()).map_err(|message| {
                Failure::decided(
                    "invalid-metadata-key",
                    format!("--exclude {key}: {message}"),
                )
            })
        })
        .collect()
}

fn exit(valid: bool) -> u8 {
    if valid { EXIT_OK } else { EXIT_NOT_VALID }
}

fn bar(bar: Option<&str>) -> Result<Option<AttestationLabel>, Failure> {
    bar.map(|bar| AttestationLabel::new("--bar", bar))
        .transpose()
        .map_err(refused)
}

fn kind(kind: &str) -> Result<AttestationKind, Failure> {
    AttestationKind::new(kind).map_err(refused)
}

fn refused(error: onetaskgraph_core::attestation::AttestationInputError) -> Failure {
    Failure::decided(
        "invalid-attestation",
        format!(
            "{error}\nnext: give {} a value of one line — a kind of letters, digits, `.`, `_` \
             and `-`.",
            error.field
        ),
    )
}

/// One record, as a person reads it.
fn recorded(attested: &Attested) -> String {
    let record = &attested.record;
    format!(
        "{}: {} recorded by {} at {} against bar {} (content {})",
        attested.id, record.kind, record.by, record.at, record.bar, record.content_digest
    )
}

fn state(check: &AttestationCheck) -> String {
    match (check.state, check.reason) {
        (AttestationState::Valid, _) => "valid".to_owned(),
        (AttestationState::Absent, _) => "absent".to_owned(),
        (AttestationState::Void, reason) => {
            use onetaskgraph_core::attestation::VoidReason;
            let named = reason.map_or("unknown", |reason| match reason {
                VoidReason::ContentMoved => "content-moved",
                VoidReason::BarMoved => "bar-moved",
                VoidReason::ImagesUnbound => "images-unbound",
            });
            match reason {
                // A record no edit can make valid again says what to do instead.
                Some(reason @ VoidReason::ImagesUnbound) => {
                    format!("void ({named}): {}", reason.message())
                }
                _ => format!("void ({named})"),
            }
        }
    }
}

fn checked_text(check: &AttestationCheck) -> String {
    format!("{}: {}", check.kind, state(check))
}

fn tasks_text(checked: &ProjectAttestationCheck) -> String {
    if checked.tasks.is_empty() {
        return format!("{}: no task to check", checked.project);
    }
    checked
        .tasks
        .iter()
        .map(|task| format!("{}\t{}", task.id, checked_text(&task.check)))
        .collect::<Vec<_>>()
        .join("\n")
}
