//! A plan whose every task names a repository of its own, copied onto a board: each task filed in
//! the repository it names, whose ids the board is asked for in one request rather than one a
//! task, and a repository GitHub does not know refusing the copy as it refuses one task alone.
//!
//! What the first copy sends is recorded as the `github-copy-requests-many-repositories` budget's
//! telemetry, which `budget_runner::report_copy_many_repositories` hands to onebudgetspec, the one
//! judge of it.

use std::path::PathBuf;
use std::process::Output;

use onetaskgraph_github_projects::graphql;
use serde_json::{Value, json};

use crate::budget_runner::directory;
use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{GitHubBoardFields, document, github_projects_with_board};

/// The budget this journey records.
pub(crate) const BUDGET: &str = "github-copy-requests-many-repositories";
/// The workload the budget states, which its report refuses any other recording of.
pub(crate) const WORKLOAD: &str = "a first project copy of a plan of 8 tasks, each naming a \
    repository of its own, onto a loopback board";
/// How many tasks the plan holds, each naming a repository no other does.
pub(crate) const TASKS: usize = 8;

fn repository(task: usize) -> String {
    format!("nickderobertis/service-{task}")
}

struct Plan {
    sandbox: Sandbox,
    github: GitHubBoardFields,
    root: PathBuf,
}

impl Plan {
    fn new() -> Self {
        let sandbox = Sandbox::new();
        let (config, github) = github_projects_with_board(&sandbox);
        let root = sandbox.subdirectory("plans");
        for folder in ["projects", "tasks"] {
            std::fs::create_dir_all(root.join(folder)).expect("a folder");
        }
        std::fs::write(
            root.join("projects/rollout.md"),
            "---\ntitle: Roll it out\nstatus: todo\n---\nEvery service, one at a time.\n",
        )
        .expect("the project");
        for task in 0..TASKS {
            std::fs::write(
                root.join(format!("tasks/t{task}.md")),
                format!(
                    "---\ntitle: Roll out service {task}\nstatus: todo\nproject: rollout\n\
                     repositories: [github.com/{}]\n---\nThe steps for service {task}.\n",
                    repository(task)
                ),
            )
            .expect("a task");
        }
        sandbox.project_document(&document(&json!({
            "plans": {"plugin": "local-md", "config": {"root": root}},
            "board": {"plugin": "github-projects", "config": config},
        })));
        Self {
            sandbox,
            github,
            root,
        }
    }

    /// One command, and every request the board was sent for it but those asking who may read a
    /// destination.
    fn run(&self, arguments: &[&str]) -> (Output, Vec<String>) {
        let before = self.github.documents().len();
        let output = self
            .sandbox
            .command()
            .args(arguments)
            .assert()
            .get_output()
            .clone();
        let sent = self.github.documents()[before..]
            .iter()
            .filter(|document| *document != graphql::PROJECT_VISIBILITY)
            .cloned()
            .collect();
        (output, sent)
    }
}

const COPY: [&str; 6] = [
    "project",
    "copy",
    "plans:rollout",
    "--to",
    "board",
    "--json",
];

#[test]
fn a_copy_over_many_repositories_files_each_task_in_its_own_and_asks_for_them_together() {
    let plan = Plan::new();
    let (output, sent) = plan.run(&COPY);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let report: Value = serde_json::from_str(&stdout(&output)).expect("a report");
    for task in 0..TASKS {
        let landed = report["items"]
            .as_array()
            .expect("items")
            .iter()
            .find(|item| item["source"] == format!("plans:t{task}"))
            .and_then(|item| item["destination"].as_str())
            .and_then(|id| id.strip_prefix("board:"))
            .unwrap_or_else(|| panic!("t{task} landed: {report}"));
        assert_eq!(
            plan.github.repository_of(landed),
            Some(repository(task)),
            "t{task} is filed in the repository it names"
        );
    }
    assert_eq!(
        sent.iter()
            .filter(|document| *document == graphql::REPOSITORIES)
            .count(),
        1,
        "the repositories are asked for together"
    );
    assert!(!sent.iter().any(|document| document == graphql::REPOSITORY));

    // Each request by what it does, as the plugin names it.
    let named: Vec<&str> = sent
        .iter()
        .map(|sent| {
            graphql::DOCUMENTS
                .iter()
                .find(|(document, _)| document == sent)
                .map_or("reading a create's context", |(_, doing)| doing)
        })
        .collect();
    let directory = directory();
    std::fs::create_dir_all(&directory).expect("the telemetry directory");
    std::fs::write(
        onetaskgraph_e2e_support::telemetry::file_in(&directory, BUDGET),
        json!({"budget": BUDGET, "value": named.len(), "workload": WORKLOAD, "tasks": TASKS,
               "requests": named, "detail": named.join("; ")})
        .to_string(),
    )
    .expect("the telemetry file");

    // The plan unchanged, a second copy files nothing and asks for no repository.
    let (output, again) = plan.run(&COPY);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        !again
            .iter()
            .any(|document| [graphql::REPOSITORIES, graphql::REPOSITORY]
                .contains(&document.as_str())),
        "{again:#?}"
    );
}

#[test]
fn a_repository_github_does_not_know_refuses_the_copy_as_it_refuses_its_task_alone() {
    let plan = Plan::new();
    plan.github.hide_repository(&repository(3));
    let task = std::fs::read_to_string(plan.root.join("tasks/t3.md")).expect("the task");
    std::fs::write(
        plan.root.join("tasks/loose.md"),
        task.replace("project: rollout\n", ""),
    )
    .expect("the same task, filed nowhere");
    let (alone, _) = plan.run(&["task", "copy", "plans:loose", "--to", "board", "--json"]);
    assert_eq!(alone.status.code(), Some(1), "{}", stdout(&alone));

    let (output, sent) = plan.run(&COPY);
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    let why = format!(
        "Could not resolve to a Repository with the name '{}'",
        repository(3)
    );
    for refused in [&alone, &output] {
        assert!(stderr(refused).contains(&why), "{}", stderr(refused));
    }
    assert!(
        !sent
            .iter()
            .any(|document| document == graphql::CREATE_ISSUES),
        "no task is created beside one that cannot be"
    );
    for title in ["Roll it out".to_owned()]
        .into_iter()
        .chain((0..TASKS).map(|task| format!("Roll out service {task}")))
    {
        assert_eq!(
            plan.github.items_titled(&title),
            Vec::<String>::new(),
            "the board holds none of the plan"
        );
    }

    // And once it names one GitHub knows, the same copy lands.
    let path = plan.root.join("tasks/t3.md");
    let task = std::fs::read_to_string(&path).expect("the task");
    std::fs::write(&path, task.replace("service-3", "service-three")).expect("the task");
    let (output, _) = plan.run(&COPY);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
}
