//! A plan on the loopback board, read and approved as a launch and a person do: what the
//! plan-reading and the approval journeys share.
//!
//! The board holds nothing back, so a command's own seconds are its own work. What GitHub would
//! have taken is added once per request it was sent, from [`LATENCIES`].

use onetaskgraph_core::attestation::{
    AttestationKind, AttestationLabel, AttestationRequirement, TaskCheckFilter,
};
use onetaskgraph_core::{AttestRequest, Engine, GlobalId, ProjectReading};
use onetaskgraph_e2e_support::common::{Sandbox, stderr};
use onetaskgraph_e2e_support::entries_told;
use onetaskgraph_e2e_support::fixtures::{
    GitHubBoardFields, document, github_projects_with_items, labelled, recorded_as_document,
};
use onetaskgraph_e2e_support::readings;
use onetaskgraph_github_projects::graphql;
use onetaskgraph_plugin_api::MetadataRecord;
use serde_json::{Value, json};
use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

pub(super) const PROJECT: &str = "PLAN-1";
pub(super) const DESIGN: &str = "DESIGN-1";
/// The kinds a plan's reviews and its design's approval are recorded under.
pub(super) const REVIEW: &str = "plan-review";
pub(super) const APPROVAL: &str = "design-approval";
pub(super) const BAR: &str = "bar-1";
/// How long after its last change this board's plan is first read: past the minute within which
/// a time proves nothing.
pub(super) const SETTLED: u64 = 120;

/// What GitHub takes to answer each request, in milliseconds, connecting included: the medians
/// the `spike-board-launch` and `spike-host-actions` spikes measured against the real board on
/// 2026-12-31, for an answer of the size each request has in these journeys.
// llmlint: ignore-block[tests_hold_no_nonfunctional_thresholds] Recorded latencies a figure is composed of, never a bound anything is held to: onebudgetspec alone judges the figure.
const LATENCIES: [(&str, u64); 6] = [
    (graphql::PLAN_LIGHT, 853),
    (graphql::PLAN_WHOLE, 1_800),
    (graphql::PLAN_OF_DOCUMENT, 1_800),
    (graphql::PLAN_MOVED, 565),
    (graphql::ADD_COMMENT_SEEN, 812),
    (graphql::ADD_COMMENT_READ, 1_035),
];
/// Any other request: one alone in its process, which is what a stray one would be at best.
const ANOTHER: u64 = 950;
// llmlint: ignore-end[tests_hold_no_nonfunctional_thresholds]

/// One request the board was sent, by what it was for, and how large its answer was.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Sent {
    pub what: &'static str,
    pub bytes: usize,
    pub millis: u64,
}

/// One command, timed from its spawn to its exit.
pub(super) struct Timed {
    pub output: Output,
    pub process: Duration,
    pub sent: Vec<Sent>,
}

/// A plan's shape.
pub(super) struct Shape {
    /// Items of other plans on the same board.
    pub others: usize,
    pub tasks: usize,
    /// About how many bytes each task's body holds.
    pub body: usize,
}

pub(super) struct PlanBoard {
    /// A host that holds what it reads of the board, as a host's own configuration has it.
    pub sandbox: Sandbox,
    /// The sources that host configures.
    sources: Value,
    /// Another host reading the same board and holding nothing: what every answer is compared
    /// with.
    pub plain: Sandbox,
    pub github: GitHubBoardFields,
    pub cache: PathBuf,
    /// Whether an instrumented binary writes its coverage profile. It does so as it exits, once
    /// it holds a file every other process writes too, which is no part of a command's own
    /// seconds: a journey that records those turns this off, and others cover the same lines.
    pub profiled: bool,
    /// The binary its commands run.
    pub binary: PathBuf,
}

/// The issue `id` as a plan's copy leaves one on the board.
pub(super) fn issue(
    id: &str,
    title: &str,
    parent: Option<&str>,
    body: &str,
    slot: &Value,
) -> Value {
    json!({"item": format!("ITEM-{id}"), "id": id, "type": "Issue", "title": title,
           "body": format!("{body}\n\n<!-- onetaskgraph.metadata\n{slot}\n-->"),
           "createdAt": "2026-09-01T00:00:00Z", "updatedAt": "2026-09-01T00:00:00Z", "itemUpdatedAt": "2026-09-01T00:00:00Z", "state": "OPEN", "reason": null, "parent": parent,
           "repo": "nickderobertis/onetaskgraph", "status": "Todo", "origin": "",
           "labels": [["L-plan", "plan", "ededed"]]})
}

