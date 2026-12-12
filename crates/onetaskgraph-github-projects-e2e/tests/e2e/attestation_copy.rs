use super::plan_copy::{Plan, landed, success};
use serde_json::Value;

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
        assert_eq!(record, original);
        assert_eq!(checked["record"]["digest_version"], 2, "{checked}");
        if kind == "task" {
            // `task digest` answers the version-1 digest it always has, of the copy as of its
            // source: the record is a version-2 digest, and the two are not the same key.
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
    assert_eq!(landed["digest_version"], 2, "{landed}");
    assert_ne!(landed["content_digest"], record["content_digest"]);
    let landed = landed.as_object_mut().expect("a record");
    landed.remove("digest_version");
    landed.insert("content_digest".into(), record["content_digest"].clone());
    assert_eq!(Value::Object(landed.clone()), record);
}
