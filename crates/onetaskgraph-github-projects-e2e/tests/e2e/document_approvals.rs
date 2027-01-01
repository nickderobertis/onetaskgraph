//! Approving a design on a board, as a person does — `document approval snapshot`, `record` and
//! `undo` — over the loopback board: one update, held to what the person read by that update's
//! own answer, and the newest approval the one that counts.
//!
//! `document attest`, which writes an attestation into the document's own metadata, is held by
//! the last journey. What an approval costs a person is `approval_seconds.rs`'s.

use super::asset_board::Kind;
use super::plan_board::{
    APPROVAL, BAR, DESIGN, PROJECT, PlanBoard, SETTLED, Shape, Timed, answered, checked,
};
use super::plan_copy::{Plan, counterparts};
use onetaskgraph_e2e_support::common::stderr;
use onetaskgraph_e2e_support::fixtures::labelled;
use serde_json::{Value, json};

const SMALL: Shape = Shape {
    others: 30,
    tasks: 3,
    body: 900,
};

const UPDATE: &str = "adding a comment to a document this host has read";
const UPDATE_AND_READ: &str = "adding a comment and reading its document";

/// The one request an approval makes of GitHub, and the requests `timed` made.
fn sent(timed: &Timed) -> Vec<&'static str> {
    timed.sent.iter().map(|sent| sent.what).collect()
}

/// Every approval comment on the design, oldest first.
fn approvals(board: &PlanBoard) -> Vec<Value> {
    board
        .github
        .comments_on(DESIGN)
        .into_iter()
        .filter(|comment| {
            comment["body"]
                .as_str()
                .is_some_and(|body| body.contains("onetaskgraph-approval"))
        })
        .collect()
}

/// A small plan whose every time on the board has settled.
fn plan() -> PlanBoard {
    let board = PlanBoard::new(&SMALL);
    board.github.pass_time(SETTLED);
    board
}

/// The approval as the plan's check and the document's own each judge it: the same way, or the
/// journey fails.
#[track_caller]
fn judged(board: &PlanBoard) -> String {
    let state = |entries: Vec<Value>| -> Value {
        entries
            .into_iter()
            .find(|entry| entry[0] == "board:DESIGN-1" && entry[1] == APPROVAL)
            .expect("the approval is checked")[2]
            .clone()
    };
    let read = state(checked(board, &board.read()));
    let alone: Value = serde_json::from_slice(
        &board
            .timed(
                &[
                    "document",
                    "attestation",
                    "check",
                    "board:DESIGN-1",
                    "--kind",
                    APPROVAL,
                    "--bar",
                    BAR,
                    "--json",
                ],
                "",
            )
            .output
            .stdout,
    )
    .expect("JSON");
    assert_eq!(read, alone["state"], "the plan's check and the document's");
    read.as_str().unwrap().to_owned()
}

#[test]
fn an_approved_plan_is_read_light_straight_after_with_its_approval() {
    let board = plan();
    let key = board.snapshot(&[]);
    board.approved(&key);
    let (reading, sent) = board.sending(|| board.read());
    assert_eq!(
        sent,
        ["reading what moved in a project"],
        "approving a design moves nothing this host must fetch again"
    );
    assert!(
        checked(&board, &reading)
            .iter()
            .any(|entry| entry[1] == APPROVAL && entry[2] == "valid")
    );
}

#[test]
fn a_document_that_changed_since_it_was_read_is_refused_and_left_unapproved() {
    for (what, change) in [
        (
            "its body",
            (|board: &PlanBoard| board.github.edit_text(DESIGN, "Another design."))
                as fn(&PlanBoard),
        ),
        ("its title", |board| {
            board
                .github
                .edit_title(DESIGN, &labelled("How a plan is read, again"));
        }),
    ] {
        // `record` reads nothing before its comment lands, so whenever before that the change was
        // made, it is the comment's own answer that shows it: told by the document's time where
        // that had settled when the key was made, and by the document itself where it had not.
        for settled in [true, false] {
            let board = PlanBoard::new(&SMALL);
            if settled {
                board.github.pass_time(SETTLED);
            } else {
                // Edited less than a minute before it is read, so its time proves nothing.
                board.github.read_as_it_changes(true);
                board.github.edit_text(DESIGN, "Just written.");
            }
            let key = board.snapshot(&[]);
            change(&board);
            let refused = board.decided("record", &key);
            let now = answered(&refused);
            assert_ne!(now["key"], key["key"], "{what}: answered its current key");
            assert_eq!(
                refused.sent[0].what,
                if settled { UPDATE } else { UPDATE_AND_READ },
                "{what}"
            );
            assert!(approvals(&board).is_empty(), "{what}: nothing is left");
            assert_eq!(judged(&board), "absent", "{what}");
            // The key it answered is the one the document now reads as, and approves it.
            assert_eq!(board.snapshot(&[]), now, "{what}");
            board.approved(&now);
            assert_eq!(judged(&board), "valid", "{what}");
        }
    }
}

