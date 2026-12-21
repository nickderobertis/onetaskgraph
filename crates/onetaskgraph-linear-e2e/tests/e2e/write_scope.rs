//! Which Linear items a source may write — `write_teams` and `write_items` — driven through the
//! binary against the loopback Linear.
//!
//! **`write_teams`.** A source naming one team is refused, before anything is sent, every kind of
//! write that would reach another: changing an issue's fields, status, metadata, content,
//! comments, parent or relations; writing a Linear project's metadata, filing a task, a document
//! or an attachment in a project shared with a team it does not name, changing a document of that
//! project, and creating a workflow state on another team. An issue a person moves to another team
//! after this source wrote it is refused as where it is now. The same writes land in the team it
//! names.
//!
//! **`write_items: own`.** A source writing only its own items adopts a person's issue as a plan
//! and creates the plan's task under it; a person's issue — and the sub-issue they made by hand
//! under the adopted one — is refused every write, nothing sent, while the created task and the
//! adopted issue take every write from a fresh process, and a new issue is filed in a person's
//! Linear project. What it created is told by the item's id: an item copied in under `any` is
//! its own under `own`, and an item Linear chose the id of — a person's, or one this source
//! created by hand under `any` — is refused, however this source wrote to it.

use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{LinearWorkspace, document, linear_workspace_with};
use crate::issue_plans::{
    Plan, REPORT, answered, empty, landed, mapping, mutations_since, native, run, succeeded,
};
use crate::linear_vocabulary::{PROJECT_STATUSES, TEAM_STATES};

/// What a command that had to be refused said: its stderr, and its stdout, where a batch verb
/// answers each entry's refusal.
fn refused(sandbox: &Sandbox, arguments: &[&str]) -> String {
    let output = run(sandbox, arguments);
    assert!(
        !output.status.success(),
        "`onetaskgraph {}` succeeded where it had to be refused\nstdout:\n{}",
        arguments.join(" "),
        stdout(&output)
    );
    format!("{}{}", stderr(&output), stdout(&output))
}

/// A file under the sandbox holding `text`; its path.
fn file(sandbox: &Sandbox, name: &str, text: &str) -> String {
    let path = sandbox.subdirectory("inputs").join(name);
    std::fs::write(&path, text).expect("an input");
    path.to_str().expect("a UTF-8 path").to_owned()
}

/// An issue row in team `team`.
fn issue(id: &str, title: &str, team: &str) -> Value {
    json!({"id": id, "title": title, "content": "As it was.\n",
           "status": {"category": "todo", "name": "Todo"}, "labels": [], "team": team})
}

/// A project row shared with `teams`.
fn project(id: &str, title: &str, teams: &[&str]) -> Value {
    json!({"id": id, "title": title, "content": "",
           "status": {"name": "Planned", "category": "todo"}, "labels": [], "_teams": teams})
}

/// A comment the viewer left on `issue`, as the shared dataset seeds one.
fn comment(id: &str, issue: &str) -> Value {
    json!({"task": issue, "comment": {"id": id, "body": "An earlier word.",
           "created_at": "2026-08-24T00:00:00Z", "updated_at": "2026-08-24T00:00:00Z",
           "author": "fixture-user"}})
}

/// The sandbox's one `linear` source over `config`, with `extra` beside the loopback's own keys.
fn configure(sandbox: &Sandbox, config: &Value, extra: Value) {
    let mut config = config.clone();
    for (key, value) in extra.as_object().expect("an object") {
        config[key] = value.clone();
    }
    sandbox.project_document(&document(&json!({
        "linear": {"plugin": "linear", "config": config},
    })));
}

/// Every write a person can make to the issue `issue` — its fields, status, metadata, content,
/// each verb of its comments starting from `comment`, a relation naming it from `other`, and its
/// parent — as the argument lists that make them.
fn issue_writes(sandbox: &Sandbox, issue: &str, comment: &str, other: &str) -> Vec<Vec<String>> {
    let mut writes = plan_issue_writes(sandbox, issue, comment, other);
    let parent = file(
        sandbox,
        &format!("parent-{issue}.json"),
        &json!({"schema_version": 1, "edges": [{"child": format!("linear:{issue}"),
                                                 "parent": format!("linear:{other}")}]})
        .to_string(),
    );
    writes.push(
        ["task", "parent", "set-many", "--input", &parent]
            .map(str::to_owned)
            .to_vec(),
    );
    writes
}