/// One item of another plan on the same board: a project every tenth, and its tasks between.
fn other(index: usize) -> Value {
    let project = index - index % 10;
    let slot = if index == project {
        json!({"onetaskgraph.item_kind": "project"})
    } else {
        json!({})
    };
    issue(
        &format!("OTHER-{index}"),
        &format!("Earlier item {index}"),
        (index != project)
            .then(|| format!("OTHER-{project}"))
            .as_deref(),
        "An item of an earlier plan.",
        &slot,
    )
}

/// Markdown of about `bytes` bytes, no two seeds alike, of the forms a plan's task is written in.
pub(super) fn prose(seed: usize, bytes: usize) -> String {
    let mut text = format!("## What task {seed} does\n\n");
    let mut line = 0;
    while text.len() < bytes {
        line += 1;
        text.push_str(&format!(
            "- **Step {seed}.{line}:** read `crates/part-{line}/src/lib.rs`, then change what it \
             answers for a plan held since [revision {line}](https://example.invalid/{seed}/{line}), \
             because *one* of its readers relies on it.\n"
        ));
        if line % 9 == 0 {
            text.push_str(&format!(
                "\n### Part {line}\n\n```rust\nlet step = {line};\n```\n\n| Name | Limit |\n|---|--:|\n| `part-{line}` | {line} |\n\n"
            ));
        }
    }
    text
}

/// Where the design's one image is served, and the metadata recording it.
pub(super) fn image(sha256: &str) -> (String, Value) {
    let url = format!(
        "https://github.com/user-attachments/assets/{}",
        &sha256[..8]
    );
    let recorded = json!({"flow.png": {"url": url, "sha256": sha256}});
    (url, recorded)
}

/// The design document, showing the image of `sha256`.
pub(super) fn design(text: &str, sha256: &str) -> (String, Value) {
    let (url, recorded) = image(sha256);
    (
        format!("{text}\n\n![The flow]({url})"),
        recorded_as_document(json!({"onetaskgraph.assets": recorded})),
    )
}

pub(super) fn id(native: &str) -> GlobalId {
    format!("board:{native}").parse().expect("a qualified id")
}

pub(super) fn requirements() -> Vec<AttestationRequirement> {
    [REVIEW, APPROVAL]
        .iter()
        .map(|kind| AttestationRequirement {
            kind: AttestationKind::new(*kind).unwrap(),
            bar: Some(AttestationLabel::new("bar", BAR).unwrap()),
        })
        .collect()
}

impl PlanBoard {
    /// A board of `shape` holding a plan whose tasks each wait on the one before, and whose
    /// design shows an image; nothing of it reviewed yet, and nothing held by this host.
    pub fn new(shape: &Shape) -> Self {
        Self::holding_in(shape, None)
    }

    /// [`Self::new`], another board whose plans this host holds in `cache`, where one is given.
    pub fn holding_in(shape: &Shape, cache: Option<PathBuf>) -> Self {
        let sandbox = Sandbox::new();
        let mut items: Vec<Value> = (0..shape.others).map(other).collect();
        items.push(issue(
            PROJECT,
            "A plan to read at once",
            None,
            "What the plan is for.",
            &json!({"onetaskgraph.item_kind": "project"}),
        ));
        items.extend((1..=shape.tasks).map(|n| {
            issue(
                &format!("STEP-{n}"),
                &format!("Step {n}"),
                Some(PROJECT),
                &prose(n, shape.body),
                &json!({"plan.area": "reads"}),
            )
        }));
        let (body, slot) = design(&prose(0, shape.body.min(40_000)), &"a".repeat(64));
        items.push(issue(
            DESIGN,
            &labelled("How a plan is read"),
            Some(PROJECT),
            &body,
            &slot,
        ));
        let (config, github) = github_projects_with_items(&sandbox, items);
        for n in 2..=shape.tasks {
            github.block(&format!("STEP-{n}"), &[format!("STEP-{}", n - 1)]);
        }
        let cache = cache.unwrap_or_else(|| sandbox.subdirectory("board-cache"));
        sandbox.secrets_file("GITHUB_PROJECTS_FIXTURE_TOKEN=test-token\n");
        let sources = json!({
            "board": {"plugin": "github-projects", "config": config,
                      "cache": {"enabled": true, "dir": cache}},
        });
        sandbox.project_document(&document(&sources));
        let plain = Sandbox::new();
        plain.secrets_file("GITHUB_PROJECTS_FIXTURE_TOKEN=test-token\n");
        plain.project_document(&document(&json!({
            "board": {"plugin": "github-projects", "config": config},
        })));
        Self {
            sandbox,
            sources,
            plain,
            github,
            cache,
            profiled: true,
            binary: onetaskgraph_e2e_support::binary().to_path_buf(),
        }
    }

