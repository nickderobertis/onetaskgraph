//! The copy verb, driven the way a user drives it.
//!
//! The round trip is the point of the whole verb, so it is proven rather than asserted:
//! a task is copied out of a destination into a folder of Markdown, the Markdown is
//! edited the way a person edits it, and the copy back updates the item it came from
//! instead of creating a second one — with every field the edit did not touch
//! byte-for-byte what it was.
//!
//! Every test here spawns the compiled binary as a subprocess and asserts on its exit
//! code, stdout and stderr. The same verb driven as a *library* call, which is the
//! consumer a command-line-only copy would strand, is proven in
//! `crates/onetaskgraph-core/tests/copy.rs`.

use std::process::Output;

use serde_json::{Value, json};

use crate::common::{SOURCE_BOUNDARIES, Sandbox, SourceBoundary, stderr, stdout};
use crate::fixtures::{
    LINEAR_REFUSED_WRITE, ROWS, SOURCE, document, empty_folder,
    github_projects_failing_a_field_write_and_its_cleanup,
    github_projects_failing_a_field_write_once,
    github_projects_failing_to_read_a_filing_and_its_cleanup,
    github_projects_failing_to_read_a_filing_once, github_projects_reading_one_item_behind,
    github_projects_with_board, linear_block, linear_empty_workspace,
    linear_failing_a_relation_write_once, qualified,
};

/// The folder every copy journey copies into, configured beside the source under test.
const NOTES: &str = "notes";

fn run(sandbox: &Sandbox, arguments: &[&str]) -> Output {
    sandbox
        .command()
        .args(arguments)
        .assert()
        .get_output()
        .clone()
}

/// Standard output of a run that had to succeed, quoting stderr when it did not.
fn ok(sandbox: &Sandbox, arguments: &[&str]) -> String {
    let output = run(sandbox, arguments);
    assert_eq!(
        output.status.code(),
        Some(0),
        "`onetaskgraph {}` exited {:?}\n{}",
        arguments.join(" "),
        output.status.code(),
        stderr(&output)
    );
    stdout(&output)
}

/// Standard error of a run that had to fail with `code`.
fn refused(sandbox: &Sandbox, arguments: &[&str], code: i32) -> String {
    let output = run(sandbox, arguments);
    assert_eq!(
        output.status.code(),
        Some(code),
        "`onetaskgraph {}` was expected to exit {code}\n{}{}",
        arguments.join(" "),
        stdout(&output),
        stderr(&output)
    );
    stderr(&output)
}

/// One item of a `--json` copy report, as a comparable triple.
fn reported(rendered: &str) -> Vec<(String, Value, String)> {
    let report: Value = serde_json::from_str(rendered).expect("a copy emits JSON");
    report["items"]
        .as_array()
        .expect("a copy report carries items")
        .iter()
        .map(|item| {
            (
                item["source"].as_str().expect("a source id").to_owned(),
                item["destination"].clone(),
                item["action"].as_str().expect("an action").to_owned(),
            )
        })
        .collect()
}

/// One item of a `<verb> show --json` response.
fn shown(sandbox: &Sandbox, verb: &str, id: &str) -> Value {
    let rendered = ok(sandbox, &[verb, "show", id, "--json"]);
    let response: Value = serde_json::from_str(&rendered).expect("show emits JSON");
    response["items"][0]["item"].clone()
}

/// Two Markdown folders, the first holding one task and the second empty, and the root
/// of the first.
///
/// This is the user's own flow in miniature: a folder standing in for the system their
/// team works out of, and a folder they author and edit in.
fn folders(sandbox: &Sandbox) -> std::path::PathBuf {
    let root = sandbox.subdirectory("remote");
    let tasks = root.join("tasks");
    std::fs::create_dir_all(&tasks).expect("the remote task folder");
    std::fs::write(
        tasks.join("ENG-1.md"),
        "---\ntitle: Rate-limit the sync loop\nstatus: doing\n\
         labels: [{id: L-1, name: bug}]\n\
         metadata: {caller.count: 3, caller.shape: {nested: [1, true, null]}}\n\
         repositories: [github.com/nickderobertis/onetaskgraph]\n---\nthe body\n",
    )
    .expect("the remote task");
    sandbox.project_document(&document(&json!({
        "remote": {"plugin": "local-md", "config": {
            "root": root,
            "status_mapping": {"todo": "todo", "doing": "in-progress", "shipped": "done"},
        }},
        NOTES: {"plugin": "local-md", "config": empty_folder(sandbox, NOTES)},
    })));
    root
}

#[test]
fn linear_is_a_permanent_task_destination_with_typed_metadata_and_repository_origins() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("linear-task-source");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    std::fs::write(root.join("tasks/A.md"), "---\ntitle: Authored locally\nstatus: Todo\nlabels: [{id: local-bug, name: bug}]\nmetadata: {object: {a: 1}, array: [1, true], string: text, number: 3.5, boolean: true, \"null\": null}\nrepositories: [github.com/acme/work]\n---\nvisible body\n").unwrap();
    sandbox.project_document(&document(&json!({
        "authored": {"plugin":"local-md","config":{"root":root,"status_mapping":{"Todo":"todo"}}},
        "linear": {"plugin":"linear","config":linear_block(&sandbox)},
    })));

    let first = reported(&ok(
        &sandbox,
        &["task", "copy", "authored:A", "--to", "linear", "--json"],
    ));
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].2, "created");
    let destination = first[0].1.as_str().unwrap().to_owned();
    let item = shown(&sandbox, "task", &destination);
    assert_eq!(item["title"], "Authored locally");
    assert_eq!(item["content"], "visible body");
    assert_eq!(item["status"]["name"], "Todo");
    assert_eq!(item["labels"][0]["name"], "bug");
    assert_eq!(item["repositories"], json!(["github.com/acme/work"]));
    for key in ["object", "array", "string", "number", "boolean", "null"] {
        let source = shown(&sandbox, "task", "authored:A");
        assert_eq!(
            item["metadata"][key], source["metadata"][key],
            "metadata key {key}"
        );
    }
    let second = reported(&ok(
        &sandbox,
        &["task", "copy", "authored:A", "--to", "linear", "--json"],
    ));
    assert_eq!(second[0].1, destination);
    assert!(matches!(second[0].2.as_str(), "updated" | "unchanged"));
}

#[test]
fn linear_project_and_task_copies_write_native_relations_and_record_only_cross_source_edges() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("linear-graph-source");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    std::fs::create_dir_all(root.join("projects")).unwrap();
    for (path, title, dependencies) in [
        ("tasks/FAR.md", "Far task", ""),
        (
            "tasks/NEAR.md",
            "Near task",
            "depends_on: [FAR, {id: \"elsewhere:P-9\", item: project}]\n",
        ),
        ("tasks/CHILD.md", "Project child", "project: NEAR\n"),
        ("projects/FAR.md", "Far project", ""),
        (
            "projects/NEAR.md",
            "Near project",
            "labels: [{id: local-roadmap, name: roadmap}]\nmetadata: {caller.project: {enabled: true}}\nrepositories: [github.com/acme/project]\ndepends_on: [FAR, {id: \"elsewhere:T-9\", item: task}]\n",
        ),
    ] {
        std::fs::write(
            root.join(path),
            format!("---\ntitle: {title}\nstatus: Todo\n{dependencies}---\nbody\n"),
        )
        .unwrap();
    }
    sandbox.project_document(&document(&json!({
        "authored": {"plugin":"local-md","config":{"root":root,"status_mapping":{"Todo":"todo"}}},
        "linear": {"plugin":"linear","config":linear_block(&sandbox)},
    })));
    let task_far = reported(&ok(
        &sandbox,
        &["task", "copy", "authored:FAR", "--to", "linear", "--json"],
    ))[0]
        .1
        .as_str()
        .unwrap()
        .to_owned();
    let task_near = reported(&ok(
        &sandbox,
        &["task", "copy", "authored:NEAR", "--to", "linear", "--json"],
    ))[0]
        .1
        .as_str()
        .unwrap()
        .to_owned();
    let project_far = reported(&ok(
        &sandbox,
        &[
            "project",
            "copy",
            "authored:FAR",
            "--to",
            "linear",
            "--no-tasks",
            "--json",
        ],
    ))[0]
        .1
        .as_str()
        .unwrap()
        .to_owned();
    let project_report = reported(&ok(
        &sandbox,
        &[
            "project",
            "copy",
            "authored:NEAR",
            "--to",
            "linear",
            "--json",
        ],
    ));
    assert_eq!(
        project_report.len(),
        2,
        "the project copy includes its task"
    );
    let project_near = project_report[0].1.as_str().unwrap().to_owned();
    let written_project = shown(&sandbox, "project", &project_near);
    assert_eq!(written_project["content"], "body");
    assert_eq!(written_project["status"]["name"], "Todo");
    assert_eq!(written_project["labels"][0]["name"], "roadmap");
    assert_eq!(
        written_project["metadata"]["caller.project"]["enabled"],
        true
    );
    assert_eq!(
        written_project["repositories"],
        json!(["github.com/acme/project"])
    );
    let child = shown(&sandbox, "task", project_report[1].1.as_str().unwrap());
    assert_eq!(child["project"], project_near.split_once(':').unwrap().1);
    let repeated = reported(&ok(
        &sandbox,
        &[
            "project",
            "copy",
            "authored:NEAR",
            "--to",
            "linear",
            "--json",
        ],
    ));
    assert_eq!(
        repeated.iter().map(|item| &item.1).collect::<Vec<_>>(),
        project_report
            .iter()
            .map(|item| &item.1)
            .collect::<Vec<_>>()
    );

    let edges = |verb: &str, id: &str, reverse: bool| {
        let mut args = vec![verb, "deps", id, "--json"];
        if reverse {
            args.splice(3..3, ["--direction", "depended-on-by"]);
        }
        serde_json::from_str::<Value>(&ok(&sandbox, &args)).unwrap()["items"]
            .as_array()
            .unwrap()
            .clone()
    };
    let task_forward = edges("task", &task_near, false);
    assert_eq!(
        task_forward.len(),
        2,
        "the repeated write does not duplicate relations"
    );
    assert!(
        task_forward.iter().any(|edge| edge["to"]["id"] == task_far),
        "{task_forward:#?}"
    );
    assert!(
        task_forward
            .iter()
            .any(|edge| edge["to"]["id"] == "elsewhere:P-9")
    );
    assert!(
        edges("task", &task_far, true)
            .iter()
            .any(|edge| edge["from"]["id"] == task_near)
    );
    let project_forward = edges("project", &project_near, false);
    assert_eq!(
        project_forward.len(),
        2,
        "the repeated project write replaces its relation set"
    );
    assert!(
        project_forward
            .iter()
            .any(|edge| edge["to"]["id"] == project_far)
    );
    assert!(
        project_forward
            .iter()
            .any(|edge| edge["to"]["id"] == "elsewhere:T-9")
    );
    assert!(
        edges("project", &project_far, true)
            .iter()
            .any(|edge| edge["from"]["id"] == project_near)
    );

    for (verb, id) in [("task", task_near.clone()), ("project", project_near)] {
        let item = shown(&sandbox, verb, &id);
        let recorded = item["metadata"]["onetaskgraph.depends_on"]
            .as_array()
            .unwrap();
        assert_eq!(recorded.len(), 1, "only the cross-source edge is recorded");
        assert!(
            recorded[0]["id"]
                .as_str()
                .unwrap()
                .starts_with("elsewhere:")
        );
    }
    let near_file = root.join("tasks/NEAR.md");
    let edited = std::fs::read_to_string(&near_file).unwrap().replace(
        "[FAR, {id: \"elsewhere:P-9\", item: project}]",
        &format!("[{{id: \"{project_far}\", item: project}}]"),
    );
    std::fs::write(&near_file, edited).unwrap();
    ok(
        &sandbox,
        &["task", "copy", "authored:NEAR", "--to", "linear"],
    );
    let replaced = edges("task", &task_near, false);
    assert_eq!(replaced.len(), 1);
    assert_eq!(replaced[0]["to"]["id"], project_far);
    let recorded = shown(&sandbox, "task", &task_near)["metadata"]["onetaskgraph.depends_on"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(
        recorded[0]["kind"], "project",
        "a same-source cross-kind far end uses the fallback because an issue relation cannot name a project"
    );
}

#[test]
fn a_round_trip_edit_updates_the_item_it_came_from_rather_than_duplicating_it() {
    let sandbox = Sandbox::new();
    folders(&sandbox);

    // Out of the destination and into Markdown.
    let copied = ok(&sandbox, &["task", "copy", "remote:ENG-1", "--to", NOTES]);
    let mut printed = copied.lines();
    assert_eq!(
        printed
            .next()
            .expect("a copy prints its item")
            .split_whitespace()
            .collect::<Vec<_>>(),
        ["remote:ENG-1", "notes:ENG-1", "created"]
    );
    // The one line every copy ends with. A task copy carries no document, so it recognised
    // no reference and says so with zeroes rather than by omission.
    assert_eq!(
        printed.next(),
        Some("references: 0 rewritten, 0 unresolved (0 ambiguous)")
    );
    assert_eq!(printed.next(), None);
    let before = shown(&sandbox, "task", "remote:ENG-1");

    // Edited the way a person edits it: one field, in the file.
    let file = sandbox.project().join(NOTES).join("tasks/ENG-1.md");
    let text = std::fs::read_to_string(&file).expect("the copied Markdown is there");
    assert!(
        text.contains("onetaskgraph.origin: remote:ENG-1"),
        "the copy records where it came from:\n{text}"
    );
    std::fs::write(
        &file,
        text.replace(
            "title: Rate-limit the sync loop",
            "title: Rate-limit the sync loop, carefully",
        ),
    )
    .expect("the edit lands");

    let back = ok(
        &sandbox,
        &["task", "copy", "notes:ENG-1", "--to", "remote", "--json"],
    );
    assert_eq!(
        reported(&back),
        vec![(
            "notes:ENG-1".to_owned(),
            json!("remote:ENG-1"),
            "updated".to_owned()
        )]
    );

    // Exactly one item where there was one before: the copy back updated, and the
    // folder holds no second document.
    assert_eq!(
        ok(&sandbox, &["task", "list", "--source", "remote"])
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count(),
        1
    );

    let after = shown(&sandbox, "task", "remote:ENG-1");
    assert_eq!(
        after["title"],
        json!("Rate-limit the sync loop, carefully"),
        "the edited field changed"
    );
    // And every field the edit did not touch is byte-for-byte what it was.
    for field in [
        "id",
        "content",
        "status",
        "labels",
        "project",
        "repositories",
        "url",
        "created_at",
        "updated_at",
    ] {
        assert_eq!(
            after[field], before[field],
            "{field} survived the round trip"
        );
    }
    for key in ["caller.count", "caller.shape"] {
        assert_eq!(
            after["metadata"][key], before["metadata"][key],
            "{key} survived the round trip"
        );
    }
    // Including the correspondence itself: the copy back found this item by following the
    // edited file's own origin, so it is the original and its provenance is its own. This
    // one was authored here and has none, and the copy back leaves it with none.
    assert_eq!(
        after["metadata"]["onetaskgraph.origin"],
        Value::Null,
        "a copy back does not stamp the original with the id of the copy that came from it"
    );
}

/// Three Markdown folders in the shape a settlement write-back has: the store a plan is
/// authored in, the store it is copied onto, and a run-owned scratch store the settled run
/// is projected back out of.
///
/// The middle one is the destination of both copies, and that is the whole of the
/// arrangement: a forward copy reaches it by searching, a copy-back reaches it by
/// following the scratch item's own origin, and only one of the two may write the origin.
fn authoring_board_and_scratch(sandbox: &Sandbox) -> std::path::PathBuf {
    let authoring = sandbox.subdirectory("authoring");
    let tasks = authoring.join("tasks");
    std::fs::create_dir_all(&tasks).expect("the authoring task folder");
    std::fs::write(
        tasks.join("plan-x.md"),
        "---\ntitle: Plan X\nstatus: todo\nmetadata: {caller.stage: authored}\n---\nthe plan\n",
    )
    .expect("the authored plan");
    let documents = authoring.join("documents");
    std::fs::create_dir_all(&documents).expect("the authoring document folder");
    std::fs::write(
        documents.join("brief-x.md"),
        "---\ntitle: Brief X\nmetadata: {caller.stage: authored}\n---\nthe brief\n",
    )
    .expect("the authored brief");
    sandbox.project_document(&document(&json!({
        "authoring": {"plugin": "local-md", "config": {
            "root": authoring,
            "status_mapping": {"todo": "todo", "doing": "in-progress", "shipped": "done"},
        }},
        "plans": {"plugin": "local-md", "config": empty_folder(sandbox, "plans")},
        "run": {"plugin": "local-md", "config": empty_folder(sandbox, "run")},
    })));
    authoring
}

/// The metadata one Markdown file records at a key, or `Value::Null` when it records none.
fn recorded_origin(sandbox: &Sandbox, source: &str, verb: &str, id: &str) -> Value {
    shown(sandbox, verb, &format!("{source}:{id}"))["metadata"]["onetaskgraph.origin"].clone()
}

#[test]
fn a_copy_back_leaves_the_destinations_own_origin_so_the_next_copy_still_finds_it() {
    // The defect this closes, driven end to end: a copy-back stamped the destination with
    // the id of the copy that came *out* of it, and the next ordinary copy from the store
    // the item was authored in then matched nothing and created a second item beside it.
    let sandbox = Sandbox::new();
    authoring_board_and_scratch(&sandbox);

    let forward = ok(
        &sandbox,
        &[
            "task",
            "copy",
            "authoring:plan-x",
            "--to",
            "plans",
            "--json",
        ],
    );
    assert_eq!(
        reported(&forward),
        vec![(
            "authoring:plan-x".to_owned(),
            json!("plans:plan-x"),
            "created".to_owned()
        )]
    );
    assert_eq!(
        recorded_origin(&sandbox, "plans", "task", "plan-x"),
        json!("authoring:plan-x"),
        "a forward copy records where it came from"
    );

    // A run projects the plan out to a scratch store of its own, settles it, and copies
    // the settled item back. The scratch item's origin names the board, so the copy-back
    // reaches the board item by following it.
    ok(
        &sandbox,
        &["task", "copy", "plans:plan-x", "--to", "run", "--json"],
    );
    let scratch = sandbox.project().join("run").join("tasks/plan-x.md");
    let text = std::fs::read_to_string(&scratch).expect("the scratch copy is there");
    assert!(
        text.contains("onetaskgraph.origin: plans:plan-x"),
        "the scratch copy knows which board item it came from:\n{text}"
    );
    std::fs::write(&scratch, text.replace("status: todo", "status: shipped"))
        .expect("the run settles the plan");

    let back = ok(
        &sandbox,
        &["task", "copy", "run:plan-x", "--to", "plans", "--json"],
    );
    assert_eq!(
        reported(&back),
        vec![(
            "run:plan-x".to_owned(),
            json!("plans:plan-x"),
            "updated".to_owned()
        )]
    );
    assert_eq!(
        shown(&sandbox, "task", "plans:plan-x")["status"]["category"],
        json!("done"),
        "the settled status landed"
    );
    assert_eq!(
        recorded_origin(&sandbox, "plans", "task", "plan-x"),
        json!("authoring:plan-x"),
        "and the board item still says where it itself came from"
    );

    // Projecting the same settled run again writes nothing: preserving the origin is not
    // a change, so a repeat settlement is not a write.
    let repeated = ok(
        &sandbox,
        &["task", "copy", "run:plan-x", "--to", "plans", "--json"],
    );
    assert_eq!(
        reported(&repeated),
        vec![(
            "run:plan-x".to_owned(),
            json!("plans:plan-x"),
            "unchanged".to_owned()
        )]
    );

    // And the plan is still readable back the way it was written: an ordinary copy from
    // the store it was authored in updates the one item rather than creating a second.
    let again = ok(
        &sandbox,
        &[
            "task",
            "copy",
            "authoring:plan-x",
            "--to",
            "plans",
            "--json",
        ],
    );
    assert_eq!(
        reported(&again),
        vec![(
            "authoring:plan-x".to_owned(),
            json!("plans:plan-x"),
            "updated".to_owned()
        )]
    );
    assert_eq!(
        ok(&sandbox, &["task", "list", "--source", "plans"])
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count(),
        1,
        "exactly one item where there was one before"
    );
}