/// [`issue_writes`] but the parent, which a source holding plans as issues keeps as the plan.
fn plan_issue_writes(
    sandbox: &Sandbox,
    issue: &str,
    comment: &str,
    other: &str,
) -> Vec<Vec<String>> {
    let body = file(sandbox, "content.md", "Rewritten.\n");
    let said = file(sandbox, "comment.md", "A word.\n");
    let issue = format!("linear:{issue}");
    let other = format!("linear:{other}");
    [
        vec!["task", "update", &issue, "--title", "Renamed"],
        vec!["task", "status", "set", &issue, "in-progress"],
        vec!["task", "metadata", "set", &issue, "team.note", "\"noted\""],
        vec!["task", "content", "set", &issue, "--file", &body],
        vec!["task", "comment", "add", &issue, "--body-file", &said],
        vec![
            "task",
            "comment",
            "edit",
            &issue,
            comment,
            "--body-file",
            &said,
        ],
        vec!["task", "comment", "delete", &issue, comment],
        vec!["task", "update", &other, "--depends-on", &issue],
    ]
    .into_iter()
    .map(|arguments| arguments.into_iter().map(str::to_owned).collect())
    .collect()
}

/// Every write that files something in, or changes, the Linear project `project` and its
/// document `document`: its metadata, a task, a document and an attachment filed in it.
fn project_writes(sandbox: &Sandbox, project: &str, document: &str) -> Vec<Vec<String>> {
    let body = file(sandbox, "new.md", "Something new.\n");
    let report = file(sandbox, "report.html", REPORT);
    let linking = file(sandbox, "linking.md", "See [the report](./report.html).\n");
    let qualified = format!("linear:{project}");
    let document = format!("linear:{document}");
    [
        vec![
            "project",
            "metadata",
            "set",
            &qualified,
            "team.note",
            "\"noted\"",
        ],
        vec![
            "task",
            "create",
            "linear",
            "--project",
            project,
            "--title",
            "New",
            "--body-file",
            &body,
        ],
        vec![
            "document",
            "create",
            "linear",
            "--project",
            project,
            "--title",
            "Notes",
            "--body-file",
            &body,
        ],
        vec![
            "document",
            "metadata",
            "set",
            &document,
            "team.note",
            "\"noted\"",
        ],
        vec![
            "task",
            "create",
            "linear",
            "--project",
            project,
            "--title",
            "Evidence",
            "--body-file",
            &linking,
            "--asset",
            &report,
        ],
    ]
    .into_iter()
    .map(|arguments| arguments.into_iter().map(str::to_owned).collect())
    .collect()
}

fn as_strs(arguments: &[String]) -> Vec<&str> {
    arguments.iter().map(String::as_str).collect()
}

/// Refuse every one of `writes`, each naming every one of `naming`, with nothing sent.
fn all_refused(
    sandbox: &Sandbox,
    workspace: &LinearWorkspace,
    writes: &[Vec<String>],
    naming: &[&str],
) {
    for arguments in writes {
        let arguments = as_strs(arguments);
        let from = workspace.served().len();
        let said = refused(sandbox, &arguments);
        for part in naming.iter().chain(&["nothing was sent"]) {
            assert!(
                said.contains(part),
                "`{}` refused without {part:?}:\n{said}",
                arguments.join(" ")
            );
        }
        assert_eq!(
            mutations_since(workspace, from),
            Vec::<String>::new(),
            "`{}` sent a mutation",
            arguments.join(" ")
        );
    }
}

/// Land every one of `writes`.
fn all_landed(sandbox: &Sandbox, writes: &[Vec<String>]) {
    for arguments in writes {
        succeeded(sandbox, &as_strs(arguments));
    }
}

