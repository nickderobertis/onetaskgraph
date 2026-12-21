//! A plan held as a Linear issue — `plans: issue` — driven through the binary against the
//! loopback Linear.
//!
//! A plan of a folder of Markdown — a project, two tasks one depending on the other, and a
//! design document linking an HTML report it carries as a file asset — is copied in with
//! `project copy --documents`: the project lands as one issue, each task as a sub-issue of it,
//! and the document as a sub-issue titled `DESIGN: <title>`. Every later command is a fresh
//! process, which reads the plan back through the binary as a project, its tasks and its
//! document. A second copy after one task changed writes that task alone, a status set moves the
//! task's workflow state, and a copy of the unchanged plan writes nothing.

use std::path::PathBuf;
use std::process::Output;

use onetaskgraph_plugin_api::Document;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{LinearMarkdown, LinearWorkspace, document, linear_workspace_with};
use crate::linear_vocabulary::{PROJECT_STATUSES, TEAM_STATES};

/// The evidence the design document carries: an HTML page, not an image.
pub(crate) const REPORT: &str =
    "<!doctype html>\n<html><body><h1>Benchmark</h1><p>Every figure.</p></body></html>\n";

pub(crate) fn run(sandbox: &Sandbox, arguments: &[&str]) -> Output {
    sandbox
        .command()
        .args(arguments)
        .assert()
        .get_output()
        .clone()
}

pub(crate) fn succeeded(sandbox: &Sandbox, arguments: &[&str]) -> String {
    let output = run(sandbox, arguments);
    assert!(
        output.status.success(),
        "`onetaskgraph {}` failed\nstdout:\n{}\nstderr:\n{}",
        arguments.join(" "),
        stdout(&output),
        stderr(&output)
    );
    stdout(&output)
}

pub(crate) fn answered(sandbox: &Sandbox, arguments: &[&str]) -> Value {
    let mut all = vec!["--json"];
    all.extend_from_slice(arguments);
    serde_json::from_str(&succeeded(sandbox, &all)).expect("one JSON document")
}

/// The mutations the loopback answered from request `from` on.
pub(crate) fn mutations_since(workspace: &LinearWorkspace, from: usize) -> Vec<String> {
    workspace
        .served()
        .into_iter()
        .skip(from)
        .filter(|(query, _)| query.trim_start().starts_with("mutation"))
        .map(|(query, _)| query)
        .collect()
}

/// The names `status_mapping` gives a task, which a plan's status is written as too.
pub(crate) fn mapping() -> Value {
    json!({
        "todo": {"task": "Todo", "project": "Planned"},
        "in-progress": {"task": "In Progress", "project": "In Progress"},
        "done": {"task": "Done", "project": "Completed"},
    })
}

/// A folder of Markdown holding a plan, a loopback Linear, and the sources over both.
pub(crate) struct Plan {
    pub(crate) sandbox: Sandbox,
    pub(crate) workspace: LinearWorkspace,
    pub(crate) notes: PathBuf,
    pub(crate) inputs: PathBuf,
    /// The `linear` source's configuration, before the journey's own settings.
    pub(crate) config: Value,
}

impl Plan {
    /// The plan `launch`, with nothing in it yet, and a Linear workspace holding `held`.
    pub(crate) fn new(held: Value) -> Self {
        let sandbox = Sandbox::new();
        let notes = sandbox.subdirectory("notes");
        let inputs = sandbox.subdirectory("inputs");
        std::fs::create_dir_all(notes.join("projects")).expect("a projects folder");
        std::fs::write(
            notes.join("projects/launch.md"),
            "---\ntitle: Launch\nstatus: todo\n---\nShip the launch.\n",
        )
        .expect("a project");
        let (config, workspace) =
            linear_workspace_with(&sandbox, held, TEAM_STATES, PROJECT_STATUSES);
        let plan = Self {
            sandbox,
            workspace,
            notes,
            inputs,
            config,
        };
        plan.configure(json!({}));
        plan
    }