#[test]
fn a_document_copy_back_leaves_the_destinations_own_origin_the_same_way() {
    // A document is not work and takes part in no graph, but it is copied by the same
    // rules and carries the same reserved key — so a settled run projecting a document
    // back must not cost that document its correspondence either.
    let sandbox = Sandbox::new();
    authoring_board_and_scratch(&sandbox);

    ok(
        &sandbox,
        &[
            "document",
            "copy",
            "authoring:brief-x",
            "--to",
            "plans",
            "--json",
        ],
    );
    assert_eq!(
        recorded_origin(&sandbox, "plans", "document", "brief-x"),
        json!("authoring:brief-x"),
        "a forward copy records where it came from"
    );

    ok(
        &sandbox,
        &["document", "copy", "plans:brief-x", "--to", "run", "--json"],
    );
    let scratch = sandbox.project().join("run").join("documents/brief-x.md");
    let text = std::fs::read_to_string(&scratch).expect("the scratch copy is there");
    assert!(
        text.contains("onetaskgraph.origin: plans:brief-x"),
        "the scratch copy knows which document it came from:\n{text}"
    );
    std::fs::write(&scratch, text.replace("the brief", "the settled brief"))
        .expect("the run settles the brief");

    let back = ok(
        &sandbox,
        &["document", "copy", "run:brief-x", "--to", "plans", "--json"],
    );
    assert_eq!(
        reported(&back),
        vec![(
            "run:brief-x".to_owned(),
            json!("plans:brief-x"),
            "updated".to_owned()
        )]
    );
    assert_eq!(
        shown(&sandbox, "document", "plans:brief-x")["content"],
        json!("the settled brief"),
        "the settled body landed"
    );
    assert_eq!(
        recorded_origin(&sandbox, "plans", "document", "brief-x"),
        json!("authoring:brief-x"),
        "and the document still says where it itself came from"
    );

    // Projecting the same settled run again is not a write.
    let repeated = ok(
        &sandbox,
        &["document", "copy", "run:brief-x", "--to", "plans", "--json"],
    );
    assert_eq!(
        reported(&repeated),
        vec![(
            "run:brief-x".to_owned(),
            json!("plans:brief-x"),
            "unchanged".to_owned()
        )]
    );

    // And the document is still readable back the way it was written.
    let again = ok(
        &sandbox,
        &[
            "document",
            "copy",
            "authoring:brief-x",
            "--to",
            "plans",
            "--json",
        ],
    );
    assert_eq!(
        reported(&again),
        vec![(
            "authoring:brief-x".to_owned(),
            json!("plans:brief-x"),
            "updated".to_owned()
        )]
    );
    assert_eq!(
        ok(&sandbox, &["document", "list", "--source", "plans"])
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count(),
        1,
        "exactly one document where there was one before"
    );
}

#[test]
fn a_copy_back_of_a_project_keeps_every_origin_and_orphans_nothing_the_source_holds() {
    // The same rule where a whole project is projected and settled: each task is matched
    // independently, so each has its own origin to lose, and a task whose origin the
    // copy-back preserved must not then read as one the source no longer holds.
    let sandbox = Sandbox::new();
    let authoring = sandbox.subdirectory("authoring");
    for (kind, id, front) in [
        ("projects", "P-1", "title: Engine\nstatus: doing"),
        ("tasks", "T-1", "title: Alpha\nstatus: todo\nproject: P-1"),
        ("tasks", "T-2", "title: Beta\nstatus: todo\nproject: P-1"),
    ] {
        let path = authoring.join(kind).join(format!("{id}.md"));
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("the folder");
        std::fs::write(path, format!("---\n{front}\n---\nbody\n")).expect("the document");
    }
    sandbox.project_document(&document(&json!({
        "authoring": {"plugin": "local-md", "config": {
            "root": authoring,
            "status_mapping": {"todo": "todo", "doing": "in-progress", "shipped": "done"},
        }},
        "plans": {"plugin": "local-md", "config": empty_folder(&sandbox, "plans")},
        "run": {"plugin": "local-md", "config": empty_folder(&sandbox, "run")},
    })));

    ok(
        &sandbox,
        &[
            "project",
            "copy",
            "authoring:P-1",
            "--to",
            "plans",
            "--json",
        ],
    );
    ok(
        &sandbox,
        &["project", "copy", "plans:P-1", "--to", "run", "--json"],
    );
    let settled = sandbox.project().join("run").join("tasks/T-1.md");
    let text = std::fs::read_to_string(&settled).expect("the scratch copy is there");
    std::fs::write(&settled, text.replace("status: todo", "status: shipped"))
        .expect("the run settles a task");

    let back = reported(&ok(
        &sandbox,
        &["project", "copy", "run:P-1", "--to", "plans", "--json"],
    ));
    assert!(
        back.iter().all(|(_, _, action)| action != "orphaned"),
        "nothing the scratch store holds is reported as gone from it: {back:?}"
    );
    for (verb, id) in [("project", "P-1"), ("task", "T-1"), ("task", "T-2")] {
        assert_eq!(
            recorded_origin(&sandbox, "plans", verb, id),
            json!(format!("authoring:{id}")),
            "{verb} {id} still says where it itself came from"
        );
    }

    // Copying the project from the store it was authored in matches every item again:
    // nothing is created, and no task the authoring store still holds is orphaned.
    let again = reported(&ok(
        &sandbox,
        &[
            "project",
            "copy",
            "authoring:P-1",
            "--to",
            "plans",
            "--json",
        ],
    ));
    assert!(
        again
            .iter()
            .all(|(_, _, action)| action == "updated" || action == "unchanged"),
        "every item was matched rather than created or orphaned: {again:?}"
    );
    assert_eq!(
        ok(&sandbox, &["task", "list", "--source", "plans"])
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count(),
        2,
        "the two tasks that were there, and no duplicates"
    );
}

#[test]
fn every_source_kind_can_be_copied_into_a_folder_of_markdown_with_its_fields_intact() {
    // A journey written once and run against every configured source kind, so no plugin
    // is proven by a suite of its own writing. The destination is a Markdown folder
    // because that is the one every source can be copied *into* today, and it is what the
    // user's own flow authors and edits in.
    for row in ROWS {
        let sandbox = Sandbox::new();
        sandbox.project_document(&row.document_with_folder(&sandbox, NOTES));
        let from = qualified(SOURCE, "T-1");

        let planned = ok(&sandbox, &["task", "copy", &from, "--to", NOTES, "--json"]);
        assert_eq!(
            reported(&planned),
            vec![(from.clone(), json!("notes:T-1"), "created".to_owned())],
            "{}",
            row.name
        );

        let source = shown(&sandbox, "task", &from);
        let copied = shown(&sandbox, "task", "notes:T-1");
        for field in ["title", "content", "status", "labels", "repositories"] {
            assert_eq!(copied[field], source[field], "{}: {field}", row.name);
        }
        // Value and JSON type alike, for every key the caller owns.
        for key in ["onepipeline.turn_budget", "caller.flags"] {
            assert_eq!(
                copied["metadata"][key], source["metadata"][key],
                "{}: {key}",
                row.name
            );
        }
        assert_eq!(
            copied["metadata"]["onetaskgraph.origin"],
            json!(from),
            "{}",
            row.name
        );
        // `url` is the destination's own and is never written.
        assert_eq!(copied["url"], Value::Null, "{}", row.name);
        // Nor `key`: a folder of Markdown issues no handle, so one here could only be the
        // source's, worn by an item that backend never numbered.
        assert_eq!(copied["key"], Value::Null, "{}", row.name);
        if let Some(handle) = (row.fixture.handle)("T-1") {
            assert_eq!(
                source["key"],
                json!(handle),
                "{}: the source really does report a handle, so the line above is not \
                 passing because there was nothing to carry",
                row.name
            );
        }

        // A second copy of the same item updates that one and creates nothing.
        let again = ok(&sandbox, &["task", "copy", &from, "--to", NOTES, "--json"]);
        assert_eq!(
            reported(&again),
            vec![(from.clone(), json!("notes:T-1"), "unchanged".to_owned())],
            "{}",
            row.name
        );
        assert_eq!(
            ok(&sandbox, &["task", "list", "--source", NOTES])
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count(),
            1,
            "{}",
            row.name
        );
    }
}

#[test]
fn a_re_copy_keeps_a_key_only_the_destination_holds_and_changes_nothing_else() {
    // The flow this rule exists for: a plan is copied out, somebody records an approval on
    // the copy — the artifact they judged — and the plan is copied again. A copy never
    // deletes a key the destination holds, so the approval outlives every re-copy, and one
    // that changes nothing is not a write at all.
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("remote");
    for (relative, text) in [
        (
            "projects/P-1.md",
            "---\ntitle: Engine\nstatus: doing\n---\nthe engine\n",
        ),
        (
            "documents/D-1.md",
            "---\ntitle: Engine design\nproject: P-1\nmetadata:\n  caller.flags: [true, null]\n\
             ---\nthe design\n",
        ),
    ] {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("a record");
    }
    sandbox.project_document(&document(&json!({
        "remote": {"plugin": "local-md", "config": empty_folder(&sandbox, "remote")},
        NOTES: {"plugin": "local-md", "config": empty_folder(&sandbox, NOTES)},
    })));
    let copy_document = || {
        reported(&ok(
            &sandbox,
            &["document", "copy", "remote:D-1", "--to", NOTES, "--json"],
        ))
    };

    let project = ok(
        &sandbox,
        &["project", "copy", "remote:P-1", "--to", NOTES, "--json"],
    );
    assert_eq!(reported(&project)[0].2, "created");
    let first = copy_document();
    assert_eq!(first[0].2, "created");
    let landed = first[0].1.as_str().expect("a destination id").to_owned();
    assert_eq!(
        shown(&sandbox, "document", &landed)["project"],
        json!("P-1"),
        "the document is filed under the project the copy before it landed"
    );

    let approval = json!({"approved_by": "a person", "body_digest": "sha256:ab"});
    ok(
        &sandbox,
        &[
            "document",
            "metadata",
            "set",
            &landed,
            "orchestrator.design-approval",
            &approval.to_string(),
        ],
    );

    // Copied again with nothing changed at the source: no write, and the approval stays.
    assert_eq!(
        copy_document(),
        vec![(
            "remote:D-1".to_owned(),
            json!(landed),
            "unchanged".to_owned()
        )]
    );
    let held = shown(&sandbox, "document", &landed);
    assert_eq!(held["metadata"]["orchestrator.design-approval"], approval);

    // Copied again after the source's body changed: the body lands and the approval stays,
    // beside every key the source carries and the origin the copy records.
    let path = root.join("documents/D-1.md");
    let edited = std::fs::read_to_string(&path)
        .expect("the source document")
        .replace("the design\n", "the design, revised\n");
    std::fs::write(&path, edited).expect("an edit");
    assert_eq!(
        copy_document(),
        vec![("remote:D-1".to_owned(), json!(landed), "updated".to_owned())]
    );
    let held = shown(&sandbox, "document", &landed);
    assert_eq!(held["content"], json!("the design, revised"));
    assert_eq!(held["metadata"]["orchestrator.design-approval"], approval);
    assert_eq!(held["metadata"]["caller.flags"], json!([true, null]));
    assert_eq!(held["metadata"]["onetaskgraph.origin"], json!("remote:D-1"));
}

/// The GitHub board every journey below copies into, beside the folder it copies from.
fn board_with_plans(sandbox: &Sandbox, folder: &str) -> crate::fixtures::GitHubBoardFields {
    let (config, board) = github_projects_with_board(sandbox);
    sandbox.project_document(&document(&json!({
        folder: {"plugin":"local-md","config":{
            "root": sandbox.subdirectory(folder),
            "status_mapping": {"Todo":"todo","Doing":"in-progress","Shipped":"done",
                               "Idea":"draft"}}},
        "board": {"plugin":"github-projects","config":config}
    })));
    board
}

#[test]
fn a_title_with_no_letter_or_digit_is_matched_on_a_board_without_asking_its_search() {
    // A board refuses to search for a text with no letter or digit, since GitHub's index holds
    // words. So a copy matching by such a title does not ask the board's search for it: it
    // looks the way it always did, and finds the issue an earlier copy filed.
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("authored");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    for id in ["A", "B"] {
        std::fs::write(
            root.join(format!("tasks/{id}.md")),
            format!("---\ntitle: '---'\nstatus: Todo\n---\nplan {id}\n"),
        )
        .unwrap();
    }
    board_with_plans(&sandbox, "authored");

    let first = ok(
        &sandbox,
        &["task", "copy", "authored:A", "--to", "board", "--json"],
    );
    let first = reported(&first);
    assert_eq!(first[0].2, "created", "{first:?}");

    let again = ok(
        &sandbox,
        &[
            "task",
            "copy",
            "authored:B",
            "--to",
            "board",
            "--match-by",
            "title",
            "--json",
        ],
    );
    let again = reported(&again);
    assert_eq!(again.len(), 1, "{again:?}");
    assert_eq!(
        (again[0].1.clone(), again[0].2.as_str()),
        (first[0].1.clone(), "updated"),
        "the issue the first copy filed is found by its title and updated"
    );
    let listed: Value = serde_json::from_str(&ok(
        &sandbox,
        &["task", "list", "--source", "board", "--json"],
    ))
    .unwrap();
    assert_eq!(
        listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|task| task["item"]["title"] == "---")
            .count(),
        1,
        "two plans matched by title are one issue: {listed}"
    );
    let shown = shown(&sandbox, "task", first[0].1.as_str().expect("an id"));
    assert_eq!(shown["content"], "plan B");
}

#[test]
fn a_board_refuses_a_value_or_text_it_cannot_search_before_asking_github_anything() {
    // GitHub's issue search indexes words, so a metadata value or a text with no letter or
    // digit is one no bounded query finds. The board says so as a refusal the caller reads
    // back — exit `4` and an error of kind `refused` naming the source and the value —
    // rather than reading the whole board for it or answering nothing, and it asks GitHub
    // nothing first.
    let sandbox = Sandbox::new();
    std::fs::create_dir_all(sandbox.subdirectory("authored")).unwrap();
    let board = board_with_plans(&sandbox, "authored");
    for (flag, value, named) in [
        (
            "--metadata",
            "team.note=",
            "cannot filter by the metadata value \"\" at \"team.note\"",
        ),
        (
            "--metadata",
            "orchestrator.follow-up/root_cause=---",
            "cannot filter by the metadata value \"---\" at \"orchestrator.follow-up/root_cause\"",
        ),
        ("--search", "--", "cannot search for the text \"--\""),
    ] {
        let given = format!("{flag}={value}");
        let arguments = ["task", "list", "--source", "board", &given];
        let said = refused(&sandbox, &arguments, 4);
        assert!(
            said.contains(named) && said.contains("GitHub's issue search indexes words"),
            "{flag} {value}: the refusal names the value and why: {said}"
        );

        let output = run(&sandbox, &[&arguments[..], &["--json"]].concat());
        assert_eq!(output.status.code(), Some(4), "{flag} {value}");
        let answered: Value = serde_json::from_str(&stdout(&output)).expect("a query response");
        let errors = answered["errors"]
            .as_array()
            .expect("the source's failure is reported");
        assert_eq!(errors.len(), 1, "{answered:#}");
        assert_eq!(errors[0]["source"], "board", "{answered:#}");
        assert_eq!(errors[0]["class"], "refused", "{answered:#}");
        assert_eq!(errors[0]["error"]["kind"], "refused", "{answered:#}");
        assert!(
            errors[0]["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains(named)),
            "{answered:#}"
        );
    }
    assert_eq!(
        board.documents(),
        Vec::<String>::new(),
        "a refused query asked GitHub something"
    );
}

#[test]
fn a_project_and_its_tasks_copy_into_a_board_without_touching_the_board_itself() {
    // The defect this replaces: the source resolved to one board id and treated it as the
    // project, so copying a project into it renamed a real user's board. A board is a
    // container of projects now — a project lands as an issue and its tasks land as that
    // issue's sub-issues — and the board's own fields are never written by anything here.
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("projects")).unwrap();
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    std::fs::write(root.join("projects/P-1.md"), "---\ntitle: Published roadmap\nstatus: Doing\nmetadata: {caller.approved: true, caller.shape: {nested: [1, true, null]}}\n---\nThe permanent plan\n").unwrap();
    std::fs::write(
        root.join("tasks/A.md"),
        "---\ntitle: First step\nstatus: Todo\nproject: P-1\n---\ndo this first\n",
    )
    .unwrap();
    std::fs::write(
        root.join("tasks/B.md"),
        "---\ntitle: Second step\nstatus: Todo\nproject: P-1\n---\nthen this\n",
    )
    .unwrap();
    let board = board_with_plans(&sandbox, "plans");
    let before = board.own();
    assert_eq!(
        before,
        json!({"title":"Fixture board",
               "shortDescription":"the board a person set up",
               "readme":"# Fixture board\n\nA person wrote this."}),
        "the board this copy lands on is a person's, with a title and a readme of its own"
    );

    let copied = ok(
        &sandbox,
        &["project", "copy", "plans:P-1", "--to", "board", "--json"],
    );
    let reported = reported(&copied);
    assert_eq!(
        reported
            .iter()
            .map(|(source, _, action)| (source.as_str(), action.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("plans:P-1", "created"),
            ("plans:A", "created"),
            ("plans:B", "created"),
        ]
    );
    let project = reported[0].1.as_str().expect("a created project id");

    let written = shown(&sandbox, "project", project);
    assert_eq!(written["title"], "Published roadmap");
    assert_eq!(written["content"], "The permanent plan");
    assert_eq!(written["status"]["category"], "in-progress");
    assert_eq!(written["metadata"]["caller.approved"], true);
    assert_eq!(
        written["metadata"]["caller.shape"],
        json!({"nested":[1,true,null]}),
        "unbounded caller JSON survives with its types intact"
    );

    let listed = ok(&sandbox, &["task", "list", "--source", "board"]);
    for title in ["First step", "Second step"] {
        assert!(listed.contains(title), "{listed}");
    }
    let filed = shown(&sandbox, "task", reported[1].1.as_str().unwrap());
    assert_eq!(
        filed["project"].as_str(),
        project.strip_prefix("board:"),
        "a project's tasks are that issue's sub-issues"
    );
    assert_eq!(filed["status"]["name"], "Todo");

    assert_eq!(
        board.own(),
        before,
        "the board's own title, shortDescription and readme are never written"
    );
}

#[test]
fn a_project_whose_goal_outgrows_a_board_description_still_copies() {
    // Why the metadata slot moved out of `shortDescription`: that field is capped at 300
    // characters, and the metadata comment spent about 110 of them before any content, so
    // a project carrying an ordinary goal statement could not be copied at all.
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("projects")).unwrap();
    let goal =
        "This plan exists so that the whole harness can author its work on a board. ".repeat(6);
    assert!(goal.len() > 300, "the goal must outgrow the old slot");
    std::fs::write(
        root.join("projects/P-1.md"),
        format!("---\ntitle: Long goal\nstatus: Todo\nmetadata: {{onepipeline.steps: [{goal:?}]}}\n---\n{goal}\n"),
    )
    .unwrap();
    board_with_plans(&sandbox, "plans");

    let copied = ok(
        &sandbox,
        &[
            "project",
            "copy",
            "plans:P-1",
            "--to",
            "board",
            "--no-tasks",
            "--json",
        ],
    );
    let id = reported(&copied)[0].1.as_str().expect("an id").to_owned();
    let written = shown(&sandbox, "project", &id);
    // The folder reads the body exactly — its trailing space included — and the board keeps
    // what it was given.
    assert_eq!(written["content"], goal);
    assert_eq!(written["metadata"]["onepipeline.steps"], json!([goal]));
}

