//! SPIKE `spike-linear-screen-bytes` — a measurement harness, never landed as it stands.
//!
//! What a public copy draws from a private Linear source at the workload budget
//! `linear-bytes-per-public-copy` holds at: a loopback Linear serving one private team of 1,000
//! projects, 2,000 issues and 100 documents, each with a 4 KB body, generated here. A task in a
//! private folder of Markdown, whose body names one private Linear issue URL, one private Linear
//! project URL and one relative Markdown path, is copied twice into a public folder of Markdown,
//! and each copy's requests and response-body bytes at the loopback Linear are printed — once
//! with the screen as the base builds it (`private_inventory`'s listing), and once with the
//! throwaway targeted-lookup prototype (`OTG_SPIKE_TARGETED_SCREEN`).
//!
//! Run one measurement with:
//!
//! ```text
//! cargo test -p onetaskgraph-linear-e2e --test e2e -- public_copy_bytes::measure --exact --nocapture
//! ```
//!
//! (after `cargo build -p onetaskgraph`, which `onetaskgraph:build` otherwise does). `otg-private-screen`
//! grows this into the budget's telemetry journey: the figures are what `telemetry::record` takes.

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{LinearWorkspace, linear_workspace};

const ISSUES: usize = 2_000;
const PROJECTS: usize = 1_000;
const DOCUMENTS: usize = 100;
const BODY: usize = 4_096;

/// The issue and the project the copied task's body names.
const NAMED_ISSUE: usize = 1_234;
const NAMED_PROJECT: usize = 567;

/// A 12-hex-digit slug id, as Linear spells one at the end of a project's or a document's URL.
fn slug_id(kind: u64, n: usize) -> String {
    let mut x = (kind << 40) ^ (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 29;
    format!("{:012x}", x & 0xFFFF_FFFF_FFFF)
}

/// A body of exactly [`BODY`] bytes of prose, distinct per record.
fn body(seed: &str) -> String {
    const WORDS: [&str; 16] = [
        "ledger",
        "service",
        "rollout",
        "migration",
        "review",
        "budget",
        "latency",
        "queue",
        "schema",
        "cache",
        "worker",
        "deadline",
        "retry",
        "metric",
        "owner",
        "release",
    ];
    let mut text = format!("## {seed}\n\n");
    let mut state = seed.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    while text.len() < BODY {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        text.push_str(WORDS[(state % 16) as usize]);
        text.push(if state % 11 == 0 { '\n' } else { ' ' });
    }
    text.truncate(BODY);
    text
}

fn issue_url(n: usize) -> String {
    format!("https://linear.app/acme/issue/FIX-{n}")
}

fn project_url(n: usize) -> String {
    format!(
        "https://linear.app/acme/project/project-{n}-{}",
        slug_id(1, n)
    )
}

/// The generated team: 2,000 issues, 1,000 projects and 100 documents, each with a 4 KB body,
/// each at the URL and under the identifier or slug id Linear gives it.
fn corpus() -> Value {
    let todo = json!({"category": "todo", "name": "Todo"});
    let tasks: Vec<Value> = (1..=ISSUES)
        .map(|n| {
            json!({"id": format!("I-{n}"), "_identifier": format!("FIX-{n}"),
                   "title": format!("Issue {n}"), "content": body(&format!("issue {n}")),
                   "status": todo, "labels": [], "project": format!("P-{}", n % PROJECTS + 1),
                   "url": issue_url(n)})
        })
        .collect();
    let projects: Vec<Value> = (1..=PROJECTS)
        .map(|n| {
            json!({"id": format!("P-{n}"), "_slug_id": slug_id(1, n),
                   "title": format!("Project {n}"), "content": body(&format!("project {n}")),
                   "status": todo, "labels": [], "url": project_url(n)})
        })
        .collect();
    let documents: Vec<Value> = (1..=DOCUMENTS)
        .map(|n| {
            json!({"id": format!("D-{n}"), "_slug_id": slug_id(2, n),
                   "title": format!("Document {n}"), "content": body(&format!("document {n}")),
                   "project": format!("P-{n}"), "labels": [],
                   "url": format!("https://linear.app/acme/document/document-{n}-{}", slug_id(2, n))})
        })
        .collect();
    json!({"tasks": tasks, "projects": projects, "documents": documents, "labels": [],
           "task_dependencies": [], "project_dependencies": []})
}

/// One copy's figures at the loopback Linear.
struct Copied {
    requests: usize,
    bytes: usize,
    /// [`Self::bytes`] with every member the request did not select taken out, as Linear
    /// answers: the loopback answers some members a document does not ask for.
    selected: usize,
    seconds: f64,
    /// Requests by the GraphQL root field they ask for.
    by_root: BTreeMap<String, (usize, usize)>,
}

struct Setup {
    sandbox: Sandbox,
    workspace: LinearWorkspace,
}

impl Setup {
    fn new() -> Self {
        let sandbox = Sandbox::new();
        let (mut config, workspace) = linear_workspace(&sandbox, corpus());
        config["status_mapping"] = crate::fixtures::linear_default_mapping();
        let drafts = sandbox.subdirectory("drafts");
        let tasks = drafts.join("tasks");
        std::fs::create_dir_all(&tasks).expect("a folder");
        std::fs::write(
            tasks.join("other.md"),
            "---\ntitle: Another draft\nstatus: todo\n---\nThe other draft.\n",
        )
        .expect("a record");
        std::fs::write(
            tasks.join("copied.md"),
            format!(
                "---\ntitle: The copied task\nstatus: todo\n---\n\
                 The work follows [the issue]({}) under [the project]({}), and \
                 [the other draft](other.md) says why.\n",
                issue_url(NAMED_ISSUE),
                project_url(NAMED_PROJECT),
            ),
        )
        .expect("a record");
        let public = sandbox.subdirectory("public");
        // The host's shape: a public copy is held to a write policy, here one passing everything.
        let configuration = json!({
            "sources": {
                "drafts": {"plugin": "local-md", "config": {"root": drafts},
                           "visibility": "private"},
                "team": {"plugin": "linear", "config": config, "visibility": "private"},
                "public": {"plugin": "local-md", "config": {"root": public}},
            },
            "write_policy": {
                "check_command": ["python3", "-c",
                    "import sys; sys.stdin.read(); print('{\"verdict\": \"pass\"}')"],
                "visibility_command": ["python3", "-c",
                    "import sys; sys.stdin.read(); print('{\"visibility\": \"private\"}')"],
            },
        });
        sandbox.project_document(&serde_json::to_string_pretty(&configuration).expect("YAML"));
        Self { sandbox, workspace }
    }

    fn copy(&self, targeted: bool) -> (Copied, Value) {
        let mark = self.workspace.served_count();
        let started = Instant::now();
        let mut command = self.sandbox.command();
        command.args(["task", "copy", "drafts:copied", "--to", "public", "--json"]);
        if targeted {
            command.env("OTG_SPIKE_TARGETED_SCREEN", "1");
        }
        let output = command.assert().get_output().clone();
        let seconds = started.elapsed().as_secs_f64();
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}{}",
            stdout(&output),
            stderr(&output)
        );
        let served = self.workspace.served_since(mark);
        let answered = self.workspace.answered_since(mark);
        let mut by_root = BTreeMap::new();
        let mut bytes = 0;
        let mut selected = 0;
        for ((query, _), answer) in served.iter().zip(&answered) {
            // Exactly the body the loopback wrote: `serde_json::to_string` of what it answered.
            let size = serde_json::to_string(answer).expect("JSON").len();
            bytes += size;
            selected += serde_json::to_string(&as_selected(answer, query))
                .expect("JSON")
                .len();
            let root = answer["data"]
                .as_object()
                .map(|data| data.keys().cloned().collect::<Vec<_>>().join("+"))
                .unwrap_or_else(|| query.chars().take(40).collect());
            let entry = by_root.entry(root).or_insert((0, 0));
            entry.0 += 1;
            entry.1 += size;
        }
        let report: Value = serde_json::from_str(&stdout(&output)).expect("JSON");
        (
            Copied {
                requests: served.len(),
                bytes,
                selected,
                seconds,
                by_root,
            },
            report,
        )
    }

    /// The content the public copy of the task holds.
    fn landed(&self, report: &Value) -> String {
        let id = report["items"]
            .as_array()
            .and_then(|outcomes| outcomes.first())
            .and_then(|outcome| outcome["destination"].as_str())
            .unwrap_or_else(|| panic!("a destination: {report}"))
            .to_owned();
        let output = self
            .sandbox
            .command()
            .args(["task", "show", &id, "--json"])
            .assert()
            .success()
            .get_output()
            .clone();
        let shown: Value = serde_json::from_str(&stdout(&output)).expect("JSON");
        shown["items"][0]["item"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }
}

