//! What a Linear status write costs, counted at the loopback Linear's endpoint.
//!
//! Each `measure_*` journey here drives one write path and records what it counted as the
//! telemetry of one budget in `crates/onetaskgraph-linear-e2e/budgets.yaml`, while this suite's
//! ordinary `test` target runs; that file's runner, `budget_runner::report`, hands the figure to
//! `onebudgetspec check`, which alone compares it with the threshold. The cold figures go
//! through the real binary, one invocation being one fresh source instance; the warm ones
//! through `onetaskgraph-core`'s own `Engine`, which is what a long-lived caller links, and
//! where one source instance makes write after write. Every workspace holds the generic
//! vocabulary below, whose task and project names differ.

use std::path::{Path, PathBuf};

use onetaskgraph_core::{
    ConfiguredSource, CopyItems, CopyRequest, CopyScope, Engine, GlobalId, ResolvedSource,
};
use onetaskgraph_plugin_api::{
    MetadataKey, SourceName, SourcePlugin as _, Status, StatusCategory, TaskUpdate,
};
use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{LinearWorkspace, document, linear_workspace_with};
use crate::telemetry::record;

/// The `status_mapping` every workspace here is configured with: a name per kind for each
/// category, the task's and the project's different, so a write resolving the wrong kind's
/// vocabulary fails rather than landing.
fn mapping() -> Value {
    json!({
        "backlog":     {"task": "Icebox",  "project": "Someday"},
        "draft":       {"task": "Sketch",  "project": "Concept"},
        "todo":        {"task": "Ready",   "project": "Scheduled"},
        "queued":      {"task": "Up Next", "project": "Committed"},
        "in-progress": {"task": "Working", "project": "Underway"},
        "unknown":     {"task": "Stuck",   "project": "On Hold"},
        "done":        {"task": "Finished", "project": "Shipped"},
        "cancelled":   {"task": "Dropped", "project": "Abandoned"},
    })
}

/// The team's workflow states, the task names [`mapping`] gives, each of the type its category
/// derives.
const TEAM_STATES: &[(&str, &str, &str)] = &[
    ("S-icebox", "Icebox", "backlog"),
    ("S-sketch", "Sketch", "backlog"),
    ("S-ready", "Ready", "unstarted"),
    ("S-up-next", "Up Next", "unstarted"),
    ("S-working", "Working", "started"),
    ("S-stuck", "Stuck", "started"),
    ("S-finished", "Finished", "completed"),
    ("S-dropped", "Dropped", "canceled"),
];

/// The workspace's project statuses, the project names [`mapping`] gives, on the same terms.
const PROJECT_STATUSES: &[(&str, &str)] = &[
    ("Someday", "backlog"),
    ("Concept", "backlog"),
    ("Scheduled", "planned"),
    ("Committed", "planned"),
    ("Underway", "started"),
    ("On Hold", "started"),
    ("Shipped", "completed"),
    ("Abandoned", "canceled"),
];

const LINEAR: &str = "linear";

/// The documents a whole project write sends of its own: the resolution when it is the first
/// write, the label lookups, the create or the rewrite, and the relation reads and writes. A
/// copy's discovery reads are none of them.
const PROJECT_WRITE: [&str; 7] = [
    onetaskgraph_linear::graphql::RESOLUTION,
    onetaskgraph_linear::graphql::PROJECT_LABEL,
    onetaskgraph_linear::graphql::PROJECT_CREATE,
    onetaskgraph_linear::graphql::PROJECT_REWRITE,
    onetaskgraph_linear::graphql::PROJECT_RELATIONS,
    onetaskgraph_linear::graphql::PROJECT_RELATION_CREATE,
    onetaskgraph_linear::graphql::PROJECT_RELATION_DELETE,
];

/// The documents a whole task write sends of its own, on the same terms.
const TASK_WRITE: [&str; 7] = [
    onetaskgraph_linear::graphql::RESOLUTION,
    onetaskgraph_linear::graphql::ISSUE_LABEL,
    onetaskgraph_linear::graphql::ISSUE_CREATE,
    onetaskgraph_linear::graphql::ISSUE_REWRITE,
    onetaskgraph_linear::graphql::ISSUE_RELATIONS,
    onetaskgraph_linear::graphql::ISSUE_RELATION_CREATE,
    onetaskgraph_linear::graphql::ISSUE_RELATION_DELETE,
];

/// The fixture's credential, and nothing of the host's: the variable the Linear source names,
/// in an environment of its own.
pub(crate) fn secrets() -> onetaskgraph_core::Secrets {
    onetaskgraph_core::Secrets::load(onetaskgraph_core::Environment::from_pairs([(
        "LINEAR_API_KEY",
        "fixture-key",
    )]))
    .expect("an environment with no credentials file")
}

fn issue(id: &str, state: &str, extra: Value) -> Value {
    let kind = TEAM_STATES
        .iter()
        .find(|held| held.1 == state)
        .expect("a state of the team")
        .2;
    let mut row = json!({
        "id": id, "title": format!("Issue {id}"), "content": format!("The body of {id}."),
        "status": {"name": state, "category": "unknown"},
        "_linear_state": {"name": state, "type": kind},
        "labels": [], "priority": "none",
    });
    for (key, value) in extra.as_object().expect("an object") {
        row[key] = value.clone();
    }
    row
}