#[test]
fn a_member_copy_into_a_board_files_a_member_it_creates_under_the_projects_issue() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("projects")).unwrap();
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    let author = |origins: &[(String, Value, String)], b_status: &str| {
        let origin = |id: &str| {
            origins
                .iter()
                .find(|(source, _, _)| source == &format!("plans:{id}"))
                .map_or_else(String::new, |(_, landed, _)| {
                    format!("metadata: {{onetaskgraph.origin: {landed}}}\n")
                })
        };
        std::fs::write(
            root.join("projects/P-1.md"),
            format!(
                "---\ntitle: Published roadmap\nstatus: Doing\n{}---\nthe plan\n",
                origin("P-1")
            ),
        )
        .unwrap();
        std::fs::write(
            root.join("tasks/A.md"),
            format!(
                "---\ntitle: First step\nstatus: Todo\nproject: P-1\n{}---\nfirst\n",
                origin("A")
            ),
        )
        .unwrap();
        std::fs::write(
            root.join("tasks/B.md"),
            format!(
                "---\ntitle: Second step\nstatus: {b_status}\nproject: P-1\n{}---\nthen\n",
                origin("B")
            ),
        )
        .unwrap();
    };
    author(&[], "Todo");
    board_with_plans(&sandbox, "plans");
    let whole = reported(&ok(
        &sandbox,
        &["project", "copy", "plans:P-1", "--to", "board", "--json"],
    ));
    let project = whole[0].1.as_str().expect("a created project").to_owned();

    // The shadow now records where each item landed; one member changes and one is new.
    author(&whole, "Doing");
    std::fs::write(
        root.join("tasks/C.md"),
        "---\ntitle: Third step\nstatus: Todo\nproject: P-1\n---\nlast\n",
    )
    .unwrap();

    let copied = reported(&ok(
        &sandbox,
        &[
            "project",
            "copy",
            "plans:P-1",
            "--to",
            "board",
            "--member",
            "plans:C",
            "--member",
            "plans:B",
            "--json",
        ],
    ));
    assert_eq!(
        copied
            .iter()
            .map(|(source, _, action)| (source.as_str(), action.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("plans:P-1", "unchanged"),
            ("plans:C", "created"),
            ("plans:B", "updated"),
        ]
    );
    assert_eq!(copied[0].1, json!(project));
    let created = shown(
        &sandbox,
        "task",
        copied[1].1.as_str().expect("a created id"),
    );
    assert_eq!(created["title"], "Third step");
    assert_eq!(
        created["project"].as_str(),
        project.strip_prefix("board:"),
        "a member the copy creates is filed under the project's issue"
    );
    assert_eq!(
        shown(&sandbox, "task", copied[2].1.as_str().expect("an id"))["status"]["name"],
        "Doing"
    );
}

#[test]
fn a_copy_says_in_words_what_it_spent_and_nothing_where_nothing_meters() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("projects")).unwrap();
    std::fs::write(
        root.join("projects/P-1.md"),
        "---\ntitle: Published roadmap\nstatus: Doing\n---\nthe plan\n",
    )
    .unwrap();
    let board = board_with_plans(&sandbox, "plans");
    let before = board.served().len();
    let said = ok(
        &sandbox,
        &[
            "project",
            "copy",
            "plans:P-1",
            "--to",
            "board",
            "--no-tasks",
        ],
    );
    let served = board.served().len() - before;
    // Every call this board answered, counted by the board rather than by the binary, and
    // the GraphQL figure named as the lower bound it is.
    let expected =
        format!("spent: {served} requests; graphql {served} points at least, rest 0 requests");
    assert!(
        said.lines().any(|line| line == expected),
        "{expected}\n{said}"
    );

    let folders_sandbox = Sandbox::new();
    folders(&folders_sandbox);
    let said = ok(
        &folders_sandbox,
        &["task", "copy", "remote:ENG-1", "--to", NOTES],
    );
    assert!(
        said.contains("references:") && !said.contains("spent:"),
        "a copy whose sources count nothing says nothing about what it spent:\n{said}"
    );
}

#[test]
fn a_board_that_fails_to_read_where_it_filed_a_created_issue_says_so_and_recovers() {
    // Landing an item on a board is more than one call — `createIssue` filing it, then a
    // read of the board item GitHub adds after answering — so GitHub can fail between them,
    // and what happens then is a journey rather than a reading of the code: the copy exits
    // non-zero saying what GitHub said, the board holds nothing it was not already holding,
    // and the retry lands exactly one item rather than two.
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    std::fs::write(
        root.join("tasks/A.md"),
        "---\ntitle: First step\nstatus: Todo\n---\ndo this first\n",
    )
    .unwrap();
    sandbox.project_document(&document(&json!({
        "plans": {"plugin":"local-md","config":{
            "root": root, "status_mapping": {"Todo":"todo"}}},
        "board": {"plugin":"github-projects",
                  "config": github_projects_failing_to_read_a_filing_once(&sandbox)}
    })));

    let said = refused(&sandbox, &["task", "copy", "plans:A", "--to", "board"], 1);
    assert!(
        said.contains("Something went wrong while executing your query"),
        "the failure GitHub reported is what the caller is told: {said}"
    );
    let listed = ok(&sandbox, &["task", "list", "--source", "board"]);
    assert!(
        !listed.contains("First step"),
        "an issue that was never filed is on no board: {listed}"
    );

    let copied = ok(
        &sandbox,
        &["task", "copy", "plans:A", "--to", "board", "--json"],
    );
    let landed = reported(&copied);
    assert_eq!(landed.len(), 1, "{copied}");
    assert_eq!(
        landed[0].1,
        json!("board:ISSUE-2"),
        "the issue the failed attempt created is on no board, so nothing can match it and \
         the retry creates its own — the orphan stays in the repository: {copied}"
    );
    let listed = ok(&sandbox, &["task", "list", "--source", "board"]);
    assert_eq!(
        listed.matches("First step").count(),
        1,
        "the retry lands one item where the failed attempt landed none: {listed}"
    );
}

#[test]
fn a_dependency_naming_a_board_item_as_the_wrong_kind_is_refused_before_anything_lands() {
    // The board holds the far end itself, so it is the board that says which kind `P-2`
    // is — a project. An edge naming it a task would be stored as a relationship at a
    // level it is not at, and the refusal comes before the issue is created.
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    std::fs::write(
        root.join("tasks/A.md"),
        "---\ntitle: First step\nstatus: Todo\n\
         depends_on: [{id: \"board:P-2\", item: task}]\n---\ndo this first\n",
    )
    .unwrap();
    board_with_plans(&sandbox, "plans");

    let said = refused(&sandbox, &["task", "copy", "plans:A", "--to", "board"], 1);
    for expected in ["P-2", "project", "task"] {
        assert!(said.contains(expected), "{expected} is named: {said}");
    }
    let listed = ok(&sandbox, &["task", "list", "--source", "board"]);
    assert!(
        !listed.contains("First step"),
        "nothing was created before the refusal: {listed}"
    );
}

#[test]
fn a_field_write_that_fails_after_an_issue_is_filed_takes_the_issue_back() {
    // The later half of the same sequence: the issue exists and is on the board, and the
    // board field that would let the next copy find it is what did not land.
    //
    // That state used to be left behind, and `--match-by title` was the escape a person
    // had to know to reach for. It is not left behind any more: creating an item here is
    // several calls, GitHub can fail at any of them, and a write that refused must not
    // leave an item nobody asked for — so the source takes back the issue it created and
    // the plain retry is a clean one. The escape itself is unaffected and is proven where
    // it belongs, over a correspondence a *person* removed.
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    std::fs::write(
        root.join("tasks/A.md"),
        "---\ntitle: First step\nstatus: Doing\n---\ndo this first\n",
    )
    .unwrap();
    sandbox.project_document(&document(&json!({
        "plans": {"plugin":"local-md","config":{
            "root": root, "status_mapping": {"Doing":"in-progress"}}},
        "board": {"plugin":"github-projects",
                  "config": github_projects_failing_a_field_write_once(&sandbox)}
    })));

    let source_before = std::fs::read(root.join("tasks/A.md")).unwrap();
    let said = refused(&sandbox, &["task", "copy", "plans:A", "--to", "board"], 1);
    assert!(
        said.contains("Something went wrong while executing your query"),
        "the failure GitHub reported is what the caller is told: {said}"
    );
    // The intent to create the copy recorded on the task is taken back with everything else,
    // byte for byte: nothing it made is left to resolve.
    assert_eq!(
        std::fs::read(root.join("tasks/A.md")).unwrap(),
        source_before,
        "the source task is as it was"
    );
    let listed = ok(&sandbox, &["task", "list", "--source", "board"]);
    assert_eq!(
        listed.matches("First step").count(),
        0,
        "the issue the failed write created is not left on the board: {listed}"
    );

    // The failure is spent, so the plain retry — no escape, no flag — creates the one
    // issue this plan owes, with the status the failed attempt could not write.
    let copied = ok(
        &sandbox,
        &["task", "copy", "plans:A", "--to", "board", "--json"],
    );
    let landed = reported(&copied);
    assert_eq!(landed.len(), 1, "{copied}");
    assert_eq!(landed[0].2, "created", "{copied}");
    let finished = shown(&sandbox, "task", landed[0].1.as_str().expect("an id"));
    assert_eq!(
        finished["status"]["category"], "in-progress",
        "the status the failed attempt could not write is what the retry lands"
    );
    let listed = ok(&sandbox, &["task", "list", "--source", "board"]);
    assert_eq!(
        listed.matches("First step").count(),
        1,
        "and one plan is one issue rather than two: {listed}"
    );
}

#[test]
fn a_status_this_integration_cannot_hold_is_refused_naming_it_and_the_source() {
    // `draft` is an ordinary status everywhere else. This source refuses it, and says why:
    // a GitHub draft issue cannot have sub-issues, and a project's tasks are sub-issues.
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    std::fs::write(
        root.join("tasks/A.md"),
        "---\ntitle: Not yet committed\nstatus: Idea\n---\nan idea\n",
    )
    .unwrap();
    board_with_plans(&sandbox, "plans");

    assert_eq!(
        shown(&sandbox, "task", "plans:A")["status"]["category"],
        "draft",
        "draft is an ordinary accepted status in the source it came from"
    );
    let complaint = refused(&sandbox, &["task", "copy", "plans:A", "--to", "board"], 1);
    assert!(complaint.contains("draft"), "{complaint}");
    assert!(complaint.contains("board"), "{complaint}");
    assert!(complaint.contains("sub-issue"), "{complaint}");
}

// llmlint: ignore-block[e2e_not_mocked, expensive_tests_stay_behind_their_own_edge] This
// contract explicitly requires each case through the compiled onetaskgraph binary against
// the repository's loopback board. The binary boundary lives in this application project,
// and the loopback board is the real subprocess double this repository uses for GitHub
// Projects journeys without spending a credential or reaching a third party.
#[test]
fn an_unknown_status_needs_one_board_option_and_round_trips_through_it() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    for word in ["failed", "provider-failed", "parked", "skipped"] {
        std::fs::write(
            root.join(format!("tasks/{word}.md")),
            format!("---\ntitle: {word}\nstatus: {word}\n---\n{word}\n"),
        )
        .unwrap();
    }
    let (mut config, _) = github_projects_with_board(&sandbox);
    config["status_mapping"]["unknown"] = json!("Shipped");
    sandbox.project_document(&document(&json!({
        "plans": {"plugin":"local-md","config":{"root":root}},
        "board": {"plugin":"github-projects","config":config}
    })));

    for word in ["failed", "provider-failed", "parked", "skipped"] {
        let copied = reported(&ok(
            &sandbox,
            &[
                "task",
                "copy",
                &format!("plans:{word}"),
                "--to",
                "board",
                "--json",
            ],
        ));
        let id = copied[0].1.as_str().expect("a destination id");
        assert_eq!(
            shown(&sandbox, "task", id)["status"],
            json!({"category":"unknown","name":"Shipped"}),
            "{word} lands on the configured option and reads back under that option's name"
        );
    }
}

#[test]
fn an_unknown_status_disabled_by_default_names_its_only_settling_remedy() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    std::fs::write(
        root.join("tasks/failed.md"),
        "---\ntitle: Failed deployment\nstatus: failed\n---\nfailed\n",
    )
    .unwrap();
    let (config, _) = github_projects_with_board(&sandbox);
    sandbox.project_document(&document(&json!({
        "plans": {"plugin":"local-md","config":{"root":root}},
        "board": {"plugin":"github-projects","config":config}
    })));

    let complaint = refused(
        &sandbox,
        &["task", "copy", "plans:failed", "--to", "board"],
        1,
    );
    assert!(complaint.contains("board Status option"), "{complaint}");
    assert!(
        complaint.contains("every word classified unknown"),
        "{complaint}"
    );
    assert!(!complaint.contains("closed state"), "{complaint}");
}

#[test]
fn an_unknown_status_cannot_be_configured_as_a_closed_state() {
    for closed in ["completed", "not-planned"] {
        let sandbox = Sandbox::new();
        let (mut config, _) = github_projects_with_board(&sandbox);
        config["status_mapping"]["unknown"] = json!({"closed":closed});
        sandbox.project_document(&document(&json!({
            "board": {"plugin":"github-projects","config":config}
        })));

        let complaint = refused(&sandbox, &["task", "list", "--source", "board"], 1);
        assert!(complaint.contains("status_mapping.unknown"), "{complaint}");
        assert!(
            complaint.contains("\"closed\", which is not an item kind"),
            "{complaint}"
        );
    }
}
// llmlint: ignore-end[e2e_not_mocked, expensive_tests_stay_behind_their_own_edge]

// llmlint: ignore-block[expensive_tests_stay_behind_their_own_edge] This must drive the compiled CLI's copy boundary, which the application crate owns; plugin-local tests separately exercise the GitHub mutations over loopback HTTP.
#[test]
fn a_copy_into_a_board_settles_instead_of_reporting_a_change_on_every_run() {
    // Writing `done` closes the issue, and writing a non-terminal status over a closed one
    // has to reopen it. Without that the item reads back `Unknown` and this loop never
    // reaches `unchanged` — a copy would report a change forever.
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    let write_status = |status: &str| {
        std::fs::write(
            root.join("tasks/A.md"),
            format!("---\ntitle: One step\nstatus: {status}\n---\ndo this\n"),
        )
        .unwrap();
    };
    write_status("Todo");
    let (config, _) = github_projects_with_board(&sandbox);
    sandbox.project_document(&document(&json!({
        "plans": {"plugin":"local-md","config":{
            "root":root,"status_mapping":{"Todo":"todo","Done":"done"}}},
        "board": {"plugin":"github-projects","config":config}
    })));

    let copy = |sandbox: &Sandbox| {
        reported(&ok(
            sandbox,
            &["task", "copy", "plans:A", "--to", "board", "--json"],
        ))
    };
    let created = copy(&sandbox);
    assert_eq!(created[0].2, "created");
    let id = created[0].1.as_str().expect("an id").to_owned();
    assert_eq!(copy(&sandbox)[0].2, "unchanged");

    write_status("Done");
    assert_eq!(copy(&sandbox)[0].2, "updated");
    assert_eq!(shown(&sandbox, "task", &id)["status"]["category"], "done");
    assert_eq!(
        copy(&sandbox)[0].2,
        "unchanged",
        "a closed issue reads back as the status that closed it"
    );

    write_status("Todo");
    assert_eq!(copy(&sandbox)[0].2, "updated");
    let reopened = shown(&sandbox, "task", &id);
    assert_eq!(
        reopened["status"],
        json!({"category":"todo","name":"Todo"}),
        "a non-terminal status reopens the issue rather than leaving it Unknown"
    );
    assert_eq!(copy(&sandbox)[0].2, "unchanged");
}
// llmlint: ignore-end[expensive_tests_stay_behind_their_own_edge]

