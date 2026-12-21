//! What a Linear source says about the teams its credential sees, and about the team that owns
//! its statuses, driven through the binary against the loopback Linear.
//!
//! A credential seeing one team is refused, before anything is written, a team, a Linear project
//! or an issue it cannot read — each refusal naming the setting, the value and the teams it can
//! see — and a credential Linear rejects is refused otherwise. A sub-team taking its workflow
//! states from its parent reports the parent as the team owning them, and `--apply` on it is
//! refused before any create, naming the parent.

use std::process::Output;

use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{LINEAR_REJECTED_KEY, LinearWorkspace, document, linear_workspace_with};
use crate::linear_vocabulary::{PROJECT_STATUSES, TEAM_STATES};

fn run(sandbox: &Sandbox, arguments: &[&str]) -> Output {
    sandbox
        .command()
        .args(arguments)
        .assert()
        .get_output()
        .clone()
}

fn answered(sandbox: &Sandbox, arguments: &[&str]) -> Value {
    let output = run(sandbox, arguments);
    assert!(
        output.status.success(),
        "`onetaskgraph {}` failed\nstdout:\n{}\nstderr:\n{}",
        arguments.join(" "),
        stdout(&output),
        stderr(&output)
    );
    serde_json::from_str(&stdout(&output)).expect("one JSON document")
}

fn refused(sandbox: &Sandbox, arguments: &[&str]) -> String {
    let output = run(sandbox, arguments);
    assert!(
        !output.status.success(),
        "`onetaskgraph {}` succeeded where it had to be refused\nstdout:\n{}",
        arguments.join(" "),
        stdout(&output)
    );
    stderr(&output)
}

fn mutations_since(workspace: &LinearWorkspace, from: usize) -> Vec<String> {
    workspace
        .served()
        .into_iter()
        .skip(from)
        .filter(|(query, _)| query.trim_start().starts_with("mutation"))
        .map(|(query, _)| query)
        .collect()
}

fn held(projects: Vec<Value>) -> Value {
    json!({
        "tasks": [], "projects": projects, "documents": [], "labels": [],
        "task_dependencies": [], "project_dependencies": [],
    })
}

/// A mapping naming, for a task, `Todo` (which every team holds) and `Shipped` (which none does).
fn mapping() -> Value {
    json!({"todo": {"task": "Todo", "project": "Planned"}, "done": {"task": "Shipped", "project": "Completed"}})
}

/// The sandbox's one `linear` source over `config`, with `extra` beside the fake's own keys.
fn configure(sandbox: &Sandbox, config: &Value, extra: Value) {
    let mut config = config.clone();
    for (key, value) in extra.as_object().expect("an object") {
        config[key] = value.clone();
    }
    sandbox.project_document(&document(&json!({
        "linear": {"plugin": "linear", "config": config},
    })));
}

#[test]
fn a_sub_team_inheriting_its_statuses_names_its_parent_and_apply_there_is_refused_sending_nothing()
{
    let sandbox = Sandbox::new();
    let (config, workspace) =
        linear_workspace_with(&sandbox, held(Vec::new()), TEAM_STATES, PROJECT_STATUSES);
    workspace.add_team("OPS", "Operations", None, true);
    workspace.add_team("POD", "Pod One", Some("OPS"), true);
    configure(
        &sandbox,
        &config,
        json!({"team": "POD", "status_mapping": mapping()}),
    );

    let report = answered(&sandbox, &["--json", "sources", "fields", "linear"]);
    assert_eq!(report["team"], "POD");
    assert_eq!(
        report["status_team"],
        json!({"key": "OPS", "name": "Operations"})
    );
    let missing: Vec<&Value> = report["names"]
        .as_array()
        .expect("names")
        .iter()
        .filter(|row| row["present"] == false)
        .collect();
    assert_eq!(missing.len(), 1, "{report:#}");
    assert_eq!(missing[0]["name"], "Shipped");
    let text = stdout(&run(&sandbox, &["sources", "fields", "linear"]));
    assert!(
        text.contains("team POD takes its workflow states from team OPS (Operations)"),
        "{text}"
    );

    let from = workspace.served().len();
    let said = refused(&sandbox, &["sources", "fields", "linear", "--apply"]);
    for part in ["\"Shipped\"", "team POD", "team OPS", "nothing was written"] {
        assert!(said.contains(part), "refused without {part:?}:\n{said}");
    }
    assert_eq!(mutations_since(&workspace, from), Vec::<String>::new());
    assert!(
        !workspace.states().iter().any(|(name, _)| name == "Shipped"),
        "nothing was created"
    );
}

