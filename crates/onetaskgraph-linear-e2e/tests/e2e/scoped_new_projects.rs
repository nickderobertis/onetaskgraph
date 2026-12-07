//! What a write needing a new project does to a Linear source, by its `new_projects`, driven
//! through the binary.
//!
//! A plan's follow-up tasks name a repository a folder of Markdown, `board`, routes to a Linear
//! source, `linear`, and are copied to `board`: the routes send them on to Linear. Configured
//! with `project`, the source reuses that project by default — every routed task is filed there
//! and no project is written — and creates one in the team only under `new_projects: create`,
//! reading the whole team so what it made reads back through it. With no `project` the source
//! is team-wide either way. Every journey runs against the loopback Linear of
//! `onetaskgraph_e2e_support::fixtures`, and asserts on what it was sent and what it holds.

use std::path::PathBuf;
use std::process::Output;

use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{LinearWorkspace, document, linear_workspace};
use crate::linear::{held, issue};
use crate::project_create::{outcome, projects_titled, succeeded, tasks_under, titles};

/// The project the Linear source is scoped to, which already holds one issue.
const SCOPE: &str = "LP-SCOPE";
/// Another project of the team, holding one issue of its own.
const OTHER: &str = "LP-OTHER";
/// The plan's own project, whose follow-ups the routes send to Linear.
const BATCH: &str = "Follow-up batch";
/// The follow-up board's counterpart of the plan's project, for the journeys that set one up.
const BOARD_HOME: &str = "Follow-ups on the board";
/// The title of the plan's document filed under its project.
const BRIEF: &str = "The batch's brief";
/// The routed follow-ups' titles.
const ROUTED: [&str; 2] = ["Retire the old queue", "Document the new queue"];

/// How the Linear source is configured, beside the loopback's own keys.
#[derive(Clone, Copy, Debug)]
enum Linear {
    /// `project` set, `new_projects` omitted.
    Scoped,
    /// `project` set and `new_projects: reuse`.
    ScopedReuse,
    /// `project` set and `new_projects: create`.
    ScopedCreate,
    /// `project` set, `new_projects` omitted, and the store's cache on in front of it.
    ScopedCached,
    /// No `project`, `new_projects` omitted.
    Wide,
    /// No `project` and `new_projects: create`.
    WideCreate,
}

impl Linear {
    fn extra(self) -> Value {
        match self {
            Self::Scoped => json!({"project": SCOPE}),
            Self::ScopedCached => json!({"project": SCOPE}),
            Self::ScopedReuse => json!({"project": SCOPE, "new_projects": "reuse"}),
            Self::ScopedCreate => json!({"project": SCOPE, "new_projects": "create"}),
            Self::Wide => json!({}),
            Self::WideCreate => json!({"new_projects": "create"}),
        }
    }
}

struct Journey {
    sandbox: Sandbox,
    workspace: LinearWorkspace,
}

