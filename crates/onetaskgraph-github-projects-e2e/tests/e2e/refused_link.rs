//! A plan copy onto a GitHub Projects board writes each dependency link exactly once, and a copy
//! the board refuses a link of names what it attempted.
//!
//! Each fixture plan is laid in a folder of Markdown configured as ai-orchestrator's `authoring`
//! source is — declared private — and copied with `project copy <plan> --to plans --documents
//! --no-interactive` through the binary onto the loopback board, configured as that host's
//! `plans` board is: public, its cache on, and a `write_policy` screening through the released
//! onevcs. The board refuses an `addBlockedBy` naming an `(issueId, blockingIssueId)` pair it
//! already holds exactly as GitHub does ([`DUPLICATE_BLOCKED_BY`]), as every loopback board does.
//!
//! Every plan here is one spike `spike-refused-link` measured refused at v0.18.3, its records
//! carrying the `onetaskgraph.attestations` `review-plan` writes: then the copy's follow-up write
//! of each attested record bound a row of the item read before the held-back batch wrote its
//! `Status` and links, sent that `Status` again and a lone `addBlockedBy` for a pair the batch had
//! written, and GitHub refused it as "Target issue has already been taken" — and the copy deleted
//! every issue it had made. A copy without the write policy, the attestations or `--documents`
//! did not reach that write, which is why each journey here sets all three.

use super::asset_board::{Board, Call};
use onetaskgraph_e2e_support::{
    binary,
    clock::SimulatedClock,
    common::{Sandbox, stderr, stdout},
    fixtures::{DUPLICATE_BLOCKED_BY, GitHubBoardFields, document, github_projects_with_items},
    onevcs::{BoundaryRecord, OnevcsHome},
};
use onetaskgraph_github_projects::graphql;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::{Output, Stdio},
};

/// The repository the host's `plans` board files an issue naming none in.
const BOARD_REPOSITORY: &str = "nickderobertis/ai-orchestrator";

/// The failing plan's three tasks, in the order the folder lists them.
const FAILING_TASKS: [&str; 3] = [
    "feat-publish-post-evidence-comments-on-a-ticket-whichever-host-owns-it-keeping-every-other-write-the-owner-s",
    "fix-deps-adopt-the-onefollowup-that-posts-evidence-comments-on-a-ticket-whichever-host-owns-it",
    "send-the-skills-batch-s-held-evidence-comments-to-the-four-tickets-other-hosts-own-and-confirm-each-landed-once",
];

/// This plan's two tasks, in the order the folder lists them: the fix, then its adoption.
const THIS_PLAN_TASKS: [&str; 2] = [
    "fix-copy-write-each-dependency-link-of-a-board-copy-once-and-name-what-a-refused-copy-attempted",
    "fix-deps-adopt-the-onetaskgraph-whose-board-copies-keep-every-dependency-link",
];

/// The fixture records, as `ai-orchestrator/.plans` held them when the copy failed.
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/refused-link")
}

/// One plan a journey copies: its project id, and every record of it, by the path under the
/// folder's root it is written at.
#[derive(Clone)]
struct Shape {
    project: &'static str,
    records: Vec<(String, String)>,
    /// The image each document stores, by its path under the folder's root.
    assets: Vec<(String, Vec<u8>)>,
}

/// `record` with `attestations`, a metadata entry's lines, put first under its `metadata` —
/// which it is given when it has none.
fn attested(record: &str, attestations: &str) -> String {
    match record.find("\nmetadata:\n") {
        Some(at) => {
            let at = at + "\nmetadata:\n".len();
            format!("{}{attestations}{}", &record[..at], &record[at..])
        }
        None => record.replacen("\n---\n", &format!("\nmetadata:\n{attestations}---\n"), 1),
    }
}

/// The `onetaskgraph.attestations` entry of the failing plan's record at `relative`, its lines
/// as they are: the `plan-review` record `review-plan` writes on every record of a plan.
fn attestations_of(relative: &str) -> String {
    let record = read(&format!("cross-host-evidence/{relative}"));
    let mut entry = String::new();
    let mut taking = false;
    for line in record.lines() {
        if line == "  onetaskgraph.attestations:" {
            taking = true;
        } else if taking && !line.starts_with("    ") {
            break;
        }
        if taking {
            entry.push_str(line);
            entry.push('\n');
        }
    }
    entry
}