#[test]
fn write_teams_refuses_every_write_reaching_another_team_and_lands_each_in_its_own() {
    let sandbox = Sandbox::new();
    let mut held = empty();
    held["tasks"] = json!([
        issue("I-FIX", "Ours", "FIX"),
        issue("I-FIX2", "Also ours", "FIX"),
        issue("I-OUT", "Theirs", "OUT"),
        issue("I-MOVE", "Ours for now", "FIX"),
    ]);
    held["projects"] = json!([
        project("P-FIX", "Our plan", &["FIX"]),
        project("P-SHARED", "A shared plan", &["FIX", "OUT"]),
    ]);
    held["documents"] = json!([
        {"id": "D-FIX", "title": "Our notes", "content": "Ours.\n", "project": "P-FIX"},
        {"id": "D-SHARED", "title": "Shared notes", "content": "Shared.\n", "project": "P-SHARED"},
    ]);
    held["comments"] = json!([comment("C-FIX", "I-FIX"), comment("C-OUT", "I-OUT")]);
    let (config, workspace) = linear_workspace_with(&sandbox, held, TEAM_STATES, PROJECT_STATUSES);
    workspace.add_team("OUT", "Outside", None, true);
    let scoped = |extra: Value| {
        let mut settings =
            json!({"team": "FIX", "write_teams": ["FIX"], "status_mapping": mapping()});
        for (key, value) in extra.as_object().expect("an object") {
            settings[key] = value.clone();
        }
        configure(&sandbox, &config, settings);
    };
    scoped(json!({}));

    // An issue of another team, every write of it.
    all_refused(
        &sandbox,
        &workspace,
        &issue_writes(&sandbox, "I-OUT", "C-OUT", "I-FIX2"),
        &[
            "I-OUT",
            "is in team OUT",
            "config.write_teams names only FIX",
        ],
    );
    assert_eq!(
        workspace.issue_row("I-OUT").expect("held")["title"],
        "Theirs"
    );

    // A project shared with another team, and its document.
    all_refused(
        &sandbox,
        &workspace,
        &project_writes(&sandbox, "P-SHARED", "D-SHARED"),
        &[
            "P-SHARED",
            "is shared with the teams FIX, OUT, of which OUT is not named",
        ],
    );
    assert!(
        workspace.uploads_named("report.html").is_empty(),
        "no attachment was uploaded for a refused write"
    );

    // A workflow state created on another team.
    configure(
        &sandbox,
        &config,
        json!({"team": "OUT", "write_teams": ["FIX"],
               "status_mapping": {"todo": {"task": "Todo", "project": "Planned"},
                                  "done": {"task": "Shipped", "project": "Completed"}}}),
    );
    all_refused(
        &sandbox,
        &workspace,
        &[["sources", "fields", "linear", "--apply"]
            .map(str::to_owned)
            .to_vec()],
        &["lands in team OUT", "config.write_teams names only FIX"],
    );

    // An issue this source wrote, moved to another team by a person since.
    scoped(json!({}));
    succeeded(
        &sandbox,
        &[
            "task",
            "update",
            "linear:I-MOVE",
            "--title",
            "Before the move",
        ],
    );
    workspace.move_issue_to_team("I-MOVE", "OUT");
    all_refused(
        &sandbox,
        &workspace,
        &[[
            "task",
            "update",
            "linear:I-MOVE",
            "--title",
            "After the move",
        ]
        .map(str::to_owned)
        .to_vec()],
        &["I-MOVE", "is in team OUT"],
    );
    assert_eq!(
        workspace.issue_row("I-MOVE").expect("held")["title"],
        "Before the move"
    );

    // The same writes, every one, in the team the source names.
    all_landed(
        &sandbox,
        &issue_writes(&sandbox, "I-FIX", "C-FIX", "I-FIX2"),
    );
    assert_eq!(
        workspace.issue_row("I-FIX").expect("held")["title"],
        "Renamed"
    );
    all_landed(&sandbox, &project_writes(&sandbox, "P-FIX", "D-FIX"));
    assert_eq!(
        workspace.uploads_named("report.html").len(),
        1,
        "the attachment landed"
    );
    configure(
        &sandbox,
        &config,
        json!({"team": "FIX", "write_teams": ["FIX"],
               "status_mapping": {"todo": {"task": "Todo", "project": "Planned"},
                                  "done": {"task": "Shipped", "project": "Completed"}}}),
    );
    succeeded(&sandbox, &["sources", "fields", "linear", "--apply"]);
    assert!(
        workspace.states().iter().any(|(name, _)| name == "Shipped"),
        "the workflow state was created on the named team"
    );
}

/// The id of the comment `task comment add` of `issue` answered it made.
fn comment_added(sandbox: &Sandbox, issue: &str) -> String {
    let said = file(sandbox, "first.md", "A first word.\n");
    let added = answered(
        sandbox,
        &["task", "comment", "add", issue, "--body-file", &said],
    );
    added["id"]
        .as_str()
        .unwrap_or_else(|| panic!("the comment's id: {added:#}"))
        .to_owned()
}