impl Journey {
    /// A plan holding the project `goal` with the two routed follow-ups under it and one task
    /// in no project; a board routing `github.com/widgetco/*` to `linear`; and a Linear team
    /// holding one issue in each of two projects. With `home`, the board already holds the
    /// counterpart of `goal`, which `goal`'s own link names.
    fn new(linear: Linear, home: bool) -> Self {
        let sandbox = Sandbox::new();
        let (config, workspace) = linear_workspace(
            &sandbox,
            held(
                vec![
                    issue("I-SCOPE", "Todo", json!({"project": SCOPE})),
                    issue("I-OTHER", "Todo", json!({"project": OTHER})),
                ],
                vec![project(SCOPE), project(OTHER)],
                vec![
                    linear_document("D-SCOPE", SCOPE, "Kept in the scope."),
                    // Stored in a spelling `sources migrate` rewrites.
                    linear_document(
                        "D-OTHER",
                        OTHER,
                        "Kept elsewhere.\n\n<!-- onetaskgraph.metadata `{\"caller.k\": \"v\"}` -->",
                    ),
                ],
            ),
        );
        let link = if home {
            "\nmetadata: {onetaskgraph.copies: {board: \"board:home\"}}"
        } else {
            ""
        };
        let mut plan = vec![
            (
                "projects/goal.md".to_owned(),
                format!("---\ntitle: {BATCH}\nstatus: todo{link}\n---\nThis batch's work.\n"),
            ),
            (
                "documents/notes.md".to_owned(),
                "---\ntitle: Loose notes\n---\nIn no project.\n".to_owned(),
            ),
            (
                "documents/brief.md".to_owned(),
                format!("---\ntitle: {BRIEF}\nproject: goal\n---\nThe batch's brief.\n"),
            ),
            (
                "tasks/loose.md".to_owned(),
                "---\ntitle: A loose end\nstatus: todo\n---\nIn no project.\n".to_owned(),
            ),
        ];
        for (index, title) in ROUTED.iter().enumerate() {
            plan.push((
                format!("tasks/follow-{index}.md"),
                format!(
                    "---\ntitle: {title}\nstatus: todo\nproject: goal\n\
                     repositories: [github.com/widgetco/api]\n---\nFollow-up {index}.\n"
                ),
            ));
        }
        let plan = folder(&sandbox, "plan", &plan);
        let board = if home {
            vec![(
                "projects/home.md".to_owned(),
                format!(
                    "---\ntitle: {BOARD_HOME}\nstatus: todo\n\
                     metadata: {{onetaskgraph.origin: \"plan:goal\"}}\n---\nThe board's.\n"
                ),
            )]
        } else {
            Vec::new()
        };
        let board = folder(&sandbox, "board", &board);
        let mut linear_config = config;
        for (key, value) in linear.extra().as_object().expect("an object") {
            linear_config[key] = value.clone();
        }
        let mut linear_source = json!({"plugin": "linear", "config": linear_config});
        if matches!(linear, Linear::ScopedCached) {
            linear_source["cache"] = json!({"enabled": true, "dir": sandbox.subdirectory("cache")});
        }
        let mut board = markdown(&board);
        board["routes"] = json!([{"repositories": ["github.com/widgetco/*"], "to": "linear"}]);
        sandbox.project_document(&document(&json!({
            "linear": linear_source,
            "plan": markdown(&plan),
            "board": board,
        })));
        Self { sandbox, workspace }
    }

    fn run(&self, arguments: &[&str]) -> (Output, Vec<(String, Value)>) {
        let from = self.workspace.served_count();
        let output = self.sandbox.command().args(arguments).output().unwrap();
        (output, self.workspace.served_since(from))
    }

    fn ok(&self, arguments: &[&str]) -> (Value, Vec<(String, Value)>) {
        let (output, served) = self.run(arguments);
        (succeeded(arguments, &output), served)
    }

    /// The routed copy of both follow-ups to the board: its report and what Linear was sent.
    fn routed_copy(&self) -> (Value, Vec<(String, Value)>) {
        self.ok(&[
            "--json",
            "task",
            "copy",
            "plan:follow-0",
            "plan:follow-1",
            "--to",
            "board",
        ])
    }

    /// The Linear issue each routed follow-up landed as, by the copy's own report.
    fn landed(report: &Value) -> Vec<String> {
        (0..ROUTED.len())
            .map(|index| {
                let landed = outcome(report, &format!("plan:follow-{index}"));
                let destination = landed["destination"]
                    .as_str()
                    .unwrap_or_else(|| panic!("where it landed: {report:#}"));
                destination
                    .strip_prefix("linear:")
                    .unwrap_or_else(|| panic!("routed to Linear: {report:#}"))
                    .to_owned()
            })
            .collect()
    }

    fn projects_titled(&self, title: &str) -> Vec<Value> {
        projects_titled(&self.sandbox, "linear", title)
    }

    /// The native ids `<verb> list --source linear` answers.
    fn listed(&self, verb: &str) -> Vec<String> {
        let arguments = ["--json", verb, "list", "--source", "linear"];
        let (answer, _) = self.ok(&arguments);
        answer["items"]
            .as_array()
            .expect("a listing")
            .iter()
            .map(|row| {
                let id = row.get("item").unwrap_or(row)["id"]
                    .as_str()
                    .expect("an id");
                id.strip_prefix("linear:").unwrap_or(id).to_owned()
            })
            .collect()
    }
}