fn held(tasks: Vec<Value>) -> Value {
    json!({"tasks": tasks, "projects": [], "documents": [], "labels": [],
           "task_dependencies": [], "project_dependencies": []})
}

/// The two workspace sizes every status-write and settlement budget is measured at: 60 issues
/// and ten times that.
const SCALES: [(&str, usize); 2] = [("1x", 60), ("10x", 600)];

/// `tasks`, and unrelated issues after them until the workspace holds `total`.
fn filled(mut tasks: Vec<Value>, total: usize) -> Vec<Value> {
    let held = tasks.len();
    tasks.extend((held..total).map(|at| issue(&format!("F-{at}"), "Ready", json!({}))));
    tasks
}

/// The workspace over `tasks`, and the source configuration that reaches it.
fn example_workspace(sandbox: &Sandbox, tasks: Vec<Value>) -> (Value, LinearWorkspace) {
    example_workspace_at(sandbox, tasks, 0)
}

/// [`example_workspace`], filled to `total` issues.
fn example_workspace_at(
    sandbox: &Sandbox,
    tasks: Vec<Value>,
    total: usize,
) -> (Value, LinearWorkspace) {
    let (mut config, workspace) = linear_workspace_with(
        sandbox,
        held(filled(tasks, total)),
        TEAM_STATES,
        PROJECT_STATUSES,
    );
    config["status_mapping"] = mapping();
    (config, workspace)
}

/// The workspace holding two projects of the team, `LP-SCOPE` and `LP-ELSEWHERE`,
/// and `tasks`; and the configuration of a source scoped to `LP-SCOPE` that reaches it.
fn example_workspace_scoped(
    sandbox: &Sandbox,
    tasks: Vec<Value>,
    total: usize,
) -> (Value, LinearWorkspace) {
    let projects = ["LP-SCOPE", "LP-ELSEWHERE"]
        .iter()
        .map(|id| {
            json!({"id": id, "title": format!("Project {id}"), "content": format!("About {id}."),
                   "status": {"name": "Scheduled", "category": "unknown",
                              "_linear_status": {"name": "Scheduled", "type": "planned"}},
                   "labels": []})
        })
        .collect::<Vec<_>>();
    let mut dataset = held(filled(tasks, total));
    dataset["projects"] = json!(projects);
    let (mut config, workspace) =
        linear_workspace_with(sandbox, dataset, TEAM_STATES, PROJECT_STATUSES);
    config["status_mapping"] = mapping();
    config["project"] = json!("LP-SCOPE");
    (config, workspace)
}

/// A status write through a source scoped to one project, each by a fresh invocation, to an
/// issue filed in its project and to one filed in another project of its team: what each of
/// `task status set` and `task update --status` sent, in that order.
fn scoped_cold(total: usize) -> Vec<usize> {
    let sandbox = Sandbox::new();
    let (config, workspace) = example_workspace_scoped(
        &sandbox,
        vec![
            issue("L-IN", "Ready", json!({"project": "LP-SCOPE"})),
            issue("L-OUT", "Ready", json!({"project": "LP-ELSEWHERE"})),
        ],
        total,
    );
    sandbox.project_document(&document(&json!({
        "scoped": {"plugin": "linear", "config": config},
    })));
    let mut spent = Vec::new();
    for id in ["L-IN", "L-OUT"] {
        let qualified = format!("scoped:{id}");
        spent.push(
            counted(
                &sandbox,
                &workspace,
                &["task", "status", "set", &qualified, "queued"],
            )
            .len(),
        );
        assert_eq!(workspace.state_of(id).as_deref(), Some("Up Next"), "{id}");
        spent.push(
            counted(
                &sandbox,
                &workspace,
                &["task", "update", &qualified, "--status", "in-progress"],
            )
            .len(),
        );
        assert_eq!(workspace.state_of(id).as_deref(), Some("Working"), "{id}");
    }
    spent
}

/// A folder of Markdown holding `files`.
fn folder(sandbox: &Sandbox, files: &[(&str, &str)]) -> PathBuf {
    let root = sandbox.subdirectory("plan");
    for kind in ["tasks", "projects", "documents"] {
        std::fs::create_dir_all(root.join(kind)).expect("a folder");
    }
    for (relative, text) in files {
        std::fs::write(root.join(relative), text).expect("a file");
    }
    root
}

fn markdown(root: &Path) -> Value {
    json!({"plugin": "local-md", "config": {"root": root}})
}

/// Run the binary, which has to succeed; how many requests the workspace answered while it
/// ran, and every one of them.
fn counted(
    sandbox: &Sandbox,
    workspace: &LinearWorkspace,
    arguments: &[&str],
) -> Vec<(String, Value)> {
    let from = workspace.served().len();
    let output = sandbox
        .command()
        .args(arguments)
        .assert()
        .get_output()
        .clone();
    assert!(
        output.status.success(),
        "`onetaskgraph {}`\nstdout:\n{}\nstderr:\n{}",
        arguments.join(" "),
        stdout(&output),
        stderr(&output)
    );
    workspace.served()[from..].to_vec()
}

