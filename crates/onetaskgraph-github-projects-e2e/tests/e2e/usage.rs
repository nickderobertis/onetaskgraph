//! What a command leaves in the usage store of the machine it ran on: one record for each
//! request a GitHub board was sent, under the verb it was given, whichever side of the plugin
//! protocol the board is on — and none of the work it read.
//!
//! What each record says is the plugin's own journey (`tests/journey/usage.rs` in
//! `onetaskgraph-github-projects`). These hold what only the binary decides.

use std::path::PathBuf;

use onetaskgraph_e2e_support::common::SourceBoundary;
use onetaskgraph_e2e_support::onevcs;
use serde_json::{Value, json};

use crate::cache::tree;
use crate::common::{Sandbox, stderr};
use crate::fixtures::{GitHubBoardFields, document, github_projects_with_board};

const TOKEN_VARIABLE: &str = "GITHUB_PROJECTS_FIXTURE_TOKEN";

/// The CI job every command here runs in, as its runner names it.
const JOB: [(&str, &str); 8] = [
    ("GITHUB_ACTIONS", "true"),
    ("GITHUB_REPOSITORY", "acme/alpha"),
    ("GITHUB_WORKFLOW", "CI"),
    ("GITHUB_JOB", "build"),
    ("GITHUB_RUN_ID", "77"),
    ("GITHUB_RUN_ATTEMPT", "2"),
    ("ONEVCS_USAGE_CI_INSTANCE", "c7"),
    ("RUNNER_OS", "Linux"),
];

/// A sandbox over the loopback board, whose commands record into a store of its own.
struct Recorded {
    sandbox: Sandbox,
    board: GitHubBoardFields,
    store: PathBuf,
}

impl Recorded {
    fn new(boundary: SourceBoundary) -> Self {
        let sandbox = Sandbox::new();
        let (config, board) = github_projects_with_board(&sandbox);
        let source = boundary.source_with_secrets("github-projects", config, &[TOKEN_VARIABLE]);
        sandbox.project_document(&document(&json!({ "board": source })));
        let store = sandbox.subdirectory("usage");
        Self {
            sandbox,
            board,
            store,
        }
    }

    fn command(&self, arguments: &[&str]) -> std::process::Output {
        self.sandbox
            .command()
            .env("ONEVCS_USAGE_DISABLE", "0")
            .env("ONEVCS_USAGE_DIR", &self.store)
            .env(
                "ONEVCS_USAGE_LABELS",
                r#"{"orchestrator.node":"fixture-node"}"#,
            )
            .env("ONEVCS_USAGE_MACHINE", "fixture-machine")
            .envs(JOB)
            .args(arguments)
            .assert()
            .get_output()
            .clone()
    }

    fn records(&self) -> Vec<Value> {
        tree(&self.store)
            .into_values()
            .flat_map(|bytes| {
                String::from_utf8(bytes)
                    .expect("a text record")
                    .lines()
                    .map(|line| serde_json::from_str(line).expect("a JSON record"))
                    .collect::<Vec<Value>>()
            })
            .collect()
    }
}

#[test]
fn a_board_s_requests_are_recorded_under_the_verb_on_either_side_of_the_plugin_protocol() {
    for (boundary, verb, caller) in [
        (SourceBoundary::Direct, "task show", "onetaskgraph"),
        (
            SourceBoundary::Subprocess,
            "get_task_details",
            "onetaskgraph-source",
        ),
    ] {
        let recorded = Recorded::new(boundary);
        let output = recorded.command(&["task", "show", "board:T-1", "--json"]);
        assert!(output.status.success(), "{}", stderr(&output));
        let records = recorded.records();
        assert_eq!(
            records.len(),
            recorded.board.served().len(),
            "{boundary:?}: one record for each request the board served"
        );
        assert!(!records.is_empty(), "{boundary:?}");
        for record in &records {
            assert_eq!(
                record["labels"],
                json!({"onetaskgraph.source": "board", "onetaskgraph.verb": verb,
                       "orchestrator.node": "fixture-node"}),
                "{boundary:?}"
            );
            assert_eq!(record["machine"], "fixture-machine", "{boundary:?}");
            assert_eq!(
                record["ci"],
                json!({"repository": "acme/alpha", "workflow": "CI", "job": "build",
                       "run_id": "77", "run_attempt": "2", "instance": "c7",
                       "runner_os": "Linux"}),
                "{boundary:?}"
            );
            assert_eq!(
                record["caller"].as_str().unwrap().trim_end_matches(".exe"),
                caller,
                "{boundary:?}"
            );
        }
    }
}