    /// Configure `vault` beside the board, a source declared private.
    pub fn with_vault(&self, vault: &Value) {
        let mut sources = self.sources.clone();
        sources["vault"] = vault.clone();
        sources["vault"]["visibility"] = json!("private");
        self.sandbox.project_document(&document(&sources));
    }

    /// Every task, the project and the design reviewed, and the design approved.
    pub fn reviewed(self, tasks: usize) -> Self {
        let engine = self.engine();
        block_on(async {
            let records = (1..=tasks)
                .map(|n| (MetadataRecord::Task, format!("STEP-{n}")))
                .chain([
                    (MetadataRecord::Project, PROJECT.to_owned()),
                    (MetadataRecord::Document, DESIGN.to_owned()),
                ]);
            for (record, native) in records {
                let request = AttestRequest {
                    id: id(&native),
                    kind: AttestationKind::new(REVIEW).unwrap(),
                    by: AttestationLabel::new("by", "reviewer").unwrap(),
                    bar: AttestationLabel::new("bar", BAR).unwrap(),
                    excludes: Vec::new(),
                    note: None,
                    if_version: None,
                };
                engine.attest(record, &request).await.unwrap();
            }
        });
        drop(engine);
        let key = self.snapshot(&[]);
        self.approved(&key);
        self
    }

    /// An engine linked as a Rust caller links one, built afresh: it starts with only what the
    /// cache directory holds.
    pub fn engine(&self) -> Engine {
        linked(&self.sandbox)
    }

    /// The plan as the board holds it now.
    pub fn read(&self) -> ProjectReading {
        block_on(self.engine().read_project(&id(PROJECT))).expect("the plan reads")
    }

    /// The plan as this host holds it.
    pub fn held(&self) -> Option<ProjectReading> {
        block_on(self.engine().held_project(&id(PROJECT))).expect("a held plan reads")
    }

    /// Every request the board has been sent since `mark`.
    pub fn sent_since(&self, mark: usize) -> Vec<Sent> {
        self.github
            .served_since(mark)
            .into_iter()
            .map(|(query, variables)| {
                let plain = graphql::without_reported_cost(&query).unwrap_or(query);
                let query = graphql::inventoried(&plain);
                let what = graphql::DOCUMENTS
                    .iter()
                    .find(|(held, _)| *held == query)
                    .map_or("a request no document names", |(_, what)| *what);
                let bytes = if query == graphql::PLAN_LIGHT || query == graphql::PLAN_WHOLE {
                    self.github.graphql(&plain, &variables).to_string().len()
                } else {
                    0
                };
                Sent {
                    what,
                    bytes,
                    millis: LATENCIES
                        .iter()
                        .find(|(held, _)| *held == query)
                        .map_or(ANOTHER, |(_, millis)| *millis),
                }
            })
            .collect()
    }

    /// What `work` answers, and what the board was sent for it.
    pub fn sending<T>(&self, work: impl FnOnce() -> T) -> (T, Vec<&'static str>) {
        let mark = self.github.served_count();
        let answer = work();
        let sent = self.sent_since(mark).iter().map(|sent| sent.what).collect();
        (answer, sent)
    }

    /// Run the built binary with `arguments`, `input` on its standard input, from spawn to exit.
    pub fn timed(&self, arguments: &[&str], input: &str) -> Timed {
        self.timed_on(&self.sandbox, arguments, input)
    }

    /// [`Self::timed`], on the host of `sandbox`.
    pub fn timed_on(&self, sandbox: &Sandbox, arguments: &[&str], input: &str) -> Timed {
        let mark = self.github.served_count();
        let mut command = sandbox.subprocess(&self.binary);
        command
            .args(arguments)
            .current_dir(sandbox.project())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if !self.profiled {
            command.env("LLVM_PROFILE_FILE", "/dev/null");
        }
        let started = Instant::now();
        let mut child = command.spawn().expect("the binary starts");
        child
            .stdin
            .take()
            .expect("its standard input")
            .write_all(input.as_bytes())
            .or_else(|error| match error.kind() {
                // A command that reads no input may have exited already.
                std::io::ErrorKind::BrokenPipe => Ok(()),
                _ => Err(error),
            })
            .expect("its input is written");
        let output = child.wait_with_output().expect("the binary exits");
        let process = started.elapsed();
        Timed {
            output,
            process,
            sent: self.sent_since(mark),
        }
    }