/// One Linear document filed under `project`, its stored description `long_form`.
fn linear_document(id: &str, project: &str, long_form: &str) -> Value {
    json!({"id": id, "title": format!("Document {id}"), "content": "", "labels": [],
           "project": project, "_linear_description": long_form})
}

fn project(id: &str) -> Value {
    json!({"id": id, "title": format!("Project {id}"), "content": format!("About {id}."),
           "status": {"category": "in-progress", "name": "Doing"}, "labels": []})
}

fn folder(sandbox: &Sandbox, name: &str, files: &[(String, String)]) -> PathBuf {
    let root = sandbox.subdirectory(name);
    for kind in ["tasks", "projects", "documents"] {
        std::fs::create_dir_all(root.join(kind)).expect("a folder");
    }
    for (relative, text) in files {
        std::fs::write(root.join(relative), text).expect("a file");
    }
    root
}

/// A `local-md` source over `root`, whose status words are the category words.
fn markdown(root: &std::path::Path) -> Value {
    let words: serde_json::Map<String, Value> = [
        "draft",
        "backlog",
        "todo",
        "queued",
        "in-progress",
        "unknown",
        "done",
        "cancelled",
    ]
    .iter()
    .map(|category| ((*category).to_owned(), json!(category)))
    .collect();
    json!({"plugin": "local-md", "config": {"root": root, "status_mapping": words}})
}

fn mutations(served: &[(String, Value)]) -> Vec<&str> {
    served
        .iter()
        .map(|(query, _)| query.as_str())
        .filter(|query| query.trim_start().starts_with("mutation"))
        .collect()
}

/// How many records `served`'s mutations create through the root field `root`, an aliased
/// batch counted by each create in it.
fn creates(served: &[(String, Value)], root: &str) -> usize {
    mutations(served)
        .iter()
        .map(|query| query.matches(&format!("{root}(")).count())
        .sum()
}

/// A copy run again: nothing created anywhere in Linear.
fn creates_nothing_again(journey: &Journey) {
    let (report, served) = journey.routed_copy();
    assert_eq!(
        (
            creates(&served, "issueCreate"),
            creates(&served, "projectCreate")
        ),
        (0, 0),
        "a repeat creates nothing: {report:#}\n{:#?}",
        mutations(&served)
    );
}

/// Under `project` and reuse — `new_projects` omitted or `reuse` — every routed follow-up lands
/// in the scope, no project is created, and a repeat creates nothing.
fn routed_into_the_scope(linear: Linear, home: bool) {
    let journey = Journey::new(linear, home);
    // A dry run and `task locate` take the filing lookup the copy takes, and place each
    // follow-up in Linear writing nothing — neither a counterpart nor a member project.
    let (planned, served) = journey.ok(&[
        "--json",
        "task",
        "copy",
        "plan:follow-0",
        "plan:follow-1",
        "--to",
        "board",
        "--dry-run",
    ]);
    assert!(mutations(&served).is_empty(), "{linear:?}: {served:#?}");
    for index in 0..ROUTED.len() {
        let source = format!("plan:follow-{index}");
        assert_eq!(
            outcome(&planned, &source)["placed"]["destination"],
            "linear",
            "{linear:?}: {planned:#?}"
        );
        let (located, served) = journey.ok(&["--json", "task", "locate", &source, "--to", "board"]);
        assert!(mutations(&served).is_empty(), "{linear:?}: {served:#?}");
        let located = &located["items"][0];
        assert_eq!(located["destination"], "linear", "{linear:?}: {located:#}");
        assert!(located["counterpart"].is_null(), "{linear:?}: {located:#}");
    }

    let (report, served) = journey.routed_copy();
    assert_eq!(
        creates(&served, "projectCreate"),
        0,
        "{linear:?}: no project is written: {:#?}",
        mutations(&served)
    );
    assert_eq!(
        creates(&served, "issueCreate"),
        ROUTED.len(),
        "{linear:?}: {report:#}"
    );
    for id in Journey::landed(&report) {
        assert_eq!(
            journey.workspace.project_of(&id).as_deref(),
            Some(SCOPE),
            "{linear:?}: {id} is filed in the scope: {report:#}"
        );
    }
    // Nothing titled as the plan's project or as the board's home exists in Linear: neither
    // a counterpart nor a member.
    assert!(journey.projects_titled(BATCH).is_empty());
    assert!(journey.projects_titled(BOARD_HOME).is_empty());
    assert_eq!(
        titles(&tasks_under(
            &journey.sandbox,
            "linear",
            &format!("linear:{SCOPE}")
        )),
        {
            let mut expected = vec![
                "Issue I-SCOPE".to_owned(),
                ROUTED[0].to_owned(),
                ROUTED[1].to_owned(),
            ];
            expected.sort();
            expected
        }
    );
    creates_nothing_again(&journey);
}