#[test]
fn write_items_own_refuses_a_persons_issues_and_writes_what_it_created_or_adopted() {
    let mut held = empty();
    held["tasks"] = json!([
        {"id": "I-OWN", "title": "Quarterly import", "content": "Someone's own notes.\n",
         "status": {"category": "todo", "name": "Todo"}, "labels": []},
        {"id": "I-HAND", "title": "A step made by hand", "content": "By hand.\n",
         "status": {"category": "todo", "name": "Todo"}, "labels": [], "_parent": "I-OWN"},
        {"id": "I-PERSON", "title": "Someone's issue", "content": "Theirs.\n",
         "status": {"category": "todo", "name": "Todo"}, "labels": []},
    ]);
    held["comments"] = json!([comment("C-PERSON", "I-PERSON"), comment("C-HAND", "I-HAND")]);
    let plan = Plan::new(held);
    plan.configure(json!({"write_items": "own"}));
    let first = plan.task("Draft the schema", "Write the schema down.\n", &[]);
    let second = plan.task("Build the importer", "Import every row.\n", &[]);

    // Adopting a person's issue is the one write `own` lets reach it.
    let report = plan.copy(&["--into", "linear:I-OWN"]);
    let at = landed(&report);
    assert_eq!(at["notes:launch"], "linear:I-OWN", "{report:#}");
    let (first, second) = (at[&first].clone(), at[&second].clone());
    // A copy of the unchanged plan writes nothing: what tells this source made an item is its id,
    // which changes nothing a copy compares.
    let from = plan.workspace.served().len();
    plan.copy(&[]);
    assert_eq!(mutations_since(&plan.workspace, from), Vec::<String>::new());

    // A person's issue, and the sub-issue they made by hand under the adopted one: every write.
    let naming = [
        "config.write_items is `own`",
        "neither one this source created",
    ];
    for (issue, comment) in [("I-PERSON", "C-PERSON"), ("I-HAND", "C-HAND")] {
        all_refused(
            &plan.sandbox,
            &plan.workspace,
            &plan_issue_writes(&plan.sandbox, issue, comment, native(&first)),
            &[&naming[..], &[issue]].concat(),
        );
    }
    assert_eq!(plan.row("I-HAND")["title"], "A step made by hand");
    assert_eq!(plan.row("I-PERSON")["title"], "Someone's issue");
    // An attachment written into a person's issue is refused before it is uploaded.
    let report = plan.input("report.html", REPORT.as_bytes());
    // Titled as the hand-made sub-issue is, so a copy matching by title lands on it.
    let evidence = plan.task(
        "A step made by hand",
        "See [the report](./report.html).\n",
        &["--asset", &report],
    );
    all_refused(
        &plan.sandbox,
        &plan.workspace,
        &[[
            "task",
            "copy",
            &evidence,
            "--to",
            "linear",
            "--match-by",
            "title",
        ]
        .map(str::to_owned)
        .to_vec()],
        &[&naming[..], &["I-HAND"]].concat(),
    );
    assert!(
        plan.workspace.uploads_named("report.html").is_empty(),
        "nothing was uploaded for a refused write"
    );

    // What this source created takes every write, each from a fresh process; so does the issue
    // it adopted, and an attachment lands on a created task.
    let comment = comment_added(&plan.sandbox, &first);
    all_landed(
        &plan.sandbox,
        &plan_issue_writes(&plan.sandbox, native(&first), &comment, native(&second)),
    );
    assert_eq!(plan.row(native(&first))["title"], "Renamed");
    succeeded(
        &plan.sandbox,
        &[
            "project",
            "metadata",
            "set",
            "linear:I-OWN",
            "team.note",
            "\"noted\"",
        ],
    );
    let landed_at = landed(&answered(
        &plan.sandbox,
        &["task", "copy", &evidence, "--to", "linear", "--recreate"],
    ));
    assert_ne!(
        landed_at[&evidence], "linear:I-HAND",
        "a new issue was created"
    );
    assert_eq!(plan.workspace.uploads_named("report.html").len(), 1);
}