#[test]
fn github_projects_is_a_permanent_destination_whose_created_items_are_issues() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("authored");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    std::fs::write(root.join("tasks/PLAN-1.md"), "---\ntitle: Publish the plan\nstatus: Todo\nmetadata: {caller.count: 3, caller.shape: {nested: [1, true, null]}}\nrepositories: [github.com/nickderobertis/onetaskgraph]\ndepends_on: [PLAN-2, {id: 'elsewhere:T-9', item: task}]\n---\nshare this plan\n").unwrap();
    std::fs::write(
        root.join("tasks/PLAN-2.md"),
        "---\ntitle: Supporting plan\nstatus: Todo\n---\nsupport it\n",
    )
    .unwrap();
    board_with_plans(&sandbox, "authored");

    let first = ok(
        &sandbox,
        &[
            "task",
            "copy",
            "authored:PLAN-1",
            "authored:PLAN-2",
            "--to",
            "board",
            "--json",
        ],
    );
    let first = reported(&first);
    assert_eq!(
        first
            .iter()
            .map(|(source, _, action)| (source.as_str(), action.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("authored:PLAN-1", "created"),
            ("authored:PLAN-2", "created"),
        ]
    );
    let one = first[0].1.as_str().expect("an id").to_owned();
    let two = first[1].1.as_str().expect("an id").to_owned();

    let copied = shown(&sandbox, "task", &one);
    assert_eq!(copied["title"], "Publish the plan");
    assert_eq!(copied["content"], "share this plan");
    assert_eq!(copied["status"]["name"], "Todo");
    assert_eq!(copied["metadata"]["caller.count"], 3);
    assert_eq!(
        copied["metadata"]["caller.shape"],
        json!({"nested":[1,true,null]})
    );
    assert_eq!(
        copied["repositories"],
        json!(["github.com/nickderobertis/onetaskgraph"]),
        "a list that is exactly the issue's own repository is derived rather than recorded"
    );

    let dependencies: Value =
        serde_json::from_str(&ok(&sandbox, &["task", "deps", &one, "--json"])).unwrap();
    assert_eq!(
        dependencies["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|edge| edge["to"].clone())
            .collect::<Vec<_>>(),
        vec![
            json!({"id":two,"kind":"task"}),
            json!({"id":"elsewhere:T-9","kind":"task"})
        ],
        "the far end inside the copied set is native and the one elsewhere is recorded"
    );

    let second = ok(
        &sandbox,
        &["task", "copy", "authored:PLAN-1", "--to", "board", "--json"],
    );
    // Copying PLAN-1 alone is not the same copy: PLAN-2 is no longer in the copied set, so
    // its edge is rewritten to name the source it is still in. That is a real change, and
    // the point here is that it lands on the item already there rather than beside it.
    assert_eq!(
        reported(&second),
        vec![("authored:PLAN-1".into(), json!(one), "updated".into())]
    );
    assert_eq!(
        ok(&sandbox, &["task", "list", "--source", "board"])
            .lines()
            .count(),
        6,
        "a second copy of the same item updates it rather than duplicating it"
    );
}

/// One authored document beside the board, in a source that has documents.
///
/// A folder of Markdown declares it holds none and the board's own documents are what this
/// journey copies *into*, so the source here is an `in-memory` one holding exactly one
/// document — carrying no labels, because items this destination creates carry none and a
/// write that named one would be refused for a reason this journey is not about.
///
/// `boundary` reaches the *board* alone. It is the destination and so the thing under
/// test, and putting the authored side behind a pipe too would double the journey's cost
/// to prove a transport the shared table already drives.
fn authored_document_beside(sandbox: &Sandbox, boundary: SourceBoundary) {
    let (config, _board) = github_projects_with_board(sandbox);
    sandbox.project_document(&document(&json!({
        "authored": {"plugin":"in-memory","config":{
            "capabilities": {"documents": "native"},
            "documents": [{
                "id": "HARNESS-1",
                "title": "Harness plan",
                "content": "the plan a manager reviews",
                "project": null,
                "labels": [],
                "metadata": {"caller.flags": [true, null],
                             "caller.shape": {"nested": [1, true, null]},
                             "onepipeline.turn_budget": 12},
                "repositories": ["github.com/nickderobertis/onetaskgraph"]
            }]}},
        "board": boundary.source_with_secrets(
            "github-projects",
            config,
            &["GITHUB_PROJECTS_FIXTURE_TOKEN"],
        )
    })));
}

#[test]
fn a_document_copies_into_a_github_board_as_an_issue_and_reads_back_unchanged() {
    // The round trip a board has to support before a design document can live on one: the
    // copy lands as an issue titled the way this board spells a document, a *later*
    // invocation reads it back with every field and every caller key intact, and a second
    // copy matches the one already there rather than adding a duplicate.
    //
    // Driven at both boundaries, because journey 19 asks every journey for it and because
    // this is the one that *writes*: the title this source rewrites on the way in and back
    // off on the way out crosses the pipe in both directions, and caller JSON has to keep
    // its types through a transport as well as through an issue body.
    for boundary in SOURCE_BOUNDARIES {
        let sandbox = Sandbox::new();
        authored_document_beside(&sandbox, boundary);

        let created = reported(&ok(
            &sandbox,
            &[
                "document",
                "copy",
                "authored:HARNESS-1",
                "--to",
                "board",
                "--json",
            ],
        ));
        assert_eq!(created.len(), 1, "{boundary:?}: {created:?}");
        assert_eq!(created[0].2, "created", "{boundary:?}: {created:?}");
        let landed_id = created[0].1.as_str().expect("a qualified id").to_owned();

        // A later invocation, against the board the first one wrote.
        let landed = shown(&sandbox, "document", &landed_id);
        let source = shown(&sandbox, "document", "authored:HARNESS-1");
        for field in ["title", "content", "repositories"] {
            assert_eq!(
                landed[field], source[field],
                "{boundary:?}: the board holds {field} as the source reported it"
            );
        }
        assert_eq!(
            landed["title"], "Harness plan",
            "{boundary:?}: the title that comes back out is the title that went in, prefix \
             and all removed"
        );
        for key in ["caller.flags", "caller.shape", "onepipeline.turn_budget"] {
            assert_eq!(
                landed["metadata"][key], source["metadata"][key],
                "{boundary:?}: the board holds the metadata key {key} with its JSON type intact"
            );
        }
        assert_eq!(
            landed["location"]["url"],
            json!(format!(
                "https://example.invalid/{}",
                landed_id.strip_prefix("board:").expect("a board id")
            )),
            "{boundary:?}: and says where it is, as a link a reader can open: {landed}"
        );

        // It is a document of that board and nothing else, which is only true if the title
        // template really landed on the issue: one recording none reads back as a task.
        assert_eq!(
            ok(&sandbox, &["task", "list", "--source", "board"])
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count(),
            4,
            "{boundary:?}: the copy added no task"
        );
        assert_eq!(
            ok(&sandbox, &["project", "list", "--source", "board"])
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count(),
            2,
            "{boundary:?}: and no project"
        );

        let again = reported(&ok(
            &sandbox,
            &[
                "document",
                "copy",
                "authored:HARNESS-1",
                "--to",
                "board",
                "--json",
            ],
        ));
        assert_eq!(again[0].1, json!(landed_id), "{boundary:?}: {again:?}");
        assert!(
            matches!(again[0].2.as_str(), "updated" | "unchanged"),
            "{boundary:?}: a second copy is not a second create: {again:?}"
        );
        assert_eq!(
            ok(&sandbox, &["document", "list", "--source", "board"])
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count(),
            4,
            "{boundary:?}: the board's own three documents and exactly one copied one"
        );
    }
}

#[test]
fn copying_an_issue_back_updates_fields_and_replaces_a_native_dependency() {
    let sandbox = Sandbox::new();
    let github = ROWS
        .iter()
        .find(|row| row.plugin == "github-projects")
        .unwrap();
    sandbox.project_document(&github.document_with_folder(&sandbox, NOTES));
    ok(&sandbox, &["task", "copy", "work:T-1", "--to", NOTES]);
    let file = sandbox.project().join(NOTES).join("tasks/T-1.md");
    std::fs::write(&file, "---\ntitle: Alpha engine revised\nstatus: Todo\nlabels: [{id: L-1, name: bug}, {id: L-3, name: core}]\nmetadata: {onetaskgraph.origin: 'work:T-1'}\nrepositories: [github.com/nickderobertis/onetaskgraph]\ndepends_on: [{id: 'work:T-3', item: task}]\n---\nthe engine core\n").unwrap();
    let copied = ok(
        &sandbox,
        &["task", "copy", "notes:T-1", "--to", "work", "--json"],
    );
    assert_eq!(
        reported(&copied),
        vec![("notes:T-1".into(), json!("work:T-1"), "updated".into())]
    );
}

#[test]
fn several_ids_in_one_command_are_one_copied_set_whose_edges_are_recreated() {
    // The ids named together *are* the set: an edge between two of them is recreated at
    // the destination, which one command per id could not do — the far end's own
    // destination id is not known until the copy that creates it has run.
    let row = &ROWS[0];
    let sandbox = Sandbox::new();
    sandbox.project_document(&row.document_with_folder(&sandbox, NOTES));
    let first = qualified(SOURCE, "T-1");
    let second = qualified(SOURCE, "T-2");

    let copied = ok(
        &sandbox,
        &["task", "copy", &first, &second, "--to", NOTES, "--json"],
    );
    assert_eq!(
        reported(&copied),
        vec![
            (first.clone(), json!("notes:T-1"), "created".to_owned()),
            (second.clone(), json!("notes:T-2"), "created".to_owned()),
        ]
    );

    let edges = ok(&sandbox, &["task", "deps", "notes:T-1", "--json"]);
    let edges: Value = serde_json::from_str(&edges).expect("deps emits JSON");
    let ends: Vec<&str> = edges["items"]
        .as_array()
        .expect("an array of edges")
        .iter()
        .map(|edge| edge["to"]["id"].as_str().expect("a qualified id"))
        .collect();
    assert!(
        ends.contains(&"notes:T-2"),
        "the far end inside the copied set is the destination's own id: {ends:?}"
    );
    assert!(
        ends.contains(&"elsewhere:P-9"),
        "a far end already naming another source is left exactly as it is: {ends:?}"
    );
}

#[test]
fn a_dry_run_reads_everything_writes_nothing_and_says_what_it_would_have_done() {
    let sandbox = Sandbox::new();
    folders(&sandbox);

    let planned = ok(
        &sandbox,
        &[
            "task",
            "copy",
            "remote:ENG-1",
            "--to",
            NOTES,
            "--dry-run",
            "--json",
        ],
    );
    assert_eq!(
        reported(&planned),
        vec![("remote:ENG-1".to_owned(), Value::Null, "created".to_owned())],
        "a dry run that would create has no destination id, because nothing was created"
    );
    assert!(
        !sandbox.project().join(NOTES).join("tasks").exists(),
        "a dry run writes nothing"
    );

    // And once something is there, a dry run over it names the id it would update.
    ok(&sandbox, &["task", "copy", "remote:ENG-1", "--to", NOTES]);
    let file = sandbox.project().join(NOTES).join("tasks/ENG-1.md");
    let before = std::fs::read(&file).expect("the copied Markdown is there");
    std::fs::write(
        &file,
        String::from_utf8(before.clone())
            .expect("UTF-8")
            .replace("title: Rate-limit", "title: Edited rate-limit"),
    )
    .expect("the edit lands");
    let edited = std::fs::read(&file).expect("the edited Markdown is there");

    let planned = ok(
        &sandbox,
        &[
            "task",
            "copy",
            "remote:ENG-1",
            "--to",
            NOTES,
            "--dry-run",
            "--json",
        ],
    );
    assert_eq!(
        reported(&planned),
        vec![(
            "remote:ENG-1".to_owned(),
            json!("notes:ENG-1"),
            "updated".to_owned()
        )]
    );
    assert_eq!(
        std::fs::read(&file).expect("the Markdown is still there"),
        edited,
        "a dry run over an item it would update still writes nothing"
    );
}

#[test]
fn a_destination_configured_with_no_write_side_exits_non_zero_naming_it_and_its_plugin() {
    let sandbox = Sandbox::new();
    sandbox.project_document(&document(&json!({
        SOURCE: {"plugin": "in-memory", "config": {"tasks": [
            {"id": "T-1", "title": "Alpha", "status": {"category": "todo", "name": "Todo"},
             "labels": []}
        ]}},
        "sealed": {"plugin": "in-memory", "config": {
            "capabilities": {"writes": "unsupported"}
        }},
    })));

    let said = refused(
        &sandbox,
        &["task", "copy", &qualified(SOURCE, "T-1"), "--to", "sealed"],
        1,
    );
    assert!(said.contains("source sealed cannot be written"), "{said}");
    assert!(said.contains("its plugin is in-memory"), "{said}");
    assert!(said.contains("sources list"), "{said}");
}

#[test]
fn a_destination_that_cannot_carry_a_key_refuses_the_write_naming_the_source_and_the_keys() {
    let sandbox = Sandbox::new();
    sandbox.project_document(&document(&json!({
        SOURCE: {"plugin": "in-memory", "config": {"tasks": [
            {"id": "T-1", "title": "Alpha", "status": {"category": "todo", "name": "Todo"},
             "labels": [], "metadata": {"caller.flags": [true, null], "caller.count": 3}}
        ]}},
        "picky": {"plugin": "in-memory", "config": {
            "capabilities": {"unwritable_metadata_keys": ["caller.flags", "caller.count"]}
        }},
    })));

    let said = refused(
        &sandbox,
        &["task", "copy", &qualified(SOURCE, "T-1"), "--to", "picky"],
        1,
    );
    assert!(said.contains("source picky could not do it"), "{said}");
    assert!(said.contains("caller.count, caller.flags"), "{said}");
    assert!(
        !said.contains("dropped"),
        "the keys are named rather than dropped: {said}"
    );
}

#[test]
fn a_stale_origin_refuses_and_recreate_falls_through_to_matching_by_origin_instead() {
    let sandbox = Sandbox::new();
    let remote = folders(&sandbox);
    ok(&sandbox, &["task", "copy", "remote:ENG-1", "--to", NOTES]);

    // Somebody deletes the counterpart at the destination on purpose.
    std::fs::remove_file(remote.join("tasks/ENG-1.md")).expect("the remote document goes away");

    let said = refused(
        &sandbox,
        &["task", "copy", "notes:ENG-1", "--to", "remote"],
        1,
    );
    assert!(
        said.contains("notes:ENG-1 was copied from remote:ENG-1"),
        "{said}"
    );
    assert!(said.contains("--recreate"), "{said}");

    let created = ok(
        &sandbox,
        &[
            "task",
            "copy",
            "notes:ENG-1",
            "--to",
            "remote",
            "--recreate",
            "--json",
        ],
    );
    assert_eq!(
        reported(&created),
        vec![(
            "notes:ENG-1".to_owned(),
            json!("remote:ENG-1"),
            "created".to_owned()
        )]
    );
}

#[test]
fn an_origin_a_person_removed_creates_until_match_by_re_establishes_the_correspondence() {
    let sandbox = Sandbox::new();
    folders(&sandbox);
    ok(&sandbox, &["task", "copy", "remote:ENG-1", "--to", NOTES]);

    // A person edits the Markdown and deletes the key: neither rule can find the
    // counterpart any more, so the next copy creates a second document.
    let file = sandbox.project().join(NOTES).join("tasks/ENG-1.md");
    let text = std::fs::read_to_string(&file).expect("the copied Markdown is there");
    std::fs::write(
        &file,
        text.replace("  onetaskgraph.origin: remote:ENG-1\n", ""),
    )
    .expect("the edit lands");

    let duplicated = ok(
        &sandbox,
        &["task", "copy", "remote:ENG-1", "--to", NOTES, "--json"],
    );
    assert_eq!(
        reported(&duplicated),
        vec![(
            "remote:ENG-1".to_owned(),
            json!("notes:ENG-1-2"),
            "created".to_owned()
        )]
    );

    // The caller-named escape re-establishes it without hand-editing ids.
    std::fs::remove_file(sandbox.project().join(NOTES).join("tasks/ENG-1-2.md"))
        .expect("the duplicate goes away");
    let matched = ok(
        &sandbox,
        &[
            "task",
            "copy",
            "remote:ENG-1",
            "--to",
            NOTES,
            "--match-by",
            "title",
            "--json",
        ],
    );
    assert_eq!(
        reported(&matched),
        vec![(
            "remote:ENG-1".to_owned(),
            json!("notes:ENG-1"),
            "updated".to_owned()
        )]
    );
}

#[test]
fn copying_a_project_carries_its_tasks_and_reports_one_the_source_no_longer_holds() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("remote");
    for (kind, id, front) in [
        (
            "projects",
            "P-1",
            "title: Engine\nstatus: doing\ndepends_on: [{id: T-1, item: task}]",
        ),
        ("tasks", "T-1", "title: Alpha\nstatus: todo\nproject: P-1"),
        ("tasks", "T-2", "title: Beta\nstatus: todo\nproject: P-1"),
    ] {
        let path = root.join(kind).join(format!("{id}.md"));
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("the folder");
        std::fs::write(path, format!("---\n{front}\n---\nbody\n")).expect("the document");
    }
    sandbox.project_document(&document(&json!({
        "remote": {"plugin": "local-md", "config": {
            "root": root,
            "status_mapping": {"todo": "todo", "doing": "in-progress"},
        }},
        NOTES: {"plugin": "local-md", "config": empty_folder(&sandbox, NOTES)},
    })));

    // A dry run of a project the destination does not hold yet still reads every task in
    // it and reports what each would have got — there is simply no destination id for any
    // of them, because nothing was written and the project they would be filed under does
    // not exist.
    let planned = ok(
        &sandbox,
        &[
            "project",
            "copy",
            "remote:P-1",
            "--to",
            NOTES,
            "--dry-run",
            "--json",
        ],
    );
    assert_eq!(
        reported(&planned),
        vec![
            ("remote:P-1".to_owned(), Value::Null, "created".to_owned()),
            ("remote:T-1".to_owned(), Value::Null, "created".to_owned()),
            ("remote:T-2".to_owned(), Value::Null, "created".to_owned()),
        ]
    );
    assert!(
        !sandbox.project().join(NOTES).join("tasks").exists()
            && !sandbox.project().join(NOTES).join("projects").exists(),
        "a dry run writes nothing"
    );

    let copied = ok(
        &sandbox,
        &["project", "copy", "remote:P-1", "--to", NOTES, "--json"],
    );
    assert_eq!(
        reported(&copied),
        vec![
            (
                "remote:P-1".to_owned(),
                json!("notes:P-1"),
                "created".to_owned()
            ),
            (
                "remote:T-1".to_owned(),
                json!("notes:T-1"),
                "created".to_owned()
            ),
            (
                "remote:T-2".to_owned(),
                json!("notes:T-2"),
                "created".to_owned()
            ),
        ]
    );
    // Each copied task is filed under the destination project rather than the source's.
    assert_eq!(
        shown(&sandbox, "task", "notes:T-1")["project"],
        json!("P-1")
    );
    let dependencies: Value =
        serde_json::from_str(&ok(&sandbox, &["project", "deps", "notes:P-1", "--json"]))
            .expect("project dependencies emit JSON");
    assert!(
        dependencies["items"]
            .as_array()
            .expect("dependency items")
            .contains(&json!({
                "from": {"id": "notes:P-1", "kind": "project"},
                "to": {"id": "notes:T-1", "kind": "task"},
                "kind": "blocks"
            })),
        "the copied project edge is recreated between destination items: {dependencies:#}"
    );

    // A second copy matches each task independently and duplicates nothing.
    let again = ok(
        &sandbox,
        &["project", "copy", "remote:P-1", "--to", NOTES, "--json"],
    );
    assert!(
        reported(&again)
            .iter()
            .all(|(_, _, action)| action == "unchanged"),
        "{again}"
    );

    // A destination item the source no longer holds is left alone and reported.
    std::fs::remove_file(root.join("tasks/T-2.md")).expect("the source drops a task");
    let orphaned = ok(
        &sandbox,
        &["project", "copy", "remote:P-1", "--to", NOTES, "--json"],
    );
    assert!(
        reported(&orphaned).contains(&(
            "remote:T-2".to_owned(),
            json!("notes:T-2"),
            "orphaned".to_owned()
        )),
        "{orphaned}"
    );
    assert_eq!(shown(&sandbox, "task", "notes:T-2")["title"], json!("Beta"));

    let alone = ok(
        &sandbox,
        &[
            "project",
            "copy",
            "remote:P-1",
            "--to",
            NOTES,
            "--no-tasks",
            "--json",
        ],
    );
    assert_eq!(reported(&alone).len(), 1);
}