/// `text` with its front matter's top-level `key` block removed.
fn without_block(front: &str, key: &str) -> String {
    let mut kept = String::new();
    let mut skipping = false;
    for line in front.lines() {
        if line.starts_with(&format!("{key}:")) {
            skipping = true;
            continue;
        }
        if skipping && (line.starts_with("- ") || line.starts_with("  ")) {
            continue;
        }
        skipping = false;
        kept.push_str(line);
        kept.push('\n');
    }
    kept
}

/// A task record with its `repositories` and `depends_on` replaced: `repositories` naming each
/// of `repositories`, and `depends_on` one `blocks` edge to each of `blockers`.
fn reshaped(record: &str, repositories: &[&str], blockers: &[&str]) -> String {
    let body_at = record[4..].find("\n---\n").expect("front matter") + 4;
    let (front, rest) = (&record[4..body_at], &record[body_at..]);
    let mut front = without_block(&without_block(front, "repositories"), "depends_on");
    if !blockers.is_empty() {
        front.push_str("depends_on:\n");
        for blocker in blockers {
            front.push_str(&format!("- id: {blocker}\n  kind: blocks\n  item: task\n"));
        }
    }
    if !repositories.is_empty() {
        front.push_str("repositories:\n");
        for repository in repositories {
            front.push_str(&format!("- github.com/{repository}\n"));
        }
    }
    format!("---\n{front}{}", &rest[1..])
}

/// The design document's one image, stored beside the document named `document`.
fn design_image(document: &str) -> (String, Vec<u8>) {
    let image = "cross-host-evidence-dag.png";
    (
        format!("documents/{document}.assets/{image}"),
        std::fs::read(fixtures().join(format!(
            "cross-host-evidence/documents/cross-host-evidence-2026-12-09-design.assets/{image}"
        )))
        .expect("the design document's image"),
    )
}

fn read(relative: &str) -> String {
    std::fs::read_to_string(fixtures().join(relative)).expect("a fixture record")
}

/// The failing plan with each task's repositories and blockers replaced as `tasks` says, the
/// project and the design document as they are.
fn failing_reshaped(tasks: [(&[&str], &[usize]); 3]) -> Shape {
    let mut records = vec![
        (
            "projects/cross-host-evidence-2026-12-09.md".to_owned(),
            read("cross-host-evidence/projects/cross-host-evidence-2026-12-09.md"),
        ),
        (
            "documents/cross-host-evidence-2026-12-09-design.md".to_owned(),
            read("cross-host-evidence/documents/cross-host-evidence-2026-12-09-design.md"),
        ),
    ];
    for (task, (repositories, blockers)) in FAILING_TASKS.iter().zip(tasks) {
        let blockers: Vec<&str> = blockers.iter().map(|at| FAILING_TASKS[*at]).collect();
        records.push((
            format!("tasks/{task}.md"),
            reshaped(
                &read(&format!("cross-host-evidence/tasks/{task}.md")),
                repositories,
                &blockers,
            ),
        ));
    }
    Shape {
        project: "cross-host-evidence-2026-12-09",
        records,
        assets: vec![design_image("cross-host-evidence-2026-12-09-design")],
    }
}

/// The plan that failed, ai-orchestrator's `cross-host-evidence-2026-12-09`, as its records were.
fn failing_plan() -> Shape {
    let mut failing = Shape {
        project: "cross-host-evidence-2026-12-09",
        records: Vec::new(),
        assets: vec![design_image("cross-host-evidence-2026-12-09-design")],
    };
    for relative in [
        "projects/cross-host-evidence-2026-12-09.md".to_owned(),
        "documents/cross-host-evidence-2026-12-09-design.md".to_owned(),
    ]
    .into_iter()
    .chain(FAILING_TASKS.iter().map(|task| format!("tasks/{task}.md")))
    {
        let text = read(&format!("cross-host-evidence/{relative}"));
        failing.records.push((relative, text));
    }
    failing
}