/// `answer` holding only the members `query` names: every object key that is not a word of the
/// document is taken out, but `data` and `errors`.
fn as_selected(answer: &Value, query: &str) -> Value {
    let words: std::collections::BTreeSet<&str> = query
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .collect();
    fn prune(value: &Value, words: &std::collections::BTreeSet<&str>, top: bool) -> Value {
        match value {
            Value::Object(members) => Value::Object(
                members
                    .iter()
                    .filter(|(key, _)| {
                        (top && (*key == "data" || *key == "errors"))
                            || words.contains(key.as_str())
                    })
                    .map(|(key, held)| (key.clone(), prune(held, words, false)))
                    .collect(),
            ),
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| prune(item, words, false)).collect())
            }
            other => other.clone(),
        }
    }
    prune(answer, &words, true)
}

fn run(targeted: bool) -> [Copied; 2] {
    let setup = Setup::new();
    let mode = if targeted { "targeted" } else { "base" };
    let copies = [1, 2].map(|copy| {
        let (copied, report) = setup.copy(targeted);
        let content = setup.landed(&report);
        assert!(
            !content.contains("linear.app") && !content.contains("other.md"),
            "{mode} copy {copy}: every private address is removed: {content}"
        );
        assert!(
            content.contains("the issue") && content.contains("the project"),
            "{mode} copy {copy}: link text is kept: {content}"
        );
        copied
    });
    for (index, copied) in copies.iter().enumerate() {
        println!(
            "{mode} copy {}: {} requests, {} response bytes ({} as selected), {:.1} s",
            index + 1,
            copied.requests,
            copied.bytes,
            copied.selected,
            copied.seconds
        );
        for (root, (requests, bytes)) in &copied.by_root {
            println!("    {root}: {requests} requests, {bytes} bytes");
        }
    }
    copies
}

#[test]
fn measure() {
    println!(
        "workload: one private Linear team of {PROJECTS} projects, {ISSUES} issues and \
         {DOCUMENTS} documents, each body {BODY} bytes; the copied body names one issue URL, one \
         project URL and one relative Markdown path; copied twice into a public folder"
    );
    let base = run(false);
    let targeted = run(true);
    let larger =
        |copies: &[Copied; 2], of: fn(&Copied) -> usize| copies.iter().map(of).max().unwrap();
    println!(
        "linear-bytes-per-public-copy: base {} bytes ({} as selected), targeted {} bytes \
         ({} as selected); target 1000000",
        larger(&base, |copied| copied.bytes),
        larger(&base, |copied| copied.selected),
        larger(&targeted, |copied| copied.bytes),
        larger(&targeted, |copied| copied.selected),
    );
}