/// Of `served`, the requests `documents` names.
fn of(served: &[(String, Value)], documents: &[&str]) -> usize {
    served
        .iter()
        .filter(|(query, _)| documents.contains(&query.as_str()))
        .count()
}

/// The requests one project copy's `write_project` sent of its own: every request of
/// [`PROJECT_WRITE`] from the first that only a write sends — the resolution, a label lookup,
/// the create or the rewrite. What the copy read before it — its counterpart, what that holds,
/// and the dependencies it has — is the copy's own discovery, and comes first.
fn project_write(served: &[(String, Value)]) -> usize {
    let starts = &PROJECT_WRITE[..4];
    served
        .iter()
        .position(|(query, _)| starts.contains(&query.as_str()))
        .map_or(0, |first| of(&served[first..], &PROJECT_WRITE))
}

/// The requests each item write of a copy sent of its own, in the order the writes landed:
/// every request of `documents` up to and including each create.
fn per_write(served: &[(String, Value)], documents: &[&str], creates: &[&str]) -> Vec<usize> {
    let mut writes = Vec::new();
    let mut running = 0;
    for (query, _) in served {
        if documents.contains(&query.as_str()) {
            running += 1;
        }
        if creates.contains(&query.as_str()) {
            writes.push(running);
            running = 0;
        }
    }
    writes
}

/// The first copy of the realistic plan into an empty loopback Linear that rewrites every long
/// form, end to end through the binary; see [`crate::plan_copy`], which also holds that copy and
/// the copies after it to what each item records and sends.
#[test]
fn measure_linear_requests_per_plan_copy() {
    let measured = crate::plan_copy::first_copy_of_the_realistic_plan();
    record(
        "linear-requests-per-plan-copy",
        measured.requests,
        &measured.detail,
    );
}