/// This plan's own original shape — its project, two design documents, and two tasks in two
/// repositories, the second blocked by the first — with its project and tasks attested as
/// `review-plan` attests them.
fn this_plan_attested() -> Shape {
    let project_review = attestations_of("projects/cross-host-evidence-2026-12-09.md");
    let task_review = attestations_of(&format!("tasks/{}.md", FAILING_TASKS[1]));
    let mut records = vec![(
        "projects/board-copy-links-2026-12-09.md".to_owned(),
        attested(
            &read("board-copy-links/projects/board-copy-links-2026-12-09.md"),
            &project_review,
        ),
    )];
    for task in THIS_PLAN_TASKS {
        records.push((
            format!("tasks/{task}.md"),
            attested(
                &read(&format!("board-copy-links/tasks/{task}.md")),
                &task_review,
            ),
        ));
    }
    let mut assets = Vec::new();
    for (name, title) in [
        (
            "board-copy-links-2026-12-09-design",
            "Board copy dependency link design",
        ),
        (
            "board-copy-links-2026-12-09-spike-refused-link-report",
            "Spike report: the refused dependency link",
        ),
    ] {
        assets.push(design_image(name));
        records.push((
            format!("documents/{name}.md"),
            format!(
                "---\ntitle: '{title}'\nproject: board-copy-links-2026-12-09\n---\n{}\n",
                read("cross-host-evidence/documents/cross-host-evidence-2026-12-09-design.md")
                    .rsplit("\n---\n")
                    .next()
                    .expect("a body")
            ),
        ));
    }
    Shape {
        project: "board-copy-links-2026-12-09",
        records,
        assets,
    }
}

/// What became of one copy.
struct Copied {
    exit: Option<i32>,
    stdout: String,
    stderr: String,
    calls: Vec<Call>,
    /// Every `addBlockedBy` the board refused during it: the issue, its blocker, the alias.
    refused: Vec<(String, String, String)>,
}

/// A folder configured as the host's `authoring` source, holding one plan, and the loopback
/// board configured as its `plans` board — with the write policy screening through the released
/// onevcs as the host's does.
struct Harness {
    sandbox: Sandbox,
    board: Board,
    github: GitHubBoardFields,
    clock: SimulatedClock,
    screening: (OnevcsHome, BoundaryRecord),
    shape: Shape,
}