    /// The sources: `notes`, and `linear` holding plans as issues with `extra` set beside.
    pub(crate) fn configure(&self, extra: Value) {
        let mut config = self.config.clone();
        config["plans"] = json!("issue");
        config["status_mapping"] = mapping();
        for (key, value) in extra.as_object().expect("an object") {
            config[key] = value.clone();
        }
        self.sandbox.project_document(&document(&json!({
            "notes": {"plugin": "local-md", "config": {"root": self.notes}},
            "linear": {"plugin": "linear", "config": config},
        })));
    }

    pub(crate) fn input(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.inputs.join(name);
        std::fs::write(&path, bytes).expect("an input");
        path.to_str().expect("a UTF-8 path").to_owned()
    }

    /// A task of the plan, titled `title`, from `body`; its qualified id.
    pub(crate) fn task(&self, title: &str, body: &str, extra: &[&str]) -> String {
        let body = self.input(&format!("{title}.md"), body.as_bytes());
        let mut arguments = vec![
            "task",
            "create",
            "notes",
            "--project",
            "launch",
            "--title",
            title,
            "--body-file",
            &body,
        ];
        arguments.extend_from_slice(extra);
        succeeded(&self.sandbox, &arguments).trim().to_owned()
    }

    /// The plan's design document, linking `report.html`, which it carries.
    pub(crate) fn design(&self) -> String {
        let report = self.input("report.html", REPORT.as_bytes());
        let body = self.input(
            "design.md",
            b"The design, with [the benchmark](./report.html).\n",
        );
        succeeded(
            &self.sandbox,
            &[
                "document",
                "create",
                "notes",
                "--project",
                "launch",
                "--title",
                "Design",
                "--body-file",
                &body,
                "--asset",
                &report,
            ],
        )
        .trim()
        .to_owned()
    }

    /// The whole plan copied to `linear`, documents and all; the report.
    pub(crate) fn copy(&self, extra: &[&str]) -> Value {
        let mut arguments = vec![
            "project",
            "copy",
            "notes:launch",
            "--to",
            "linear",
            "--documents",
        ];
        arguments.extend_from_slice(extra);
        answered(&self.sandbox, &arguments)
    }

    /// The one record file of the folder holding `text`, and what it holds.
    pub(crate) fn file_holding(&self, text: &str) -> (PathBuf, String) {
        let mut pending = vec![self.notes.clone()];
        let mut found = Vec::new();
        while let Some(directory) = pending.pop() {
            for entry in std::fs::read_dir(&directory).expect("a folder") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    pending.push(path);
                } else if path.extension().is_some_and(|extension| extension == "md")
                    && let Ok(held) = std::fs::read_to_string(&path)
                    && held.contains(text)
                {
                    found.push((path, held));
                }
            }
        }
        assert_eq!(found.len(), 1, "one record holds {text:?}");
        found.pop().expect("one")
    }

    /// The Linear issue row the loopback holds under `id`.
    pub(crate) fn row(&self, id: &str) -> Value {
        self.workspace
            .issue_row(id)
            .unwrap_or_else(|| panic!("no issue {id}"))
    }
}

/// The empty workspace a plan is copied into.
pub(crate) fn empty() -> Value {
    json!({
        "tasks": [], "projects": [], "documents": [], "labels": [],
        "task_dependencies": [], "project_dependencies": [],
    })
}

/// The destination id each copied item landed at, by its source id.
pub(crate) fn landed(report: &Value) -> std::collections::BTreeMap<String, String> {
    let mut landed = std::collections::BTreeMap::new();
    let mut walk = vec![report];
    while let Some(value) = walk.pop() {
        match value {
            Value::Object(fields) => {
                if let (Some(source), Some(destination)) = (
                    fields.get("source").and_then(Value::as_str),
                    fields.get("destination").and_then(Value::as_str),
                ) {
                    landed.insert(source.to_owned(), destination.to_owned());
                }
                walk.extend(fields.values());
            }
            Value::Array(items) => walk.extend(items),
            _ => {}
        }
    }
    landed
}