#[test]
fn a_recent_edit_has_the_update_answer_the_document_itself_in_one_request() {
    let board = PlanBoard::new(&SMALL);
    board.github.read_as_it_changes(true);
    board.github.edit_text(DESIGN, "Written a moment ago.");
    let key = board.snapshot(&[]);
    assert_eq!(sent(&board.approved(&key)), [UPDATE_AND_READ]);
    assert_eq!(judged(&board), "valid");
}

#[test]
fn an_edit_put_back_is_still_what_was_approved() {
    let board = plan();
    let key = board.snapshot(&[]);
    let body = board.github.body(DESIGN);
    board
        .github
        .edit_text(DESIGN, "Something else, for a moment.");
    board.github.edit_body(DESIGN, body.as_str().unwrap());
    board.approved(&key);
    assert_eq!(judged(&board), "valid");
}

#[test]
fn with_nothing_held_under_the_key_an_approval_reads_the_document_first() {
    let board = plan();
    let key = board.snapshot(&[]);
    std::fs::remove_dir_all(board.cache.join("plans-v1")).unwrap();
    let approved = board.approved(&key);
    assert!(
        sent(&approved).len() > 1,
        "it is decided on a read: {:?}",
        sent(&approved)
    );
    assert_eq!(judged(&board), "valid");

    std::fs::remove_dir_all(board.cache.join("plans-v1")).unwrap();
    board.github.edit_text(DESIGN, "Changed since.");
    let refused = answered(&board.decided("record", &key));
    assert_ne!(refused["key"], key["key"]);
    assert_eq!(approvals(&board).len(), 1, "nothing was written");
}

#[test]
fn a_plan_that_cannot_be_read_whole_still_has_its_document_approved() {
    let board = plan();
    // Nothing may depend on a document, so the plan is refused, and the design still reads.
    board.github.block("STEP-1", &[DESIGN.to_owned()]);
    assert!(
        super::plan_board::block_on(board.engine().read_project(&super::plan_board::id(PROJECT)))
            .is_err()
    );
    let key = board.snapshot(&[]);
    board.approved(&key);
    assert_eq!(approvals(&board).len(), 1);
    board.github.unblock("STEP-1", DESIGN);
    assert_eq!(judged(&board), "valid");
}

#[test]
fn a_refused_update_is_not_recorded_and_approving_again_succeeds() {
    let board = plan();
    let key = board.snapshot(&[]);
    board.github.refuse_once("addComment(");
    let refused = board.decided("record", &key);
    assert!(!refused.output.status.success(), "the board refused it");
    assert!(refused.output.stdout.is_empty(), "and nothing says it is");
    assert!(!stderr(&refused.output).is_empty());
    assert_eq!(judged(&board), "absent");
    board.approved(&key);
    assert_eq!(judged(&board), "valid");
}

#[test]
fn an_approval_whose_answer_never_arrived_is_whole_and_approving_again_succeeds() {
    let board = plan();
    let key = board.snapshot(&[]);
    // The board applies the update and the process ends with no answer: what a process killed
    // after its write leaves, here and on the board.
    board.github.drop_response_once("addComment(");
    let cut = board.decided("record", &key);
    assert!(!cut.output.status.success());
    assert_eq!(approvals(&board).len(), 1, "the board holds it");
    assert_eq!(judged(&board), "valid", "of exactly what the person read");
    board.approved(&key);
    assert_eq!(approvals(&board).len(), 2);
    assert_eq!(judged(&board), "valid");
}

#[test]
fn the_newest_approval_counts_and_an_undo_leaves_none() {
    let board = plan();
    let first = board.snapshot(&[]);
    board.approved(&first);
    board.approved(&first);
    assert_eq!(approvals(&board).len(), 2, "the earlier one stays");
    assert_eq!(judged(&board), "valid", "twice for one content");

    // A second version: its own approval is the newest, so the older ones say nothing of it.
    board.github.edit_text(DESIGN, "A second version.");
    assert_eq!(judged(&board), "void", "approved only as it was");
    board.github.pass_time(SETTLED);
    let second = board.snapshot(&[]);
    board.approved(&second);
    assert_eq!(approvals(&board).len(), 3);
    assert_eq!(judged(&board), "valid");

    answered(&board.decided("undo", &second));
    assert!(approvals(&board).is_empty(), "every one is taken back");
    assert_eq!(judged(&board), "absent");
    board
        .github
        .add_comment(DESIGN, "A remark, and no approval.");
    answered(&board.decided("undo", &second));
    assert_eq!(judged(&board), "absent", "undone again, and still none");
}