#[test]
fn write_items_own_files_a_new_issue_in_a_persons_project_and_refuses_the_persons_items() {
    let sandbox = Sandbox::new();
    let mut held = empty();
    held["projects"] = json!([project("P-PERSON", "Someone's project", &["FIX"])]);
    held["tasks"] = json!([issue("I-PERSON", "Someone's issue", "FIX")]);
    held["comments"] = json!([comment("C-PERSON", "I-PERSON")]);
    let (config, workspace) = linear_workspace_with(&sandbox, held, TEAM_STATES, PROJECT_STATUSES);
    configure(
        &sandbox,
        &config,
        json!({"team": "FIX", "write_items": "own", "status_mapping": mapping()}),
    );
    let body = file(&sandbox, "new.md", "Something new.\n");
    let created = succeeded(
        &sandbox,
        &[
            "task",
            "create",
            "linear",
            "--project",
            "P-PERSON",
            "--title",
            "New",
            "--body-file",
            &body,
        ],
    )
    .trim()
    .to_owned();
    assert_eq!(
        workspace.issue_row(native(&created)).expect("created")["project"],
        "P-PERSON"
    );
    let other = succeeded(
        &sandbox,
        &[
            "task",
            "create",
            "linear",
            "--project",
            "P-PERSON",
            "--title",
            "Other",
            "--body-file",
            &body,
        ],
    )
    .trim()
    .to_owned();
    // A person's issue, every write of it, its parent among them.
    all_refused(
        &sandbox,
        &workspace,
        &issue_writes(&sandbox, "I-PERSON", "C-PERSON", native(&other)),
        &[
            "I-PERSON",
            "config.write_items is `own`",
            "neither one this source created",
        ],
    );
    // What this source created, every write, each from a fresh process.
    let comment = comment_added(&sandbox, &created);
    all_landed(
        &sandbox,
        &issue_writes(&sandbox, native(&created), &comment, native(&other)),
    );
    assert_eq!(
        workspace.issue_row(native(&created)).expect("held")["title"],
        "Renamed"
    );
    all_refused(
        &sandbox,
        &workspace,
        &[[
            "project",
            "metadata",
            "set",
            "linear:P-PERSON",
            "team.note",
            "\"noted\"",
        ]
        .map(str::to_owned)
        .to_vec()],
        &["Linear project P-PERSON", "config.write_items is `own`"],
    );
}

/// The qualified id a create verb printed.
fn created(sandbox: &Sandbox, arguments: &[&str]) -> String {
    succeeded(sandbox, arguments).trim().to_owned()
}

/// A Linear project, an issue, a second issue and a document in it, each created with its verb
/// from `body`; their qualified ids.
fn create_each(sandbox: &Sandbox, body: &str, prefix: &str) -> (String, String, String, String) {
    let project = created(
        sandbox,
        &[
            "project",
            "create",
            "linear",
            "--id",
            &format!("{prefix}-plan"),
            "--title",
            &format!("{prefix} project"),
            "--body-file",
            body,
        ],
    );
    let [task, other] = ["issue", "other issue"].map(|title| {
        created(
            sandbox,
            &[
                "task",
                "create",
                "linear",
                "--project",
                native(&project),
                "--title",
                &format!("{prefix} {title}"),
                "--body-file",
                body,
            ],
        )
    });
    let notes = created(
        sandbox,
        &[
            "document",
            "create",
            "linear",
            "--project",
            native(&project),
            "--title",
            &format!("{prefix} notes"),
            "--body-file",
            body,
        ],
    );
    (project, task, other, notes)
}

/// The metadata write of a Linear project or a document `item`, as its argument list.
fn metadata_write(kind: &str, item: &str) -> Vec<String> {
    [kind, "metadata", "set", item, "team.note", "\"own\""]
        .map(str::to_owned)
        .to_vec()
}