/// A folder of Markdown whose one project files its tasks in a folder of its own, so every
/// task id is scoped to the project: `rule-scope/alpha` depends on `rule-scope/beta`. It is
/// configured as `authoring`, beside an empty [`NOTES`]. Answers its root.
fn project_scoped_plans(sandbox: &Sandbox) -> std::path::PathBuf {
    let root = sandbox.subdirectory("authoring");
    for (path, front) in [
        ("projects/rule-scope.md", "title: Rule scope\nstatus: doing"),
        (
            "tasks/rule-scope/alpha.md",
            "title: Alpha\nstatus: todo\nproject: rule-scope\ndepends_on: [rule-scope/beta]",
        ),
        (
            "tasks/rule-scope/beta.md",
            "title: Beta\nstatus: todo\nproject: rule-scope",
        ),
    ] {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("the folder");
        std::fs::write(path, format!("---\n{front}\n---\nbody\n")).expect("the document");
    }
    sandbox.project_document(&document(&json!({
        "authoring": {"plugin": "local-md", "config": {
            "root": root,
            "status_mapping": {"todo": "todo", "doing": "in-progress"},
        }},
        NOTES: {"plugin": "local-md", "config": empty_folder(sandbox, NOTES)},
    })));
    root
}

#[test]
fn a_project_copied_beside_itself_files_its_tasks_under_the_copy_and_links_them_there() {
    // The defect: a project copied into the folder it came from landed as `rule-scope-2`,
    // and each of its tasks kept its source id — so it was written under
    // `tasks/rule-scope/`, as `rule-scope/alpha-2`, while its `project` named
    // `rule-scope-2`. The next reader scoped to the copy refused every task as outside it.
    let sandbox = Sandbox::new();
    let root = project_scoped_plans(&sandbox);

    let copied = ok(
        &sandbox,
        &[
            "project",
            "copy",
            "authoring:rule-scope",
            "--to",
            "authoring",
            "--json",
        ],
    );
    let landed = reported(&copied);
    assert_eq!(
        landed,
        vec![
            (
                "authoring:rule-scope".to_owned(),
                json!("authoring:rule-scope-2"),
                "created".to_owned()
            ),
            (
                "authoring:rule-scope/alpha".to_owned(),
                json!("authoring:rule-scope-2/alpha"),
                "created".to_owned()
            ),
            (
                "authoring:rule-scope/beta".to_owned(),
                json!("authoring:rule-scope-2/beta"),
                "created".to_owned()
            ),
        ]
    );
    let project = landed[0].1.as_str().expect("the copied project's id");
    for (_, task, _) in &landed[1..] {
        let task = task.as_str().expect("a created task id");
        assert!(
            task.starts_with(&format!("{project}/")),
            "{task} is scoped to the project it was copied into, {project}"
        );
        let shown = shown(&sandbox, "task", task);
        assert_eq!(shown["project"], json!("rule-scope-2"), "{shown:#}");
        let location = shown["location"]["path"]
            .as_str()
            .expect("a Markdown task reports its file");
        let folder = std::fs::canonicalize(root.join("tasks/rule-scope-2"))
            .expect("the copied project's task folder");
        assert!(
            std::path::Path::new(location).starts_with(&folder),
            "{task} is stored under {}, not at {location}",
            folder.display()
        );
    }

    // The copied project's own dependency resolves inside it, rather than reaching back into
    // the project it was copied from.
    let dependencies: Value = serde_json::from_str(&ok(
        &sandbox,
        &["task", "deps", "authoring:rule-scope-2/alpha", "--json"],
    ))
    .expect("task dependencies emit JSON");
    assert_eq!(
        dependencies["items"],
        json!([{
            "from": {"id": "authoring:rule-scope-2/alpha", "kind": "task"},
            "to": {"id": "authoring:rule-scope-2/beta", "kind": "task"},
            "kind": "blocks"
        }]),
        "{dependencies:#}"
    );
    // The original is as it was, but for the two entries that record where it was copied to
    // and where that copy is.
    let copied = std::fs::canonicalize(root.join("tasks/rule-scope-2/alpha.md")).expect("the copy");
    assert_eq!(
        std::fs::read_to_string(root.join("tasks/rule-scope/alpha.md")).expect("the original"),
        format!(
            "---\ntitle: Alpha\nstatus: todo\nproject: rule-scope\n\
             depends_on: [rule-scope/beta]\nmetadata:\n  \
             \"onetaskgraph.copies\": {{\"authoring\":\"authoring:rule-scope-2/alpha\"}}\n  \
             \"onetaskgraph.copy_locations\": {{\"authoring\":{{\"id\":\"authoring:rule-scope-2/alpha\",\
             \"location\":{{\"path\":{}}}}}}}\n---\nbody\n",
            json!(copied)
        )
    );

    // Copied again onto the copy it made, each task is found where the first copy put it and
    // nothing is created twice.
    let again = ok(
        &sandbox,
        &[
            "project",
            "copy",
            "authoring:rule-scope",
            "--to",
            "authoring",
            "--json",
        ],
    );
    assert_eq!(
        reported(&again)
            .into_iter()
            .map(|(_, destination, _)| destination)
            .collect::<Vec<_>>(),
        landed
            .iter()
            .map(|(_, destination, _)| destination.clone())
            .collect::<Vec<_>>(),
        "{again}"
    );
    assert_eq!(
        files(&root.join("tasks"))
            .into_iter()
            .map(|(path, _)| path)
            .collect::<Vec<_>>(),
        vec![
            root.join("tasks/rule-scope/alpha.md"),
            root.join("tasks/rule-scope/beta.md"),
            root.join("tasks/rule-scope-2/alpha.md"),
            root.join("tasks/rule-scope-2/beta.md"),
        ]
    );

    // A task the project gains afterwards, copied on its own, follows the project's copy too.
    std::fs::write(
        root.join("tasks/rule-scope/gamma.md"),
        "---\ntitle: Gamma\nstatus: todo\nproject: rule-scope\n---\nbody\n",
    )
    .expect("a later task");
    let alone = ok(
        &sandbox,
        &[
            "task",
            "copy",
            "authoring:rule-scope/gamma",
            "--to",
            "authoring",
            "--json",
        ],
    );
    assert_eq!(
        reported(&alone),
        vec![(
            "authoring:rule-scope/gamma".to_owned(),
            json!("authoring:rule-scope-2/gamma"),
            "created".to_owned()
        )]
    );
    assert_eq!(
        shown(&sandbox, "task", "authoring:rule-scope-2/gamma")["project"],
        json!("rule-scope-2")
    );
}

#[test]
fn tasks_copied_together_beside_themselves_depend_on_each_others_copies() {
    // With no copy of their project to follow, the copies stay in it; what moves is the edge,
    // which names the other copy rather than the task it was copied from.
    let sandbox = Sandbox::new();
    let root = project_scoped_plans(&sandbox);

    let copied = ok(
        &sandbox,
        &[
            "task",
            "copy",
            "authoring:rule-scope/alpha",
            "authoring:rule-scope/beta",
            "--to",
            "authoring",
            "--json",
        ],
    );
    assert_eq!(
        reported(&copied)
            .into_iter()
            .map(|(_, destination, _)| destination)
            .collect::<Vec<_>>(),
        vec![
            json!("authoring:rule-scope/alpha-2"),
            json!("authoring:rule-scope/beta-2")
        ]
    );
    let dependencies: Value = serde_json::from_str(&ok(
        &sandbox,
        &["task", "deps", "authoring:rule-scope/alpha-2", "--json"],
    ))
    .expect("task dependencies emit JSON");
    assert_eq!(
        dependencies["items"],
        json!([{
            "from": {"id": "authoring:rule-scope/alpha-2", "kind": "task"},
            "to": {"id": "authoring:rule-scope/beta-2", "kind": "task"},
            "kind": "blocks"
        }]),
        "{dependencies:#}"
    );
    assert!(
        std::fs::read_to_string(root.join("tasks/rule-scope/alpha.md"))
            .expect("the original")
            .contains("depends_on: [rule-scope/beta]"),
        "the task copied from keeps its own edge"
    );
}

#[test]
fn a_project_copied_into_another_folder_files_its_tasks_under_the_project_it_landed_as() {
    // The destination already holds a project of that name, so the copy lands beside it as
    // `rule-scope-2`, and each task has to follow it there rather than into the other one.
    let sandbox = Sandbox::new();
    project_scoped_plans(&sandbox);
    let notes = sandbox.subdirectory(NOTES);
    std::fs::create_dir_all(notes.join("projects")).expect("the destination's projects");
    std::fs::write(
        notes.join("projects/rule-scope.md"),
        "---\ntitle: Someone else's\nstatus: todo\n---\nbody\n",
    )
    .expect("the project already there");

    let copied = ok(
        &sandbox,
        &[
            "project",
            "copy",
            "authoring:rule-scope",
            "--to",
            NOTES,
            "--json",
        ],
    );
    assert_eq!(
        reported(&copied)
            .into_iter()
            .map(|(_, destination, action)| (destination, action))
            .collect::<Vec<_>>(),
        vec![
            (json!("notes:rule-scope-2"), "created".to_owned()),
            (json!("notes:rule-scope-2/alpha"), "created".to_owned()),
            (json!("notes:rule-scope-2/beta"), "created".to_owned()),
        ]
    );
    assert_eq!(
        files(&notes.join("tasks"))
            .into_iter()
            .map(|(path, _)| path)
            .collect::<Vec<_>>(),
        vec![
            notes.join("tasks/rule-scope-2/alpha.md"),
            notes.join("tasks/rule-scope-2/beta.md"),
        ]
    );
    let dependencies: Value = serde_json::from_str(&ok(
        &sandbox,
        &["task", "deps", "notes:rule-scope-2/alpha", "--json"],
    ))
    .expect("task dependencies emit JSON");
    assert_eq!(
        dependencies["items"],
        json!([{
            "from": {"id": "notes:rule-scope-2/alpha", "kind": "task"},
            "to": {"id": "notes:rule-scope-2/beta", "kind": "task"},
            "kind": "blocks"
        }]),
        "{dependencies:#}"
    );
}

/// Every file under `root`, with its bytes, in a stable order.
///
/// What a destination folder holds is exactly these, so two of them compared equal is a
/// destination nothing wrote to — byte for byte, a person's own edit included.
fn files(root: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(&folder).expect("a readable folder") {
            let path = entry.expect("a folder entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let bytes = std::fs::read(&path).expect("a readable file");
                found.push((path, bytes));
            }
        }
    }
    found.sort();
    found
}

/// A Markdown project of four tasks copied whole into [`NOTES`], then authored the way a
/// write-back authors its shadow: every item the destination holds records the destination
/// id it landed on at `onetaskgraph.origin` — except `T-1`, which records none.
///
/// `T-2` depends on `T-3`, and `T-4` on `T-1`. Answers the source root.
fn shadowed(sandbox: &Sandbox) -> std::path::PathBuf {
    let root = sandbox.subdirectory("remote");
    sandbox.project_document(&document(&json!({
        "remote": {"plugin": "local-md", "config": {
            "root": root,
            "status_mapping": {"todo": "todo", "doing": "in-progress", "done": "done"},
        }},
        NOTES: {"plugin": "local-md", "config": empty_folder(sandbox, NOTES)},
    })));
    let author = |origins: bool| {
        let origin = |id: &str| {
            if origins && id != "T-1" {
                format!("\nmetadata: {{onetaskgraph.origin: \"notes:{id}\"}}")
            } else {
                String::new()
            }
        };
        for (kind, id, front) in [
            ("projects", "P-1", "title: Engine\nstatus: doing".to_owned()),
            (
                "tasks",
                "T-1",
                "title: Alpha\nstatus: todo\nproject: P-1".to_owned(),
            ),
            (
                "tasks",
                "T-2",
                "title: Beta\nstatus: todo\nproject: P-1\ndepends_on: [T-3]".to_owned(),
            ),
            (
                "tasks",
                "T-3",
                "title: Gamma\nstatus: todo\nproject: P-1".to_owned(),
            ),
            (
                "tasks",
                "T-4",
                "title: Delta\nstatus: todo\nproject: P-1\ndepends_on: [T-1]".to_owned(),
            ),
        ] {
            let path = root.join(kind).join(format!("{id}.md"));
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("the folder");
            std::fs::write(path, format!("---\n{front}{}\n---\nbody\n", origin(id)))
                .expect("the document");
        }
    };
    author(false);
    ok(
        sandbox,
        &["project", "copy", "remote:P-1", "--to", NOTES, "--json"],
    );
    author(true);
    root
}

#[test]
fn a_member_copy_carries_the_project_and_exactly_the_members_it_names() {
    let sandbox = Sandbox::new();
    let root = shadowed(&sandbox);
    let notes = sandbox.project().join(NOTES);

    // The person working in the destination edits a task this copy is not told about.
    let edited = notes.join("tasks/T-3.md");
    let text = std::fs::read_to_string(&edited).expect("the copied task");
    std::fs::write(
        &edited,
        text.replace("title: Gamma", "title: Gamma, as a person left it"),
    )
    .expect("the person's edit");
    // At the source, one named member changes, one is new, and one member is gone — which a
    // whole copy would report orphaned.
    let beta = root.join("tasks/T-2.md");
    let text = std::fs::read_to_string(&beta).expect("the source task");
    std::fs::write(&beta, text.replace("status: todo", "status: doing")).expect("the change");
    std::fs::write(
        root.join("tasks/T-5.md"),
        "---\ntitle: Epsilon\nstatus: todo\nproject: P-1\n---\nnew work\n",
    )
    .expect("a new task");
    std::fs::remove_file(root.join("tasks/T-4.md")).expect("the source drops a task");
    let unnamed = |files: Vec<(std::path::PathBuf, Vec<u8>)>| {
        files
            .into_iter()
            .filter(|(path, _)| {
                ["T-1.md", "T-3.md", "T-4.md"]
                    .iter()
                    .any(|name| path.ends_with(format!("tasks/{name}")))
            })
            .collect::<Vec<_>>()
    };
    let before = unnamed(files(&notes));
    assert_eq!(
        before.len(),
        3,
        "the destination holds every unnamed member"
    );

    let copied = ok(
        &sandbox,
        &[
            "project",
            "copy",
            "remote:P-1",
            "--to",
            NOTES,
            "--member",
            "remote:T-5",
            "--member",
            "remote:T-2",
            "--json",
        ],
    );
    // The project first, then each named member in the order it was named — not the order
    // the source lists them in — and nothing orphaned, though `T-4` is gone at the source.
    assert_eq!(
        reported(&copied),
        vec![
            (
                "remote:P-1".to_owned(),
                json!("notes:P-1"),
                "unchanged".to_owned()
            ),
            (
                "remote:T-5".to_owned(),
                json!("notes:T-5"),
                "created".to_owned()
            ),
            (
                "remote:T-2".to_owned(),
                json!("notes:T-2"),
                "updated".to_owned()
            ),
        ]
    );

    assert_eq!(
        shown(&sandbox, "task", "notes:T-5")["project"],
        json!("P-1"),
        "a named member with no counterpart is created, filed under the project's"
    );
    assert_eq!(
        shown(&sandbox, "task", "notes:T-2")["status"]["category"],
        json!("in-progress")
    );
    let dependencies: Value =
        serde_json::from_str(&ok(&sandbox, &["task", "deps", "notes:T-2", "--json"]))
            .expect("task dependencies emit JSON");
    assert_eq!(
        dependencies["items"]
            .as_array()
            .expect("dependency items")
            .iter()
            .map(|edge| edge["to"]["id"].clone())
            .collect::<Vec<_>>(),
        vec![json!("notes:T-3")],
        "an edge to a member the copy does not carry names the destination id that member \
         records, not the id it has at its source: {dependencies:#}"
    );
    assert_eq!(
        unnamed(files(&notes)),
        before,
        "every member the copy was not told about is byte-for-byte what it was"
    );
}

#[test]
fn a_member_copy_it_cannot_finish_is_refused_before_it_writes_anything() {
    let sandbox = Sandbox::new();
    let root = shadowed(&sandbox);
    let notes = sandbox.project().join(NOTES);
    // Both a named member and the project differ from the destination, so a copy that wrote
    // before it refused would leave a mark.
    for (path, from, to) in [
        ("tasks/T-2.md", "status: todo", "status: doing"),
        ("projects/P-1.md", "title: Engine", "title: Engine, renamed"),
    ] {
        let path = root.join(path);
        let text = std::fs::read_to_string(&path).expect("the source item");
        std::fs::write(&path, text.replace(from, to)).expect("the change");
    }
    let before = files(&notes);

    for (member, named) in [
        ("remote:T-9", "remote:T-9 is not a task of remote:P-1"),
        ("notes:T-1", "notes:T-1 is not a task of remote:P-1"),
    ] {
        let said = refused(
            &sandbox,
            &[
                "project",
                "copy",
                "remote:P-1",
                "--to",
                NOTES,
                "--member",
                "remote:T-2",
                "--member",
                member,
            ],
            1,
        );
        assert!(said.contains(named) && said.contains("next:"), "{said}");
        assert_eq!(
            files(&notes),
            before,
            "a refused member copy wrote something"
        );
    }

    let said = refused(
        &sandbox,
        &[
            "project",
            "copy",
            "remote:P-1",
            "--to",
            NOTES,
            "--member",
            "remote:T-2",
            "--member",
            "remote:T-4",
        ],
        1,
    );
    assert!(
        said.contains("remote:T-4 depends on remote:T-1")
            && said.contains("records no origin in notes")
            && said.contains("next:"),
        "{said}"
    );
    assert_eq!(
        files(&notes),
        before,
        "a refused member copy wrote something"
    );

    let said = refused(
        &sandbox,
        &[
            "project",
            "copy",
            "remote:P-1",
            "--to",
            NOTES,
            "--member",
            "remote:T-2",
            "--no-tasks",
        ],
        2,
    );
    assert!(said.contains("--no-tasks"), "{said}");
    assert_eq!(files(&notes), before);
}