pub(crate) fn native(qualified: &str) -> &str {
    qualified.split_once(':').map_or(qualified, |(_, id)| id)
}

#[test]
fn a_plan_copied_in_lands_as_an_issue_with_its_tasks_and_document_as_sub_issues_and_reads_back() {
    let plan = Plan::new(empty());
    // Every link destination stored in angle brackets, as the scratch team stores the document's
    // link to its report: what Linear stored, not what was sent, is what a repeat compares with.
    plan.workspace
        .rewrite_markdown_on_write(LinearMarkdown::Angled);
    let first = plan.task("Draft the schema", "Write the schema down.\n", &[]);
    let second = plan.task(
        "Build the importer",
        "Import every row.\n",
        &["--depends-on", &first],
    );
    let design = plan.design();

    let report = plan.copy(&[]);
    let landed = landed(&report);
    let project = landed
        .get("notes:launch")
        .expect("the project landed")
        .clone();
    let first_at = landed.get(&first).expect("the first task landed").clone();
    let second_at = landed.get(&second).expect("the second task landed").clone();
    let design_at = landed.get(&design).expect("the document landed").clone();

    // As the loopback holds them: one plan issue, its tasks and its document under it.
    let plan_row = plan.row(native(&project));
    assert!(
        plan_row.get("_parent").is_none_or(Value::is_null),
        "{plan_row:#}"
    );
    assert_eq!(plan_row["title"], "Launch");
    for task in [&first_at, &second_at, &design_at] {
        assert_eq!(
            plan.row(native(task))["_parent"],
            json!(native(&project)),
            "{task}"
        );
    }
    assert_eq!(
        plan.row(native(&design_at))["title"],
        format!("{}Design", Document::DESIGN_TITLE_PREFIX)
    );

    // Read back through the binary, each command its own process.
    let shown = answered(&plan.sandbox, &["project", "show", &project]);
    assert_eq!(shown["items"][0]["item"]["title"], "Launch", "{shown:#}");
    assert_eq!(shown["items"][0]["item"]["content"], "Ship the launch.");
    let tasks = answered(
        &plan.sandbox,
        &["task", "list", "--source", "linear", "--project", &project],
    );
    let mut titles: Vec<&str> = tasks["items"]
        .as_array()
        .expect("tasks")
        .iter()
        .map(|row| row["item"]["title"].as_str().expect("a title"))
        .collect();
    titles.sort_unstable();
    assert_eq!(
        titles,
        ["Build the importer", "Draft the schema"],
        "{tasks:#}"
    );
    for row in tasks["items"].as_array().expect("tasks") {
        assert_eq!(row["item"]["project"], json!(native(&project)));
        assert!(
            row["item"]["metadata"]
                .get("onetaskgraph.item_kind")
                .is_none(),
            "the kind marker is the store's own: {row:#}"
        );
    }
    let depends = answered(&plan.sandbox, &["task", "deps", &second_at]);
    assert!(
        depends.to_string().contains(native(&first_at)),
        "the dependency reads back: {depends:#}"
    );
    let documents = answered(
        &plan.sandbox,
        &[
            "document",
            "list",
            "--source",
            "linear",
            "--project",
            &project,
        ],
    );
    let listed = documents["items"].as_array().expect("documents");
    assert_eq!(listed.len(), 1, "{documents:#}");
    assert_eq!(listed[0]["item"]["title"], "Design");
    let document = answered(&plan.sandbox, &["document", "show", &design_at]);
    // The report was uploaded as HTML, its bytes as given, and the document records it.
    let uploads = plan.workspace.uploads_named("report.html");
    assert_eq!(uploads.len(), 1, "uploaded once");
    assert_eq!(uploads[0].0, "text/html");
    assert_eq!(uploads[0].1, REPORT.as_bytes());
    let recorded = &document["items"][0]["item"]["metadata"]["onetaskgraph.assets"]["report.html"];
    assert_eq!(
        recorded["sha256"],
        format!("{:x}", Sha256::digest(REPORT.as_bytes())),
        "{document:#}"
    );
    let content = document["items"][0]["item"]["content"]
        .as_str()
        .expect("content");
    assert!(
        content.contains("[the benchmark](") && !content.contains("](./report.html)"),
        "the link names where Linear serves the file: {content}"
    );
    // The project listing answers the plan issue and nothing else.
    let projects = answered(&plan.sandbox, &["project", "list", "--source", "linear"]);
    let listed: Vec<&Value> = projects["items"]
        .as_array()
        .expect("projects")
        .iter()
        .collect();
    assert_eq!(listed.len(), 1, "{projects:#}");
    assert_eq!(listed[0]["item"]["id"], json!(native(&project)));

    // One task changed, copied again: that task is written, and nothing else is.
    let (file, held) = plan.file_holding("Write the schema down.");
    std::fs::write(
        &file,
        held.replace("Write the schema down.", "Write the schema down, twice."),
    )
    .expect("an edit");
    let from = plan.workspace.served().len();
    plan.copy(&[]);
    let written: Vec<String> = plan
        .workspace
        .served()
        .into_iter()
        .skip(from)
        .filter(|(query, _)| query.trim_start().starts_with("mutation"))
        .map(|(_, variables)| variables["id"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        written,
        [native(&first_at)],
        "only the changed task is written"
    );
    let task = answered(&plan.sandbox, &["task", "show", &first_at]);
    assert_eq!(
        task["items"][0]["item"]["content"],
        "Write the schema down, twice.\n"
    );

    // The unchanged plan copied once more writes nothing.
    let from = plan.workspace.served().len();
    plan.copy(&[]);
    assert_eq!(mutations_since(&plan.workspace, from), Vec::<String>::new());

    // Its status moved in Linear, read back by a fresh process.
    succeeded(
        &plan.sandbox,
        &["task", "status", "set", &second_at, "done"],
    );
    let task = answered(&plan.sandbox, &["task", "show", &second_at]);
    assert_eq!(
        task["items"][0]["item"]["status"]["category"], "done",
        "{task:#}"
    );
    assert_eq!(task["items"][0]["item"]["status"]["name"], "Done");
}

/// A workspace holding the Linear project `P-OTH` of the team `OTH`, beside the default team.
fn two_teams() -> Value {
    let mut held = empty();
    held["projects"] = json!([{
        "id": "P-OTH", "title": "Other work", "content": "Other work.",
        "status": {"category": "todo", "name": "Planned"}, "labels": [], "_teams": ["OTH"],
    }]);
    held
}

#[test]
fn a_sub_issue_lands_in_its_plan_issues_team_and_linear_project_whatever_the_source_names() {
    let plan = Plan::new(two_teams());
    plan.workspace.add_team("OTH", "Other", None, false);
    // The plan made in `OTH`, filed in its Linear project `P-OTH`.
    plan.configure(json!({"team": "OTH", "project": "P-OTH"}));
    let first = plan.task("Draft the schema", "Write the schema down.\n", &[]);
    let landed_first = landed(&plan.copy(&[]));
    let project = landed_first["notes:launch"].clone();
    let plan_row = plan.row(native(&project));
    assert_eq!(plan_row["team"], "OTH", "{plan_row:#}");
    assert_eq!(plan_row["project"], "P-OTH", "{plan_row:#}");

    // Read and extended by a source naming the default team, and then by one naming none.
    for (extra, title) in [
        (json!({}), "Build the importer"),
        (json!({"team": null}), "Load the rows"),
    ] {
        plan.configure(extra.clone());
        let next = plan.task(title, &format!("{title}.\n"), &["--depends-on", &first]);
        let landed = landed(&plan.copy(&[]));
        let next_at = landed.get(&next).expect("the new task landed").clone();
        let row = plan.row(native(&next_at));
        assert_eq!(row["team"], "OTH", "{extra}: {row:#}");
        assert_eq!(row["project"], "P-OTH", "{extra}: {row:#}");
        assert_eq!(row["_parent"], json!(native(&project)), "{extra}: {row:#}");

        // Its status is resolved in `OTH`, where the plan issue is.
        let from = plan.workspace.served().len();
        succeeded(&plan.sandbox, &["task", "status", "set", &next_at, "done"]);
        let asked: Vec<Value> = plan
            .workspace
            .served()
            .into_iter()
            .skip(from)
            .filter_map(|(_, variables)| variables.get("key").cloned())
            .collect();
        assert!(
            !asked.is_empty() && asked.iter().all(|team| team == "OTH"),
            "{extra}: the states asked for: {asked:?}"
        );
        let shown = answered(&plan.sandbox, &["task", "show", &next_at]);
        assert_eq!(
            shown["items"][0]["item"]["status"]["name"], "Done",
            "{extra}"
        );
        let shown = answered(&plan.sandbox, &["project", "show", &project]);
        assert_eq!(shown["items"][0]["item"]["title"], "Launch", "{extra}");
    }
}

#[test]
fn a_plans_document_is_approved_on_its_own_sub_issue_and_the_approval_undone() {
    let plan = Plan::new(empty());
    let design = plan.design();
    let design_at = landed(&plan.copy(&[]))[&design].clone();
    let body = plan.row(native(&design_at))["_linear_description"].clone();
    let approval = |verb: &str| {
        vec![
            "--json".to_owned(),
            "document".to_owned(),
            "approval".to_owned(),
            verb.to_owned(),
            "--kind".to_owned(),
            "design-approval".to_owned(),
        ]
    };
    let mut snapshot = approval("snapshot");
    snapshot.extend([design_at.clone(), "--bar".to_owned(), "bar-1".to_owned()]);
    let snapshot: Vec<&str> = snapshot.iter().map(String::as_str).collect();
    let key: Value = serde_json::from_str(&succeeded(&plan.sandbox, &snapshot)).expect("a key");
    let request = plan.input(
        "approval.json",
        json!({"board_copy": key["board_copy"], "key": key["key"], "actor": "ada"})
            .to_string()
            .as_bytes(),
    );
    let mut record = approval("record");
    record.extend([
        "--bar".to_owned(),
        "bar-1".to_owned(),
        "--input".to_owned(),
        request.clone(),
    ]);
    let record: Vec<&str> = record.iter().map(String::as_str).collect();
    let recorded: Value = serde_json::from_str(&succeeded(&plan.sandbox, &record)).expect("a key");
    assert_eq!(recorded["key"], key["key"], "{recorded:#}");

    // One comment, on the document's own sub-issue; the document is not written.
    let comments = plan.workspace.comments_on(native(&design_at));
    assert_eq!(comments.len(), 1, "{comments:#?}");
    assert_eq!(
        plan.row(native(&design_at))["_linear_description"],
        body,
        "the document's body stands"
    );
    // A check exits 0 only for a valid attestation, and prints its answer either way.
    let check = |expected: &str| {
        let output = run(
            &plan.sandbox,
            &[
                "--json",
                "document",
                "attestation",
                "check",
                &design_at,
                "--kind",
                "design-approval",
                "--bar",
                "bar-1",
            ],
        );
        assert_eq!(output.status.success(), expected == "valid", "{expected}");
        let checked: Value = serde_json::from_slice(&output.stdout).expect("an answer");
        assert_eq!(checked["state"], expected, "{checked:#}");
    };
    check("valid");
    let mut undo = approval("undo");
    undo.extend(["--input".to_owned(), request]);
    let undo: Vec<&str> = undo.iter().map(String::as_str).collect();
    succeeded(&plan.sandbox, &undo);
    assert_eq!(plan.workspace.comments_on(native(&design_at)).len(), 0);
    check("absent");
}
