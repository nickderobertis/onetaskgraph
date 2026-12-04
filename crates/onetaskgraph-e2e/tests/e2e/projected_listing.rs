//! A listing narrowed by a projected field, through the binary on a folder of Markdown — a
//! source projecting no metadata onto any field, whose stored metadata is therefore what a
//! `--projected` match is held to, exactly as `--metadata` holds it.
//!
//! `task list --projected` keeps the tasks whose metadata holds the value at the location and
//! drops one holding another value and one holding none, each kept task carrying the `projected`
//! member — empty, since the folder projects nothing — that a listing asked for no projected
//! field leaves out. `task comments --since --projected` answers the comments on those tasks
//! alone, and each commented task once under `tasks`, as the listing read it. A match naming a
//! location whose stored value is an array or an object is refused by both, naming it.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::document;

const NARROWING: &str = "orchestrator.follow-up/host=lima-hp";

fn run(sandbox: &Sandbox, arguments: &[&str]) -> Value {
    let mut full = vec!["--json"];
    full.extend(arguments);
    let output = sandbox.command().args(&full).assert().get_output().clone();
    assert_eq!(
        output.status.code(),
        Some(0),
        "`onetaskgraph {}`\nstdout:\n{}\nstderr:\n{}",
        full.join(" "),
        stdout(&output),
        stderr(&output)
    );
    serde_json::from_str(&stdout(&output)).expect("the run answers JSON")
}

/// A folder of Markdown holding four tasks: `A` and `D` recording this host, `B` another host,
/// and `C` no follow-up metadata at all.
fn folder(sandbox: &Sandbox) -> PathBuf {
    let root = sandbox.subdirectory("folder");
    std::fs::create_dir_all(root.join("tasks")).expect("the task folder");
    for (id, metadata) in [
        (
            "A",
            "metadata:\n  orchestrator.follow-up:\n    host: lima-hp\n",
        ),
        (
            "B",
            "metadata:\n  orchestrator.follow-up:\n    host: shulgin\n",
        ),
        ("C", ""),
        (
            "D",
            "metadata:\n  orchestrator.follow-up:\n    host: lima-hp\n",
        ),
    ] {
        std::fs::write(
            root.join("tasks").join(format!("{id}.md")),
            format!("---\ntitle: Task {id}\nstatus: todo\n{metadata}---\nBody.\n"),
        )
        .expect("a task");
    }
    root
}

fn sandbox() -> Sandbox {
    let sandbox = Sandbox::new();
    let root = folder(&sandbox);
    sandbox.project_document(&document(&json!({
        "folder": {"plugin": "local-md", "config": {"root": root}},
    })));
    sandbox
}

fn comment(sandbox: &Sandbox, task: &str, text: &str) {
    let path = sandbox
        .project()
        .join(format!("{}.md", task.replace(':', "-")));
    std::fs::write(&path, text).expect("a body");
    run(
        sandbox,
        &[
            "task",
            "comment",
            "add",
            task,
            "--body-file",
            path.to_str().expect("a path"),
        ],
    );
}

/// The ids an answer's entries name under `at`, in order.
fn ids(entries: &Value, at: &str) -> Vec<String> {
    entries
        .as_array()
        .expect("a list")
        .iter()
        .map(|entry| entry[at].as_str().expect("an id").to_owned())
        .collect()
}

#[test]
fn a_task_list_narrowed_by_a_projected_location_keeps_the_tasks_whose_metadata_holds_it() {
    let sandbox = sandbox();
    let listed = run(
        &sandbox,
        &[
            "task",
            "list",
            "--source",
            "folder",
            "--projected",
            NARROWING,
        ],
    );
    let mut kept = ids(&listed["items"], "id");
    kept.sort();
    assert_eq!(kept, ["folder:A", "folder:D"], "{listed:#}");
    for item in listed["items"].as_array().expect("items") {
        assert_eq!(item["projected"], json!([]), "{item:#}");
    }
    // The folder projects nothing, so the engine holds the match to stored metadata itself.
    assert_eq!(
        listed["plan"]["per_source"][0]["applied_locally"],
        json!(["projected"]),
        "{listed:#}"
    );

    // A listing that named no projected field answers as it did before projections.
    let whole = run(&sandbox, &["task", "list", "--source", "folder"]);
    assert_eq!(whole["items"].as_array().expect("items").len(), 4);
    for item in whole["items"].as_array().expect("items") {
        assert!(item.get("projected").is_none(), "{item:#}");
    }
}