#[test]
fn write_items_own_tells_what_it_created_by_id_and_refuses_what_it_only_wrote() {
    let mut held = empty();
    held["tasks"] = json!([
        {"id": "I-PERSON", "title": "Someone's issue", "content": "Theirs.\n",
         "status": {"category": "todo", "name": "Todo"}, "labels": []},
    ]);
    held["projects"] = json!([
        {"id": "P-PERSON", "title": "Someone's project", "content": "Theirs.\n",
         "status": {"name": "Planned", "category": "todo"}, "labels": []},
    ]);
    held["documents"] = json!([
        {"id": "D-PERSON", "title": "Someone's notes", "content": "Theirs.\n",
         "project": "P-PERSON"},
    ]);
    held["comments"] = json!([comment("C-PERSON", "I-PERSON")]);
    let plan = Plan::new(held);
    let sandbox = &plan.sandbox;
    let body = file(sandbox, "ours.md", "Ours.\n");
    let any = json!({"plans": "project"});
    plan.configure(any.clone());

    // Under `any`, the default: a plan copied in, each item under the id its origin derives; an
    // issue, a project and a document created by hand, each under an id Linear chose; and a
    // person's issue, project and document each written — none of which makes them this
    // source's.
    let step = plan.task("Draft the schema", "Write the schema down.\n", &[]);
    let design = plan.design();
    let at = landed(&plan.copy(&[]));
    let (copied_plan, copied_step, copied_design) = (
        at["notes:launch"].clone(),
        at[&step].clone(),
        at[&design].clone(),
    );
    let from = plan.workspace.served().len();
    let (by_hand, by_hand_task, _, by_hand_notes) = create_each(sandbox, &body, "Earlier");
    let sent_ids: Vec<Value> = plan.workspace.served()[from..]
        .iter()
        .filter(|(query, _)| query.trim_start().starts_with("mutation"))
        .filter_map(|(_, variables)| variables["input"].get("id").cloned())
        .collect();
    assert_eq!(
        sent_ids,
        Vec::<Value>::new(),
        "under `any` a create by hand names no id, as it always did"
    );
    for arguments in [
        vec![
            "task",
            "update",
            "linear:I-PERSON",
            "--title",
            "Touched under any",
        ],
        vec!["task", "content", "set", "linear:I-PERSON", "--file", &body],
        vec![
            "project",
            "metadata",
            "set",
            "linear:P-PERSON",
            "team.note",
            "\"any\"",
        ],
        vec![
            "document",
            "metadata",
            "set",
            "linear:D-PERSON",
            "team.note",
            "\"any\"",
        ],
    ] {
        succeeded(sandbox, &arguments);
    }

    // Under `own`: an issue, a project and a document created by hand, each under an id this
    // source chose, with nothing added to what it stores.
    let mut own = any;
    own["write_items"] = json!("own");
    plan.configure(own);
    let (project, task, other, notes) = create_each(sandbox, &body, "Ours");
    let stored = plan.row(native(&task));
    assert!(
        !stored.to_string().contains("onetaskgraph"),
        "the created issue holds only what it was given: {stored:#}"
    );

    // Every write of what this source created lands, each from a fresh process — created by
    // hand under `own`, and copied in under `any` alike.
    for (issue, beside) in [(&task, &other), (&copied_step, &task)] {
        let comment = comment_added(sandbox, issue);
        all_landed(
            sandbox,
            &issue_writes(sandbox, native(issue), &comment, native(beside)),
        );
        assert_eq!(plan.row(native(issue))["title"], "Renamed");
    }
    all_landed(
        sandbox,
        &[
            metadata_write("project", &project),
            metadata_write("project", &copied_plan),
            metadata_write("document", &notes),
            metadata_write("document", &copied_design),
        ],
    );
    // A copy of the changed plan rewrites what it made under `any`, onto the same issue.
    std::fs::write(
        plan.file_holding("Write the schema down.").0,
        "---\ntitle: Draft the schema\nstatus: todo\nproject: launch\n---\nWrite it all down.\n",
    )
    .expect("an edit");
    let from = plan.workspace.served().len();
    let report = plan.copy(&[]);
    assert!(
        !mutations_since(&plan.workspace, from).is_empty(),
        "the changed plan was written: {report:#}"
    );
    assert_eq!(landed(&report)[&step], copied_step, "{report:#}");

    // What Linear chose the id of is not this source's, whatever wrote it: a person's issue,
    // project and document, each written under `any`, and what this source created by hand
    // under `any` — every write refused, nothing sent.
    let naming = [
        "config.write_items is `own`",
        "neither one this source created",
    ];
    for (issue, comment) in [("I-PERSON", "C-PERSON"), (native(&by_hand_task), "")] {
        let mut writes = issue_writes(sandbox, issue, comment, native(&task));
        if comment.is_empty() {
            // It holds no comment to edit or delete.
            writes.retain(|arguments| !matches!(arguments[2].as_str(), "edit" | "delete"));
        }
        all_refused(
            sandbox,
            &plan.workspace,
            &writes,
            &[&naming[..], &[issue]].concat(),
        );
    }
    for (kind, item) in [
        ("project", "linear:P-PERSON"),
        ("document", "linear:D-PERSON"),
        ("project", by_hand.as_str()),
        ("document", by_hand_notes.as_str()),
    ] {
        all_refused(
            sandbox,
            &plan.workspace,
            &[metadata_write(kind, item)],
            &[&naming[..], &[native(item)]].concat(),
        );
    }
    assert_eq!(plan.row("I-PERSON")["title"], "Touched under any");
}