/// The design's body as it stands.
fn approved_body(board: &PlanBoard) -> String {
    board.github.body(DESIGN).as_str().unwrap().to_owned()
}

#[test]
fn an_older_version_s_approval_never_answers_for_a_newer_one() {
    let board = plan();
    let original = approved_body(&board);
    let first = board.snapshot(&[]);
    board.approved(&first);
    board.github.edit_text(DESIGN, "A second version.");
    board.github.pass_time(SETTLED);
    let second = board.snapshot(&[]);
    board.approved(&second);
    // Put back to the first version, which an older comment cleared: the newest is the one that
    // counts, and it cleared another.
    board.github.edit_body(DESIGN, &original);
    assert_eq!(judged(&board), "void");
}

#[test]
fn a_snapshot_leaves_the_plan_held_and_a_known_digest_asks_the_board_nothing() {
    let board = plan();
    let (key, asked) = board.sending(|| board.snapshot(&[]));
    assert_eq!(
        asked,
        ["reading the project of one document whole"],
        "the document's whole plan, in one request"
    );
    let held = board.held().expect("the plan is held");
    assert_eq!(held.tasks.len(), SMALL.tasks);
    assert_eq!(held.project.id.to_string(), format!("board:{PROJECT}"));
    let digest = held
        .document_digest(&held.documents[0].id)
        .expect("the design is in it")
        .to_string();

    // The digest this host holds makes the key a snapshot that reads makes, with no request —
    // and leaves that key held, so the approval under it is still one update.
    let (from_digest, asked) = board.sending(|| board.snapshot(&["--content-digest", &digest]));
    assert!(asked.is_empty(), "{asked:?}");
    assert_eq!(from_digest, key);
    assert_eq!(sent(&board.approved(&from_digest)), [UPDATE]);

    // Another bar's key from the same digest, held like the first.
    let another = board.timed(
        &[
            "document",
            "approval",
            "snapshot",
            "board:DESIGN-1",
            "--kind",
            APPROVAL,
            "--bar",
            "bar-2",
            "--content-digest",
            &digest,
            "--json",
        ],
        "",
    );
    assert!(another.sent.is_empty());
    assert_ne!(answered(&another)["key"], key["key"]);

    // A digest this host does not hold leaves the document to be read.
    board.github.edit_text(DESIGN, "A newer design.");
    let unknown = format!("sha256:{}", "0".repeat(64));
    let (read, asked) = board.sending(|| board.snapshot(&["--content-digest", &unknown]));
    assert!(!asked.is_empty(), "the document is read");
    assert_eq!(read, board.snapshot(&[]));
    assert_ne!(read["key"], key["key"]);

    // And one that is no digest is refused before anything is asked.
    let refused = board.timed(
        &[
            "document",
            "approval",
            "snapshot",
            "board:DESIGN-1",
            "--kind",
            APPROVAL,
            "--bar",
            BAR,
            "--content-digest",
            "abc",
        ],
        "",
    );
    assert!(!refused.output.status.success());
    assert!(refused.sent.is_empty());
    assert!(stderr(&refused.output).contains("--content-digest"));
}

#[test]
fn a_screened_approval_is_still_one_update_and_a_plan_made_private_refuses_it() {
    let plan = Plan::host(30, Vec::new(), true);
    let (project, document, _) = plan.copy();
    let at = counterparts(&project, &document);
    let design = format!("board:{}", at["D"]);
    plan.github.pass_time(SETTLED);
    let file = plan.sandbox.subdirectory("inputs").join("approval.json");
    let snapshot = || {
        let (key, _) = plan.measured(&[
            "document", "approval", "snapshot", &design, "--kind", APPROVAL, "--bar", BAR, "--json",
        ]);
        let request = json!({"board_copy": key["board_copy"], "key": key["key"], "actor": "ada",
                             "on_behalf_of": null});
        std::fs::write(&file, request.to_string()).unwrap();
        key
    };
    let approve = || {
        plan.measured_output(&[
            "document",
            "approval",
            "record",
            "--kind",
            APPROVAL,
            "--bar",
            BAR,
            "--input",
            file.to_str().unwrap(),
        ])
    };
    let key = snapshot();
    let screened_before = plan.boundary_calls().len();
    let (recorded, calls) = approve();
    assert_eq!(recorded.status.code(), Some(0), "{}", stderr(&recorded));
    let recorded: Value = serde_json::from_slice(&recorded.stdout).unwrap();
    assert_eq!(recorded, key);
    let kinds: Vec<Kind> = calls.iter().map(|call| call.kind).collect();
    assert_eq!(kinds, [Kind::Mutation], "screened, and still one update");
    assert!(
        plan.boundary_calls().len() > screened_before,
        "the approval was screened before it was sent"
    );

    // A task of the plan made private: the document is as private as its plan, and a private
    // one takes no write on a public board. What this host holds says so, with nothing asked.
    super::plan_copy::record_repository(&plan, &at["T-1"], "github.com/synthco/unheard-of");
    plan.github.pass_time(SETTLED);
    snapshot();
    let before = plan.github.comments_on(&at["D"]).len();
    let (refused, calls) = approve();
    assert_eq!(refused.status.code(), Some(1), "{}", stderr(&refused));
    assert!(calls.is_empty(), "refused before anything is sent");
    assert_eq!(plan.github.comments_on(&at["D"]).len(), before);
}