#[test]
fn a_scoped_source_reuses_its_project_for_routed_follow_ups_by_default_and_under_reuse() {
    for linear in [Linear::Scoped, Linear::ScopedReuse] {
        routed_into_the_scope(linear, false);
    }
}

#[test]
fn a_scoped_source_reuses_its_project_when_the_batch_already_has_a_home_on_the_board() {
    for linear in [Linear::Scoped, Linear::ScopedReuse] {
        routed_into_the_scope(linear, true);
    }
}

#[test]
fn a_scoped_source_behind_the_cache_still_reuses_its_project_for_routed_follow_ups() {
    for home in [false, true] {
        routed_into_the_scope(Linear::ScopedCached, home);
    }
}

#[test]
fn a_scoped_source_under_reuse_keeps_documents_and_migration_to_its_project() {
    for linear in [Linear::Scoped, Linear::ScopedReuse] {
        let journey = Journey::new(linear, false);
        assert_eq!(journey.listed("document"), ["D-SCOPE"], "{linear:?}");
        let (output, _) = journey.run(&["--json", "document", "show", "linear:D-OTHER"]);
        assert_ne!(
            output.status.code(),
            Some(0),
            "{linear:?}: {}",
            stdout(&output)
        );
        let (dry, _) = journey.ok(&["--json", "sources", "migrate", "linear", "--dry-run"]);
        assert!(!dry.to_string().contains("D-OTHER"), "{linear:?}: {dry:#}");
    }
}

#[test]
fn a_scoped_source_under_create_reads_writes_and_migrates_documents_across_the_team() {
    let journey = Journey::new(Linear::ScopedCreate, false);
    let mut listed = journey.listed("document");
    listed.sort();
    assert_eq!(listed, ["D-OTHER", "D-SCOPE"]);
    let (shown, _) = journey.ok(&["--json", "document", "show", "linear:D-OTHER"]);
    assert_eq!(
        shown["items"][0]["item"]["content"], "Kept elsewhere.",
        "{shown:#}"
    );
    let (dry, served) = journey.ok(&["--json", "sources", "migrate", "linear", "--dry-run"]);
    assert!(mutations(&served).is_empty(), "{served:#?}");
    assert!(
        dry["rewritten"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["id"] == "linear:D-OTHER")),
        "migration reaches a document outside `project`: {dry:#}"
    );

    // A document written with no project lands in `project`.
    let (report, _) = journey.ok(&["--json", "document", "copy", "plan:notes", "--to", "linear"]);
    let notes = outcome(&report, "plan:notes")["destination"]
        .as_str()
        .and_then(|id| id.strip_prefix("linear:"))
        .unwrap_or_else(|| panic!("in Linear: {report:#}"))
        .to_owned();
    assert_eq!(
        journey.workspace.document_project(&notes).as_deref(),
        Some(SCOPE)
    );

    // One filed under the plan's project lands under the project the copy creates in the team.
    let (report, _) = journey.ok(&[
        "--json",
        "project",
        "copy",
        "plan:goal",
        "--documents",
        "--to",
        "linear",
    ]);
    let made = journey.projects_titled(BATCH);
    assert_eq!(made.len(), 1, "{made:#?}");
    let made = made[0]["id"].as_str().expect("an id");
    let brief = outcome(&report, "plan:brief")["destination"]
        .as_str()
        .and_then(|id| id.strip_prefix("linear:"))
        .unwrap_or_else(|| panic!("in Linear: {report:#}"))
        .to_owned();
    assert_eq!(
        journey.workspace.document_project(&brief).as_deref(),
        Some(made.strip_prefix("linear:").unwrap_or(made)),
        "{report:#}"
    );
}