#[test]
fn comments_since_narrowed_by_a_projected_location_answers_each_commented_task_once() {
    let sandbox = sandbox();
    let since = "2000-01-01T00:00:00Z";
    comment(&sandbox, "folder:A", "A first question.\n");
    comment(&sandbox, "folder:B", "A question for the other host.\n");
    comment(&sandbox, "folder:C", "A question on an unrecorded task.\n");
    comment(&sandbox, "folder:A", "A second question.\n");

    let answer = run(
        &sandbox,
        &[
            "task",
            "comments",
            "folder",
            "--since",
            since,
            "--projected",
            NARROWING,
        ],
    );
    assert_eq!(answer["schema_version"], 2, "{answer:#}");
    assert_eq!(
        ids(&answer["comments"], "item"),
        ["folder:A", "folder:A"],
        "{answer:#}"
    );
    // `A` once, though two of its comments are answered; `D`, never commented on, not at all.
    let tasks = answer["tasks"].as_array().expect("tasks");
    assert_eq!(ids(&answer["tasks"], "item"), ["folder:A"], "{answer:#}");
    assert_eq!(tasks[0]["task"]["id"], "A", "{answer:#}");
    assert_eq!(
        tasks[0]["task"]["metadata"]["orchestrator.follow-up"]["host"],
        "lima-hp"
    );
    assert_eq!(tasks[0]["projected"], json!([]), "{answer:#}");

    // Unnarrowed, every commented task is answered once, in first-comment order.
    let every = run(&sandbox, &["task", "comments", "folder", "--since", since]);
    assert_eq!(
        ids(&every["tasks"], "item"),
        ["folder:A", "folder:B", "folder:C"],
        "{every:#}"
    );
}

/// A folder of Markdown whose task `E` stores an array at `orchestrator.follow-up/hosts` and an
/// object at `orchestrator.follow-up/owner`, beside `F` storing single strings at both; and a
/// second folder, `plain`, whose one task `G` stores single strings there alone.
fn several_values() -> Sandbox {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("folder");
    std::fs::create_dir_all(root.join("tasks")).expect("the task folder");
    for (id, metadata) in [
        (
            "E",
            "metadata:\n  orchestrator.follow-up:\n    hosts: [lima-hp, shulgin]\n    \
             owner:\n      host: lima-hp\n",
        ),
        (
            "F",
            "metadata:\n  orchestrator.follow-up:\n    hosts: lima-hp\n    owner: lima-hp\n",
        ),
    ] {
        std::fs::write(
            root.join("tasks").join(format!("{id}.md")),
            format!("---\ntitle: Task {id}\nstatus: todo\n{metadata}---\nBody.\n"),
        )
        .expect("a task");
    }
    let plain = sandbox.subdirectory("plain");
    std::fs::create_dir_all(plain.join("tasks")).expect("the task folder");
    std::fs::write(
        plain.join("tasks").join("G.md"),
        "---\ntitle: Task G\nstatus: todo\nmetadata:\n  orchestrator.follow-up:\n    \
         hosts: lima-hp\n---\nBody.\n",
    )
    .expect("a task");
    sandbox.project_document(&document(&json!({
        "folder": {"plugin": "local-md", "config": {"root": root}},
        "plain": {"plugin": "local-md", "config": {"root": plain}},
    })));
    sandbox
}

#[test]
fn a_projected_refusal_refuses_the_whole_listing_even_with_partial_answers_allowed() {
    let sandbox = several_values();
    // `plain` alone answers the match; `folder` holds an array there. Accepting a partial answer
    // does not turn the refusal into one, so `plain`'s task is not printed either.
    let output = sandbox
        .command()
        .args([
            "--json",
            "task",
            "list",
            "--projected",
            "orchestrator.follow-up/hosts=lima-hp",
            "--allow-partial",
        ])
        .assert()
        .get_output()
        .clone();
    let said = stderr(&output);
    assert_ne!(output.status.code(), Some(0), "{}", stdout(&output));
    assert!(
        said.contains("orchestrator.follow-up/hosts") && said.contains("an array"),
        "{said}"
    );
    assert!(
        !stdout(&output).contains("\"items\""),
        "{}",
        stdout(&output)
    );
    assert!(!stdout(&output).contains("Task G"), "{}", stdout(&output));
}