#[test]
fn a_team_owning_its_statuses_reports_itself_and_apply_creates_what_is_missing_as_before() {
    let sandbox = Sandbox::new();
    let (config, workspace) =
        linear_workspace_with(&sandbox, held(Vec::new()), TEAM_STATES, PROJECT_STATUSES);
    // A sub-team that does not inherit owns its own, as a top-level team does.
    workspace.add_team("OPS", "Operations", None, true);
    workspace.add_team("OWN", "Own Flow", Some("OPS"), false);
    for team in ["FIX", "OWN"] {
        configure(
            &sandbox,
            &config,
            json!({"team": team, "status_mapping": mapping()}),
        );
        let report = answered(&sandbox, &["--json", "sources", "fields", "linear"]);
        assert_eq!(report["status_team"]["key"], team, "{report:#}");
    }
    let applied = answered(
        &sandbox,
        &["--json", "sources", "fields", "linear", "--apply"],
    );
    assert_eq!(
        applied["status_team"],
        json!({"key": "OWN", "name": "Own Flow"})
    );
    assert!(
        workspace
            .states()
            .iter()
            .any(|(name, kind)| name == "Shipped" && kind == "completed"),
        "{:?}",
        workspace.states()
    );
}

#[test]
fn a_team_a_project_and_an_issue_the_credential_cannot_see_are_each_refused_naming_what_it_can() {
    let sandbox = Sandbox::new();
    let (config, workspace) = linear_workspace_with(
        &sandbox,
        held(vec![json!({
            "id": "P-HIDDEN", "title": "Hidden plan", "content": "",
            "status": {"name": "Planned", "category": "todo"}, "labels": [],
            "_teams": ["SECRET"],
        })]),
        TEAM_STATES,
        PROJECT_STATUSES,
    );
    workspace.add_team("SECRET", "Secret Team", None, true);
    workspace.add_issue(json!({
        "id": "I-HIDDEN", "title": "Hidden plan issue", "content": "",
        "status": {"category": "todo", "name": "Todo"}, "labels": [], "team": "SECRET",
    }));
    workspace.hide_team("SECRET");

    // The team.
    configure(
        &sandbox,
        &config,
        json!({"team": "SECRET", "status_mapping": mapping()}),
    );
    let body = sandbox.subdirectory("bodies").join("never.md");
    std::fs::write(&body, "Never written.\n").expect("a body");
    let body = body.to_str().expect("a path").to_owned();
    let from = workspace.served().len();
    for arguments in [
        &["sources", "fields", "linear"][..],
        &[
            "task",
            "create",
            "linear",
            "--project",
            "P-HIDDEN",
            "--title",
            "Never",
            "--body-file",
            &body,
        ][..],
    ] {
        let said = refused(&sandbox, arguments);
        for part in [
            "config.team",
            "\"SECRET\"",
            "may not exist, or may not be visible to this credential",
            "FIX (Fixture)",
            "nothing was written",
        ] {
            assert!(
                said.contains(part),
                "`{}` refused without {part:?}:\n{said}",
                arguments.join(" ")
            );
        }
        assert!(!said.contains("SECRET (Secret Team)"), "{said}");
    }
    assert_eq!(mutations_since(&workspace, from), Vec::<String>::new());

    // The project, on a team the credential does see.
    configure(
        &sandbox,
        &config,
        json!({"team": "FIX", "project": "P-HIDDEN", "status_mapping": mapping()}),
    );
    let said = refused(&sandbox, &["sources", "fields", "linear"]);
    for part in [
        "config.project",
        "\"P-HIDDEN\"",
        "may not exist, or may not be visible to this credential",
        "FIX (Fixture)",
    ] {
        assert!(said.contains(part), "refused without {part:?}:\n{said}");
    }
    assert_eq!(mutations_since(&workspace, from), Vec::<String>::new());

    // An issue, read as a plan under `plans: issue`: a task written into it.
    configure(
        &sandbox,
        &config,
        json!({"team": "FIX", "plans": "issue", "status_mapping": mapping()}),
    );
    let said = refused(
        &sandbox,
        &[
            "task",
            "create",
            "linear",
            "--project",
            "I-HIDDEN",
            "--title",
            "Never",
            "--body-file",
            &body,
        ],
    );
    for part in [
        "issue \"I-HIDDEN\"",
        "may not exist, or may not be visible to this credential",
        "FIX (Fixture)",
        "nothing was written",
    ] {
        assert!(said.contains(part), "refused without {part:?}:\n{said}");
    }
    assert!(!said.contains("SECRET (Secret Team)"), "{said}");
    assert_eq!(mutations_since(&workspace, from), Vec::<String>::new());

    // A credential Linear rejects outright is a refusal of its own.
    sandbox.secrets_file(&format!("LINEAR_API_KEY={LINEAR_REJECTED_KEY}\n"));
    let said = refused(&sandbox, &["sources", "fields", "linear"]);
    assert!(
        said.contains("rejected the configured credential"),
        "{said}"
    );
    assert!(!said.contains("may not be visible"), "{said}");
}