impl Harness {
    fn new(shape: Shape) -> Self {
        let clock = SimulatedClock::start(1);
        let sandbox = Sandbox::new();
        let (mut config, github) = github_projects_with_items(&sandbox, Vec::new());
        github.file_new_items_without_status(true);
        github.use_repository(BOARD_REPOSITORY);
        let board = Board::new(config["endpoint"].as_str().unwrap(), &clock, 0, None);
        config["endpoint"] = json!(board.endpoint);
        config["pacing"] = json!({});
        config["repository"] = json!(BOARD_REPOSITORY);
        let root = sandbox.subdirectory("plans");
        for (relative, bytes) in shape
            .records
            .iter()
            .map(|(relative, text)| (relative, text.as_bytes()))
            .chain(
                shape
                    .assets
                    .iter()
                    .map(|(relative, bytes)| (relative, bytes.as_slice())),
            )
        {
            let path = root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        let mut home = OnevcsHome::new(&sandbox);
        for name in ["onefollowup", "ai-orchestrator", "onetaskgraph"] {
            home.public("nickderobertis", name);
        }
        let record = home.recorded_sanitizing(&sandbox, json!([]));
        board.count_screening(record.counter());
        let sources = json!({
            "authoring": {"plugin": "local-md", "visibility": "private",
                          "config": {"root": std::fs::canonicalize(&root).unwrap()}},
            "plans": {"plugin": "github-projects", "visibility": "public", "config": config,
                      "cache": {"enabled": true, "dir": sandbox.subdirectory("board-cache")}},
        });
        let mut configured: Value = serde_json::from_str(&document(&sources)).unwrap();
        configured["write_policy"] = record.write_policy().clone();
        sandbox.project_document(&configured.to_string());
        Self {
            sandbox,
            board,
            github,
            clock,
            screening: (home, record),
            shape,
        }
    }

    fn run(&self, arguments: &[&str]) -> Output {
        let lease = self.clock.lease(0);
        let mut command = self.sandbox.subprocess(binary());
        command
            .env("ONEVCS_HOME", self.screening.0.path())
            .args(arguments)
            .envs(self.clock.client_env(0))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let output = command.spawn().unwrap().wait_with_output().unwrap();
        lease.wait_for_detach();
        output
    }

    /// `project copy <plan> --to plans --documents --no-interactive`, the command that failed.
    fn copy(&self) -> Copied {
        let before = self.board.calls_count();
        let refused_before = self.github.refused_blocked_by().len();
        let id = format!("authoring:{}", self.shape.project);
        let output = self.run(&[
            "project",
            "copy",
            id.as_str(),
            "--to",
            "plans",
            "--documents",
            "--no-interactive",
        ]);
        Copied {
            exit: output.status.code(),
            stdout: stdout(&output),
            stderr: stderr(&output),
            calls: self.board.calls_since(before),
            refused: self.github.refused_blocked_by()[refused_before..].to_vec(),
        }
    }

    /// Every task's title, by its id in the folder.
    fn task_titles(&self) -> BTreeMap<String, String> {
        self.shape
            .records
            .iter()
            .filter_map(|(relative, text)| {
                let id = relative.strip_prefix("tasks/")?.strip_suffix(".md")?;
                Some((id.to_owned(), front_title(text)))
            })
            .collect()
    }

    /// Every link the plan holds, as `(task, task it is blocked by)` by title.
    fn planned_links(&self) -> Vec<(String, String)> {
        let titles = self.task_titles();
        let mut links = Vec::new();
        for (relative, text) in &self.shape.records {
            let Some(id) = relative
                .strip_prefix("tasks/")
                .and_then(|name| name.strip_suffix(".md"))
            else {
                continue;
            };
            for blocker in front_blockers(text) {
                links.push((titles[id].clone(), titles[&blocker].clone()));
            }
        }
        links.sort();
        links
    }

    /// Every link the board holds between issues the copy made, as `(issue, issue blocking
    /// it)` by title, as many times as the board holds it.
    fn held_links(&self) -> Vec<(String, String)> {
        let titles: BTreeMap<String, String> = self
            .github
            .issues()
            .iter()
            .filter_map(|issue| {
                Some((
                    issue["id"].as_str()?.to_owned(),
                    issue["title"].as_str()?.to_owned(),
                ))
            })
            .collect();
        let mut held: Vec<(String, String)> = self
            .github
            .blocked_by_pairs()
            .into_iter()
            .filter(|(issue, _)| issue.starts_with("ISSUE-"))
            .map(|(issue, blocker)| {
                (
                    titles.get(&issue).cloned().unwrap_or(issue),
                    titles.get(&blocker).cloned().unwrap_or(blocker),
                )
            })
            .collect();
        held.sort();
        held
    }
}

/// The `title` of a record's front matter, unquoted.
fn front_title(record: &str) -> String {
    let line = record
        .lines()
        .find_map(|line| line.strip_prefix("title: "))
        .expect("a title");
    match line
        .strip_prefix('\'')
        .and_then(|line| line.strip_suffix('\''))
    {
        Some(quoted) => quoted.replace("''", "'"),
        None => line.trim_matches('"').to_owned(),
    }
}

/// The task ids a record's `depends_on` names.
fn front_blockers(record: &str) -> Vec<String> {
    let front = record[4..].split("\n---\n").next().unwrap_or_default();
    let mut blockers = Vec::new();
    let mut inside = false;
    for line in front.lines() {
        if line == "depends_on:" {
            inside = true;
            continue;
        }
        if inside && !(line.starts_with("- ") || line.starts_with("  ")) {
            inside = false;
        }
        if inside && let Some(id) = line.strip_prefix("- id: ") {
            blockers.push(id.trim().to_owned());
        }
    }
    blockers
}

/// Every `addBlockedBy` one call sent, as `(issue, issue blocking it)`: alone, or as an alias of a
/// batch of held-back writes.
fn blocked_bys(call: &Call) -> Vec<(String, String)> {
    let sent: Value = serde_json::from_slice(&call.bytes).unwrap_or(Value::Null);
    let query = sent["query"].as_str().unwrap_or_default();
    let variables = &sent["variables"];
    let pair = |input: &Value| {
        (
            input["issueId"].as_str().unwrap_or_default().to_owned(),
            input["blockingIssueId"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        )
    };
    if query == graphql::ADD_BLOCKED_BY {
        return vec![pair(&variables["input"])];
    }
    let send = if query == graphql::ADD_BLOCKED_BYS {
        "send"
    } else if query == graphql::WRITE_FIELDS_AND_EDGES {
        "sendBlock"
    } else {
        assert!(
            !query.contains("addBlockedBy"),
            "an addBlockedBy in a document this journey does not know: {query}"
        );
        return Vec::new();
    };
    (0..onetaskgraph_github_projects::WRITE_BATCH)
        .filter(|slot| variables[format!("{send}{slot}")] == true)
        .map(|slot| pair(&variables[format!("block{slot}")]))
        .collect()
}

/// Every `addBlockedBy` `copied` sent, in order.
fn sent_links(copied: &Copied) -> Vec<(String, String)> {
    copied.calls.iter().flat_map(blocked_bys).collect()
}

/// Copy `shape` onto a fresh board, then copy it again bound to what the first copy made, and
/// hold both to every dependency link landing once: the first copy succeeds with every planned
/// link on the board exactly once, each pair's `addBlockedBy` sent at most once and none
/// refused; the second succeeds sending no `addBlockedBy` at all and leaves the links as they
/// were.
fn copies_each_link_once(shape: Shape) {
    let harness = Harness::new(shape);
    let planned = harness.planned_links();
    assert!(
        !planned.is_empty(),
        "a plan holding no link proves nothing here"
    );

    let first = harness.copy();
    assert_eq!(
        first.exit,
        Some(0),
        "the copy failed\nstdout: {}\nstderr: {}",
        first.stdout,
        first.stderr
    );
    assert!(
        first.refused.is_empty(),
        "the board refused links the copy sent: {:?}",
        first.refused
    );
    let sent = sent_links(&first);
    for pair in &sent {
        assert_eq!(
            sent.iter().filter(|other| *other == pair).count(),
            1,
            "the copy sent the addBlockedBy of {pair:?} more than once: {sent:?}"
        );
    }
    assert_eq!(
        sent.len(),
        planned.len(),
        "the copy sent {sent:?} for the plan's links {planned:?}"
    );
    assert_eq!(
        harness.held_links(),
        planned,
        "the board does not hold each of the plan's links exactly once"
    );

    let again = harness.copy();
    assert_eq!(
        again.exit,
        Some(0),
        "the bound re-copy failed\nstdout: {}\nstderr: {}",
        again.stdout,
        again.stderr
    );
    assert_eq!(
        sent_links(&again),
        Vec::<(String, String)>::new(),
        "a re-copy of the same plan sent an addBlockedBy"
    );
    assert!(again.refused.is_empty(), "{:?}", again.refused);
    assert_eq!(harness.held_links(), planned);
}

#[test]
fn the_failing_plans_own_records_copy_with_each_link_once() {
    copies_each_link_once(failing_plan());
}

#[test]
fn a_plan_whose_tasks_each_name_one_repository_copies_with_each_link_once() {
    copies_each_link_once(failing_reshaped([
        (&["nickderobertis/onefollowup"], &[]),
        (&["nickderobertis/ai-orchestrator"], &[0]),
        (&["nickderobertis/ai-orchestrator"], &[1]),
    ]));
}

#[test]
fn a_plan_whose_tasks_are_all_in_one_repository_copies_with_each_link_once() {
    copies_each_link_once(failing_reshaped([
        (&["nickderobertis/ai-orchestrator"], &[]),
        (&["nickderobertis/ai-orchestrator"], &[0]),
        (&["nickderobertis/ai-orchestrator"], &[1]),
    ]));
}

/// Each task blocked by the one the folder lists after it, the last naming no repository.
#[test]
fn a_plan_whose_links_run_against_the_folders_order_copies_with_each_link_once() {
    copies_each_link_once(failing_reshaped([
        (&["nickderobertis/onefollowup"], &[1]),
        (&["nickderobertis/ai-orchestrator"], &[2]),
        (&[], &[]),
    ]));
}

#[test]
fn this_plans_attested_two_task_shape_copies_with_its_link_once() {
    copies_each_link_once(this_plan_attested());
}

/// A copy whose link the board refuses exits non-zero, and its refusal names the link it was
/// refused — both of its tasks, by their ids in the folder, and the issue each had been made as
/// — and every issue it made and took back; the board then holds none of them.
#[test]
fn a_copy_refused_a_link_names_the_link_and_every_issue_it_took_back() {
    let harness = Harness::new(failing_plan());
    harness.github.refuse_every_blocked_by(true);
    let copied = harness.copy();
    assert_ne!(copied.exit, Some(0), "stdout: {}", copied.stdout);
    let (issue, blocker, _) = copied
        .refused
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("the board refused no link: {}", copied.stderr));
    assert!(
        copied.stderr.contains(DUPLICATE_BLOCKED_BY),
        "the refusal does not say what GitHub said: {}",
        copied.stderr
    );
    let titles = harness.task_titles();
    let by_title: BTreeMap<&str, &str> = titles
        .iter()
        .map(|(id, title)| (title.as_str(), id.as_str()))
        .collect();
    let created = created_issues(&copied.calls);
    assert!(
        created.len() >= 5,
        "the copy made {created:?}; the plan is a project, three tasks and a document"
    );
    let task_of = |issue: &str| {
        let title = created
            .iter()
            .find(|(id, _)| id == issue)
            .map(|(_, title)| title.as_str())
            .unwrap_or_else(|| panic!("{issue} is no issue this copy made: {created:?}"));
        format!("authoring:{}", by_title[title])
    };
    for (task, issue) in [(task_of(&issue), &issue), (task_of(&blocker), &blocker)] {
        assert!(
            copied
                .stderr
                .contains(&format!("{task} (created by this copy as plans:{issue})")),
            "the refusal does not name {task}, made as {issue}, of the refused link: {}",
            copied.stderr
        );
    }
    for (id, title) in &created {
        assert!(
            !harness.github.holds_issue(id),
            "the board still holds {id}, {title:?}"
        );
        assert!(
            copied
                .stderr
                .contains(&format!("plans:{id} (copied from authoring:")),
            "the refusal does not name {id}, {title:?}, as taken back: {}",
            copied.stderr
        );
    }
}

/// A bound re-copy whose new link the board refuses — sent alone, by the write of the task it
/// blocks — exits non-zero naming that link by both of its tasks' ids in the folder and the
/// issues they were copied to, and leaves the board's links as they were.
#[test]
fn a_recopy_refused_a_new_link_names_the_link() {
    let unlinked = failing_reshaped([
        (&["nickderobertis/onefollowup"], &[]),
        (&["nickderobertis/ai-orchestrator"], &[]),
        (&["nickderobertis/ai-orchestrator"], &[]),
    ]);
    let harness = Harness::new(unlinked);
    let first = harness.copy();
    assert_eq!(first.exit, Some(0), "{}", first.stderr);
    let created = created_issues(&first.calls);
    let issue_of = |task: &str| {
        let title = &harness.task_titles()[task];
        created
            .iter()
            .find(|(_, made)| made == title)
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| panic!("no issue was made for {task}: {created:?}"))
    };
    let (near, far) = (FAILING_TASKS[1], FAILING_TASKS[0]);
    let relative = format!("tasks/{near}.md");
    let path = harness.sandbox.subdirectory("plans").join(&relative);
    let record = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        reshaped(&record, &["nickderobertis/ai-orchestrator"], &[far]),
    )
    .unwrap();
    harness.github.refuse_every_blocked_by(true);

    let again = harness.copy();
    assert_ne!(again.exit, Some(0), "stdout: {}", again.stdout);
    assert_eq!(
        again
            .refused
            .iter()
            .map(|(issue, blocker, alias)| (issue.clone(), blocker.clone(), alias.as_str()))
            .collect::<Vec<_>>(),
        [(issue_of(near), issue_of(far), "addBlockedBy")],
        "the board was sent the new link alone, and only it: {}",
        again.stderr
    );
    assert!(
        again.stderr.contains(&format!(
            "GitHub refused adding issue {} as blocking issue {}",
            issue_of(far),
            issue_of(near)
        )),
        "the refusal does not say which link it was: {}",
        again.stderr
    );
    assert!(
        again.stderr.contains(&format!(
            "authoring:{near} (written by this copy over plans:{})",
            issue_of(near)
        )),
        "the refusal does not name the task the link was written onto: {}",
        again.stderr
    );
    assert_eq!(
        harness.held_links(),
        Vec::<(String, String)>::new(),
        "the refused re-copy left a link behind"
    );
}