#[test]
fn a_scoped_source_under_create_makes_one_counterpart_in_the_team_and_reads_it_back() {
    let journey = Journey::new(Linear::ScopedCreate, false);
    let (report, served) = journey.routed_copy();
    assert_eq!(
        creates(&served, "projectCreate"),
        1,
        "{:#?}",
        mutations(&served)
    );
    let made = journey.projects_titled(BATCH);
    assert_eq!(made.len(), 1, "one counterpart, read back: {made:#?}");
    let made = made[0]["id"].as_str().expect("an id").to_owned();
    let native = made.strip_prefix("linear:").unwrap_or(&made).to_owned();
    for id in Journey::landed(&report) {
        assert_eq!(
            journey.workspace.project_of(&id).as_deref(),
            Some(native.as_str())
        );
    }
    let qualified = format!("linear:{native}");
    assert_eq!(
        titles(&tasks_under(&journey.sandbox, "linear", &qualified)),
        {
            let mut expected: Vec<String> = ROUTED.iter().map(|t| (*t).to_owned()).collect();
            expected.sort();
            expected
        }
    );
    let (shown, _) = journey.ok(&["--json", "project", "show", &qualified]);
    assert_eq!(shown["items"][0]["item"]["title"], BATCH, "{shown:#}");
    creates_nothing_again(&journey);

    // A task written with no project still lands in `project`.
    let (report, _) = journey.ok(&["--json", "task", "copy", "plan:loose", "--to", "linear"]);
    let loose = outcome(&report, "plan:loose")["destination"]
        .as_str()
        .expect("where it landed")
        .strip_prefix("linear:")
        .expect("in Linear")
        .to_owned();
    assert_eq!(journey.workspace.project_of(&loose).as_deref(), Some(SCOPE));
}

#[test]
fn a_scoped_source_under_create_makes_one_member_of_the_boards_home_and_reads_it_back() {
    let journey = Journey::new(Linear::ScopedCreate, true);
    let (report, served) = journey.routed_copy();
    assert_eq!(
        creates(&served, "projectCreate"),
        1,
        "{:#?}",
        mutations(&served)
    );
    // A member is titled as its home, and names it.
    let member = journey.projects_titled(BOARD_HOME);
    assert_eq!(member.len(), 1, "one member, read back: {member:#?}");
    assert_eq!(
        member[0]["metadata"]["onetaskgraph.member_of"], "board:home",
        "{member:#?}"
    );
    let member = member[0]["id"].as_str().expect("an id").to_owned();
    let native = member.strip_prefix("linear:").unwrap_or(&member).to_owned();
    for id in Journey::landed(&report) {
        assert_eq!(
            journey.workspace.project_of(&id).as_deref(),
            Some(native.as_str())
        );
    }
    let qualified = format!("linear:{native}");
    assert_eq!(
        titles(&tasks_under(&journey.sandbox, "linear", &qualified)),
        {
            let mut expected: Vec<String> = ROUTED.iter().map(|t| (*t).to_owned()).collect();
            expected.sort();
            expected
        }
    );
    let (shown, _) = journey.ok(&["--json", "project", "show", &qualified]);
    assert_eq!(shown["items"][0]["item"]["title"], BOARD_HOME, "{shown:#}");
    creates_nothing_again(&journey);
}

#[test]
fn reuse_with_no_project_is_refused_when_the_configuration_is_read_naming_the_fix() {
    let sandbox = Sandbox::new();
    let (mut config, workspace) =
        linear_workspace(&sandbox, held(Vec::new(), Vec::new(), Vec::new()));
    config["new_projects"] = json!("reuse");
    sandbox.project_document(&document(&json!({
        "linear": {"plugin": "linear", "config": config},
    })));
    let output = sandbox
        .command()
        .args(["task", "list", "--source", "linear"])
        .output()
        .unwrap();
    let said = stderr(&output);
    assert_ne!(output.status.code(), Some(0), "{}{said}", stdout(&output));
    for needed in ["new_projects", "`project`", "set `new_projects: create`"] {
        assert!(said.contains(needed), "names {needed}: {said}");
    }
    assert!(
        workspace.served().is_empty(),
        "nothing is sent: {:#?}",
        workspace.served()
    );
}