/// [`shadowed`], then changed at the source the way a write-back changes it between two
/// member copies: the project renamed, `T-2` moved to `doing` and made the deliverer of a
/// ticket the destination keeps, and a new task `T-5` — while the destination holds a task
/// filed under the project that the source no longer has, which a whole copy reports
/// orphaned. Answers the source root.
fn shadowed_and_changed(sandbox: &Sandbox) -> std::path::PathBuf {
    let root = shadowed(sandbox);
    let notes = sandbox.project().join(NOTES);
    for (path, from, to) in [
        ("projects/P-1.md", "title: Engine", "title: Engine, renamed"),
        (
            "tasks/T-2.md",
            "status: todo",
            "status: doing\ndelivers: [\"notes:TICKET\"]",
        ),
    ] {
        let path = root.join(path);
        let text = std::fs::read_to_string(&path).expect("the source item");
        std::fs::write(&path, text.replace(from, to)).expect("the change");
    }
    std::fs::write(
        root.join("tasks/T-5.md"),
        "---\ntitle: Epsilon\nstatus: todo\nproject: P-1\n---\nnew work\n",
    )
    .expect("a new task");
    std::fs::write(
        notes.join("tasks/TICKET.md"),
        "---\ntitle: The ticket the plan delivers\nstatus: todo\n---\nfiled by a person\n",
    )
    .expect("the ticket");
    std::fs::write(
        notes.join("tasks/GONE.md"),
        "---\ntitle: Gone at the source\nstatus: todo\nproject: P-1\n\
         metadata: {onetaskgraph.origin: \"remote:T-9\"}\n---\nleft behind\n",
    )
    .expect("an orphan");
    root
}