#[test]
fn an_attestation_on_a_copied_design_is_one_read_and_one_screened_write() {
    let plan = Plan::host(30, Vec::new(), true);
    let (project, document, _) = plan.copy();
    let at = counterparts(&project, &document);
    assert_eq!(at.len(), 10, "the plan is ten items: {at:?}");
    let design = format!("board:{}", at["D"]);
    let shown = super::plan_copy::success(&plan.run(&["document", "show", &design, "--json"]));
    assert_eq!(
        shown["assets"].as_array().map(Vec::len),
        Some(1),
        "the design document carries one image: {shown}"
    );

    // Recorded at the version the document was read at, as the verb's own read is held to it.
    let version = shown["items"][0]["item"]["version"]
        .as_str()
        .expect("a board document reports its version")
        .to_owned();
    let screened_before = plan.boundary_calls().len();
    let (attested, calls) = plan.measured(&[
        "document",
        "attest",
        &design,
        "--kind",
        APPROVAL,
        "--by",
        "ada",
        "--bar",
        BAR,
        "--note",
        "approved as drafted",
        "--if-version",
        &version,
        "--json",
    ]);
    assert_eq!(attested["id"], json!(design));
    let record = &attested["record"];
    assert_eq!(
        (
            &record["kind"],
            &record["by"],
            &record["bar"],
            &record["note"]
        ),
        (
            &json!(APPROVAL),
            &json!("ada"),
            &json!(BAR),
            &json!("approved as drafted")
        )
    );
    // The write went through the write policy, as every public write of the plan did.
    assert!(
        plan.boundary_calls().len() > screened_before,
        "the attestation's write was screened before it was sent"
    );
    let kinds: Vec<Kind> = calls.iter().map(|call| call.kind).collect();
    assert_eq!(
        kinds,
        [Kind::ItemRead, Kind::Mutation],
        "one read of the document, then one write"
    );

    // Held to a version the board has moved past, it is refused writing nothing.
    let (refused, sent) = plan.measured_output(&[
        "document",
        "attest",
        &design,
        "--kind",
        APPROVAL,
        "--by",
        "ada",
        "--bar",
        BAR,
        "--if-version",
        &version,
        "--json",
    ]);
    assert_eq!(refused.status.code(), Some(1), "{}", stderr(&refused));
    assert!(
        stderr(&refused).contains("is at version"),
        "{}",
        stderr(&refused)
    );
    assert!(
        sent.iter()
            .all(|call| !matches!(call.kind, Kind::Mutation | Kind::AliasedMutations)),
        "a refused attestation writes nothing"
    );

    // The record holds against the bar it was given, and a check is a read alone.
    let (checked, check_calls) = plan.measured(&[
        "document",
        "attestation",
        "check",
        &design,
        "--kind",
        APPROVAL,
        "--bar",
        BAR,
        "--json",
    ]);
    assert_eq!(checked["state"], "valid", "{checked}");
    assert_eq!(&checked["record"], record);
    assert!(
        check_calls
            .iter()
            .all(|call| !matches!(call.kind, Kind::Mutation | Kind::AliasedMutations)),
        "a check writes nothing"
    );
    let (output, _) = plan.measured_output(&[
        "document",
        "attestation",
        "check",
        &design,
        "--kind",
        APPROVAL,
        "--bar",
        "sha256:other",
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    let moved: Value =
        serde_json::from_str(&onetaskgraph_e2e_support::common::stdout(&output)).expect("JSON");
    assert_eq!(
        (&moved["state"], &moved["reason"]),
        (&json!("void"), &json!("bar-moved"))
    );
}