#[test]
fn a_plans_project_copy_follows_new_projects_and_an_unrouted_task_copy_lands_as_before() {
    for linear in [Linear::Scoped, Linear::ScopedReuse] {
        let journey = Journey::new(linear, false);
        let (output, served) = journey.run(&["project", "copy", "plan:goal", "--to", "linear"]);
        assert_ne!(
            output.status.code(),
            Some(0),
            "{linear:?}: {}",
            stdout(&output)
        );
        assert!(
            stderr(&output).contains(&format!(
                "is scoped to the Linear project {SCOPE} and holds no other project"
            )),
            "{linear:?}: today's scope refusal: {}",
            stderr(&output)
        );
        assert!(mutations(&served).is_empty(), "{linear:?}: {served:#?}");
        unrouted_lands_in_the_scope(&journey);
    }

    let journey = Journey::new(Linear::ScopedCreate, false);
    let (report, served) =
        journey.ok(&["--json", "project", "copy", "plan:goal", "--to", "linear"]);
    assert_eq!(
        creates(&served, "projectCreate"),
        1,
        "{report:#}\n{:#?}",
        mutations(&served)
    );
    let made = journey.projects_titled(BATCH);
    assert_eq!(made.len(), 1, "{made:#?}");
    let made = made[0]["id"].as_str().expect("an id");
    assert_eq!(
        outcome(&report, "plan:goal")["destination"].as_str(),
        Some(format!("linear:{}", made.strip_prefix("linear:").unwrap_or(made)).as_str()),
        "{report:#}"
    );
    unrouted_lands_in_the_scope(&journey);
}

/// A task in no project copied straight to `linear` lands in the scope.
fn unrouted_lands_in_the_scope(journey: &Journey) {
    let (report, _) = journey.ok(&["--json", "task", "copy", "plan:loose", "--to", "linear"]);
    let loose = outcome(&report, "plan:loose")["destination"]
        .as_str()
        .expect("where it landed")
        .strip_prefix("linear:")
        .expect("in Linear")
        .to_owned();
    assert_eq!(journey.workspace.project_of(&loose).as_deref(), Some(SCOPE));
}

/// A team-wide source lists the team's projects and their tasks, and a routed copy makes one
/// counterpart: what it was sent, mutation by mutation.
fn team_wide(linear: Linear) -> Vec<(String, Value)> {
    let journey = Journey::new(linear, false);
    let tasks = journey.listed("task");
    for id in ["I-SCOPE", "I-OTHER"] {
        assert!(tasks.contains(&id.to_owned()), "{linear:?}: {tasks:?}");
    }
    let projects = journey.listed("project");
    for id in [SCOPE, OTHER] {
        assert!(
            projects.contains(&id.to_owned()),
            "{linear:?}: {projects:?}"
        );
    }
    let from = journey.workspace.served_count();
    let (report, served) = journey.routed_copy();
    assert_eq!(
        creates(&served, "projectCreate"),
        1,
        "{linear:?}: {report:#}"
    );
    let made = journey.projects_titled(BATCH);
    assert_eq!(made.len(), 1, "{linear:?}: {made:#?}");
    let made = made[0]["id"].as_str().expect("an id");
    let native = made.strip_prefix("linear:").unwrap_or(made);
    for id in Journey::landed(&report) {
        assert_eq!(journey.workspace.project_of(&id).as_deref(), Some(native));
    }
    creates_nothing_again(&journey);
    journey
        .workspace
        .served_since(from)
        .into_iter()
        .filter(|(query, _)| query.trim_start().starts_with("mutation"))
        .collect()
}

#[test]
fn a_source_with_no_project_is_team_wide_whether_new_projects_is_omitted_or_create() {
    let omitted = team_wide(Linear::Wide);
    let create = team_wide(Linear::WideCreate);
    assert_eq!(
        omitted, create,
        "the two configurations send the same mutations"
    );
}