#[test]
fn a_members_only_copy_carries_the_named_members_and_leaves_the_project_alone() {
    let member_copy = |only: bool| {
        let sandbox = Sandbox::new();
        shadowed_and_changed(&sandbox);
        let mut arguments = vec![
            "project",
            "copy",
            "remote:P-1",
            "--to",
            NOTES,
            "--member",
            "remote:T-5",
            "--member",
            "remote:T-2",
            "--json",
        ];
        if only {
            arguments.push("--members-only");
        }
        let notes = sandbox.project().join(NOTES);
        let before = files(&notes);
        if only {
            let source = sandbox.project().join("remote");
            let source_before = files(&source);
            let mut preview = arguments.clone();
            preview.push("--dry-run");
            let preview: Value =
                serde_json::from_str(&ok(&sandbox, &preview)).expect("preview JSON");
            assert_eq!(preview["items"].as_array().expect("preview items").len(), 2);
            assert_eq!(
                files(&source),
                source_before,
                "dry-run leaves source links unchanged"
            );
            assert_eq!(
                files(&notes),
                before,
                "dry-run leaves the destination unchanged"
            );
        }
        let report: Value =
            serde_json::from_str(&ok(&sandbox, &arguments)).expect("a copy emits JSON");
        (sandbox, before, report)
    };
    let (_, _, members) = member_copy(false);
    let (sandbox, before, only) = member_copy(true);
    let notes = sandbox.project().join(NOTES);

    // The tasks, their `via` and what they delivered are exactly what the same copy with
    // `--member` alone reports — less the project, which it neither compares nor reports.
    let items = members["items"]
        .as_array()
        .expect("a copy report carries items");
    assert_eq!(items[0]["source"], json!("remote:P-1"), "{members:#}");
    assert_eq!(items[0]["action"], json!("updated"), "{members:#}");
    assert_eq!(only["items"], json!(items[1..]), "{only:#}");
    assert_eq!(only["delivered"], members["delivered"], "{only:#}");
    assert_eq!(
        reported(&only.to_string()),
        vec![
            (
                "remote:T-5".to_owned(),
                json!("notes:T-5"),
                "created".to_owned()
            ),
            (
                "remote:T-2".to_owned(),
                json!("notes:T-2"),
                "updated".to_owned()
            ),
        ],
        "nothing is reported orphaned: {only:#}"
    );
    assert_eq!(only["items"][1]["via"], json!("origin"), "{only:#}");
    assert_eq!(
        only["delivered"][0]["ticket"],
        json!("notes:TICKET"),
        "{only:#}"
    );
    assert_eq!(
        shown(&sandbox, "task", "notes:TICKET")["status"]["category"],
        json!("in-progress"),
        "the ticket the copied member delivers is kept in step"
    );

    assert_eq!(
        shown(&sandbox, "task", "notes:T-5")["project"],
        json!("P-1"),
        "a named member with no counterpart is created under the project already there"
    );
    let dependencies: Value =
        serde_json::from_str(&ok(&sandbox, &["task", "deps", "notes:T-2", "--json"]))
            .expect("task dependencies emit JSON");
    assert_eq!(
        dependencies["items"]
            .as_array()
            .expect("dependency items")
            .iter()
            .map(|edge| edge["to"]["id"].clone())
            .collect::<Vec<_>>(),
        vec![json!("notes:T-3")],
        "an edge to an unnamed member resolves as a member copy resolves it: {dependencies:#}"
    );
    let untouched = |files: Vec<(std::path::PathBuf, Vec<u8>)>| {
        files
            .into_iter()
            .filter(|(path, _)| {
                path.ends_with("projects/P-1.md")
                    || ["T-1.md", "T-3.md", "T-4.md", "GONE.md"]
                        .iter()
                        .any(|name| path.ends_with(format!("tasks/{name}")))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(untouched(before.clone()).len(), 5);
    assert_eq!(
        untouched(files(&notes)),
        untouched(before),
        "the project, the unnamed members and the orphan are byte-for-byte what they were"
    );
}

#[test]
fn a_members_only_copy_of_a_project_the_destination_lacks_is_refused_before_any_write() {
    let sandbox = Sandbox::new();
    let root = shadowed(&sandbox);
    let notes = sandbox.project().join(NOTES);
    std::fs::write(
        root.join("projects/P-2.md"),
        "---\ntitle: Not yet copied\nstatus: doing\n---\nnew plan\n",
    )
    .expect("a project");
    std::fs::write(
        root.join("tasks/T-6.md"),
        "---\ntitle: Zeta\nstatus: todo\nproject: P-2\n---\nnew work\n",
    )
    .expect("its task");
    let before = files(&notes);

    let output = sandbox
        .command()
        .args([
            "project",
            "copy",
            "remote:P-2",
            "--to",
            NOTES,
            "--member",
            "remote:T-6",
            "--members-only",
            "--json",
        ])
        .assert()
        .code(1)
        .get_output()
        .clone();
    let failure: Value = serde_json::from_slice(&output.stdout).expect("a failure document");
    assert_eq!(
        failure["failure"]["kind"], "no-project-counterpart",
        "{failure:#}"
    );

    let said = refused(
        &sandbox,
        &[
            "project",
            "copy",
            "remote:P-2",
            "--to",
            NOTES,
            "--member",
            "remote:T-6",
            "--members-only",
        ],
        1,
    );
    assert!(
        said.contains("remote:P-2 has no counterpart in notes")
            && said.contains("`onetaskgraph project copy remote:P-2 --to notes`")
            && said.contains("next:"),
        "{said}"
    );
    assert_eq!(
        files(&notes),
        before,
        "a refused members-only copy wrote something"
    );

    let said = refused(
        &sandbox,
        &[
            "project",
            "copy",
            "remote:P-1",
            "--to",
            NOTES,
            "--members-only",
        ],
        2,
    );
    assert!(said.contains("--member"), "{said}");
    assert_eq!(files(&notes), before);
}

#[test]
fn a_copy_that_cannot_run_at_all_exits_non_zero_with_a_suggested_next_action() {
    let sandbox = Sandbox::new();
    folders(&sandbox);

    for (arguments, expected) in [
        (
            vec!["task", "copy", "remote:absent", "--to", NOTES],
            "no item with the id remote:absent",
        ),
        (
            vec!["task", "copy", "remote:ENG-1", "--to", "nowhere"],
            "no source named \"nowhere\" is configured",
        ),
        (
            vec!["task", "copy", "ENG-1", "--to", NOTES],
            "is not a qualified id",
        ),
        (
            vec!["task", "copy", "remote:ENG-1", "--to", "NOT A NAME"],
            "--to NOT A NAME",
        ),
    ] {
        let said = refused(&sandbox, &arguments, 1);
        assert!(said.contains(expected), "{arguments:?}: {said}");
        assert!(said.contains("next:"), "{arguments:?}: {said}");
    }
}

/// A folder holding one project and two tasks in it, the second blocking the first.
///
/// The shape a plan is authored in: `A` cannot start until `B` is done, and both are part
/// of one project. Copying it is what needs the far end of that edge — an item the same
/// run is creating — to be findable at the destination.
fn plans_with_a_dependency(sandbox: &Sandbox) -> std::path::PathBuf {
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("projects")).unwrap();
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    std::fs::write(
        root.join("projects/P-1.md"),
        "---\ntitle: Published roadmap\nstatus: Doing\n---\nThe permanent plan\n",
    )
    .unwrap();
    std::fs::write(
        root.join("tasks/A.md"),
        "---\ntitle: First step\nstatus: Todo\nproject: P-1\n\
         depends_on: [B]\n---\ndo this after B\n",
    )
    .unwrap();
    std::fs::write(
        root.join("tasks/B.md"),
        "---\ntitle: Second step\nstatus: Todo\nproject: P-1\n---\nthen this\n",
    )
    .unwrap();
    root
}

#[test]
fn a_copy_resolves_a_dependency_on_an_item_it_created_in_the_same_run() {
    // The defect: three runs of one project copy each created some items and then refused,
    // naming "GitHub dependency item <node-id> was not found" — an item that same run had
    // just created. GitHub's board read is eventually consistent, so the far end of an edge
    // written moments after its creation was routinely absent from the read that looked it
    // up. The board this runs against never shows the item most recently filed on it, which
    // is that hazard with the timing taken out of it.
    let sandbox = Sandbox::new();
    plans_with_a_dependency(&sandbox);
    sandbox.project_document(&document(&json!({
        "plans": {"plugin":"local-md","config":{
            "root": sandbox.subdirectory("plans"),
            "status_mapping": {"Todo":"todo","Doing":"in-progress","Shipped":"done"}}},
        "board": {"plugin":"github-projects",
                  "config": github_projects_reading_one_item_behind(&sandbox)}
    })));

    let output = run(
        &sandbox,
        &["project", "copy", "plans:P-1", "--to", "board", "--json"],
    );
    let said = stderr(&output);
    assert!(
        !said.contains("was not found"),
        "no item this run created is reported as missing: {said}"
    );
    assert_eq!(output.status.code(), Some(0), "{said}");

    let landed = reported(&stdout(&output));
    assert_eq!(
        landed
            .iter()
            .map(|(source, _, action)| (source.as_str(), action.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("plans:P-1", "created"),
            ("plans:A", "created"),
            ("plans:B", "created"),
        ]
    );

    // The edge is really there, read back through the binary's own dependency verb, and it
    // names the destination's item rather than the id it had at its source.
    let first = landed[1].1.as_str().expect("a created task id");
    let second = landed[2].1.as_str().expect("a created task id");
    let edges = ok(&sandbox, &["task", "deps", first]);
    assert!(
        edges.contains(second),
        "{first} depends on {second} at the destination:\n{edges}"
    );
    assert!(
        !edges.contains("plans:B"),
        "the far end is the destination's own item, not the id it had at its source:\n{edges}"
    );
}

#[test]
fn a_copy_that_cannot_finish_leaves_the_board_as_it_found_it() {
    // A copy is either complete or it never happened. Half of one has to be run again, and
    // the re-run is the mutation burst that trips GitHub's secondary rate limiter — which
    // then refuses even reads for the next fifty minutes. So the copy undoes the items it
    // created and the retry starts from the board it started from.
    //
    // The board here fails the first field write onto an item it has already filed: the
    // issue exists and is on the board when the refusal arrives, which is exactly the state
    // that used to be left behind.
    let sandbox = Sandbox::new();
    plans_with_a_dependency(&sandbox);
    sandbox.project_document(&document(&json!({
        "plans": {"plugin":"local-md","config":{
            "root": sandbox.subdirectory("plans"),
            "status_mapping": {"Todo":"todo","Doing":"in-progress","Shipped":"done"}}},
        "board": {"plugin":"github-projects",
                  "config": github_projects_failing_a_field_write_once(&sandbox)}
    })));

    let said = refused(
        &sandbox,
        &["project", "copy", "plans:P-1", "--to", "board"],
        1,
    );
    assert!(
        said.contains("Something went wrong while executing your query"),
        "the failure GitHub reported is what the caller is told: {said}"
    );
    assert!(
        !said.contains("could not be undone"),
        "this board takes its items back, so the copy must not report otherwise: {said}"
    );

    // Nothing of that copy is on the board: not the project written first, and not the
    // task whose creation landed before the refusal.
    let projects = ok(&sandbox, &["project", "list", "--source", "board"]);
    assert!(
        !projects.contains("Published roadmap"),
        "the destination holds none of that copy's items:\n{projects}"
    );
    let tasks = ok(&sandbox, &["task", "list", "--source", "board"]);
    for title in ["First step", "Second step"] {
        assert!(
            !tasks.contains(title),
            "the destination holds none of that copy's items:\n{tasks}"
        );
    }

    // And the retry is a clean one: the failure is spent, so the same copy now completes.
    let again = ok(
        &sandbox,
        &["project", "copy", "plans:P-1", "--to", "board", "--json"],
    );
    assert_eq!(
        reported(&again)
            .iter()
            .map(|(source, _, action)| (source.as_str(), action.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("plans:P-1", "created"),
            ("plans:A", "created"),
            ("plans:B", "created"),
        ]
    );
}

#[test]
fn a_copy_into_linear_that_cannot_finish_leaves_the_workspace_as_it_found_it() {
    // The same rule as the board above, against the other hosted destination this
    // repository ships: a copy is either complete or it never happened. Linear could not
    // take a project back until `projectDelete` was pinned, so a project copy that failed
    // part way left the project it had created behind — which is the state this asserts
    // is gone.
    //
    // The workspace here fails the relation between two issues it has already created, so
    // the refusal arrives with the project and both of its tasks landed: every kind of
    // item this copy can create is there to be taken back.
    let sandbox = Sandbox::new();
    plans_with_a_dependency(&sandbox);
    sandbox.project_document(&document(&json!({
        "plans": {"plugin":"local-md","config":{
            "root": sandbox.subdirectory("plans"),
            "status_mapping": {"Todo":"todo","Doing":"in-progress","Shipped":"done"}}},
        "work": {"plugin":"linear","config":linear_failing_a_relation_write_once(&sandbox)}
    })));

    let said = refused(
        &sandbox,
        &["project", "copy", "plans:P-1", "--to", "work"],
        1,
    );
    assert!(
        said.contains(LINEAR_REFUSED_WRITE),
        "the failure Linear reported is what the caller is told: {said}"
    );
    assert!(
        !said.contains("could not be undone"),
        "this workspace takes its items back, so the copy must not report otherwise: {said}"
    );

    // Nothing of that copy is in the workspace: not the project written first, and not
    // either task whose creation landed before the refusal.
    let projects = ok(&sandbox, &["project", "list", "--source", "work"]);
    assert!(
        !projects.contains("Published roadmap"),
        "the destination holds none of that copy's items:\n{projects}"
    );
    let tasks = ok(&sandbox, &["task", "list", "--source", "work"]);
    for title in ["First step", "Second step"] {
        assert!(
            !tasks.contains(title),
            "the destination holds none of that copy's items:\n{tasks}"
        );
    }

    // And the retry is a clean one: the failure is spent, so the same copy now completes.
    let again = ok(
        &sandbox,
        &["project", "copy", "plans:P-1", "--to", "work", "--json"],
    );
    assert_eq!(
        reported(&again)
            .iter()
            .map(|(source, _, action)| (source.as_str(), action.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("plans:P-1", "created"),
            ("plans:A", "created"),
            ("plans:B", "created"),
        ]
    );
}

#[test]
fn a_cleanup_that_also_fails_reports_the_write_that_failed_rather_than_the_tidy_up() {
    // Filing an item on a board is several calls, so a failure after the first leaves an
    // issue this run created and nobody asked for — which the source takes back. GitHub can
    // refuse that removal too, and what the caller is owed then is *why the copy stopped*.
    // The tidy-up's own failure is about an item they never asked to exist; reporting it
    // instead would leave them reading a deletion error for a copy they made.
    //
    // This board refuses the field write and then refuses the source's removal, so both
    // failures are real and the copy has to choose which one to say.
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    std::fs::write(
        root.join("tasks/A.md"),
        "---\ntitle: First step\nstatus: Doing\n---\ndo this first\n",
    )
    .unwrap();
    sandbox.project_document(&document(&json!({
        "plans": {"plugin":"local-md","config":{
            "root": root, "status_mapping": {"Doing":"in-progress"}}},
        "board": {"plugin":"github-projects",
                  "config": github_projects_failing_a_field_write_and_its_cleanup(&sandbox)}
    })));

    let said = refused(&sandbox, &["task", "copy", "plans:A", "--to", "board"], 1);
    assert!(
        said.contains("updateProjectV2ItemFieldValue"),
        "the failure that stopped the copy is what the caller is told: {said}"
    );
    assert!(
        !said.contains("deleteIssue"),
        "and not the failure of the tidy-up that followed it: {said}"
    );

    // The source's own removal was refused, and the copy's undo — which journalled the issue
    // when it was created — took it back on its own attempt, so the board holds nothing of the
    // failed copy, and the plain retry files exactly one.
    let listed = ok(&sandbox, &["task", "list", "--source", "board"]);
    assert_eq!(
        listed.matches("First step").count(),
        0,
        "the copy's undo took back the item the source's removal could not: {listed}"
    );
    let again = ok(
        &sandbox,
        &["task", "copy", "plans:A", "--to", "board", "--json"],
    );
    assert_eq!(reported(&again)[0].2, "created", "{again}");
    let listed = ok(&sandbox, &["task", "list", "--source", "board"]);
    assert_eq!(
        listed.matches("First step").count(),
        1,
        "and one plan is one issue rather than two: {listed}"
    );
}

#[test]
fn a_creation_whose_filing_read_and_cleanup_both_fail_still_reports_the_read() {
    // The earlier half of the same sequence: `createIssue` lands, the read of the board item
    // it filed does not, and the removal that would take the created issue back is refused as
    // well.
    // The caller is told why the copy stopped — an issue they never asked to exist failing
    // to be removed is not something they can act on, and reporting it would replace the
    // reason with a consequence.
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("plans");
    std::fs::create_dir_all(root.join("tasks")).unwrap();
    std::fs::write(
        root.join("tasks/A.md"),
        "---\ntitle: First step\nstatus: Doing\n---\ndo this first\n",
    )
    .unwrap();
    sandbox.project_document(&document(&json!({
        "plans": {"plugin":"local-md","config":{
            "root": root, "status_mapping": {"Doing":"in-progress"}}},
        "board": {"plugin":"github-projects",
                  "config": github_projects_failing_to_read_a_filing_and_its_cleanup(&sandbox)}
    })));

    let said = refused(&sandbox, &["task", "copy", "plans:A", "--to", "board"], 1);
    assert!(
        said.contains("status:fieldValueByName(name:$statusName)"),
        "the failure that stopped the copy is what the caller is told: {said}"
    );
    assert!(
        !said.contains("deleteIssue"),
        "and not the failure of the tidy-up that followed it: {said}"
    );

    // The issue never reached the board, so nothing there answers for this plan — and the
    // retry, with both failures spent, files exactly one.
    let listed = ok(&sandbox, &["task", "list", "--source", "board"]);
    assert_eq!(listed.matches("First step").count(), 0, "{listed}");
    let again = ok(
        &sandbox,
        &["task", "copy", "plans:A", "--to", "board", "--json"],
    );
    assert_eq!(reported(&again)[0].2, "created", "{again}");
    let listed = ok(&sandbox, &["task", "list", "--source", "board"]);
    assert_eq!(listed.matches("First step").count(), 1, "{listed}");
}

/// The document-bearing destination the document copy journeys copy into.
const STORE: &str = "store";

/// Every row whose source holds documents; the rest assert the refusal below.
///
/// The copy *round trip* out of every one of these rows — created, read back, and matched
/// rather than duplicated on a second copy — needs a destination that outlives one
/// invocation, so it lives in `document_store.rs` beside the peer that provides one for
/// any source. What stays here is the pair of refusals, which write nothing and so need no
/// destination to read back, and the round trip out of the one row whose own plugin is a
/// destination that outlives an invocation.
fn documentary_rows() -> impl Iterator<Item = &'static crate::fixtures::Row> {
    ROWS.iter()
        .filter(|row| row.declared().documents.is_native())
}

#[test]
fn a_document_copy_into_a_source_that_has_none_is_refused_naming_it_and_its_plugin() {
    // Refused from the declaration rather than from a failed write, so nothing is read
    // first — the same shape the write-support refusal already has.
    for row in documentary_rows() {
        let sandbox = Sandbox::new();
        sandbox.project_document(&row.document_with_documentless(&sandbox, NOTES));

        let complaint = refused(
            &sandbox,
            &["document", "copy", &qualified(SOURCE, "D-1"), "--to", NOTES],
            1,
        );
        assert!(
            complaint.contains(NOTES) && complaint.contains("in-memory"),
            "{}: the refusal names the source and its plugin:\n{complaint}",
            row.name
        );
        assert!(
            complaint.contains("has no documents"),
            "{}: and says what is wrong with it:\n{complaint}",
            row.name
        );
    }
}

#[test]
fn a_project_copy_carrying_its_documents_into_a_source_that_has_none_is_refused_before_any_read() {
    for row in documentary_rows() {
        let sandbox = Sandbox::new();
        sandbox.project_document(&row.document_with_documentless(&sandbox, NOTES));
        // A project that does not exist: refused for the destination's documents rather than
        // as an id naming nothing, so the plan was never read.
        let complaint = refused(
            &sandbox,
            &[
                "project",
                "copy",
                &qualified(SOURCE, "NO-SUCH-PROJECT"),
                "--documents",
                "--to",
                NOTES,
            ],
            1,
        );
        assert!(
            complaint.contains(NOTES) && complaint.contains("has no documents"),
            "{}: the refusal names the source and what is wrong with it:\n{complaint}",
            row.name
        );
        assert!(
            !complaint.contains("NO-SUCH-PROJECT"),
            "{}: and nothing of the plan was read to find it missing:\n{complaint}",
            row.name
        );
    }
}

#[test]
fn a_project_copy_carrying_its_documents_and_naming_members_is_refused_as_an_invocation() {
    let sandbox = Sandbox::new();
    sandbox.project_document(&ROWS[0].document_with_documentless(&sandbox, NOTES));
    let complaint = refused(
        &sandbox,
        &[
            "project",
            "copy",
            &qualified(SOURCE, "P-1"),
            "--documents",
            "--member",
            &qualified(SOURCE, "T-1"),
            "--to",
            NOTES,
        ],
        2,
    );
    assert!(
        complaint.contains("--documents") && complaint.contains("--member"),
        "the refusal names both flags:\n{complaint}"
    );
}

#[test]
fn a_document_copy_out_of_a_source_that_has_none_is_refused_naming_it_and_its_plugin() {
    for row in ROWS
        .iter()
        .filter(|row| !row.declared().documents.is_native())
    {
        let sandbox = Sandbox::new();
        sandbox.project_document(&row.document_with_store(&sandbox, STORE));

        let complaint = refused(
            &sandbox,
            &["document", "copy", &qualified(SOURCE, "D-1"), "--to", STORE],
            1,
        );
        assert!(
            complaint.contains(SOURCE) && complaint.contains(row.plugin),
            "{}: the refusal names the source and its plugin:\n{complaint}",
            row.name
        );
        assert!(
            complaint.contains("has no documents"),
            "{}: and says what is wrong with it:\n{complaint}",
            row.name
        );
    }
}

/// The Markdown folder these document journeys read out of, at one boundary or the other.
///
/// Both sources are the same plugin, and both go behind the boundary under test: a copy is
/// a read and a write, so putting only one side over the pipe would leave half the seam
/// driven by the in-process source.
fn markdown_pair(sandbox: &Sandbox, boundary: SourceBoundary) -> String {
    document(&json!({
        SOURCE: boundary.source("local-md", crate::fixtures::local_md_config(sandbox)),
        NOTES: boundary.source("local-md", empty_folder(sandbox, NOTES)),
    }))
}

/// Where the Markdown folder `name` holds the entity `id` of kind `verb`.
fn markdown_path(sandbox: &Sandbox, name: &str, verb: &str, id: &str) -> String {
    let path = sandbox
        .subdirectory(name)
        .join(format!("{verb}s"))
        .join(format!("{id}.md"));
    std::fs::canonicalize(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .to_string_lossy()
        .into_owned()
}

#[test]
fn a_document_copies_into_a_folder_of_markdown_and_the_next_invocation_reads_it_all_back() {
    // A folder of Markdown outlives the invocation that wrote it, so this is the whole
    // round trip through the command line a user types: list, show, copy, and then a
    // *separate* run that reads back what landed. Driven at both boundaries, because a
    // plugin a process away must answer exactly what the in-process one does.
    for boundary in SOURCE_BOUNDARIES {
        let sandbox = Sandbox::new();
        sandbox.project_document(&markdown_pair(&sandbox, boundary));

        let listing = ok(&sandbox, &["document", "list", "--source", SOURCE]);
        for id in ["D-1", "D-2", "D-3"] {
            assert!(
                listing.contains(&qualified(SOURCE, id)),
                "{boundary:?}: the folder lists {id}:\n{listing}"
            );
        }
        assert!(
            listing.contains("Alpha design") && listing.contains("Loose note"),
            "{boundary:?}: a document list carries each title:\n{listing}"
        );

        // Shown, and where each of the three kinds is is the path of the file behind it.
        for (verb, id) in [("document", "D-1"), ("task", "T-1"), ("project", "P-1")] {
            let shown = ok(&sandbox, &[verb, "show", &qualified(SOURCE, id), "--json"]);
            let response: Value = serde_json::from_str(&shown).expect("a show emits JSON");
            assert_eq!(
                response["items"][0]["item"]["location"],
                json!({"path": markdown_path(&sandbox, "local-md", verb, id)}),
                "{boundary:?}: `{verb} show {id}` reports the file behind it:\n{shown}"
            );
        }

        let held = shown(&sandbox, "document", &qualified(SOURCE, "D-1"));

        let created = reported(&ok(
            &sandbox,
            &[
                "document",
                "copy",
                &qualified(SOURCE, "D-1"),
                "--to",
                NOTES,
                "--json",
            ],
        ));
        assert_eq!(
            created,
            vec![(
                qualified(SOURCE, "D-1"),
                json!(qualified(NOTES, "D-1")),
                "created".to_owned()
            )],
            "{boundary:?}"
        );
        // One file, under `documents/` and nowhere else.
        assert!(
            sandbox
                .subdirectory(NOTES)
                .join("documents/D-1.md")
                .is_file(),
            "{boundary:?}: the copy landed as one file under documents/"
        );

        // And a *later* invocation reads back every field the copy carried, with its JSON
        // types intact.
        let landed = shown(&sandbox, "document", &qualified(NOTES, "D-1"));
        for field in ["title", "content", "labels", "project", "repositories"] {
            assert_eq!(
                landed[field], held[field],
                "{boundary:?}: the folder holds {field} as the source reported it"
            );
        }
        for key in ["onepipeline.turn_budget", "caller.flags"] {
            assert_eq!(
                landed["metadata"][key], held["metadata"][key],
                "{boundary:?}: the folder holds the metadata key {key} with its JSON type intact"
            );
        }
        assert_eq!(
            landed["metadata"]["onetaskgraph.origin"],
            json!(qualified(SOURCE, "D-1")),
            "{boundary:?}: and the origin the copy recorded"
        );

        // The three a copy never writes, and so the only three a reader finds different:
        // the location is this folder's own file, and the URL and the times are absent
        // because this destination has none of its own to report.
        assert_eq!(
            landed["location"],
            json!({"path": markdown_path(&sandbox, NOTES, "document", "D-1")}),
            "{boundary:?}: the destination reports where *it* holds the document"
        );
        assert_ne!(
            landed["location"], held["location"],
            "{boundary:?}: which is not where the source held it"
        );
        for own in ["url", "created_at", "updated_at"] {
            assert_eq!(
                landed[own],
                json!(null),
                "{boundary:?}: {own} is the destination's own and was never written"
            );
        }

        // A second copy updates the one already there rather than adding a duplicate.
        let again = reported(&ok(
            &sandbox,
            &[
                "document",
                "copy",
                &qualified(SOURCE, "D-1"),
                "--to",
                NOTES,
                "--json",
            ],
        ));
        assert_eq!(
            again[0].1,
            json!(qualified(NOTES, "D-1")),
            "{boundary:?}: the second copy found the first one's document"
        );
        assert!(
            matches!(again[0].2.as_str(), "updated" | "unchanged"),
            "{boundary:?}: a second copy is not a second create: {:?}",
            again[0]
        );
        let listed = ok(&sandbox, &["document", "list", "--source", NOTES]);
        assert_eq!(
            listed
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count(),
            1,
            "{boundary:?}: exactly one where there was one before:\n{listed}"
        );
    }
}

/// The three Markdown folders either reference topology below is built out of.
///
/// A `local-md` root is the destination this journey needs: it persists between
/// invocations, holds all three record kinds, is writable, and reports `Location::Path` —
/// so a rewrite from one root's paths to another's is directly observable through a
/// *later* command, which is what makes this a journey rather than an assertion about a
/// report a process printed and then exited.
///
/// The document is written by [`plan_naming`] afterwards rather than here, because what it
/// has to name is what the source itself reports, and that is a canonical absolute path
/// under a temporary tree nothing can spell in advance.
fn plan_stores(sandbox: &Sandbox) {
    let root = sandbox.subdirectory("authoring");
    for (kind, id, front, body) in [
        (
            "projects",
            "P-1",
            "title: The plan\nstatus: Todo",
            "the plan",
        ),
        (
            "tasks",
            "A",
            "title: Alpha\nstatus: Todo\nproject: P-1",
            "the first task",
        ),
        (
            "tasks",
            "B",
            "title: Beta\nstatus: Todo\nproject: P-1",
            "the second task",
        ),
    ] {
        let path = root.join(kind).join(format!("{id}.md"));
        std::fs::create_dir_all(path.parent().expect("a fixture parent")).expect("the folder");
        std::fs::write(path, format!("---\n{front}\n---\n{body}\n")).expect("the Markdown");
    }
    sandbox.project_document(&document(&json!({
        "authoring": {"plugin": "local-md", "config": {
            "root": root, "status_mapping": {"todo": "todo"},
        }},
        "staging": {"plugin": "local-md", "config": empty_folder(sandbox, "staging")},
        "board": {"plugin": "local-md", "config": empty_folder(sandbox, "board")},
    })));
}

/// The design document the plan ends with, in the shape the artifact this exists for
/// really has: a table of the planned tasks, one row apiece, whose last column is a bare
/// absolute path inside backticks.
///
/// The last line is the whole-reference guard: the same path with a further suffix names a
/// different file, and must come through byte-for-byte however the rest of the table is
/// rewritten.
///
/// Answers with the body as the source *reports* it, which is the file's own text without
/// its closing newline — a folder of Markdown holds the body in the file and trims that,
/// so comparing against the text written here would be comparing against something no
/// reader ever sees.
fn plan_naming(sandbox: &Sandbox) -> String {
    let content = format!(
        "## Planned tasks\n\n\
         | Task | Where |\n\
         | --- | --- |\n\
         | Alpha | `{alpha}` |\n\
         | Beta | `{beta}` |\n\n\
         The backup at `{alpha}.bak` is not the task.",
        alpha = markdown_path(sandbox, "authoring", "task", "A"),
        beta = markdown_path(sandbox, "authoring", "task", "B"),
    );
    let path = sandbox.subdirectory("authoring").join("documents/D-1.md");
    std::fs::create_dir_all(path.parent().expect("a fixture parent")).expect("the folder");
    std::fs::write(
        &path,
        format!(
            "---\ntitle: Design review\nproject: P-1\n\
             metadata: {{caller.flags: [true, null]}}\n---\n{content}\n"
        ),
    )
    .expect("the authored document");
    content
}

/// The body one source holds for a document, read back by a later invocation.
fn body(sandbox: &Sandbox, id: &str) -> String {
    shown(sandbox, "document", id)["content"]
        .as_str()
        .expect("a document carries a body")
        .to_owned()
}

/// The three figures a `--json` copy reports, as a comparable triple.
///
/// `Value::Null` where a figure is **absent**, which is what a figure of zero is on the
/// wire: a copy that recognised nothing writes no key at all, so machine output that never
/// carried these figures is exactly what such a copy still emits.
fn references(rendered: &str) -> (Value, Value, Value) {
    let report: Value = serde_json::from_str(rendered).expect("a copy emits JSON");
    (
        report["references_rewritten"].clone(),
        report["references_unresolved"].clone(),
        report["references_ambiguous"].clone(),
    )
}

/// The one line a copy's ordinary summary output says about references.
fn reference_line(rendered: &str) -> String {
    rendered
        .lines()
        .find(|line| line.starts_with("references:"))
        .unwrap_or_else(|| panic!("a copy says what it did to references:\n{rendered}"))
        .to_owned()
}

// llmlint: ignore-block[expensive_tests_stay_behind_their_own_edge] No service, no
// credential, no container: three `local-md` roots under the test's own temporary tree,
// about a fifth of a second each. AGENTS.md requires every journey this repository owes
// to drive the binary from this one suite, whose table check-journey-matrix.sh
// reconciles against the registry.
#[test]
fn a_copied_document_names_the_destinations_own_records_across_a_one_level_fan_out() {
    // The fan-out the two keys resolve: the project and its tasks are copied out of
    // `authoring` into *both* other stores, and the document travels to `board` by way of
    // `staging`. So `staging`'s tasks and `board`'s tasks each record `authoring:…` and
    // neither holds the other's id — the correspondence exists only through the one
    // predecessor they share, which is the only thing the second key buys.
    let sandbox = Sandbox::new();
    plan_stores(&sandbox);
    let authored = plan_naming(&sandbox);

    ok(
        &sandbox,
        &["project", "copy", "authoring:P-1", "--to", "staging"],
    );
    let onto_staging = ok(
        &sandbox,
        &[
            "document",
            "copy",
            "authoring:D-1",
            "--to",
            "staging",
            "--json",
        ],
    );
    assert_eq!(
        references(&onto_staging),
        (json!(2), Value::Null, Value::Null),
        "the first hop rewrites both rows, and the two figures with nothing to say are \
         absent rather than nought: {onto_staging}"
    );
    ok(
        &sandbox,
        &["project", "copy", "authoring:P-1", "--to", "board"],
    );

    // A dry run reads everything, writes nothing, and reports what it would have done.
    let planned = ok(
        &sandbox,
        &[
            "document",
            "copy",
            "staging:D-1",
            "--to",
            "board",
            "--dry-run",
            "--json",
        ],
    );
    assert_eq!(
        references(&planned),
        (json!(2), Value::Null, Value::Null),
        "a dry run reports the figures it would have made"
    );
    assert!(
        !sandbox
            .subdirectory("board")
            .join("documents/D-1.md")
            .is_file(),
        "a dry run writes nothing"
    );

    let copied = ok(
        &sandbox,
        &["document", "copy", "staging:D-1", "--to", "board"],
    );
    assert_eq!(
        reference_line(&copied),
        "references: 2 rewritten, 0 unresolved (0 ambiguous)",
        "the same three figures reach the ordinary summary output:\n{copied}"
    );

    // Read back by a *separate* invocation: every row of the table names the board's own
    // file, so a reader of the copy can reach what it names.
    let landed = body(&sandbox, "board:D-1");
    assert_eq!(
        landed,
        format!(
            "## Planned tasks\n\n\
             | Task | Where |\n\
             | --- | --- |\n\
             | Alpha | `{alpha}` |\n\
             | Beta | `{beta}` |\n\n\
             The backup at `{authored_alpha}.bak` is not the task.",
            alpha = markdown_path(&sandbox, "board", "task", "A"),
            beta = markdown_path(&sandbox, "board", "task", "B"),
            authored_alpha = markdown_path(&sandbox, "authoring", "task", "A"),
        ),
        "the backup path is a longer location-like string and is left byte-for-byte;\n\
         the authored body was:\n{authored}"
    );

    // Nothing else about the document moved.
    let held = shown(&sandbox, "document", "board:D-1");
    assert_eq!(held["title"], json!("Design review"));
    assert_eq!(held["metadata"]["caller.flags"], json!([true, null]));
    assert_eq!(
        held["metadata"]["onetaskgraph.origin"],
        json!("staging:D-1")
    );

    // A correct reference is never rewritten into something else.
    let again = ok(
        &sandbox,
        &["document", "copy", "staging:D-1", "--to", "board", "--json"],
    );
    assert_eq!(
        reported(&again),
        vec![(
            "staging:D-1".to_owned(),
            json!("board:D-1"),
            "unchanged".to_owned()
        )]
    );
    assert_eq!(body(&sandbox, "board:D-1"), landed);
}

#[test]
fn a_copied_document_leaves_a_two_hop_chain_byte_for_byte_and_says_it_was_unresolved() {
    // The chain the two keys cannot reach: the records travel `authoring` → `staging` →
    // `board`, so the board keys them by `staging:…` and `authoring:…` is gone — every hop
    // overwrites the one origin there is. The document is copied to the board directly out
    // of `authoring`, where the records were authored and so record no origin at all.
    // Disjoint key sets, permanently.
    let sandbox = Sandbox::new();
    plan_stores(&sandbox);
    let authored = plan_naming(&sandbox);

    ok(
        &sandbox,
        &["project", "copy", "authoring:P-1", "--to", "staging"],
    );
    ok(
        &sandbox,
        &["project", "copy", "staging:P-1", "--to", "board"],
    );

    let copied = ok(
        &sandbox,
        &["document", "copy", "authoring:D-1", "--to", "board"],
    );
    assert_eq!(
        reference_line(&copied),
        "references: 0 rewritten, 2 unresolved (0 ambiguous)",
        "a history the two keys cannot prove is counted, never guessed at:\n{copied}"
    );
    assert_eq!(
        body(&sandbox, "board:D-1"),
        authored,
        "and the text comes through byte-for-byte as it was"
    );

    // The board really does hold its own record for both tasks — the copy declined a
    // correspondence it could not prove rather than one that was not there.
    for id in ["A", "B"] {
        assert_eq!(
            shown(&sandbox, "task", &format!("board:{id}"))["metadata"]["onetaskgraph.origin"],
            json!(format!("staging:{id}")),
        );
    }
}
// llmlint: ignore-end[expensive_tests_stay_behind_their_own_edge]

/// A plan in the folder `plans` whose design document summarises its budgets and links
/// out to the owning task's `## Budgets` section, beside `destination` as `dest`.
///
/// The link carries a `#fragment` after the task's location, which is the reference this
/// journey is about; the bare path in backticks beside it is the reference every copy
/// already rewrote, kept so one copy proves both.
fn budget_summary_beside(sandbox: &Sandbox, destination: Value) {
    let root = sandbox.subdirectory("plans");
    for (kind, id, front, body) in [
        (
            "projects",
            "P-1",
            "title: The plan\nstatus: todo",
            "the plan",
        ),
        (
            "tasks",
            "A",
            "title: Alpha\nstatus: todo\nproject: P-1",
            "## Budgets\n\nTwelve turns.",
        ),
    ] {
        let path = root.join(kind).join(format!("{id}.md"));
        std::fs::create_dir_all(path.parent().expect("a fixture parent")).expect("the folder");
        std::fs::write(path, format!("---\n{front}\n---\n{body}\n")).expect("the Markdown");
    }
    let alpha = markdown_path(sandbox, "plans", "task", "A");
    let documents = root.join("documents");
    std::fs::create_dir_all(&documents).expect("the folder");
    std::fs::write(
        documents.join("D-1.md"),
        format!(
            "---\ntitle: Design\nproject: P-1\n---\n## Budgets\n\n\
             | Task | Detail |\n| --- | --- |\n| Alpha | [t1]({alpha}#budgets) |\n\n\
             Alpha itself is `{alpha}`.\n"
        ),
    )
    .expect("the design document");
    sandbox.project_document(&document(&json!({
        "plans": {"plugin": "local-md", "config": empty_folder(sandbox, "plans")},
        "dest": destination,
    })));
}

// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No service and no credential: a folder of Markdown and the loopback stand-ins this suite already drives for both hosted destinations, a few seconds in all. AGENTS.md puts a journey crossing more than one plugin in this suite.
#[test]
fn a_reference_carrying_a_fragment_lands_on_the_copied_tasks_destination_location() {
    // A design document's budget summary links to each owning task's `## Budgets` section.
    // Copied after its project, every destination has to receive the link pointing at its
    // *own* record for the task with the fragment still on it — a link left naming the
    // authoring checkout's file is dead on the board a plan is reviewed from.
    for plugin in ["local-md", "github-projects", "linear"] {
        let sandbox = Sandbox::new();
        let config = match plugin {
            "local-md" => empty_folder(&sandbox, "dest"),
            "github-projects" => github_projects_with_board(&sandbox).0,
            _ => linear_empty_workspace(&sandbox),
        };
        budget_summary_beside(&sandbox, json!({"plugin": plugin, "config": config}));

        let project = ok(
            &sandbox,
            &["project", "copy", "plans:P-1", "--to", "dest", "--json"],
        );
        let alpha_there = reported(&project)
            .into_iter()
            .find(|(source, _, _)| source == "plans:A")
            .unwrap_or_else(|| panic!("{plugin}: the task was copied: {project}"))
            .1;
        let alpha_there = alpha_there.as_str().expect("a qualified id");
        let location = shown(&sandbox, "task", alpha_there)["location"].clone();
        let there = location["path"]
            .as_str()
            .or_else(|| location["url"].as_str())
            .unwrap_or_else(|| panic!("{plugin}: the copied task says where it is: {location}"))
            .to_owned();
        let here = markdown_path(&sandbox, "plans", "task", "A");
        assert_ne!(there, here, "{plugin}");

        let copied = ok(
            &sandbox,
            &["document", "copy", "plans:D-1", "--to", "dest", "--json"],
        );
        assert_eq!(
            references(&copied),
            (json!(2), Value::Null, Value::Null),
            "{plugin}: the fragment link and the bare path are both counted rewritten: {copied}"
        );
        let landed = reported(&copied)[0].1.clone();
        let landed = landed.as_str().expect("a qualified id");

        // Read back by a separate invocation, from the destination itself.
        let authored = body(&sandbox, "plans:D-1");
        assert!(
            authored.contains(&format!("[t1]({here}#budgets)")),
            "{authored}"
        );
        // The copy sends the content as composed, predicting nothing of what a destination
        // stores, and this loopback Linear stores it as it is sent. The section link is in the
        // destination's own section form (README "Section links"): a folder of Markdown's path
        // relative to the linking file, GitHub's `user-content-` anchor, Linear's heading link
        // naming the id its editor stored the heading under.
        let landed_body = body(&sandbox, landed);
        let link = match plugin {
            "local-md" => "../tasks/A.md#budgets".to_owned(),
            "github-projects" => format!("{there}#user-content-budgets"),
            _ => {
                let start = landed_body
                    .find(&format!("[t1]({there}#heading-budgets-"))
                    .unwrap_or_else(|| panic!("a Linear heading link: {landed_body}"));
                let id8 = &landed_body[start..]
                    .split_once("#heading-budgets-")
                    .unwrap()
                    .1[..8];
                assert!(id8.chars().all(|c| c.is_ascii_hexdigit()), "{landed_body}");
                format!("{there}#heading-budgets-{id8}")
            }
        };
        let expected = authored
            .replace(&format!("{here}#budgets"), &link)
            .replace(&here, &there);
        assert_eq!(
            landed_body, expected,
            "{plugin}: the link names the destination's task, its heading in the destination's \
             form, and nothing else moved"
        );
    }
}

/// One `linear` source at `boundary`, carrying the credential name across the pipe.
///
/// `SourceBoundary::source` cannot do this for every plugin and must not try: §3.1 clears
/// a spawned plugin's environment, so a hosted source sees only the credentials its own
/// configuration *names*, and a source with no credential names none. This one has one.
fn linear_at(boundary: SourceBoundary, config: Value) -> Value {
    match boundary {
        SourceBoundary::Direct => json!({"plugin": "linear", "config": config}),
        SourceBoundary::Subprocess => json!({
            "plugin": "subprocess",
            "config": {
                "command": onetaskgraph_e2e_support::source_binary(),
                "secrets": ["LINEAR_API_KEY"],
                "settings": {"kind": "linear", "config": config},
            },
        }),
    }
}

#[test]
fn a_document_copies_into_a_linear_workspace_and_the_next_invocation_reads_it_all_back() {
    // The whole round trip against Linear's own document type, through the command line a
    // user types: list, show, copy, and then a *separate* run that reads back what landed.
    // The responder holds its workspace in this process, so a destination written by one
    // invocation really is still there for the next one — which is what makes this a round
    // trip rather than an assertion about what a copy would have written.
    //
    // Driven at both boundaries, because a plugin a process away must answer exactly what
    // the in-process one does, and the credential has to cross that pipe for it to.
    for boundary in SOURCE_BOUNDARIES {
        let sandbox = Sandbox::new();
        // A standalone document copy preserves its project. That project must already
        // exist at the destination for Linear's team-scoped listing to reach the copy.
        let mut destination = crate::fixtures::dataset();
        destination["documents"] = json!([]);
        let (destination, _) = crate::fixtures::linear_workspace(&sandbox, destination);
        sandbox.project_document(&document(&json!({
            SOURCE: linear_at(boundary, linear_block(&sandbox)),
            NOTES: linear_at(boundary, destination),
        })));

        let listing = ok(&sandbox, &["document", "list", "--source", SOURCE]);
        for id in ["D-1", "D-2", "D-3"] {
            assert!(
                listing.contains(&qualified(SOURCE, id)),
                "{boundary:?}: the workspace lists {id}:\n{listing}"
            );
        }
        assert!(
            listing.contains("Alpha design") && listing.contains("Loose note"),
            "{boundary:?}: a document list carries each title:\n{listing}"
        );

        // Shown, and where each of the three kinds is is a link a reader can open — never
        // a path, which is what a source over a remote service has none of.
        for (verb, id) in [("document", "D-1"), ("task", "T-1"), ("project", "P-1")] {
            let held = shown(&sandbox, verb, &qualified(SOURCE, id));
            let location = &held["location"];
            assert!(
                location["url"].as_str().is_some_and(|url| !url.is_empty()),
                "{boundary:?}: `{verb} show {id}` reports a link:\n{location}"
            );
            assert!(
                location.get("path").is_none(),
                "{boundary:?}: and only a link:\n{location}"
            );
        }

        let held = shown(&sandbox, "document", &qualified(SOURCE, "D-1"));

        let created = reported(&ok(
            &sandbox,
            &[
                "document",
                "copy",
                &qualified(SOURCE, "D-1"),
                "--to",
                NOTES,
                "--json",
            ],
        ));
        assert_eq!(created.len(), 1, "{boundary:?}: one document, one write");
        assert_eq!(created[0].0, qualified(SOURCE, "D-1"), "{boundary:?}");
        assert_eq!(created[0].2, "created", "{boundary:?}");
        let landed_id = created[0].1.as_str().expect("a destination id").to_owned();

        // And a *later* invocation reads back every field the copy carried, out of this
        // source's own trailing slot, with its JSON types intact.
        let landed = shown(&sandbox, "document", &landed_id);
        for field in ["title", "content", "project", "repositories"] {
            assert_eq!(
                landed[field], held[field],
                "{boundary:?}: the workspace holds {field} as the source reported it"
            );
        }
        for key in ["onepipeline.turn_budget", "caller.flags"] {
            assert_eq!(
                landed["metadata"][key], held["metadata"][key],
                "{boundary:?}: and the metadata key {key} with its JSON type intact"
            );
        }
        assert_eq!(
            landed["metadata"]["onetaskgraph.origin"],
            json!(qualified(SOURCE, "D-1")),
            "{boundary:?}: and the origin the copy recorded"
        );
        // The visible body is the text a person wrote: the slot the metadata above came
        // out of is not in it.
        assert!(
            !landed["content"]
                .as_str()
                .expect("a body")
                .contains("onetaskgraph.metadata"),
            "{boundary:?}: the slot is taken off the visible body:\n{}",
            landed["content"]
        );
        // Where the destination holds it is the destination's own page, not the source's.
        assert!(
            landed["location"]["url"]
                .as_str()
                .is_some_and(|url| !url.is_empty()),
            "{boundary:?}: the destination says where *it* holds the document"
        );
        assert_ne!(
            landed["location"], held["location"],
            "{boundary:?}: which is not where the source held it"
        );

        // A second copy updates the one already there rather than adding a duplicate.
        let again = reported(&ok(
            &sandbox,
            &[
                "document",
                "copy",
                &qualified(SOURCE, "D-1"),
                "--to",
                NOTES,
                "--json",
            ],
        ));
        assert_eq!(
            again[0].1,
            json!(landed_id),
            "{boundary:?}: the second copy found the first one's document"
        );
        assert!(
            matches!(again[0].2.as_str(), "updated" | "unchanged"),
            "{boundary:?}: a second copy is not a second create: {:?}",
            again[0]
        );
        let listed = ok(&sandbox, &["document", "list", "--source", NOTES]);
        assert_eq!(
            listed
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count(),
            1,
            "{boundary:?}: exactly one where there was one before:\n{listed}"
        );
    }
}

#[test]
fn a_copy_by_id_beside_a_status_refuses_an_id_it_cannot_read_and_writes_nothing() {
    let sandbox = Sandbox::new();
    let plan = sandbox.subdirectory("plan");
    std::fs::create_dir_all(plan.join("tasks")).expect("the task folder");
    std::fs::write(
        plan.join("tasks/proposal.md"),
        "---\ntitle: A proposal\nstatus: backlog\n---\nAsked for.\n",
    )
    .expect("a task");
    // A title that opens a YAML sequence it never closes: the folder cannot read this task.
    std::fs::write(
        plan.join("tasks/broken.md"),
        "---\ntitle: [unclosed\nstatus: backlog\n---\nAsked for.\n",
    )
    .expect("an unreadable task");
    let notes = sandbox.subdirectory(NOTES);
    std::fs::create_dir_all(&notes).expect("the destination folder");
    sandbox.project_document(&document(&json!({
        "plan": {"plugin": "local-md", "config": {"root": plan}},
        NOTES: {"plugin": "local-md", "config": {"root": notes}},
        // A folder nothing created, so this source cannot start.
        "gone": {"plugin": "local-md", "config": {"root": plan.with_file_name("nowhere")}},
    })));
    // Each id the copy names beside `--status` is read for its status before anything is
    // written, so the readable task named first is not copied when a later one fails.
    for (named, says) in [
        ("gone:T-1", "source gone could not be built"),
        ("plan:missing", "no task with the id plan:missing"),
        ("plan:broken", "broken.md"),
    ] {
        let said = refused(
            &sandbox,
            &[
                "task",
                "copy",
                "plan:proposal",
                named,
                "--status",
                "backlog",
                "--to",
                NOTES,
            ],
            1,
        );
        assert!(said.contains(says), "{named}: {said}");
        assert!(said.contains("next:"), "{named}: a next action: {said}");
        assert!(
            !notes.join("tasks").exists(),
            "{named}: the destination holds nothing: {:?}",
            std::fs::read_dir(&notes).map(|entries| entries.count())
        );
    }
    assert_eq!(
        std::fs::read_to_string(plan.join("tasks/proposal.md")).expect("the task"),
        "---\ntitle: A proposal\nstatus: backlog\n---\nAsked for.\n",
        "the source records no link to a copy that never happened"
    );
}

#[test]
fn a_members_only_copy_refuses_an_unrecorded_edge_before_writing() {
    let sandbox = Sandbox::new();
    shadowed(&sandbox);
    let notes = sandbox.project().join(NOTES);
    let before = files(&notes);
    let said = refused(
        &sandbox,
        &[
            "project",
            "copy",
            "remote:P-1",
            "--to",
            NOTES,
            "--member",
            "remote:T-2",
            "--member",
            "remote:T-4",
            "--members-only",
        ],
        1,
    );
    assert!(
        said.contains("remote:T-4 depends on remote:T-1")
            && said.contains("records no origin in notes"),
        "{said}"
    );
    assert_eq!(files(&notes), before);
}

#[test]
fn status_policy_keeps_destination_decisions_and_creates_with_source_status() {
    for policy in ["source", "preserve-destination"] {
        let sandbox = Sandbox::new();
        let root = folders(&sandbox);
        let args = [
            "task",
            "copy",
            "remote:ENG-1",
            "--to",
            NOTES,
            "--status-policy",
            policy,
        ];
        ok(&sandbox, &args);
        assert_eq!(
            shown(&sandbox, "task", "notes:ENG-1")["status"]["category"],
            "in-progress"
        );
        ok(&sandbox, &["task", "status", "set", "notes:ENG-1", "done"]);
        if policy == "preserve-destination" {
            let before = files(&sandbox.project());
            let mut preview = args.to_vec();
            preview.extend(["--dry-run", "--json"]);
            assert_eq!(reported(&ok(&sandbox, &preview))[0].2, "unchanged");
            assert_eq!(files(&sandbox.project()), before);
        }
        // Keep the source's correspondence written by the first copy while editing its body.
        let path = root.join("tasks/ENG-1.md");
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(
            &path,
            text.replace("status: doing", "status: todo")
                .replace("the body", "the revised body"),
        )
        .unwrap();
        if policy == "preserve-destination" {
            let before = files(&sandbox.project());
            let mut preview = args.to_vec();
            preview.extend(["--dry-run", "--json"]);
            assert_eq!(reported(&ok(&sandbox, &preview))[0].2, "updated");
            assert_eq!(files(&sandbox.project()), before);
        }
        ok(&sandbox, &args);
        let held = shown(&sandbox, "task", "notes:ENG-1");
        assert_eq!(
            held["status"]["category"],
            if policy == "source" { "todo" } else { "done" }
        );
        assert!(
            held["content"]
                .as_str()
                .unwrap()
                .contains("the revised body")
        );
        // Omitting the policy still intentionally carries the source's status.
        ok(&sandbox, &["task", "copy", "remote:ENG-1", "--to", NOTES]);
        assert_eq!(
            shown(&sandbox, "task", "notes:ENG-1")["status"]["category"],
            "todo"
        );
    }
}

#[test]
fn both_copy_verbs_refuse_an_unknown_status_policy_at_parse() {
    let sandbox = Sandbox::new();
    for verb in ["task", "project"] {
        let error = refused(
            &sandbox,
            &[
                verb,
                "copy",
                "remote:one",
                "--to",
                NOTES,
                "--status-policy",
                "guess",
            ],
            2,
        );
        assert!(error.contains("invalid value 'guess'"), "{error}");
        assert!(error.contains("preserve-destination"), "{error}");
    }
}

#[test]
fn status_policy_preserves_items_even_when_the_source_category_has_no_destination_mapping() {
    for kind in ["task", "project"] {
        let sandbox = Sandbox::new();
        let root = sandbox.subdirectory("authored");
        std::fs::create_dir_all(root.join(format!("{kind}s"))).unwrap();
        let path = root.join(format!("{kind}s/A.md"));
        std::fs::write(
            &path,
            "---\ntitle: A step\nstatus: Done\n---\noriginal body\n",
        )
        .unwrap();
        let mut config = linear_empty_workspace(&sandbox);
        config["status_mapping"] = json!({"done":"Shipped"});
        sandbox.project_document(&document(&json!({
            "authored": {"plugin":"local-md","config":{"root":root,"status_mapping":{"Done":"done","Todo":"todo"}}},
            "linear": {"plugin":"linear","config":config},
        })));
        let mut args = vec![kind, "copy", "authored:A", "--to", "linear", "--json"];
        if kind == "project" {
            args.push("--no-tasks");
        }
        let first = reported(&ok(&sandbox, &args));
        let destination = first[0].1.as_str().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(
            &path,
            text.replace("status: Done", "status: Todo")
                .replace("original body", "revised body"),
        )
        .unwrap();
        let mut preserve = args.clone();
        preserve.extend(["--status-policy", "preserve-destination"]);
        ok(&sandbox, &preserve);
        let held = shown(&sandbox, kind, destination);
        assert_eq!(held["status"]["category"], "done", "{held:#}");
        assert_eq!(held["content"], "revised body");
        // Source policy and creates still require the source category's mapping.
        let error = refused(&sandbox, &args, 1);
        assert!(error.contains("status_mapping.todo"), "{error}");
        std::fs::write(
            root.join(format!("{kind}s/B.md")),
            "---\ntitle: Another step\nstatus: Todo\n---\nnew body\n",
        )
        .unwrap();
        preserve[2] = "authored:B";
        let error = refused(&sandbox, &preserve, 1);
        assert!(error.contains("status_mapping.todo"), "{error}");
        assert_eq!(shown(&sandbox, kind, destination), held);
    }
}