#[test]
fn a_projected_match_on_an_array_or_an_object_is_refused_naming_its_location() {
    let sandbox = several_values();
    // Both comments in one process: the order between them is nothing this journey reads.
    let added = sandbox
        .command()
        .args([
            "--json", "task", "comment", "add-many", "folder", "--input", "-",
        ])
        .write_stdin(
            json!({"schema_version": 1, "comments": [
                {"item": "folder:E", "body": "A question.\n"},
                {"item": "folder:F", "body": "Another question.\n"},
            ]})
            .to_string(),
        )
        .assert()
        .get_output()
        .clone();
    assert_eq!(added.status.code(), Some(0), "{}", stderr(&added));
    for (location, several) in [
        ("orchestrator.follow-up/hosts", "an array"),
        ("orchestrator.follow-up/owner", "an object"),
    ] {
        let narrowing = format!("{location}=lima-hp");
        for verb in [
            vec!["task", "list", "--source", "folder"],
            vec![
                "task",
                "comments",
                "folder",
                "--since",
                "2000-01-01T00:00:00Z",
            ],
        ] {
            let mut arguments = vec!["--json"];
            arguments.extend(&verb);
            arguments.extend(["--projected", narrowing.as_str()]);
            let output = sandbox
                .command()
                .args(&arguments)
                .assert()
                .get_output()
                .clone();
            let said = stderr(&output);
            assert_ne!(
                output.status.code(),
                Some(0),
                "`onetaskgraph {}` answered:\n{}",
                arguments.join(" "),
                stdout(&output)
            );
            assert!(
                said.contains(location) && said.contains(several),
                "`onetaskgraph {}` must name {location} as {several}:\n{said}",
                arguments.join(" ")
            );
            assert!(
                !stdout(&output).contains("\"items\"") && !stdout(&output).contains("\"tasks\""),
                "`onetaskgraph {}` printed a listing:\n{}",
                arguments.join(" "),
                stdout(&output)
            );
        }
    }
}

#[test]
fn a_projected_listing_walks_its_pages_and_its_token_names_the_match_it_was_given() {
    let sandbox = sandbox();
    let narrowed = [
        "task",
        "list",
        "--source",
        "folder",
        "--projected",
        NARROWING,
    ];
    let first = run(&sandbox, &[&narrowed[..], &["--limit", "1"]].concat());
    let token = first["next"].as_str().expect("a second page").to_owned();
    let second = run(
        &sandbox,
        &[&narrowed[..], &["--limit", "1", "--page", &token]].concat(),
    );
    let mut walked = ids(&first["items"], "id");
    walked.extend(ids(&second["items"], "id"));
    walked.sort();
    assert_eq!(walked, ["folder:A", "folder:D"], "{first:#}\n{second:#}");
    assert!(second["next"].is_null(), "{second:#}");

    // The token belongs to the match it was issued under: another value refuses it.
    let output = sandbox
        .command()
        .args([
            "--json",
            "task",
            "list",
            "--source",
            "folder",
            "--projected",
            "orchestrator.follow-up/host=shulgin",
            "--limit",
            "1",
            "--page",
            &token,
        ])
        .assert()
        .get_output()
        .clone();
    assert_ne!(output.status.code(), Some(0), "{}", stdout(&output));
    assert!(stderr(&output).contains("token"), "{}", stderr(&output));
}

#[test]
fn a_source_hosted_over_the_stdio_protocol_is_narrowed_by_its_stored_metadata() {
    // The same folder, read through a plugin a process away: it declares no projection, so the
    // engine holds the match to each task's stored metadata, as it does in process.
    let sandbox = Sandbox::new();
    let root = folder(&sandbox);
    sandbox.project_document(&document(&json!({
        "hosted": {
            "plugin": "subprocess",
            "config": {
                "command": onetaskgraph_e2e_support::source_binary(),
                "settings": {"kind": "local-md", "config": {"root": root}},
            },
        },
    })));
    let listed = run(
        &sandbox,
        &[
            "task",
            "list",
            "--source",
            "hosted",
            "--projected",
            NARROWING,
        ],
    );
    let mut kept = ids(&listed["items"], "id");
    kept.sort();
    assert_eq!(kept, ["hosted:A", "hosted:D"], "{listed:#}");
    for item in listed["items"].as_array().expect("items") {
        assert_eq!(item["projected"], json!([]), "{item:#}");
    }
    assert_eq!(
        listed["plan"]["per_source"][0]["applied_locally"],
        json!(["projected"]),
        "{listed:#}"
    );
}
