use super::plan_copy::{Plan, landed, success, tally};
use onetaskgraph_e2e_support::images;
use serde_json::Value;
use std::collections::BTreeMap;

/// Record a `kind` attestation of `id` by `by` against `bar`.
fn attest(plan: &Plan, kind: &str, id: &str, review: &str, by: &str, bar: &str) {
    success(&plan.run(&[
        kind, "attest", id, "--kind", review, "--by", by, "--bar", bar, "--json",
    ]));
}

/// What `kind attestation check` answers for `id`'s `review` record against `bar`, whatever it
/// exits with.
fn check(plan: &Plan, kind: &str, id: &str, review: &str, bar: &str) -> Value {
    let output = plan.run(&[
        kind,
        "attestation",
        "check",
        id,
        "--kind",
        review,
        "--bar",
        bar,
        "--json",
    ]);
    serde_json::from_slice(&output.stdout).unwrap_or_else(|_| {
        panic!(
            "no check answer: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

/// The requests of each copy of the plan, by operation: its first, a repeat of the plan
/// unchanged, and one after a reviewed task's content changed — and, of a reviewed plan, that its
/// design document's review, whose body references an image the board serves at a URL of its
/// own, reads valid on the board straight after the first copy.
fn copies(reviewed: bool, dependent_reviews: bool) -> [BTreeMap<String, usize>; 3] {
    let plan = Plan::new(0, Vec::new());
    if reviewed {
        for (kind, id) in [
            ("project", "notes:P"),
            ("task", "notes:T-1"),
            ("document", "notes:D"),
        ] {
            attest(&plan, kind, id, "plan-review", "reviewer", "bar");
        }
        if dependent_reviews {
            for n in 2..=8 {
                attest(
                    &plan,
                    "task",
                    &format!("notes:T-{n}"),
                    "plan-review",
                    "reviewer",
                    "bar",
                );
            }
        }
    }
    let (_, document, first) = plan.copy();
    if reviewed {
        let design = format!("board:{}", landed(&document, "notes:D"));
        let checked = check(&plan, "document", &design, "plan-review", "bar");
        assert_eq!(checked["state"], "valid", "{checked}");
        assert_eq!(checked["record"]["digest_version"], 4, "{checked}");
    }
    let (_, _, unchanged) = plan.copy();
    plan.write_task(2, "The second task, revised.\n", true);
    let (_, _, changed) = plan.copy();
    [tally(&first), tally(&unchanged), tally(&changed)]
}

#[test]
fn graph_reviews_reuse_every_copy_request() {
    let plain = copies(false, false);
    assert_eq!(
        copies(true, false),
        plain,
        "reviews without dependencies need no later write"
    );
    assert_eq!(
        copies(true, true),
        plain,
        "seven reviewed dependent tasks need no later rebinding write"
    );
}

#[test]
fn a_board_record_of_a_kind_the_source_lacks_is_kept_and_one_it_holds_is_replaced() {
    let plan = Plan::new(0, Vec::new());
    attest(&plan, "task", "notes:T-2", "plan-review", "author", "bar");
    attest(&plan, "document", "notes:D", "plan-review", "author", "bar");
    let (project, document, _) = plan.copy();
    let task = format!("board:{}", landed(&project, "notes:T-2"));
    let design = format!("board:{}", landed(&document, "notes:D"));
    // On the board: a review of a kind only it holds, and one of the source's kind by somebody
    // else, which the next copy replaces with the source's.
    for (kind, id) in [("task", &task), ("document", &design)] {
        attest(&plan, kind, id, "board-review", "board-reviewer", "bar");
        attest(&plan, kind, id, "plan-review", "board-reviewer", "bar");
    }
    // The task moves at the source — a status no digest reads, so it is rewritten saying what
    // both reviews saw — and the document's image changes under the same name: its body at the
    // source is as it was, and the board stores it under a new URL.
    success(&plan.run(&[
        "task",
        "status",
        "set",
        "notes:T-2",
        "in-progress",
        "--json",
    ]));
    std::fs::write(
        plan.root.join("documents/D.assets/diagram.png"),
        images::png(7, 60_000),
    )
    .unwrap();
    let (project, document, _) = plan.copy();
    assert_eq!(
        format!("board:{}", landed(&project, "notes:T-2")),
        task,
        "{project:#}"
    );
    assert_eq!(
        format!("board:{}", landed(&document, "notes:D")),
        design,
        "{document:#}"
    );
    let replaced = check(&plan, "task", &task, "plan-review", "bar");
    assert_eq!(replaced["state"], "valid", "{replaced}");
    assert_eq!(replaced["record"]["by"], "author", "{replaced}");
    let kept = check(&plan, "task", &task, "board-review", "bar");
    assert_eq!(kept["state"], "valid", "{kept}");
    assert_eq!(kept["record"]["by"], "board-reviewer", "{kept}");
    let replaced = check(&plan, "document", &design, "plan-review", "bar");
    assert_eq!(replaced["record"]["by"], "author", "{replaced}");
    // The board's own review was of the image it held before, at the URL that image was
    // stored under: what the board holds now does not say what it reviewed.
    let moved = check(&plan, "document", &design, "board-review", "bar");
    assert_ne!(moved["state"], "valid", "{moved}");
}

#[test]
fn copied_reviews_keep_the_existing_record_and_digest_contract() {
    let plan = Plan::new(0, Vec::new());
    let mut originals = Vec::new();
    for (kind, id) in [
        ("project", "notes:P"),
        ("task", "notes:T-2"),
        ("document", "notes:D"),
    ] {
        let recorded = success(&plan.run(&[
            kind,
            "attest",
            id,
            "--kind",
            "plan-review",
            "--by",
            "reviewer",
            "--bar",
            "stable-bar",
            "--note",
            "Compatible record",
            "--exclude",
            "workflow.counter",
            "--json",
        ]));
        let checked = success(&plan.run(&[
            kind,
            "attestation",
            "check",
            id,
            "--kind",
            "plan-review",
            "--bar",
            "stable-bar",
            "--json",
        ]));
        assert_eq!(checked["record"], recorded["record"]);
        originals.push((kind, id, recorded["record"].clone()));
    }
    let (project, document, _) = plan.copy();
    for (kind, source, original) in originals {
        let destination = format!(
            "board:{}",
            landed(
                if kind == "document" {
                    &document
                } else {
                    &project
                },
                source
            )
        );
        let checked = success(&plan.run(&[
            kind,
            "attestation",
            "check",
            &destination,
            "--kind",
            "plan-review",
            "--bar",
            "stable-bar",
            "--json",
        ]));
        assert_eq!(checked["state"], "valid", "{checked}");
        let mut record = checked["record"].clone();
        record["content_digest"] = original["content_digest"].clone();
        record["digest_version"] = original["digest_version"].clone();
        assert_eq!(record, original);
        assert_eq!(checked["record"]["digest_version"], 4, "{checked}");
        if kind == "task" {
            // `task digest` answers the version-1 digest it always has, of the copy as of its
            // source: the record is a version-4 digest, and the two are not the same key.
            let digest = |id: &str| {
                success(&plan.run(&[
                    "task",
                    "digest",
                    id,
                    "--exclude",
                    "workflow.counter",
                    "--json",
                ]))["content_digest"]
                    .clone()
            };
            assert_eq!(digest(&destination), digest(source));
            assert_ne!(digest(&destination), checked["record"]["content_digest"]);
        }
        let changed_bar = plan.run(&[
            kind,
            "attestation",
            "check",
            &destination,
            "--kind",
            "plan-review",
            "--bar",
            "different-bar",
            "--json",
        ]);
        assert_eq!(changed_bar.status.code(), Some(3));
        let checked: Value = serde_json::from_slice(&changed_bar.stdout).expect("check");
        assert_eq!(checked["state"], "void");
    }
}

#[test]
fn a_legacy_record_is_checkable_before_and_after_github_copy() {
    let plan = Plan::new(0, Vec::new());
    // Fixed record under the original canonical JSON contract, independent of `attest`.
    let record = serde_json::json!({"kind":"plan-review","by":"legacy-reviewer","at":"2026-11-01T00:00:00.123Z","bar":"legacy-bar","content_digest":"sha256:c6ab516c0071d07b3804eac9daf044d2643802ff32d83c7c2a2a612b6f1c9789","excludes":["workflow.counter"]});
    let path = plan.root.join("tasks/legacy.md");
    std::fs::write(&path, format!("---\ntitle: Legacy\nstatus: todo\nmetadata:\n  onetaskgraph.attestations: {{\"plan-review\":{record}}}\n---\nLegacy review.\n\n")).expect("legacy task");
    let checked = success(&plan.run(&[
        "task",
        "attestation",
        "check",
        "notes:legacy",
        "--kind",
        "plan-review",
        "--bar",
        "legacy-bar",
        "--json",
    ]));
    assert_eq!(checked["state"], "valid");
    assert_eq!(checked["record"], record);
    let report = success(&plan.run(&["task", "copy", "notes:legacy", "--to", "board", "--json"]));
    let destination = report["items"][0]["destination"]
        .as_str()
        .expect("destination");
    let checked = success(&plan.run(&[
        "task",
        "attestation",
        "check",
        destination,
        "--kind",
        "plan-review",
        "--bar",
        "legacy-bar",
        "--json",
    ]));
    assert_eq!(checked["state"], "valid");
    // Valid where it was written, the record lands re-keyed under the canonical digest of what
    // the board holds, every other member as it was.
    let mut landed = checked["record"].clone();
    assert_eq!(landed["digest_version"], 4, "{landed}");
    assert_ne!(landed["content_digest"], record["content_digest"]);
    let landed = landed.as_object_mut().expect("a record");
    landed.remove("digest_version");
    landed.insert("content_digest".into(), record["content_digest"].clone());
    assert_eq!(Value::Object(landed.clone()), record);
}

#[test]
fn reviews_of_tasks_linking_each_others_headings_read_valid_on_the_board() {
    // Each body links a heading of the other, so whichever the board takes first is sent with a
    // link it cannot yet address and has it finished by a later write of the same copy: each
    // review is settled over the body as finished, not as first sent.
    let copied = |reviewed: bool| {
        let plan = Plan::new(0, Vec::new());
        plan.write_task(
            1,
            "## Scope\n\nThe first task.\n\nIt follows [the second's scope](./T-2.md#scope).\n",
            true,
        );
        plan.write_task(
            2,
            "## Scope\n\nThe second task.\n\nIt follows [the first's scope](./T-1.md#scope).\n",
            true,
        );
        for id in ["notes:T-1", "notes:T-2"] {
            if reviewed {
                attest(&plan, "task", id, "plan-review", "reviewer", "bar");
            }
        }
        let (project, _, calls) = plan.copy();
        for id in ["notes:T-1", "notes:T-2"] {
            let copy = format!("board:{}", landed(&project, id));
            let checked = check(&plan, "task", &copy, "plan-review", "bar");
            if reviewed {
                assert_eq!(checked["state"], "valid", "{id} at {copy}: {checked}");
                assert_eq!(checked["record"]["digest_version"], 4, "{checked}");
            } else {
                assert_eq!(checked["state"], "absent");
            }
            let shown: Value =
                serde_json::from_slice(&plan.run(&["task", "show", &copy, "--json"]).stdout)
                    .unwrap();
            assert!(
                shown["items"][0]["item"]["content"]
                    .as_str()
                    .is_some_and(|content| content.contains("#user-content-scope")),
                "{id}'s link to the other's heading is finished on the board: {shown:#}"
            );
        }
        tally(&calls)
    };
    assert_eq!(
        copied(true),
        copied(false),
        "graph rebinding shares the writes already finishing body references"
    );
}

#[test]
fn a_review_binds_its_document_s_image_bytes_at_the_source_and_on_every_copy() {
    let plan = Plan::new(0, Vec::new());
    attest(
        &plan,
        "document",
        "notes:D",
        "plan-review",
        "reviewer",
        "bar",
    );
    let source = check(&plan, "document", "notes:D", "plan-review", "bar");
    assert_eq!(source["state"], "valid", "{source}");
    assert_eq!(source["record"]["digest_version"], 4, "{source}");

    // The unchanged document: the board serves its image at a URL of its own, and the review
    // lands bound to the uploaded bytes, valid over the body that names that URL.
    let (_, document, _) = plan.copy();
    let native = landed(&document, "notes:D");
    let design = format!("board:{native}");
    let body = plan.github.body(&native);
    let body = body.as_str().expect("the issue's body");
    assert!(
        body.contains("/user-attachments/assets/") && !body.contains("](./diagram.png)"),
        "the copy references the uploaded image: {body}"
    );
    let landed_review = check(&plan, "document", &design, "plan-review", "bar");
    assert_eq!(landed_review["state"], "valid", "{landed_review}");
    assert_eq!(
        landed_review["record"]["digest_version"], 4,
        "{landed_review}"
    );
    assert_eq!(landed_review["record"]["by"], "reviewer", "{landed_review}");

    // Other pixels under the same name: the body reads as it did, and the review of the image
    // it approved no longer holds — at the source, and on the copy made afterwards.
    std::fs::write(
        plan.root.join("documents/D.assets/diagram.png"),
        images::png(7, 60_000),
    )
    .unwrap();
    let moved = check(&plan, "document", "notes:D", "plan-review", "bar");
    assert_eq!(
        (&moved["state"], &moved["reason"]),
        (&Value::from("void"), &Value::from("content-moved")),
        "{moved}"
    );
    let (_, document, _) = plan.copy();
    assert_eq!(landed(&document, "notes:D"), native, "{document:#}");
    let after = check(&plan, "document", &design, "plan-review", "bar");
    assert_ne!(after["state"], "valid", "{after}");
}