/// Every issue the creates in `calls` made, by the id the loopback board gave it — `ISSUE-<n>`
/// in the order it created them — and the title it was created with.
fn created_issues(calls: &[Call]) -> Vec<(String, String)> {
    let mut created = Vec::new();
    for call in calls {
        let sent: Value = serde_json::from_slice(&call.bytes).unwrap_or(Value::Null);
        let query = sent["query"].as_str().unwrap_or_default();
        if call.status != 200 {
            continue;
        }
        let mut titles = Vec::new();
        if query == graphql::CREATE_ISSUE {
            titles.push(
                sent["variables"]["input"]["title"]
                    .as_str()
                    .unwrap_or_default(),
            );
        } else if query == graphql::CREATE_ISSUES {
            for slot in 0..onetaskgraph_github_projects::MUTATION_BATCH {
                if sent["variables"][format!("send{slot}")] == true {
                    titles.push(
                        sent["variables"][format!("create{slot}")]["title"]
                            .as_str()
                            .unwrap_or_default(),
                    );
                }
            }
        }
        for title in titles {
            created.push((format!("ISSUE-{}", created.len() + 1), title.to_owned()));
        }
    }
    created
}

/// The loopback board's GitHub rule every journey of this suite relies on, held without a binary:
/// an `addBlockedBy` of a pair the board holds is refused with GitHub's message at its alias —
/// sent alone or among others, whose new pairs still land — while a pair it no longer holds lands
/// again; and a board told to refuse every link refuses one it does not hold.
#[test]
fn the_loopback_board_refuses_a_held_blocked_by_pair_as_github_does() {
    let sandbox = Sandbox::new();
    let (_, github) = github_projects_with_items(&sandbox, Vec::new());
    let add = |issue: &str, blocker: &str| {
        github.graphql_response(
            graphql::ADD_BLOCKED_BY,
            &json!({"input": {"issueId": issue, "blockingIssueId": blocker}}),
        )
    };
    // The fixture's own `T-1` is blocked by `T-2` already.
    let refused = add("T-1", "T-2");
    assert_eq!(refused["data"]["addBlockedBy"], Value::Null, "{refused}");
    assert_eq!(refused["errors"][0]["message"], DUPLICATE_BLOCKED_BY);
    assert_eq!(refused["errors"][0]["path"], json!(["addBlockedBy"]));
    let landed = add("T-2", "T-3");
    assert_eq!(
        landed["data"]["addBlockedBy"]["issue"]["id"], "T-2",
        "{landed}"
    );
    let removed = github.graphql_response(
        graphql::REMOVE_BLOCKED_BY,
        &json!({"input": {"issueId": "T-2", "blockingIssueId": "T-3"}}),
    );
    assert!(removed.get("errors").is_none(), "{removed}");
    assert!(add("T-2", "T-3").get("errors").is_none());
    let mut variables = serde_json::Map::new();
    for slot in 0..onetaskgraph_github_projects::WRITE_BATCH {
        let pair = if slot == 1 {
            ("T-4", "T-1")
        } else {
            ("T-3", "T-2")
        };
        variables.insert(
            format!("block{slot}"),
            json!({"issueId": pair.0, "blockingIssueId": pair.1}),
        );
        variables.insert(format!("send{slot}"), json!(slot < 2));
    }
    let batch = github.graphql_response(graphql::ADD_BLOCKED_BYS, &Value::Object(variables));
    assert_eq!(batch["data"]["block0"], Value::Null, "{batch}");
    assert_eq!(batch["errors"][0]["path"], json!(["block0"]));
    assert_eq!(batch["errors"][0]["message"], DUPLICATE_BLOCKED_BY);
    assert_eq!(batch["data"]["block1"]["issue"]["id"], "T-4", "{batch}");
    github.refuse_every_blocked_by(true);
    let unheld = add("T-4", "T-2");
    assert_eq!(
        unheld["errors"][0]["message"], DUPLICATE_BLOCKED_BY,
        "{unheld}"
    );
    assert_eq!(
        github.refused_blocked_by(),
        [
            (
                "T-1".to_owned(),
                "T-2".to_owned(),
                "addBlockedBy".to_owned()
            ),
            ("T-3".to_owned(), "T-2".to_owned(), "block0".to_owned()),
            (
                "T-4".to_owned(),
                "T-2".to_owned(),
                "addBlockedBy".to_owned()
            ),
        ]
    );
    assert_eq!(
        github
            .blocked_by_pairs()
            .iter()
            .filter(|pair| *pair == &("T-1".to_owned(), "T-2".to_owned()))
            .count(),
        1,
        "a held pair is never recorded twice"
    );
}