// llmlint: ignore-block[expensive_tests_stay_behind_their_own_edge] The task places this budget journey in the e2e crate's `test` target, whose telemetry its budget reads, and AGENTS.md records the aggregate coverage run repeating every crate's tests as the accepted cost of one coverage report; the module runs in about three seconds on a warm build.
#[test]
fn measure_linear_requests_per_status_write_cold() {
    let measured: Vec<(usize, String)> = SCALES
        .iter()
        .map(|(scale, total)| {
            let (highest, detail) = status_write_cold(*total);
            (highest, format!("{scale} ({total} issues): {detail}"))
        })
        .collect();
    record(
        "linear-requests-per-status-write-cold",
        measured
            .iter()
            .map(|(highest, _)| *highest)
            .max()
            .unwrap_or_default(),
        &format!(
            "the larger of each scale; each the most of: {}",
            measured
                .iter()
                .map(|(_, detail)| detail.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        ),
    );
}
// llmlint: ignore-end[expensive_tests_stay_behind_their_own_edge]

/// What each cold status write costs on a workspace of `total` issues: the most of them, and
/// each.
fn status_write_cold(total: usize) -> (usize, String) {
    let sandbox = Sandbox::new();
    let (config, workspace) = example_workspace_at(
        &sandbox,
        vec![
            issue("L-SET", "Ready", json!({})),
            issue("L-UPDATE", "Ready", json!({})),
        ],
        total,
    );
    let plan = folder(
        &sandbox,
        &[
            (
                "projects/alone.md",
                "---\ntitle: Alone\nstatus: todo\n---\nA project with no tasks.\n",
            ),
            (
                "projects/goal.md",
                "---\ntitle: One goal\nstatus: todo\n---\nAcross both orgs.\n",
            ),
            (
                "tasks/own.md",
                "---\ntitle: Own\nstatus: todo\nproject: goal\n\
                 repositories: [github.com/nickderobertis/lib]\n---\nStays.\n",
            ),
            (
                "tasks/routed.md",
                "---\ntitle: Routed\nstatus: todo\nproject: goal\n\
                 repositories: [github.com/widgetco/api]\n---\nRoutes.\n",
            ),
        ],
    );
    let notes = sandbox.subdirectory("notes");
    sandbox.project_document(&document(&json!({
        LINEAR: {"plugin": "linear", "config": config},
        "plan": markdown(&plan),
        "notes": {"plugin": "local-md", "config": {"root": notes},
                  "routes": [{"repositories": ["github.com/widgetco/*"], "to": LINEAR}]},
    })));

    // A task, from a mapped state of one category to a mapped state of another, each by a
    // fresh invocation: the resolution, and the mutation.
    let set = counted(
        &sandbox,
        &workspace,
        &["task", "status", "set", "linear:L-SET", "in-progress"],
    )
    .len();
    let update = counted(
        &sandbox,
        &workspace,
        &[
            "task",
            "update",
            "linear:L-UPDATE",
            "--status",
            "in-progress",
        ],
    )
    .len();
    assert_eq!(workspace.state_of("L-SET").as_deref(), Some("Working"));
    assert_eq!(workspace.state_of("L-UPDATE").as_deref(), Some("Working"));

    // A project with no tasks, labels or edges, created by a copy — the requests
    // `write_project` sends of its own, beside the copy's discovery reads.
    let alone = counted(
        &sandbox,
        &workspace,
        &[
            "project",
            "copy",
            "plan:alone",
            "--to",
            LINEAR,
            "--no-tasks",
        ],
    );
    let project = project_write(&alone);
    // And a member project a routed copy creates, the project the copy writes there first:
    // its own requests up to and including its create.
    let routed = counted(
        &sandbox,
        &workspace,
        &["project", "copy", "plan:goal", "--to", "notes"],
    );
    let member = per_write(
        &routed,
        &PROJECT_WRITE,
        &[onetaskgraph_linear::graphql::PROJECT_CREATE],
    );
    assert_eq!(
        member.len(),
        1,
        "one member project was created: {routed:#?}"
    );
    // And a source scoped to one project, writing an issue of its own project and one filed
    // in another project of its team.
    let scoped = scoped_cold(total);
    let highest = set
        .max(update)
        .max(project)
        .max(member[0])
        .max(scoped.iter().copied().max().unwrap_or_default());
    (
        highest,
        format!(
            "task status set {set}, task update --status {update}, write_project of a project \
             copy {project}, write_project of a routed member {}, a scoped source's task status \
             set and task update --status in its project and elsewhere {scoped:?}",
            member[0]
        ),
    )
}

// llmlint: ignore-block[expensive_tests_stay_behind_their_own_edge] The task places this budget journey in the e2e crate's `test` target, whose telemetry its budget reads, and AGENTS.md records the aggregate coverage run repeating every crate's tests as the accepted cost of one coverage report; the module runs in about three seconds on a warm build.
#[test]
fn measure_linear_requests_per_status_write_warm() {
    let measured: Vec<(usize, String)> = SCALES
        .iter()
        .map(|(scale, total)| {
            let (highest, detail) = status_write_warm(*total);
            (highest, format!("{scale} ({total} issues): {detail}"))
        })
        .collect();
    record(
        "linear-requests-per-status-write-warm",
        measured
            .iter()
            .map(|(highest, _)| *highest)
            .max()
            .unwrap_or_default(),
        &format!(
            "the larger of each scale; each the most of: {}",
            measured
                .iter()
                .map(|(_, detail)| detail.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        ),
    );
}
// llmlint: ignore-end[expensive_tests_stay_behind_their_own_edge]

/// What each status write after the first costs on one long-lived source over a workspace of
/// `total` issues: the most of them, and each.
fn status_write_warm(total: usize) -> (usize, String) {
    // A copy creating a project and its five tasks, each create carrying a status: one
    // resolution, then one mutation per item.
    let sandbox = Sandbox::new();
    let (config, workspace) = example_workspace_at(&sandbox, Vec::new(), total);
    let mut files = vec![(
        "projects/big.md".to_owned(),
        "---\ntitle: Big\nstatus: todo\n---\nFive tasks.\n".to_owned(),
    )];
    for (at, category) in ["todo", "queued", "in-progress", "done", "backlog"]
        .iter()
        .enumerate()
    {
        files.push((
            format!("tasks/t{at}.md"),
            format!("---\ntitle: Task {at}\nstatus: {category}\nproject: big\n---\nBody.\n"),
        ));
    }
    let files = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect::<Vec<_>>();
    let plan = folder(&sandbox, &files);
    sandbox.project_document(&document(&json!({
        LINEAR: {"plugin": "linear", "config": config.clone()},
        "plan": markdown(&plan),
    })));
    let copied = counted(
        &sandbox,
        &workspace,
        &["project", "copy", "plan:big", "--to", LINEAR],
    );
    let writes = per_write(
        &crate::fixtures::linear_per_item(&copied),
        &[&PROJECT_WRITE[..], &TASK_WRITE[..]].concat(),
        &[
            onetaskgraph_linear::graphql::PROJECT_CREATE,
            onetaskgraph_linear::graphql::ISSUE_CREATE,
        ],
    );
    assert_eq!(writes.len(), 6, "a project and five tasks: {copied:#?}");
    let created = writes[1..].iter().copied().max().unwrap_or_default();

    // In one Engine, as a long-lived caller holds one source: five status-only updates, and
    // five rewrites of a project a copy keeps in step, each ended with `Engine::end_command`.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let sandbox = Sandbox::new();
    let tasks = (0..5)
        .map(|at| issue(&format!("L-{at}"), "Ready", json!({})))
        .collect();
    let (config, workspace) = example_workspace_at(&sandbox, tasks, total);
    let plan = folder(
        &sandbox,
        &[(
            "projects/kept.md",
            "---\ntitle: Kept in step\nstatus: todo\n---\nRewritten.\n",
        )],
    );
    let engine = engine(&config, Some(&plan));
    let mut updates = Vec::new();
    let mut rewrites = Vec::new();
    runtime.block_on(async {
        for (at, category) in [
            StatusCategory::InProgress,
            StatusCategory::Queued,
            StatusCategory::Done,
            StatusCategory::Backlog,
            StatusCategory::Cancelled,
        ]
        .into_iter()
        .enumerate()
        {
            let from = workspace.served().len();
            engine
                .update_task(
                    &global(&format!("linear:L-{at}")),
                    &TaskUpdate {
                        status: Some(Status {
                            category,
                            name: String::new(),
                        }),
                        ..TaskUpdate::default()
                    },
                )
                .await
                .expect("the status lands");
            updates.push(workspace.served().len() - from);
            // Each update is one unit of work, ended as the worker ends one.
            engine.end_command().await.expect("the command ends");
        }
        // The first copy creates the project; every one after it rewrites it.
        for category in [
            "todo",
            "queued",
            "in-progress",
            "done",
            "cancelled",
            "backlog",
        ] {
            std::fs::write(
                plan.join("projects/kept.md"),
                format!("---\ntitle: Kept in step\nstatus: {category}\n---\nRewritten.\n"),
            )
            .expect("the plan's project");
            let from = workspace.served().len();
            engine
                .copy(&CopyRequest {
                    items: CopyItems::new(vec![global("plan:kept")]).expect("one item"),
                    scope: CopyScope::Projects {
                        tasks: false,
                        documents: false,
                    },
                    destination: SourceName::new(LINEAR).unwrap(),
                    target_task: None,
                    into: None,
                    match_by: None,
                    recreate: false,
                    create: false,
                    dry_run: false,
                    comments: false,
                    no_link: false,
                    expect: None,
                    status_policy: onetaskgraph_core::StatusPolicy::Source,
                    statuses: Vec::new(),
                    conditions: Default::default(),
                })
                .await
                .expect("the copy lands");
            rewrites.push(project_write(&workspace.served()[from..]));
            engine.end_command().await.expect("the command ends");
        }
    });
    assert_eq!(
        updates[0], 2,
        "the first update reads the resolution: {updates:?}"
    );
    let updated = updates[1..].iter().copied().max().unwrap_or_default();
    let rewritten = rewrites[1..].iter().copied().max().unwrap_or_default();

    // And in one Engine over a source scoped to one project, five status-only updates
    // alternating between issues of its project and issues filed in another of its team.
    let sandbox = Sandbox::new();
    let tasks = (0..5)
        .map(|at| {
            let project = if at % 2 == 0 {
                "LP-ELSEWHERE"
            } else {
                "LP-SCOPE"
            };
            issue(&format!("L-{at}"), "Ready", json!({"project": project}))
        })
        .collect();
    let (config, workspace) = example_workspace_scoped(&sandbox, tasks, total);
    let scoped_engine = self::engine(&config, None);
    let mut scoped = Vec::new();
    runtime.block_on(async {
        for at in 0..5 {
            let id = format!("L-{at}");
            let from = workspace.served().len();
            scoped_engine
                .update_task(
                    &global(&format!("linear:{id}")),
                    &TaskUpdate {
                        status: Some(Status {
                            category: StatusCategory::Done,
                            name: String::new(),
                        }),
                        ..TaskUpdate::default()
                    },
                )
                .await
                .expect("the status lands wherever the issue is filed");
            scoped.push(workspace.served().len() - from);
            scoped_engine.end_command().await.expect("the command ends");
            assert_eq!(workspace.state_of(&id).as_deref(), Some("Finished"), "{id}");
        }
    });
    let scoped_updated = scoped[1..].iter().copied().max().unwrap_or_default();
    let highest = created.max(updated).max(rewritten).max(scoped_updated);
    (
        highest,
        format!(
            "a copy's task creates after the first {:?}, status-only updates after the first \
             {:?}, project rewrites after the first create {:?}, a scoped source's status-only \
             updates after the first {:?}",
            &writes[1..],
            &updates[1..],
            &rewrites[1..],
            &scoped[1..]
        ),
    )
}

/// An Engine over the Linear source `config` configures — and the folder of Markdown at
/// `plan`, when there is one, as the source a copy reads from.
fn engine(config: &Value, plan: Option<&Path>) -> Engine {
    let name = SourceName::new(LINEAR).unwrap();
    let linear = onetaskgraph_linear::Plugin
        .build(&name, config, &secrets())
        .expect("the Linear source builds");
    let mut sources = vec![ConfiguredSource::Ready(ResolvedSource::adopt(
        name.clone(),
        linear,
    ))];
    let mut selection = vec![name];
    if let Some(plan) = plan {
        let name = SourceName::new("plan").unwrap();
        let local = onetaskgraph_core::plugin_for("local-md")
            .expect("local-md is registered")
            .build(&name, &json!({"root": plan}), &secrets())
            .expect("the folder builds");
        sources.push(ConfiguredSource::Ready(ResolvedSource::adopt(
            name.clone(),
            local,
        )));
        selection.push(name);
    }
    Engine::new(sources, selection)
}

fn global(id: &str) -> GlobalId {
    id.parse().expect("a qualified id")
}

/// A person's text above the slot, and an unrelated key in it, which a settlement must leave
/// byte for byte.
const PERSONS_TEXT: &str = "A person's own words, edited by hand.";

/// Five settlement-shaped updates in one Engine — a status and one `onepipeline.*` key each,
/// with `Engine::end_command` after each as the write-back worker calls it — and what each
/// cost, every one checked to have kept the person's text and the unrelated key.
fn settlements(total: usize) -> Vec<usize> {
    let sandbox = Sandbox::new();
    let tasks = (0..5)
        .map(|at| {
            issue(
                &format!("S-{at}"),
                "Ready",
                json!({"content": PERSONS_TEXT, "metadata": {"caller.unrelated": "kept"}}),
            )
        })
        .collect();
    let (config, workspace) = example_workspace_at(&sandbox, tasks, total);
    let before = (0..5)
        .map(|at| {
            workspace
                .long_form("tasks", &format!("S-{at}"))
                .expect("a description")
        })
        .collect::<Vec<_>>();
    let engine = engine(&config, None);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let mut spent = Vec::new();
    runtime.block_on(async {
        for (at, before) in before.iter().enumerate() {
            let id = format!("S-{at}");
            let mut update = TaskUpdate {
                status: Some(Status {
                    category: StatusCategory::Done,
                    name: String::new(),
                }),
                ..TaskUpdate::default()
            };
            update.metadata_set.insert(
                MetadataKey::new("onepipeline.settlement").unwrap(),
                json!({"outcome": "landed", "turn": at}),
            );
            let from = workspace.served().len();
            engine
                .update_task(&global(&format!("linear:{id}")), &update)
                .await
                .expect("the settlement lands");
            spent.push(workspace.served().len() - from);
            // Each settlement is one unit of work, ended as the write-back worker ends one.
            engine.end_command().await.expect("the command ends");
            let after = workspace.long_form("tasks", &id).expect("a description");
            let (text, slot) = split_slot(&after);
            let (text_before, slot_before) = split_slot(before);
            assert_eq!(text, text_before, "{id}: the person's text, byte for byte");
            assert!(text.starts_with(PERSONS_TEXT), "{id}: {after}");
            assert_eq!(slot["caller.unrelated"], slot_before["caller.unrelated"]);
            assert_eq!(slot["caller.unrelated"], "kept", "{id}: {after}");
            assert_eq!(
                slot["onepipeline.settlement"],
                json!({"outcome": "landed", "turn": at}),
                "{id}: {after}"
            );
            assert_eq!(workspace.state_of(&id).as_deref(), Some("Finished"), "{id}");
        }
    });
    spent
}

/// The text above an item's trailing metadata slot, and the slot's JSON, in any spelling.
fn split_slot(field: &str) -> (String, Value) {
    // The collapsed block this source writes: its payload is the last code span before the close.
    if let Some(start) = field.rfind("+++ onetaskgraph metadata\n\n") {
        let body = field[start..]
            .trim_end_matches('\n')
            .trim_end_matches("\n\n+++");
        let encoded = body.rsplit('\n').next().unwrap_or_default();
        let encoded = encoded
            .strip_prefix('`')
            .and_then(|span| span.strip_suffix('`'));
        return (
            field[..start].to_owned(),
            serde_json::from_str(encoded.expect("the block holds one code span"))
                .expect("the block holds JSON"),
        );
    }
    let start = field
        .rfind("<!-- onetaskgraph.metadata")
        .expect("the field ends in a slot");
    let slot = &field[start + "<!-- onetaskgraph.metadata".len()..];
    let encoded = match slot.strip_prefix(" `") {
        Some(span) => span.trim_end().trim_end_matches("` -->"),
        None => slot
            .trim_start_matches('\n')
            .trim_end_matches("-->")
            .trim_end_matches('\n'),
    };
    (
        field[..start].to_owned(),
        serde_json::from_str(encoded).expect("the slot holds JSON"),
    )
}

// llmlint: ignore-block[expensive_tests_stay_behind_their_own_edge] The task places this budget journey in the e2e crate's `test` target, whose telemetry its budget reads, and AGENTS.md records the aggregate coverage run repeating every crate's tests as the accepted cost of one coverage report; the module runs in about three seconds on a warm build.
#[test]
fn measure_linear_requests_per_settlement_update() {
    let spent: Vec<(&str, usize, Vec<usize>)> = SCALES
        .iter()
        .map(|(scale, total)| (*scale, *total, settlements(*total)))
        .collect();
    let each = |pick: &dyn Fn(&[usize]) -> usize| {
        let figures: Vec<usize> = spent.iter().map(|(_, _, spent)| pick(spent)).collect();
        let detail = spent
            .iter()
            .map(|(scale, total, spent)| format!("{scale} ({total} issues) {spent:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        (figures.into_iter().max().unwrap_or_default(), detail)
    };
    let (cold, detail) = each(&|spent| spent[0]);
    record(
        "linear-requests-per-settlement-update-cold",
        cold,
        &format!(
            "the larger over the scales of the first settlement of each: {detail}; the issue \
             read carrying the resolution, and the mutation"
        ),
    );
    let (warm, detail) = each(&|spent| spent[1..].iter().copied().max().unwrap_or_default());
    record(
        "linear-requests-per-settlement-update-warm",
        warm,
        &format!(
            "the larger over the scales of every settlement after the first: {detail}; the \
             issue read and the mutation"
        ),
    );
}
// llmlint: ignore-end[expensive_tests_stay_behind_their_own_edge]

/// The requests one copy sent besides its item writes: everything before the first request
/// only a write sends, and everything after it that no write sends.
fn discovery(served: &[(String, Value)]) -> usize {
    let writes = [&PROJECT_WRITE[..], &TASK_WRITE[..]].concat();
    let starts = [&PROJECT_WRITE[..4], &TASK_WRITE[..4]].concat();
    let first = served
        .iter()
        .position(|(query, _)| starts.contains(&query.as_str()))
        .unwrap_or(served.len());
    first + served[first..].len() - of(&served[first..], &writes)
}

/// How many of `served` are a read by id of an id a create later in `served` is sent under: the
/// read a copy makes of each item its lookup by origin listed nothing for, by the id that item's
/// origin's key derives, before it creates the item under that id. Added after the base below
/// and counted apart from it, one for each item a copy creates.
fn key_reads(served: &[(String, Value)]) -> usize {
    let mutation = |query: &str| query.trim_start().starts_with("mutation");
    served
        .iter()
        .enumerate()
        .filter(|(at, (query, variables))| {
            !mutation(query)
                && variables["id"].as_str().is_some_and(|id| {
                    served[at + 1..].iter().any(|(later, sent)| {
                        mutation(later) && sent["input"]["id"].as_str() == Some(id)
                    })
                })
        })
        .count()
}

/// The base the reads, listings and copy discovery of a mapped source are held to, and what each
/// cost there. This is a regression check of its own, not a budget.
///
/// Measured at commit c9e75a8 — `chore: release v0.2.58` — through the same binary and
/// engine calls against the same loopback workspace, on a configuration that commit completes:
/// the shared workspace's team with no `status_mapping`, which that commit wrote by type and
/// read by type, and its projects at the dataset's own status names. (A per-kind
/// mapping is one it could not load, and a project status it resolved by the item's own name
/// is one it could not find.)
const BASE: &str = "c9e75a8";
const BASE_TASK_SHOW: usize = 2; // ISSUE, ISSUE_COMMENTS
const BASE_PROJECT_SHOW: usize = 1; // PROJECT
const BASE_TASK_LIST_STATUS: usize = 1; // ISSUES
const BASE_PROJECT_LIST_STATUS: usize = 1; // PROJECTS
const BASE_COPY_PROJECT_ALONE: usize = 1; // PROJECTS
const BASE_COPY_ROUTED_MEMBER: usize = 1; // ISSUES
const BASE_COPY_PROJECT_AND_TASKS: usize = 6; // PROJECTS, and ISSUES for each of five tasks
const BASE_RECOPY_PROJECT: usize = 3; // PROJECTS, PROJECT, PROJECT_RELATIONS

#[test]
fn task_and_project_reads_status_listings_and_copy_discovery_cost_no_more_than_on_the_base() {
    let sandbox = Sandbox::new();
    let (config, workspace) =
        example_workspace(&sandbox, vec![issue("L-READ", "Working", json!({}))]);
    let plan = folder(
        &sandbox,
        &[
            (
                "projects/alone.md",
                "---\ntitle: Alone\nstatus: todo\n---\nA project with no tasks.\n",
            ),
            (
                "projects/goal.md",
                "---\ntitle: One goal\nstatus: todo\n---\nAcross both orgs.\n",
            ),
            (
                "tasks/own.md",
                "---\ntitle: Own\nstatus: todo\nproject: goal\n\
                 repositories: [github.com/nickderobertis/lib]\n---\nStays.\n",
            ),
            (
                "tasks/routed.md",
                "---\ntitle: Routed\nstatus: todo\nproject: goal\n\
                 repositories: [github.com/widgetco/api]\n---\nRoutes.\n",
            ),
        ],
    );
    let notes = sandbox.subdirectory("notes");
    sandbox.project_document(&document(&json!({
        LINEAR: {"plugin": "linear", "config": config},
        "plan": markdown(&plan),
        "notes": {"plugin": "local-md", "config": {"root": notes},
                  "routes": [{"repositories": ["github.com/widgetco/*"], "to": LINEAR}]},
    })));
    let alone = counted(
        &sandbox,
        &workspace,
        &[
            "project",
            "copy",
            "plan:alone",
            "--to",
            LINEAR,
            "--no-tasks",
        ],
    );
    assert_eq!(
        of(&alone, &[onetaskgraph_linear::graphql::PROJECT_CREATE]),
        1
    );
    assert_eq!(key_reads(&alone), 1, "one read by id before its one create");
    let routed = counted(
        &sandbox,
        &workspace,
        &["project", "copy", "plan:goal", "--to", "notes"],
    );

    let shown = counted(&sandbox, &workspace, &["task", "show", "linear:L-READ"]).len();
    let project_id = {
        let listed = sandbox
            .command()
            .args(["--json", "project", "list", "--source", LINEAR])
            .assert()
            .get_output()
            .clone();
        let listed: Value = serde_json::from_slice(&listed.stdout).expect("a page of projects");
        listed["items"][0]["id"]
            .as_str()
            .expect("a project")
            .to_owned()
    };
    let project_shown = counted(&sandbox, &workspace, &["project", "show", &project_id]).len();
    let tasks_listed = counted(
        &sandbox,
        &workspace,
        &[
            "task",
            "list",
            "--source",
            LINEAR,
            "--status",
            "in-progress",
        ],
    )
    .len();
    let projects_listed = counted(
        &sandbox,
        &workspace,
        &["project", "list", "--source", LINEAR, "--status", "todo"],
    )
    .len();

    for (operation, now, base) in [
        ("task show", shown, BASE_TASK_SHOW),
        ("project show", project_shown, BASE_PROJECT_SHOW),
        ("task list --status", tasks_listed, BASE_TASK_LIST_STATUS),
        (
            "project list --status",
            projects_listed,
            BASE_PROJECT_LIST_STATUS,
        ),
        // llmlint: ignore-block[tests_hold_no_nonfunctional_thresholds] The comparison against the request counts the c9e75a8 binary measured is this module's stated regression check of wire behaviour, not a budget (see `BASE`); this change only separates out the one read by id before each create, which it counts exactly rather than bounding.
        (
            "project copy --no-tasks, besides its write and its key read",
            discovery(&alone) - key_reads(&alone),
            BASE_COPY_PROJECT_ALONE,
        ),
        (
            "a routed copy, besides its writes and its key reads",
            discovery(&routed) - key_reads(&routed),
            BASE_COPY_ROUTED_MEMBER,
        ),
        // llmlint: ignore-end[tests_hold_no_nonfunctional_thresholds]
    ] {
        assert!(
            now <= base,
            "{operation} sends {now} requests, more than the {base} it sent at {BASE}"
        );
    }

    // A copy of a project and its five tasks, and a project re-copied into one engine, besides
    // what their writes send.
    let sandbox = Sandbox::new();
    let (config, workspace) = example_workspace(&sandbox, Vec::new());
    let mut files = vec![(
        "projects/big.md".to_owned(),
        "---\ntitle: Big\nstatus: todo\n---\nFive tasks.\n".to_owned(),
    )];
    for at in 0..5 {
        files.push((
            format!("tasks/t{at}.md"),
            format!("---\ntitle: Task {at}\nstatus: todo\nproject: big\n---\nBody.\n"),
        ));
    }
    files.push((
        "projects/kept.md".to_owned(),
        "---\ntitle: Kept\nstatus: todo\n---\nRewritten.\n".to_owned(),
    ));
    let files = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect::<Vec<_>>();
    let plan = folder(&sandbox, &files);
    sandbox.project_document(&document(&json!({
        LINEAR: {"plugin": "linear", "config": config.clone()},
        "plan": markdown(&plan),
    })));
    let big = crate::fixtures::linear_per_item(&counted(
        &sandbox,
        &workspace,
        &["project", "copy", "plan:big", "--to", LINEAR],
    ));
    // A copy creating several issues reads none of their ids first — the keyed create's own
    // conflict finds an earlier copy's issue — so the project is the one item read by its id.
    assert_eq!(
        key_reads(&big),
        1,
        "one read by id, before the project's create"
    );
    // llmlint: ignore[tests_hold_no_nonfunctional_thresholds] The comparison against the request counts the c9e75a8 binary measured is this module's stated regression check of wire behaviour, not a budget (see `BASE`); this change only separates out the one read by id before each create, which it counts exactly rather than bounding.
    assert!(
        discovery(&big) - key_reads(&big) <= BASE_COPY_PROJECT_AND_TASKS,
        "a copy of a project and five tasks sends {} requests besides its writes and its key \
         reads, more than the {BASE_COPY_PROJECT_AND_TASKS} at {BASE}",
        discovery(&big) - key_reads(&big)
    );
    let engine = engine(&config, Some(&plan));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        for at in 0..3 {
            std::fs::write(
                plan.join("projects/kept.md"),
                format!("---\ntitle: Kept {at}\nstatus: todo\n---\nRewritten.\n"),
            )
            .expect("the plan's project");
            let from = workspace.served().len();
            engine
                .copy(&CopyRequest {
                    items: CopyItems::new(vec![global("plan:kept")]).expect("one item"),
                    scope: CopyScope::Projects {
                        tasks: false,
                        documents: false,
                    },
                    destination: SourceName::new(LINEAR).unwrap(),
                    target_task: None,
                    into: None,
                    match_by: None,
                    recreate: false,
                    create: false,
                    dry_run: false,
                    comments: false,
                    no_link: false,
                    expect: None,
                    status_policy: onetaskgraph_core::StatusPolicy::Source,
                    statuses: Vec::new(),
                    conditions: Default::default(),
                })
                .await
                .expect("the copy lands");
            if at > 0 {
                let other = discovery(&workspace.served()[from..]);
                assert!(
                    other <= BASE_RECOPY_PROJECT,
                    "a project re-copy sends {other} requests besides its write, more than \
                     the {BASE_RECOPY_PROJECT} at {BASE}"
                );
            }
        }
    });
}