    /// `document approval snapshot` of the design, with `more` arguments.
    pub fn snapshot(&self, more: &[&str]) -> Value {
        let mut arguments = vec![
            "document",
            "approval",
            "snapshot",
            "board:DESIGN-1",
            "--kind",
            APPROVAL,
            "--bar",
            BAR,
            "--json",
        ];
        arguments.extend(more);
        answered(&self.timed(&arguments, ""))
    }

    /// `document approval record` under `key`, or `undo`, as a person approving runs it.
    pub fn decided(&self, verb: &str, key: &Value) -> Timed {
        let request = json!({"board_copy": key["board_copy"], "key": key["key"],
                             "actor": "ada", "on_behalf_of": null});
        let mut arguments = vec!["document", "approval", verb, "--kind", APPROVAL];
        if verb == "record" {
            arguments.extend(["--bar", BAR]);
        }
        self.timed(&arguments, &request.to_string())
    }

    /// The design approved under `key`.
    pub fn approved(&self, key: &Value) -> Timed {
        let recorded = self.decided("record", key);
        assert_eq!(
            answered(&recorded),
            *key,
            "the approval was recorded: {:?}",
            recorded.sent
        );
        recorded
    }
}

/// An engine over the configuration `sandbox` holds.
fn linked(sandbox: &Sandbox) -> Engine {
    let environment = onetaskgraph_core::Environment::from_pairs([(
        "XDG_CONFIG_HOME".to_owned(),
        sandbox.config_home().to_string_lossy().into_owned(),
    )]);
    let loaded = onetaskgraph_core::config::load(
        &sandbox.project(),
        &environment,
        &onetaskgraph_core::config::Layer::default(),
    )
    .expect("the configuration loads");
    Engine::build(&loaded.config, &loaded.secrets)
}

/// What a command that succeeded printed.
pub(super) fn answered(timed: &Timed) -> Value {
    assert!(
        timed.output.status.success(),
        "exit {:?}: {}",
        timed.output.status.code(),
        stderr(&timed.output)
    );
    serde_json::from_slice(&timed.output.stdout).expect("JSON")
}

pub(super) fn block_on<T>(work: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
        .block_on(work)
}

/// What the separate reads and the single checks say of the plan, with nothing held.
pub(super) fn separately(board: &PlanBoard) -> (Value, Vec<Value>) {
    let run = |arguments: &[&str]| -> Value {
        let mut arguments = arguments.to_vec();
        arguments.push("--json");
        let timed = board.timed_on(&board.plain, &arguments, "");
        serde_json::from_slice(&timed.output.stdout).unwrap_or_else(|error| {
            panic!("{arguments:?}: {error}: {}", stderr(&timed.output));
        })
    };
    let told = readings::separately(&run, "board:PLAN-1");
    let checked = readings::checked_separately(
        &run,
        "board:PLAN-1",
        &told,
        &[(REVIEW, BAR), (APPROVAL, BAR)],
    );
    (told, checked)
}

/// `reading` checked against the plan's reviews and its approval.
pub(super) fn checked(board: &PlanBoard, reading: &ProjectReading) -> Vec<Value> {
    let batch = block_on(board.engine().check_reading(
        reading,
        &requirements(),
        &TaskCheckFilter::default(),
        &[],
    ))
    .expect("the reading checks");
    entries_told!(batch)
}

/// The recording a budget's report reads.
pub(super) fn recording(
    budget: &str,
    seconds: f64,
    detail: &str,
    workload: &Value,
    runs: usize,
) -> Value {
    json!({"budget": budget, "value": seconds, "detail": detail, "workload": workload,
           "runs": runs})
}

/// The budget approving a design is held to.
pub(super) const APPROVAL_BUDGET: &str = "plan-approval-seconds";

/// The budget reading and checking an unchanged plan is held to.
pub(super) const READ_BUDGET: &str = "plan-read-seconds";

/// Where this crate's suites record what its budgets read.
pub(super) fn telemetry_directory() -> PathBuf {
    onetaskgraph_e2e_support::telemetry::suite_directory(
        "GITHUB_ASSET_TELEMETRY_DIR",
        "onetaskgraph-github-projects-e2e",
    )
}

/// The workload both budgets are measured at.
pub(super) const MEASURED: Shape = Shape {
    others: 2_000,
    tasks: 20,
    body: 60_000,
};

/// What a recording at [`MEASURED`] says it was of, its bodies holding `bytes` in all.
pub(super) fn measured_workload(bytes: usize) -> Value {
    json!({"board": MEASURED.others, "tasks": MEASURED.tasks, "documents": 1, "images": 1,
           "body_megabytes": (bytes as f64 / 100_000.0).round() / 10.0, "held": true})
}