#[test]
fn recording_writes_to_the_usage_store_alone_and_holds_nothing_of_the_work() {
    let recorded = Recorded::new(SourceBoundary::Direct);
    let root = recorded.sandbox.project().to_path_buf();
    let before = tree(&root);
    let output = recorded.command(&["task", "show", "board:T-1", "--json"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let shown: Value = serde_json::from_slice(&output.stdout).unwrap();
    let task = &shown["items"][0]["item"];
    let written: Vec<(PathBuf, Vec<u8>)> = tree(&root)
        .into_iter()
        .filter(|(path, bytes)| before.get(path) != Some(bytes))
        .collect();
    assert!(!written.is_empty(), "nothing was recorded");
    for (path, bytes) in written {
        assert!(
            path.starts_with(&recorded.store),
            "{} changed",
            path.display()
        );
        let text = String::from_utf8(bytes).unwrap();
        for member in ["title", "content", "url"] {
            let work = task[member].as_str().filter(|work| !work.is_empty());
            let work = work.unwrap_or_else(|| panic!("the fixture task has a {member}"));
            assert!(!text.contains(work), "a record holds the task's {member}");
        }
    }
}

/// A plugin that says what environment it was given and then ends.
const ENVIRONMENT: &str = "import json, os, sys; \
    open(sys.argv[1], 'w', encoding='utf-8').write(json.dumps(dict(os.environ)))";

/// The environment a subprocess plugin is spawned with, by a `task list` run with `machine` as
/// the engine's `ONEVCS_USAGE_MACHINE` or with none.
fn spawned_environment(
    recorded: &Recorded,
    machine: Option<&str>,
) -> std::collections::BTreeMap<String, String> {
    let seen = recorded.sandbox.project().join("environment.json");
    recorded.sandbox.project_document(&document(&json!({
        "peer": {"plugin": "subprocess", "config": {
            "command": onevcs::python(),
            "args": ["-c", ENVIRONMENT, seen.display().to_string()],
            "settings": {},
        }},
    })));
    let mut command = recorded.sandbox.command();
    match machine {
        Some(machine) => command.env("ONEVCS_USAGE_MACHINE", machine),
        None => command.env_remove("ONEVCS_USAGE_MACHINE"),
    };
    let output = command
        .env("ONEVCS_USAGE_DISABLE", "1")
        .env("ONEVCS_USAGE_DIR", &recorded.store)
        .env("ONEVCS_USAGE_MANAGER_SESSION", "fixture-session")
        .env("ONEVCS_USAGE_LABELS", r#"{"orchestrator.node":"n"}"#)
        .envs(JOB)
        .env("GH_TOKEN", "ghp_ambient-fixture")
        .env("GITHUB_TOKEN", "ghp_ambient-fixture")
        .env("HOME", recorded.sandbox.project())
        .args(["task", "list", "--source", "peer"])
        .assert()
        .get_output()
        .clone();
    assert!(!output.status.success(), "it spoke no protocol");
    serde_json::from_slice(&std::fs::read(&seen).expect("the plugin ran")).unwrap()
}

#[test]
fn a_spawned_plugin_is_given_where_to_record_and_no_credential() {
    let recorded = Recorded::new(SourceBoundary::Direct);
    let given = spawned_environment(&recorded, Some("fixture-machine"));
    let store = recorded.store.display().to_string();
    for (name, value) in [
        ("ONEVCS_USAGE_DISABLE", "1"),
        ("ONEVCS_USAGE_DIR", store.as_str()),
        ("ONEVCS_USAGE_MACHINE", "fixture-machine"),
        ("ONEVCS_USAGE_MANAGER_SESSION", "fixture-session"),
        ("ONEVCS_USAGE_LABELS", r#"{"orchestrator.node":"n"}"#),
    ]
    .into_iter()
    .chain(JOB)
    {
        assert_eq!(given.get(name).map(String::as_str), Some(value), "{name}");
    }
    // The protocol document's own list is exactly what crossed, beside what the platform and the
    // interpreter put there.
    let protocol = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/plugin-protocol.md"
    ))
    .expect("the protocol document");
    let (_, list) = protocol
        .split_once("one fixed list that says where the engine")
        .expect("the document introduces the list");
    let (list, _) = list.split_once("None").expect("the list ends");
    let of_usage = |name: &&str| {
        ["ONEVCS_", "GITHUB_", "RUNNER_"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
    };
    let documented: std::collections::BTreeSet<&str> = list.split('`').skip(1).step_by(2).collect();
    let crossed: std::collections::BTreeSet<&str> =
        given.keys().map(String::as_str).filter(of_usage).collect();
    assert_eq!(crossed, documented);
    for name in ["GH_TOKEN", "GITHUB_TOKEN", "HOME"] {
        assert!(!given.contains_key(name), "{name} crossed to the plugin");
    }
    assert!(
        !given.values().any(|value| value.contains("ghp_ambient")),
        "a credential crossed to the plugin: {given:?}"
    );
}

/// Asking the host name starts a process outside Linux, so the engine passes on only a machine it
/// was given; a plugin that records finds the same host name itself, as `onevcs-usage` does.
#[test]
fn a_spawned_plugin_is_given_no_machine_where_the_engine_was_given_none() {
    let recorded = Recorded::new(SourceBoundary::Direct);
    let given = spawned_environment(&recorded, None);
    assert_eq!(given.get("ONEVCS_USAGE_MACHINE"), None, "{given:?}");
    let store = recorded.store.display().to_string();
    assert_eq!(given.get("ONEVCS_USAGE_DIR"), Some(&store), "{given:?}");
}
