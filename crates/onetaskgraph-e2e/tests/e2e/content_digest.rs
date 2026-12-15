//! `task digest`, driven through the binary over a folder of Markdown: the digest of a task's
//! authored content with caller-named metadata keys left out, preserving the released raw
//! digest independently of the current attestation algorithm.

use serde_json::Value;

use crate::attestations::Plan;
use crate::common::stderr;

/// A task holding the caller keys `myapp.owner` and `myapp.size`, under one project.
fn seed(plan: &Plan) -> String {
    plan.exits(
        &[
            "project", "create", "notes", "--id", "plan-1", "--title", "The plan",
        ],
        0,
    );
    let created = plan.exits(
        &[
            "task",
            "create",
            "notes",
            "--project",
            "plan-1",
            "--title",
            "Build",
            "--metadata",
            "myapp.owner=\"ops\"",
            "--metadata",
            "myapp.size=1",
        ],
        0,
    );
    String::from_utf8(created.stdout)
        .expect("UTF-8")
        .trim()
        .to_owned()
}

fn digest(plan: &Plan, id: &str, excludes: &[&str]) -> Value {
    let mut arguments = vec!["task", "digest", id];
    for key in excludes {
        arguments.extend(["--exclude", key]);
    }
    let answered = plan.json(&arguments);
    assert_eq!(answered["id"], id, "{answered}");
    answered
}

#[test]
fn the_raw_digest_stays_stable_independently_of_current_attestations() {
    let plan = Plan::new(false);
    let id = seed(&plan);
    // `Plan::attest` leaves `myapp.owner` out of a task's digest.
    let record = plan.attest("task", &id);
    let excluded = digest(&plan, &id, &["myapp.owner"]);
    assert_ne!(excluded["content_digest"], record["content_digest"]);
    assert_eq!(plan.check("task", &id, None)["state"], "valid");
    assert_eq!(excluded["excludes"], serde_json::json!(["myapp.owner"]));
    // A repeated key is the same exclusion, and the digest is stable across reads; the
    // exclusions come back sorted and once each, whatever order and repeats they were given in.
    let repeated = digest(&plan, &id, &["myapp.size", "myapp.owner", "myapp.size"]);
    assert_eq!(
        repeated["excludes"],
        serde_json::json!(["myapp.owner", "myapp.size"])
    );
    assert_eq!(
        digest(&plan, &id, &["myapp.owner", "myapp.owner"])["content_digest"],
        excluded["content_digest"]
    );
    // The human rendering is one line naming the task and the same digest.
    let human = plan.exits(&["task", "digest", &id, "--exclude", "myapp.owner"], 0);
    assert_eq!(
        String::from_utf8(human.stdout).expect("UTF-8"),
        format!(
            "{id}: {}\n",
            excluded["content_digest"].as_str().expect("a digest")
        )
    );
    // Without the exclusion the key is part of the content, so the digest differs.
    let whole = digest(&plan, &id, &[]);
    assert_ne!(whole["content_digest"], excluded["content_digest"]);
    // An excluded key moving leaves it; the content moving moves it.
    plan.exits(
        &["task", "metadata", "set", &id, "myapp.owner", "\"dev\""],
        0,
    );
    assert_eq!(
        digest(&plan, &id, &["myapp.owner"])["content_digest"],
        excluded["content_digest"]
    );
    plan.exits(&["task", "update", &id, "--title", "Build it"], 0);
    assert_ne!(
        digest(&plan, &id, &["myapp.owner"])["content_digest"],
        excluded["content_digest"]
    );
}

#[test]
fn an_unknown_task_and_a_reserved_key_are_refused() {
    let plan = Plan::new(false);
    let id = seed(&plan);
    let missing = plan.run(&["task", "digest", "notes:no-such-task"]);
    assert_ne!(missing.status.code(), Some(0), "{}", stderr(&missing));
    let reserved = plan.run(&["task", "digest", &id, "--exclude", "onetaskgraph.origin"]);
    assert_ne!(reserved.status.code(), Some(0), "{}", stderr(&reserved));
    assert!(
        stderr(&reserved).contains("--exclude"),
        "{}",
        stderr(&reserved)
    );
}
