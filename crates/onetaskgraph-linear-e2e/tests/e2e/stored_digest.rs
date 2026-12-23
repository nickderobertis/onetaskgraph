//! A rendering written to Linear records the digest of what Linear stores, through the binary.
//!
//! The loopback Linear is made to store every long form it is written as spike
//! `spike-linear-stored-content` measured real Linear storing it — `- ` bullets come back `* `, a
//! delimiter row `| -- |`, a domain-like token linked, brackets and tildes escaped, `_y_` as
//! `*y*`, a list item's next lines run on under it, a fence and a lone image set apart by blank
//! lines, and the rest `fixtures::LinearMarkdown::Measured` names — so a store recording the
//! digest of what it *sent* would record one no read matches. The store predicts none of it: it
//! sends what it composed, reads what Linear stored off the write's own answer, and writes that
//! back once beside the fingerprints recomputed over it. Every journey reads the item back
//! through the binary and hashes its content here, never taking a digest from the engine that
//! wrote it, and reads the workspace's request log for what was sent. A second mode stores a
//! follow-up write otherwise again, which the store refuses as `stored-content-diverged` rather
//! than record.

use std::path::PathBuf;
use std::process::Output;

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{LinearMarkdown, LinearWorkspace, document, linear_workspace_with};

const TEAM_STATES: &[(&str, &str, &str)] = &[
    ("S-ready", "Ready", "unstarted"),
    ("S-working", "Working", "started"),
    ("S-finished", "Finished", "completed"),
    ("S-dropped", "Dropped", "canceled"),
];

const PROJECT_STATUSES: &[(&str, &str)] = &[
    ("Scheduled", "planned"),
    ("Underway", "started"),
    ("Shipped", "completed"),
    ("Abandoned", "canceled"),
];

fn mapping() -> Value {
    json!({
        "todo":        {"task": "Ready",    "project": "Scheduled"},
        "in-progress": {"task": "Working",  "project": "Underway"},
        "done":        {"task": "Finished", "project": "Shipped"},
        "cancelled":   {"task": "Dropped",  "project": "Abandoned"},
    })
}

/// The Markdown every rendering here holds outside code — each thing Linear rewrites, and a
/// numbered line opening `1) ` it keeps — and the same text inside an inline code span and a
/// fenced block, where it is kept.
const BODY: &str = "Goal: {{ goal }}\n\
\n\
- build it\n\
- ship it\n\
\n\
| Step | Owner |\n\
| --- | --- |\n\
| build | ops |\n\
\n\
Ship it to example.com once [x] is ticked, ~2 days, _soon_.\n\
1) Then review it.\n\
\n\
Kept: `- [x] _y_ example.com ~` here.\n\
\n\
```text\n\
- [x] _y_ example.com ~\n\
```\n";

/// A loader document whose one template is a heading over [`BODY`].
fn loader(reference: &str, heading: &str) -> String {
    let source = format!(
        "---\nonetaskgraph_template: 1\nvariables:\n  goal:\n    description: What it is for\n\
         ---\n# {heading}\n{BODY}"
    );
    json!({
        "reference": reference,
        "entry": "entry.md",
        "templates": [{"name": "entry.md", "source": source}],
    })
    .to_string()
}

/// `sha256:` and the hex SHA-256 of `content`, hashed here.
fn sha256(content: &str) -> String {
    let digest = Sha256::digest(content.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{hex}")
}

/// A folder of Markdown `plan` and a loopback Linear workspace `linear`
/// holding one project to file what is created there under, with a loader document for a plan
/// task, a project description and a design document.
struct Plan {
    sandbox: Sandbox,
    workspace: LinearWorkspace,
    plan: PathBuf,
    task: String,
    project: String,
    design: String,
}

impl Plan {
    fn new() -> Self {
        Self::caching(false)
    }

    /// [`Plan::new`], with the Linear source's local cache on when `cache` says so — the store
    /// then reaches the plugin through the cache that stands in front of it.
    fn caching(cache: bool) -> Self {
        Self::configured(if cache {
            Hosting::Cached
        } else {
            Hosting::InProcess
        })
    }

    /// [`Plan::new`], with the Linear source reached as `hosting` says.
    fn configured(hosting: Hosting) -> Self {
        Self::configured_teams(hosting, false)
    }

    fn configured_teams(hosting: Hosting, two_teams: bool) -> Self {
        let sandbox = Sandbox::new();
        let mut held = json!({
            "tasks": [], "documents": [], "labels": [],
            "task_dependencies": [], "project_dependencies": [],
            "projects": [{"id": "P-1", "title": "Home", "content": "Where it lives.",
                          "status": {"category": "todo", "name": "Scheduled"}, "labels": []}],
        });
        if two_teams {
            held["_linear_teams"] =
                json!([{"key":"ALPHA","id":"TEAM-A"},{"key":"BETA","id":"TEAM-B"}]);
            held["_linear_local_assets"] = json!(true);
        }
        let (mut config, workspace) =
            linear_workspace_with(&sandbox, held, TEAM_STATES, PROJECT_STATUSES);
        config["status_mapping"] = mapping();
        let mut second = config.clone();
        if two_teams {
            config["team"] = json!("ALPHA");
            second["team"] = json!("BETA");
        }
        workspace.rewrite_markdown_on_write(LinearMarkdown::Measured);
        let plan = sandbox.subdirectory("plan");
        for kind in ["tasks", "projects", "documents"] {
            std::fs::create_dir_all(plan.join(kind)).expect("a folder");
        }
        let linear = match hosting {
            Hosting::InProcess => json!({"plugin": "linear", "config": config}),
            Hosting::Cached => json!({
                "plugin": "linear",
                "config": config,
                "cache": {"enabled": true, "dir": sandbox.subdirectory("cache")},
            }),
            // The Linear plugin of this build served by the binary's own stdio host, so every
            // request the store makes of it crosses the plugin protocol over a real pipe.
            Hosting::Stdio => json!({
                "plugin": "subprocess",
                "config": {
                    "command": onetaskgraph_e2e_support::binary(),
                    "args": ["plugin-serve", "linear"],
                    "secrets": ["LINEAR_API_KEY"],
                    "settings": config,
                },
            }),
        };
        let mut sources = json!({
            "linear": linear,
            "plan": {"plugin": "local-md", "config": {"root": plan}},
        });
        if two_teams {
            sources["second"] = json!({"plugin":"linear", "config": second});
        }
        sandbox.project_document(&document(&sources));
        let inputs = sandbox.subdirectory("inputs");
        let write = |name: &str, text: String| {
            let path = inputs.join(name);
            std::fs::write(&path, text).expect("a loader document");
            path.display().to_string()
        };
        let task = write("task.json", loader("host:plan-task", "Step"));
        let project = write("project.json", loader("host:plan-description", "Plan"));
        let design = write("design.json", loader("host:design-document", "Design"));
        Self {
            sandbox,
            workspace,
            plan,
            task,
            project,
            design,
        }
    }

    /// One command, and every request the workspace answered for it.
    fn run(&self, arguments: &[&str]) -> (Output, Vec<(String, Value)>) {
        let from = self.workspace.served().len();
        let output = self
            .sandbox
            .command()
            .args(arguments)
            .assert()
            .get_output()
            .clone();
        (output, self.workspace.served()[from..].to_vec())
    }

    /// One command that exits `code`, and every request it sent.
    fn exits(&self, arguments: &[&str], code: i32) -> (Output, Vec<(String, Value)>) {
        let (output, served) = self.run(arguments);
        assert_eq!(
            output.status.code(),
            Some(code),
            "`onetaskgraph {}`\n{}{}",
            arguments.join(" "),
            stdout(&output),
            stderr(&output)
        );
        (output, served)
    }

    /// What a command that had to succeed printed, trimmed.
    fn printed(&self, arguments: &[&str]) -> String {
        stdout(&self.exits(arguments, 0).0).trim().to_owned()
    }

    /// One task, project or document as `<kind> show --json` reads it.
    fn show(&self, kind: &str, id: &str) -> Value {
        let output = self.exits(&[kind, "show", id, "--json"], 0).0;
        let shown: Value = serde_json::from_str(&stdout(&output)).expect("JSON");
        shown["items"][0]["item"].clone()
    }

    /// A copy, answering its report and every request it sent.
    fn copy(&self, arguments: &[&str], code: i32) -> (Value, String, Vec<(String, Value)>) {
        let mut all = arguments.to_vec();
        all.push("--json");
        let (output, served) = self.exits(&all, code);
        let report = serde_json::from_str(&stdout(&output)).expect("a copy report");
        (report, stderr(&output), served)
    }

    /// A rendered project `goal`, a rendered task and a rendered design document filed under it,
    /// all in the folder `plan`: the task's and the document's qualified ids.
    fn rendered_plan(&self) -> (String, String) {
        self.printed(&[
            "project",
            "create",
            "plan",
            "--id",
            "goal",
            "--title",
            "Goal",
            "--template-loader",
            &self.project,
            "--var",
            "goal=Ship the plan",
            "--no-interactive",
        ]);
        let task = self.printed(&[
            "task",
            "create",
            "plan",
            "--project",
            "goal",
            "--title",
            "Build it",
            "--template-loader",
            &self.task,
            "--var",
            "goal=Build the thing",
            "--no-interactive",
        ]);
        let design = self.printed(&[
            "document",
            "create",
            "plan",
            "--project",
            "goal",
            "--title",
            "Design",
            "--template-loader",
            &self.design,
            "--var",
            "goal=Design the thing",
            "--no-interactive",
        ]);
        (task, design)
    }

    /// Copy the rendered plan to Linear — the project with its task, then its design document.
    fn copy_plan(&self, design: &str, code: i32) -> (Vec<Value>, String, Vec<String>) {
        let (project, project_errors, project_served) =
            self.copy(&["project", "copy", "plan:goal", "--to", "linear"], code);
        let (document, document_errors, document_served) =
            self.copy(&["document", "copy", design, "--to", "linear"], code);
        let mut items: Vec<Value> = project["items"].as_array().expect("items").clone();
        items.extend(document["items"].as_array().expect("items").iter().cloned());
        (
            items,
            format!("{project_errors}{document_errors}"),
            roots(&project_served)
                .into_iter()
                .chain(roots(&document_served))
                .collect(),
        )
    }
}

/// How the store reaches the Linear plugin.
#[derive(Debug, Clone, Copy)]
enum Hosting {
    /// Built in process, as `plugin: linear` configures it.
    InProcess,
    /// Built in process behind the source's local cache.
    Cached,
    /// Spawned and spoken to over the stdio plugin protocol, as `plugin: subprocess` running
    /// `onetaskgraph plugin-serve linear` configures it.
    Stdio,
}

/// The outcome a copy report gave the item copied from `source`.
fn outcome<'a>(items: &'a [Value], source: &str) -> &'a Value {
    items
        .iter()
        .find(|item| item["source"] == source)
        .unwrap_or_else(|| panic!("the copy reports {source}: {items:#?}"))
}

/// The kind of show verb an item copied from `source` is read with.
fn kind_of(source: &str) -> &'static str {
    if source.ends_with(":goal") {
        "project"
    } else if source.contains(":design") {
        "document"
    } else {
        "task"
    }
}

/// Every request in `served`, by its first root field, aliased ones by their alias.
fn roots(served: &[(String, Value)]) -> Vec<String> {
    served
        .iter()
        .map(|(query, _)| {
            query
                .split_once('{')
                .and_then(|(_, rest)| {
                    rest.trim_start()
                        .split(['(', ' ', '{', ':'])
                        .next()
                        .map(str::to_owned)
                })
                .unwrap_or_default()
        })
        .collect()
}

/// Every mutation in `served`, by its root field.
fn mutations(served: &[(String, Value)]) -> Vec<String> {
    served
        .iter()
        .filter(|(query, _)| query.trim_start().starts_with("mutation"))
        .map(|(query, _)| {
            query
                .split_once('{')
                .and_then(|(_, rest)| rest.trim_start().split('(').next())
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
}

/// Assert `item`'s content, as a read through the binary hands it back, hashes to the
/// `body_digest` its `onetaskgraph.template` entry records — and keeps the code span and the
/// fenced block of [`BODY`] byte for byte while the prose around them is Linear's.
fn verifiable(item: &Value, what: &str) {
    let content = item["content"].as_str().expect("content");
    assert_eq!(
        item["metadata"]["onetaskgraph.template"]["body_digest"],
        sha256(content),
        "{what} reads back as content whose digest its provenance records:\n{content}"
    );
    for kept in [
        "Kept: `- [x] _y_ example.com ~` here.\n",
        "```text\n- [x] _y_ example.com ~\n```",
    ] {
        assert!(
            content.contains(kept),
            "{what} keeps {kept:?} byte for byte:\n{content}"
        );
    }
    for rewritten in [
        "* build it\n* ship it\n",
        "| -- | -- |\n",
        "Ship it to [example.com](<http://example.com>) once \\[x\\] is ticked, \\~2 days, *soon*.",
    ] {
        assert!(
            content.contains(rewritten),
            "{what} holds the prose as Linear stores it, {rewritten:?}:\n{content}"
        );
    }
}

#[test]
fn a_copied_plan_reads_back_from_linear_as_the_digest_its_provenance_records() {
    for cache in [false, true] {
        let plan = Plan::caching(cache);
        let (task, design) = plan.rendered_plan();
        let (items, errors, sent) = plan.copy_plan(&design, 0);
        assert!(errors.is_empty(), "{errors}");
        if !cache {
            // Every request this copy sends, and nothing else: one origin read for the project
            // and its task, one read of the project by the id its origin's key derives before it
            // is created under that id — a copy creating several items reads no issue's id
            // first, the keyed create's own conflict finding an earlier copy's — one write of each item as composed, one follow-up write
            // of each item Linear rewrote — all three — and the document's own origin lookup; no
            // read of an item after a write of it, and no read of the destination project the
            // document is filed under. What Linear stores is read off each mutation's own answer.
            // llmlint: ignore[tests_hold_no_nonfunctional_thresholds] The change's own acceptance criterion: the copy sends exactly these requests, asserted exactly off the loopback's request log. A budget's threshold would admit the read after a write this assertion exists to refuse; the plan-copy budget of budgets.yaml holds the realistic plan's figure.
            assert_eq!(
                sent,
                [
                    "originIssues",
                    "project",
                    "projectCreate",
                    "issueCreate",
                    "projectUpdate",
                    "issueUpdate",
                    "documents",
                    "document",
                    "documentCreate",
                    "documentUpdate",
                ],
                "the first copy's requests"
            );
        }
        for source in ["plan:goal", task.as_str(), design.as_str()] {
            let landed = outcome(&items, source);
            assert_eq!(landed["action"], "created", "cache {cache}: {landed}");
            let destination = landed["destination"].as_str().expect("an id");
            verifiable(&plan.show(kind_of(source), destination), destination);
        }
    }
}

/// The Markdown the Linear plugin's live probe sent real Linear in CI run 39361674659, and two
/// images on adjacent lines as the asset journey of that run wrote them.
const OBSERVED_SENT: &str = "- bullet\n| a | b |\n| --- | --- |\nsee https://example.com/a.\n\
example.com and \"caller.live\"\n[x] done ~5 _y_\nsay \\\"hi\\\" a \\d b\n-->\n```\n\
- [x] _y_ example.com ~\n```\nkept `- [x] _y_ example.com ~` span\n\n\
![alt 0](https://uploads.linear.app/a)\n![alt 1](https://uploads.linear.app/b)\n";

/// What real Linear stored of [`OBSERVED_SENT`], quoted from the logs of that run and of CI run
/// 39375395042: every line after the bullet run on under it, a blank line either side of the
/// fence — and of the second image, the empty line the asset journey's refusal quoted at line 2
/// — and nothing after the second image, where the later run's refusal quoted the content as
/// ending at that line.
const OBSERVED_STORED: &str = concat!(
    "* bullet\n  | a | b |\n  | --- | --- |\n",
    "  see [https://example.com/a](<https://example.com/a>).\n",
    "  [example.com](<http://example.com>) and \"[caller.live](<http://caller.live>)\"\n",
    "  \\[x\\] done \\~5 *y*\n  say \"hi\" a \\\\d b\n  \\-->\n\n```\n- [x] _y_ example.com ~\n```\n\n",
    "kept `- [x] _y_ example.com ~` span\n\n",
    "![alt 0](https://uploads.linear.app/a)\n\n![alt 1](https://uploads.linear.app/b)",
);

#[test]
fn a_rendering_holding_what_real_linear_rewrote_is_copied_as_linear_stores_it() {
    let plan = Plan::new();
    plan.rendered_plan();
    let inputs = plan.sandbox.subdirectory("observed");
    let source = format!(
        "---\nonetaskgraph_template: 1\nvariables:\n  goal:\n    description: What it is for\n\
         ---\nGoal: {{{{ goal }}}}\n\n{OBSERVED_SENT}"
    );
    let path = inputs.join("observed.json");
    std::fs::write(
        &path,
        json!({
            "reference": "host:observed",
            "entry": "entry.md",
            "templates": [{"name": "entry.md", "source": source}],
        })
        .to_string(),
    )
    .expect("a loader document");
    let task = plan.printed(&[
        "task",
        "create",
        "plan",
        "--project",
        "goal",
        "--title",
        "Observed",
        "--template-loader",
        &path.display().to_string(),
        "--var",
        "goal=Hold what Linear did",
        "--no-interactive",
    ]);
    let (report, errors, _) = plan.copy(&["task", "copy", &task, "--to", "linear"], 0);
    assert!(errors.is_empty(), "{errors}");
    let items = report["items"].as_array().expect("items");
    let landed = outcome(items, &task);
    assert_eq!(landed["action"], "created", "{landed}");
    let item = plan.show("task", landed["destination"].as_str().expect("an id"));
    let content = item["content"].as_str().expect("content");
    assert_eq!(
        content,
        format!("Goal: Hold what Linear did\n\n{OBSERVED_STORED}"),
        "the copy sends, and the loopback stores, exactly what real Linear stored"
    );
    assert_eq!(
        item["metadata"]["onetaskgraph.template"]["body_digest"],
        sha256(content),
        "{item}"
    );
}

#[test]
fn a_repeat_copy_of_an_unchanged_plan_writes_nothing_to_linear() {
    let plan = Plan::new();
    let (_, design) = plan.rendered_plan();
    plan.copy_plan(&design, 0);
    let (project, _, project_served) =
        plan.copy(&["project", "copy", "plan:goal", "--to", "linear"], 0);
    let (document, _, document_served) =
        plan.copy(&["document", "copy", &design, "--to", "linear"], 0);
    let updates: Vec<String> = mutations(&project_served)
        .into_iter()
        .chain(mutations(&document_served))
        .filter(|root| {
            matches!(
                root.as_str(),
                "issueUpdate" | "projectUpdate" | "documentUpdate"
            )
        })
        .collect();
    assert!(
        updates.is_empty(),
        "an unchanged plan writes nothing: {updates:?}"
    );
    for item in project["items"]
        .as_array()
        .into_iter()
        .chain(document["items"].as_array())
        .flatten()
    {
        assert_eq!(item["action"], "unchanged", "{item}");
    }
}

#[test]
fn a_re_rendered_plan_updates_each_linear_item_to_a_digest_its_content_reads_as() {
    let plan = Plan::new();
    let (task, design) = plan.rendered_plan();
    plan.copy_plan(&design, 0);
    for (kind, id, loader) in [
        ("project", "plan:goal", &plan.project),
        ("task", task.as_str(), &plan.task),
        ("document", design.as_str(), &plan.design),
    ] {
        plan.exits(
            &[
                kind,
                "render",
                id,
                "--template-loader",
                loader,
                "--var",
                "goal=Changed at the source",
                "--no-interactive",
            ],
            0,
        );
    }
    let (items, errors, _) = plan.copy_plan(&design, 0);
    assert!(errors.is_empty(), "{errors}");
    for source in ["plan:goal", task.as_str(), design.as_str()] {
        let landed = outcome(&items, source);
        assert_eq!(landed["action"], "updated", "{landed}");
        let destination = landed["destination"].as_str().expect("an id");
        let item = plan.show(kind_of(source), destination);
        verifiable(&item, destination);
        assert!(
            item["content"]
                .as_str()
                .is_some_and(|content| content.contains("Goal: Changed at the source")),
            "{item}"
        );
    }

    // The update path refuses a backend that stores its own stored content otherwise, as the
    // create path does.
    for (kind, id, loader) in [
        ("project", "plan:goal", &plan.project),
        ("task", task.as_str(), &plan.task),
        ("document", design.as_str(), &plan.design),
    ] {
        plan.exits(
            &[
                kind,
                "render",
                id,
                "--template-loader",
                loader,
                "--var",
                "goal=Changed once more",
                "--no-interactive",
            ],
            0,
        );
    }
    plan.workspace
        .rewrite_markdown_on_write(LinearMarkdown::Unstable);
    let (items, errors, _) = plan.copy_plan(&design, 4);
    for source in ["plan:goal", task.as_str(), design.as_str()] {
        assert_eq!(
            outcome(&items, source)["error"]["kind"],
            "stored-content-diverged",
            "{items:#?}"
        );
    }
    assert!(
        errors.contains("did not keep the content it said it stores"),
        "{errors}"
    );
}

#[test]
fn a_backend_that_rewrites_its_own_stored_content_is_refused_as_stored_content_diverged() {
    for hosting in [Hosting::InProcess, Hosting::Cached] {
        refused_as_diverged(hosting);
    }
}

/// [`a_backend_that_rewrites_its_own_stored_content_is_refused_as_stored_content_diverged`],
/// with the Linear source reached as `hosting` says.
fn refused_as_diverged(hosting: Hosting) {
    let plan = Plan::configured(hosting);
    let (task, design) = plan.rendered_plan();
    plan.workspace
        .rewrite_markdown_on_write(LinearMarkdown::Unstable);
    let (items, errors, _) = plan.copy_plan(&design, 4);
    for source in ["plan:goal", task.as_str(), design.as_str()] {
        let failed = outcome(&items, source);
        assert_eq!(failed["action"], "failed", "{failed}");
        assert_eq!(
            failed["error"]["kind"], "stored-content-diverged",
            "{failed}"
        );
        assert_eq!(failed["error"]["source"], "linear", "{failed}");
        let message = failed["error"]["message"].as_str().expect("a message");
        // The item is written, under an id the message names: its first write's answer said
        // Linear stores `+ build it`, the follow-up sent that back and was answered `* build
        // it`, so the digest it records is of content a read does not hand back.
        let destination = message
            .split_whitespace()
            .next()
            .expect("the message opens with the item's id");
        assert!(destination.starts_with("linear:"), "{message}");
        for named in [
            "first at line 4",
            "sent:   \"+ build it\"",
            "stored: \"* build it\"",
            "did not keep the content it said it stores",
        ] {
            assert!(message.contains(named), "names {named:?}: {message}");
        }
        assert!(errors.contains(destination), "{errors}");
        let item = plan.show(kind_of(source), destination);
        assert_ne!(
            item["metadata"]["onetaskgraph.template"]["body_digest"],
            sha256(item["content"].as_str().expect("content")),
            "{item}"
        );
        // Its link names the item, so the next copy finds and writes it rather than another.
        let copied = plan.show(kind_of(source), source);
        assert_eq!(
            copied["metadata"]["onetaskgraph.copies"]["linear"], destination,
            "{hosting:?}: {copied}"
        );
    }
}

/// The Linear plugin served over the stdio plugin protocol says what Linear stored across the
/// pipe: a copied plan reads back as the digest it records, a repeat copy of it writes nothing,
/// and a backend storing its own stored content otherwise is refused as it is in process.
#[test]
fn over_the_stdio_protocol_linear_stores_what_the_copy_records_and_refuses_what_it_cannot_explain()
{
    let plan = Plan::configured(Hosting::Stdio);
    let (task, design) = plan.rendered_plan();
    let (items, errors, _) = plan.copy_plan(&design, 0);
    assert!(errors.is_empty(), "{errors}");
    for source in ["plan:goal", task.as_str(), design.as_str()] {
        let landed = outcome(&items, source);
        assert_eq!(landed["action"], "created", "{landed}");
        let destination = landed["destination"].as_str().expect("an id");
        verifiable(&plan.show(kind_of(source), destination), destination);
    }

    let (project, _, project_served) =
        plan.copy(&["project", "copy", "plan:goal", "--to", "linear"], 0);
    let (document, _, document_served) =
        plan.copy(&["document", "copy", &design, "--to", "linear"], 0);
    let updates: Vec<String> = mutations(&project_served)
        .into_iter()
        .chain(mutations(&document_served))
        .filter(|root| {
            matches!(
                root.as_str(),
                "issueUpdate" | "projectUpdate" | "documentUpdate"
            )
        })
        .collect();
    assert!(
        updates.is_empty(),
        "an unchanged plan writes nothing over the pipe: {updates:?}"
    );
    for item in project["items"]
        .as_array()
        .into_iter()
        .chain(document["items"].as_array())
        .flatten()
    {
        assert_eq!(item["action"], "unchanged", "{item}");
    }

    refused_as_diverged(Hosting::Stdio);
}

/// An item that depends on another of the same copy lands first without that edge and is
/// written again once its far end exists — which, a copy creating what an item depends on
/// before the item, takes two tasks depending on each other; that second write's answer is
/// read exactly as the first's was, its follow-up answered for, so a backend storing its own
/// stored content otherwise from that write on is still refused.
#[test]
fn a_repair_write_linear_stores_otherwise_is_refused_as_stored_content_diverged() {
    let plan = Plan::new();
    let tasks = plan.plan.join("tasks");
    std::fs::write(
        tasks.join("A.md"),
        "---\ntitle: Waits on its upstream\nstatus: todo\ndepends_on: [B]\n---\n\
         Step one.\n\n- Then review it.\n",
    )
    .expect("a task file");
    std::fs::write(
        tasks.join("B.md"),
        "---\ntitle: Upstream\nstatus: todo\ndepends_on: [A]\n---\nDone first.\n",
    )
    .expect("a task file");
    // Linear stores its own stored content otherwise from the moment it has created the second
    // issue — after every first write of this copy and before the repair of the first.
    plan.workspace.after_request(
        |query, _| query.contains("issueCreate("),
        1,
        |workspace| workspace.rewrite_markdown_on_write(LinearMarkdown::Unstable),
    );
    let (copied, errors, served) =
        plan.copy(&["task", "copy", "plan:A", "plan:B", "--to", "linear"], 4);
    let items = copied["items"].as_array().expect("items");
    // The repair of the first, and the one follow-up of that repair's answer: the first write's
    // own follow-up is superseded by the repair, and the second task was stored as sent.
    assert_eq!(
        mutations(&served)
            .iter()
            .filter(|name| name.as_str() == "issueUpdate")
            .count(),
        2,
        "the first task is repaired once, after both were created, and followed up once: \
         {served:#?}"
    );
    let landed = outcome(items, "plan:B");
    assert_eq!(landed["action"], "created", "{landed}");
    let failed = outcome(items, "plan:A");
    assert_eq!(failed["action"], "failed", "{failed}");
    assert_eq!(
        failed["error"]["kind"], "stored-content-diverged",
        "{failed}"
    );
    let message = failed["error"]["message"].as_str().expect("a message");
    let destination = message
        .split_whitespace()
        .next()
        .expect("the message opens with the item's id");
    assert!(destination.starts_with("linear:"), "{message}");
    for named in [
        "first at line 3",
        "sent:   \"+ Then review it.\"",
        "stored: \"* Then review it.\"",
    ] {
        assert!(message.contains(named), "names {named:?}: {message}");
    }
    assert!(errors.contains(destination), "{errors}");
}

#[test]
fn a_rendering_edited_by_hand_keeps_its_provenance_unrestamped_on_the_way_to_linear() {
    let plan = Plan::new();
    let (task, _) = plan.rendered_plan();
    let file = plan
        .plan
        .join("tasks")
        .join(format!("{}.md", task.trim_start_matches("plan:")));
    let held = std::fs::read_to_string(&file).expect("the task file");
    std::fs::write(
        &file,
        held.replacen("- ship it\n", "- ship it\n- edited by hand\n", 1),
    )
    .expect("a hand edit");
    let recorded = plan.show("task", &task)["metadata"]["onetaskgraph.template"].clone();
    let (copied, errors, _) = plan.copy(&["task", "copy", &task, "--to", "linear"], 0);
    assert!(errors.is_empty(), "{errors}");
    let destination = copied["items"][0]["destination"]
        .as_str()
        .expect("an id")
        .to_owned();
    let item = plan.show("task", &destination);
    assert_eq!(
        item["metadata"]["onetaskgraph.template"], recorded,
        "a hand edit's provenance is carried as it was, never laundered"
    );
    let content = item["content"].as_str().expect("content");
    assert!(content.contains("* edited by hand\n"), "{content}");
    assert_ne!(recorded["body_digest"], sha256(content));
}

#[test]
fn items_created_and_rendered_in_linear_record_the_digest_of_what_linear_stores() {
    let plan = Plan::new();
    let created = [
        (
            "task",
            plan.printed(&[
                "task",
                "create",
                "linear",
                "--project",
                "P-1",
                "--title",
                "Built in Linear",
                "--template-loader",
                &plan.task,
                "--var",
                "goal=Built in Linear",
                "--no-interactive",
            ]),
            &plan.task,
        ),
        (
            "project",
            plan.printed(&[
                "project",
                "create",
                "linear",
                "--id",
                "planned-in-linear",
                "--title",
                "Planned in Linear",
                "--template-loader",
                &plan.project,
                "--var",
                "goal=Planned in Linear",
                "--no-interactive",
            ]),
            &plan.project,
        ),
        (
            "document",
            plan.printed(&[
                "document",
                "create",
                "linear",
                "--project",
                "P-1",
                "--title",
                "Designed in Linear",
                "--template-loader",
                &plan.design,
                "--var",
                "goal=Designed in Linear",
                "--no-interactive",
            ]),
            &plan.design,
        ),
    ];
    for (kind, id, loader) in &created {
        verifiable(&plan.show(kind, id), id);
        plan.exits(
            &[
                kind,
                "render",
                id,
                "--template-loader",
                loader,
                "--var",
                "goal=Rendered again",
                "--no-interactive",
            ],
            0,
        );
        let item = plan.show(kind, id);
        verifiable(&item, id);
        assert!(
            item["content"]
                .as_str()
                .is_some_and(|content| content.contains("Goal: Rendered again")),
            "{item}"
        );
    }

    plan.workspace
        .rewrite_markdown_on_write(LinearMarkdown::Unstable);
    for (kind, id, loader) in &created {
        let (refused, _) = plan.exits(
            &[
                kind,
                "render",
                id,
                "--template-loader",
                loader,
                "--var",
                "goal=Never verifiable",
                "--no-interactive",
                "--json",
            ],
            1,
        );
        let failure: Value = serde_json::from_str(&stdout(&refused)).expect("a failure document");
        assert_eq!(
            failure["failure"]["kind"], "stored-content-diverged",
            "{kind} render: {failure}"
        );
    }
    for (kind, create) in [
        (
            "task",
            vec![
                "task",
                "create",
                "linear",
                "--project",
                "P-1",
                "--title",
                "Refused",
            ],
        ),
        (
            "project",
            vec![
                "project", "create", "linear", "--id", "refused", "--title", "Refused",
            ],
        ),
        (
            "document",
            vec![
                "document",
                "create",
                "linear",
                "--project",
                "P-1",
                "--title",
                "Refused",
            ],
        ),
    ] {
        let loader = match kind {
            "task" => &plan.task,
            "project" => &plan.project,
            _ => &plan.design,
        };
        let mut arguments = create;
        arguments.extend([
            "--template-loader",
            loader,
            "--var",
            "goal=Never verifiable",
            "--no-interactive",
            "--json",
        ]);
        let (refused, _) = plan.exits(&arguments, 1);
        let failure: Value = serde_json::from_str(&stdout(&refused)).expect("a failure document");
        assert_eq!(
            failure["failure"]["kind"], "stored-content-diverged",
            "{kind} create: {failure}"
        );
        assert!(
            stderr(&refused).contains("first at line 4"),
            "{}",
            stderr(&refused)
        );
    }
}

/// A create of `body` on the Linear source, with no template and no metadata, so no slot
/// follows the content: the command's output and the issue the workspace holds under `title`.
fn plain_create(plan: &Plan, title: &str, body: &str, code: i32) -> (Output, String) {
    let path = plan
        .sandbox
        .subdirectory("plain")
        .join(format!("{title}.md"));
    std::fs::write(&path, body).expect("a body");
    let (output, _) = plan.exits(
        &[
            "task",
            "create",
            "linear",
            "--project",
            "P-1",
            "--title",
            title,
            "--body-file",
            &path.display().to_string(),
            "--json",
        ],
        code,
    );
    let held = plan.workspace.issue_titled(title).expect("the issue");
    (output, held)
}

/// A field ending in a table keeps the table's last line break, as CI run 39375395042 observed
/// of real Linear: the workspace holds it, and a read hands it back, so nothing is removed between
/// what Linear stores and what is compared.
#[test]
fn a_plain_create_ending_in_a_table_sends_and_reads_back_its_line_break() {
    let plan = Plan::new();
    let stored = "Owners:\n\n| Step | Owner |\n| -- | -- |\n";
    let (created, held) = plan_create_table(&plan);
    let id = serde_json::from_str::<Value>(&stdout(&created)).expect("JSON")["items"][0]["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    assert_eq!(
        plan.workspace.long_form("tasks", &held).as_deref(),
        Some(stored)
    );
    assert_eq!(plan.show("task", &id)["content"], stored);
}

fn plan_create_table(plan: &Plan) -> (Output, String) {
    plain_create(
        plan,
        "Ends in a table",
        "Owners:\n\n\n| Step | Owner |\n| --- | --- |",
        0,
    )
}

fn attest(plan: &Plan, kind: &str, id: &str, approval: &str) -> Value {
    let (output, _) = plan.exits(
        &[
            kind,
            "attest",
            id,
            "--kind",
            approval,
            "--by",
            "reviewer",
            "--bar",
            "bar-v1",
            "--note",
            "Reviewed carefully",
            "--exclude",
            "workflow.counter",
            "--json",
        ],
        0,
    );
    serde_json::from_str::<Value>(&stdout(&output)).expect("attestation")["record"].clone()
}

fn check_approval(plan: &Plan, kind: &str, id: &str, approval: &str, valid: bool) {
    check_named_approval(plan, kind, id, approval, valid, id);
}

fn check_named_approval(
    plan: &Plan,
    kind: &str,
    id: &str,
    approval: &str,
    valid: bool,
    context: &str,
) {
    let (output, _) = plan.run(&[
        kind,
        "attestation",
        "check",
        id,
        "--kind",
        approval,
        "--bar",
        "bar-v1",
        "--json",
    ]);
    let checked: Value = serde_json::from_str(&stdout(&output)).expect("check");
    assert_eq!(
        output.status.code(),
        Some(if valid { 0 } else { 3 }),
        "{context}: {checked}"
    );
    assert_eq!(checked["state"] == "valid", valid, "{context}: {checked}");
}

#[test]
fn copied_attestations_cover_stored_markdown_and_destination_design_approval_survives_recopy() {
    let plan = Plan::new();
    let (task, design) = plan.rendered_plan();
    std::fs::write(
        plan.plan.join("tasks/upstream.md"),
        "---\ntitle: Upstream\nstatus: todo\nproject: goal\n---\nReady.\n",
    )
    .expect("upstream");
    let path = plan
        .plan
        .join(format!("tasks/{}.md", task.trim_start_matches("plan:")));
    let text = std::fs::read_to_string(&path).expect("task");
    std::fs::write(
        &path,
        text.replacen("---\n", "---\ndepends_on: [upstream]\n", 1),
    )
    .expect("dependency");
    let sources = [
        ("project", "plan:goal"),
        ("task", "plan:upstream"),
        ("task", task.as_str()),
        ("document", design.as_str()),
    ];
    let records: Vec<_> = sources
        .iter()
        .map(|(kind, id)| attest(&plan, kind, id, "plan-review"))
        .collect();
    for (kind, id) in &sources {
        plan.exits(
            &[
                kind,
                "metadata",
                "set",
                id,
                "workflow.counter",
                "7",
                "--json",
            ],
            0,
        );
        check_approval(&plan, kind, id, "plan-review", true);
    }
    let (report, errors, _) = plan.copy(
        &[
            "project",
            "copy",
            "plan:goal",
            "--documents",
            "--to",
            "linear",
        ],
        0,
    );
    let items = report["items"]
        .as_array()
        .expect("project, tasks and design")
        .clone();
    assert!(errors.is_empty(), "{errors}");
    for ((kind, source), original) in sources.iter().zip(&records) {
        let destination = outcome(&items, source)["destination"]
            .as_str()
            .expect("destination");
        check_approval(&plan, kind, destination, "plan-review", true);
        let landed = plan.show(kind, destination);
        let mut record = landed["metadata"]["onetaskgraph.attestations"]["plan-review"].clone();
        record["content_digest"] = original["content_digest"].clone();
        record["digest_version"] = original["digest_version"].clone();
        assert_eq!(&record, original);
    }
    let destination = outcome(&items, &design)["destination"]
        .as_str()
        .expect("design");
    let approval = attest(&plan, "document", destination, "design-approval");
    let signoff = attest(&plan, "document", destination, "architecture-signoff");
    let (_, errors, _) = plan.copy(
        &[
            "project",
            "copy",
            "plan:goal",
            "--documents",
            "--to",
            "linear",
        ],
        0,
    );
    assert!(errors.is_empty(), "{errors}");
    check_approval(&plan, "document", destination, "design-approval", true);
    assert_eq!(
        plan.show("document", destination)["metadata"]["onetaskgraph.attestations"]["design-approval"],
        approval
    );
    check_approval(&plan, "document", destination, "architecture-signoff", true);
    assert_eq!(
        plan.show("document", destination)["metadata"]["onetaskgraph.attestations"]["architecture-signoff"],
        signoff
    );
    for (kind, source) in sources {
        check_approval(
            &plan,
            kind,
            outcome(&items, source)["destination"]
                .as_str()
                .expect("destination"),
            "plan-review",
            true,
        );
    }
}

/// A rendering ending in a table, copied to Linear with its slot after it, where the loopback
/// stores the slot's separator after the table's own line break as one line break, as the spike
/// measured: the item lands after exactly one follow-up write and no second, the table keeps its
/// line break, the read content hashes to the digest the provenance records, a later metadata
/// write leaves that content byte for byte and reads nothing after it, and a second copy of the
/// unchanged rendering writes nothing.
#[test]
fn a_rendering_ending_in_a_table_copies_to_linear_verifiably_and_recopies_as_nothing() {
    let plan = Plan::new();
    let path = plan.sandbox.subdirectory("table").join("table.json");
    let source = "---\nonetaskgraph_template: 1\nvariables:\n  goal:\n    description: What it \
                  is for\n---\nGoal: {{ goal }}\n\n| Step | Owner |\n| --- | --- |\n| build | \
                  ops |\n";
    std::fs::write(
        &path,
        json!({
            "reference": "host:table",
            "entry": "entry.md",
            "templates": [{"name": "entry.md", "source": source}],
        })
        .to_string(),
    )
    .expect("a loader document");
    plan.rendered_plan();
    let task = plan.printed(&[
        "task",
        "create",
        "plan",
        "--project",
        "goal",
        "--title",
        "Tabled",
        "--template-loader",
        &path.display().to_string(),
        "--var",
        "goal=End in a table",
        "--no-interactive",
    ]);
    let (report, errors, served) = plan.copy(&["task", "copy", &task, "--to", "linear"], 0);
    assert!(errors.is_empty(), "{errors}");
    let landed = outcome(report["items"].as_array().expect("items"), &task);
    assert_eq!(landed["action"], "created", "{landed}");
    assert_eq!(
        mutations(&served),
        ["issueCreate", "issueUpdate"],
        "one create and exactly one follow-up write"
    );
    let destination = landed["destination"].as_str().expect("an id").to_owned();
    let native = destination.trim_start_matches("linear:");
    let held = plan.workspace.long_form("tasks", native).expect("held");
    assert!(
        held.contains("| build | ops |\n\n+++ onetaskgraph metadata\n\n`"),
        "the separator after the table's line break is one line break: {held:?}"
    );
    let item = plan.show("task", &destination);
    let content = item["content"].as_str().expect("content").to_owned();
    assert!(
        content.ends_with("| Step | Owner |\n| -- | -- |\n| build | ops |\n"),
        "no reader cuts the table's own line break: {content:?}"
    );
    assert_eq!(
        item["metadata"]["onetaskgraph.template"]["body_digest"],
        sha256(&content),
        "{item}"
    );
    let (again, _, served) = plan.copy(&["task", "copy", &task, "--to", "linear"], 0);
    assert_eq!(
        outcome(again["items"].as_array().expect("items"), &task)["action"],
        "unchanged",
        "{again}"
    );
    assert!(
        !mutations(&served).iter().any(|root| root == "issueUpdate"),
        "an unchanged table writes nothing: {:?}",
        mutations(&served)
    );
    let (set, served) = plan.exits(
        &[
            "task",
            "metadata",
            "set",
            &destination,
            "myapp.approved",
            "true",
            "--json",
        ],
        0,
    );
    let answered: Value = serde_json::from_str(&stdout(&set)).expect("JSON");
    assert_eq!(mutations(&served), ["issueUpdate"], "{}", stdout(&set));
    let after_write = served
        .iter()
        .skip_while(|(query, _)| !query.trim_start().starts_with("mutation"))
        .count();
    assert_eq!(after_write, 1, "no read after the write: {served:#?}");
    let reread = plan.show("task", &destination);
    assert_eq!(reread["content"], content.as_str(), "{answered}");
    assert_eq!(
        reread["metadata"]["onetaskgraph.template"]["body_digest"],
        sha256(&content)
    );
}

#[test]
fn one_plan_copied_to_two_linear_teams_keeps_each_design_and_diagram_in_its_own_project() {
    let plan = Plan::configured_teams(Hosting::InProcess, true);
    plan.rendered_plan();
    let inputs = plan.sandbox.subdirectory("diagram");
    let image = inputs.join("diagram.png");
    let expected = include_bytes!("../fixtures/linear_rewrites/first.png");
    std::fs::write(&image, expected).expect("diagram");
    let body = inputs.join("design.md");
    std::fs::write(
        &body,
        "# Architecture\n\nThe worker calls the store.\n\n![Architecture](./diagram.png)\n",
    )
    .expect("body");
    let design = plan.printed(&[
        "document",
        "create",
        "plan",
        "--project",
        "goal",
        "--title",
        "Architecture",
        "--body-file",
        body.to_str().expect("path"),
        "--asset",
        image.to_str().expect("path"),
    ]);
    let copy = |destination| {
        let (report, errors, _) = plan.copy(
            &[
                "project",
                "copy",
                "plan:goal",
                "--documents",
                "--to",
                destination,
            ],
            0,
        );
        assert!(errors.is_empty(), "{errors}");
        let rows = report["items"].as_array().expect("items");
        (
            outcome(rows, "plan:goal")["destination"]
                .as_str()
                .expect("project")
                .to_owned(),
            outcome(rows, &design)["destination"]
                .as_str()
                .expect("design")
                .to_owned(),
        )
    };
    let first = copy("linear");
    let before = plan.show("document", &first.1);
    let first_project = plan.show("project", &first.0);
    let first_raw = plan
        .workspace
        .long_form("documents", first.1.split_once(':').expect("qualified").1)
        .expect("stored document");
    let second = copy("second");
    assert_ne!(
        first.0.split_once(':').expect("project").1,
        second.0.split_once(':').expect("project").1
    );
    assert_ne!(
        first.1.split_once(':').expect("design").1,
        second.1.split_once(':').expect("design").1
    );
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let verify = |id: &str, project: &str| {
        let shown = plan.show("document", id);
        assert_eq!(
            shown["project"],
            project.split_once(':').expect("project").1
        );
        let content = shown["content"].as_str().expect("body");
        assert!(content.contains("The worker calls the store."), "{shown}");
        let assets = shown["metadata"]["onetaskgraph.assets"]
            .as_object()
            .expect("assets");
        assert_eq!(assets.len(), 1, "{shown}");
        let url = assets.values().next().expect("diagram")["url"]
            .as_str()
            .expect("asset URL");
        assert!(content.contains(url), "{shown}");
        let bytes = runtime.block_on(async {
            reqwest::get(url)
                .await
                .expect("asset response")
                .error_for_status()
                .expect("accessible asset")
                .bytes()
                .await
                .expect("asset bytes")
        });
        assert_eq!(bytes.as_ref(), expected);
        shown
    };
    verify(&first.1, &first.0);
    verify(&second.1, &second.0);
    assert_eq!(plan.show("document", &first.1), before);
    assert_eq!(plan.show("project", &first.0), first_project);
    assert_eq!(
        plan.workspace
            .long_form("documents", first.1.split_once(':').expect("qualified").1)
            .as_deref(),
        Some(first_raw.as_str())
    );
    assert_eq!(copy("second"), second);
    verify(&second.1, &second.0);
    assert_eq!(plan.show("document", &first.1), before);
    assert_eq!(plan.show("project", &first.0), first_project);
    assert_eq!(
        plan.workspace
            .long_form("documents", first.1.split_once(':').expect("qualified").1)
            .as_deref(),
        Some(first_raw.as_str())
    );
}

#[test]
fn substantive_source_edits_and_void_records_never_gain_clearance_in_copy() {
    for change in [
        "prose",
        "fenced-code",
        "inline-code",
        "link",
        "list",
        "table",
        "heading",
        "title",
        "answers",
        "metadata",
        "repository",
        "dependency",
        "malformed",
    ] {
        let plan = Plan::new();
        let (task, _) = plan.rendered_plan();
        let path = plan
            .plan
            .join(format!("tasks/{}.md", task.trim_start_matches("plan:")));
        let mut text = std::fs::read_to_string(&path).expect("task");
        text.push_str("\n[Reference](https://example.org/original)\n");
        std::fs::write(&path, &text).expect("body with link");
        attest(&plan, "task", &task, "plan-review");
        let (initial, _, _) = plan.copy(&["task", "copy", &task, "--to", "linear"], 0);
        let existing = initial["items"][0]["destination"]
            .as_str()
            .expect("destination");
        attest(&plan, "task", existing, "design-approval");
        text = std::fs::read_to_string(&path).expect("attested task");
        let changed = match change {
            "prose" => text.replace("build it", "delete it"),
            "fenced-code" => text.replace("```text\n- [x]", "```text\n+ [x]"),
            "inline-code" => text.replace("`- [x]", "`+ [x]"),
            "link" => text.replace("https://example.org/original", "https://example.org/other"),
            "list" => text.replace("- ship it", "  - ship it"),
            "table" => text.replace("| build | ops |", "| build | security |"),
            "heading" => text.replace("# Step", "## Step"),
            "title" => text.replace("Build it", "Remove it"),
            "answers" => {
                let shown = plan.show("task", &task);
                let digest = shown["metadata"]["onetaskgraph.template"]["answers_digest"]
                    .as_str()
                    .expect("answers");
                text.replace(digest, &format!("sha256:{}", "0".repeat(64)))
            }
            "metadata" => {
                plan.exits(
                    &[
                        "task",
                        "metadata",
                        "set",
                        &task,
                        "caller.decision",
                        "true",
                        "--json",
                    ],
                    0,
                );
                std::fs::read_to_string(&path).expect("metadata edit")
            }
            "repository" => text.replacen(
                "---\n",
                "---\nrepositories: [github.com/example/other]\n",
                1,
            ),
            "dependency" => {
                std::fs::write(
                    plan.plan.join("tasks/new.md"),
                    "---\ntitle: New dependency\nstatus: todo\n---\nNew.\n",
                )
                .expect("dependency");
                text.replacen("---\n", "---\ndepends_on: [new]\n", 1)
            }
            "malformed" => text.replace("\"kind\":\"plan-review\"", "\"kind\":\"wrong-kind\""),
            _ => unreachable!(),
        };
        assert_ne!(changed, text, "{change} edits authored input");
        std::fs::write(&path, changed).expect("source edit");
        check_approval(&plan, "task", &task, "plan-review", false);
        let (copied, errors, _) = plan.copy(&["task", "copy", &task, "--to", "linear"], 0);
        assert!(errors.is_empty(), "{change}: {errors}");
        let destination = copied["items"][0]["destination"]
            .as_str()
            .expect("destination");
        check_approval(&plan, "task", destination, "plan-review", false);
        check_approval(
            &plan,
            "task",
            destination,
            "design-approval",
            change == "malformed",
        );
    }
}

#[test]
fn a_destination_only_approval_is_neither_revived_after_an_edit_nor_transferred_to_different_meaning()
 {
    for (before, after) in [
        ("Reviewed prose.", "Different prose."),
        ("```text\nkeep  spaces\n```", "```text\nkeep spaces\n```"),
        ("`old()`", "`new()`"),
        ("token", "[token](token)"),
        (
            "https://example.org/a/b",
            "[https://example.org/a/b](https://example.org/a%2Fb)",
        ),
        (
            "[old label](https://example.org)",
            "[new label](https://example.org)",
        ),
        (
            "[Read](https://example.org/old)",
            "[Read](https://example.org/new)",
        ),
        ("- first\n- second", "- second\n- first"),
        ("- first\n  - second", "- first\n- second"),
        (
            "| A | B |\n| --- | --- |\n| 1 | 2 |",
            "| A | B |\n| --- | --- |\n| 2 | 1 |",
        ),
        ("# Heading\n\nBody", "## Heading\n\nBody"),
    ] {
        let plan = Plan::new();
        plan.rendered_plan();
        let body = plan.sandbox.subdirectory("review").join("design.md");
        std::fs::write(&body, before).expect("body");
        let design = plan.printed(&[
            "document",
            "create",
            "plan",
            "--project",
            "goal",
            "--title",
            "Reviewed design",
            "--body-file",
            body.to_str().expect("path"),
        ]);
        let (copied, _, _) = plan.copy(&["document", "copy", &design, "--to", "linear"], 0);
        let destination = copied["items"][0]["destination"]
            .as_str()
            .expect("destination");
        attest(&plan, "document", destination, "design-approval");
        let path = plan.plan.join(format!(
            "documents/{}.md",
            design.trim_start_matches("plan:")
        ));
        let text = std::fs::read_to_string(&path).expect("source");
        std::fs::write(&path, text.replace(before, after)).expect("edit source");
        plan.copy(&["document", "copy", &design, "--to", "linear"], 0);
        check_named_approval(
            &plan,
            "document",
            destination,
            "design-approval",
            false,
            &format!("incoming {before:?} -> {after:?}"),
        );
        attest(&plan, "document", destination, "design-approval");
        plan.workspace.prepend_long_form(
            "documents",
            destination.split_once(':').expect("id").1,
            "A substantive destination edit.\n\n",
        );
        check_named_approval(
            &plan,
            "document",
            destination,
            "design-approval",
            false,
            &format!("void destination over {after:?}"),
        );
        plan.copy(&["document", "copy", &design, "--to", "linear"], 0);
        check_named_approval(
            &plan,
            "document",
            destination,
            "design-approval",
            false,
            &format!("void destination over {after:?}"),
        );
    }
}

#[test]
fn a_backend_adding_prose_cannot_transfer_a_source_review() {
    let plan = Plan::new();
    let (task, _) = plan.rendered_plan();
    attest(&plan, "task", &task, "plan-review");
    plan.workspace
        .rewrite_markdown_on_write(LinearMarkdown::PersonEdited);
    let (report, _, _) = plan.copy(&["task", "copy", &task, "--to", "linear"], 4);
    let source = outcome(report["items"].as_array().expect("items"), &task);
    assert_eq!(source["action"], "failed", "{report}");
}

#[test]
fn source_reviews_transfer_only_across_meaning_preserving_measured_linear_fixtures() {
    let plan = Plan::new();
    plan.rendered_plan();
    for (name, body) in [
        (
            "autolinks",
            "Read https://example.org/日本語 and example.com. Use _emphasis_, [x] and ~2 days.\n",
        ),
        (
            "bullet-list",
            include_str!("../fixtures/linear_rewrites/bullet-list.md"),
        ),
        (
            "pipe-table",
            include_str!("../fixtures/linear_rewrites/pipe-table.md"),
        ),
        (
            "indented-code",
            include_str!("../fixtures/linear_rewrites/indented-code.md"),
        ),
        (
            "code-span-wrap",
            include_str!("../fixtures/linear_rewrites/code-span-wrap.md"),
        ),
        (
            "bold-wrap",
            include_str!("../fixtures/linear_rewrites/bold-wrap.md"),
        ),
        (
            "lazy-ordered-item",
            include_str!("../fixtures/linear_rewrites/lazy-ordered-item.md"),
        ),
        (
            "list-after-heading",
            include_str!("../fixtures/linear_rewrites/list-after-heading.md"),
        ),
        (
            "list-after-paragraph",
            include_str!("../fixtures/linear_rewrites/list-after-paragraph.md"),
        ),
        (
            "adjacent-images",
            include_str!("../fixtures/linear_rewrites/adjacent-images.md"),
        ),
    ] {
        let inputs = plan.sandbox.subdirectory(name);
        let path = inputs.join("body.md");
        std::fs::write(&path, body).expect("measured Markdown");
        let first = inputs.join("first.png");
        let second = inputs.join("second.png");
        std::fs::write(
            &first,
            include_bytes!("../fixtures/linear_rewrites/first.png"),
        )
        .expect("first diagram");
        std::fs::write(
            &second,
            include_bytes!("../fixtures/linear_rewrites/second.png"),
        )
        .expect("second diagram");
        let mut arguments = vec![
            "document",
            "create",
            "plan",
            "--project",
            "goal",
            "--title",
            name,
            "--body-file",
            path.to_str().expect("path"),
        ];
        if name == "adjacent-images" {
            arguments.extend([
                "--asset",
                first.to_str().expect("path"),
                "--asset",
                second.to_str().expect("path"),
            ]);
        }
        let id = plan.printed(&arguments);
        attest(&plan, "document", &id, "plan-review");
        let (report, errors, _) = plan.copy(&["document", "copy", &id, "--to", "linear"], 0);
        assert!(errors.is_empty(), "{name}: {errors}");
        let destination = report["items"][0]["destination"]
            .as_str()
            .expect("destination");
        assert!(!plan.show("document", destination)["metadata"]["onetaskgraph.attestations"]["plan-review"].is_null(), "fixture {name}");
        check_named_approval(
            &plan,
            "document",
            destination,
            "plan-review",
            name != "lazy-ordered-item",
            &format!(
                "fixture {name}: source {} stored {}",
                plan.show("document", &id)["content"],
                plan.show("document", destination)["content"]
            ),
        );
    }
}

#[test]
fn stable_backend_prose_changes_keep_a_source_review_void() {
    let plan = Plan::new();
    let (task, _) = plan.rendered_plan();
    let record = attest(&plan, "task", &task, "plan-review");
    plan.workspace
        .rewrite_markdown_on_write(LinearMarkdown::Substantive);
    let (report, errors, _) = plan.copy(&["task", "copy", &task, "--to", "linear"], 0);
    assert!(errors.is_empty(), "{errors}");
    let destination = report["items"][0]["destination"]
        .as_str()
        .expect("destination");
    check_approval(&plan, "task", &task, "plan-review", true);
    check_approval(&plan, "task", destination, "plan-review", false);
    let shown = plan.show("task", destination);
    assert!(
        shown["content"]
            .as_str()
            .expect("body")
            .contains("delete it")
    );
    assert_eq!(
        shown["metadata"]["onetaskgraph.attestations"]["plan-review"],
        record
    );
}

#[test]
fn formatting_never_revives_a_stale_source_record_and_malformed_destination_records_stay_uncleared()
{
    let plan = Plan::new();
    let (task, design) = plan.rendered_plan();
    let (items, _, _) = plan.copy_plan(&design, 0);
    let destination = outcome(&items, &task)["destination"]
        .as_str()
        .expect("task");
    // A version-1 record of the copy as Linear stores it, byte for byte: stale on the source,
    // whose bytes Linear reformatted, and one the destination's formatting alone would clear.
    let mut record = attest(&plan, "task", destination, "plan-review");
    let (digest, _) = plan.exits(
        &[
            "task",
            "digest",
            destination,
            "--exclude",
            "workflow.counter",
            "--json",
        ],
        0,
    );
    record["content_digest"] =
        serde_json::from_str::<Value>(&stdout(&digest)).expect("a digest")["content_digest"]
            .clone();
    record
        .as_object_mut()
        .expect("a record")
        .remove("digest_version");
    let path = plan
        .plan
        .join(format!("tasks/{}.md", task.trim_start_matches("plan:")));
    let text = std::fs::read_to_string(&path).expect("source task");
    let changed = text.replacen(
        "metadata:\n",
        &format!("metadata:\n  onetaskgraph.attestations: {{\"plan-review\":{record}}}\n"),
        1,
    );
    assert_ne!(changed, text);
    std::fs::write(&path, changed).expect("stale source record");
    check_approval(&plan, "task", &task, "plan-review", false);
    for _ in 0..2 {
        plan.copy(&["task", "copy", &task, "--to", "linear"], 0);
        check_approval(&plan, "task", destination, "plan-review", false);
    }
    let destination = outcome(&items, &design)["destination"]
        .as_str()
        .expect("design");
    attest(&plan, "document", destination, "design-approval");
    let native = destination.split_once(':').expect("qualified").1;
    let content = plan
        .workspace
        .long_form("documents", native)
        .expect("held document");
    let malformed = content.replace("\"kind\":\"design-approval\"", "\"kind\":37");
    assert_ne!(malformed, content, "corrupt the actual record");
    plan.workspace.edit_document_content(native, &malformed);
    check_approval(&plan, "document", destination, "design-approval", false);
    plan.copy(&["document", "copy", &design, "--to", "linear"], 0);
    check_approval(&plan, "document", destination, "design-approval", false);
}

#[test]
fn destination_only_project_approval_does_not_clear_an_incoming_dependency_change() {
    let plan = Plan::new();
    plan.rendered_plan();
    let (report, _, _) = plan.copy(&["project", "copy", "plan:goal", "--to", "linear"], 0);
    let destination =
        outcome(report["items"].as_array().expect("items"), "plan:goal")["destination"]
            .as_str()
            .expect("project");
    attest(&plan, "project", destination, "design-approval");
    std::fs::write(
        plan.plan.join("projects/upstream.md"),
        "---\ntitle: Upstream\nstatus: todo\n---\nUpstream plan.\n",
    )
    .expect("upstream project");
    let path = plan.plan.join("projects/goal.md");
    let text = std::fs::read_to_string(&path).expect("source project");
    std::fs::write(
        &path,
        text.replacen("---\n", "---\ndepends_on: [upstream]\n", 1),
    )
    .expect("new dependency");
    plan.copy(&["project", "copy", "plan:goal", "--to", "linear"], 0);
    check_approval(&plan, "project", destination, "design-approval", false);
}

#[test]
fn positional_sequences_are_never_rekeyed_as_attestation_records() {
    let plan = Plan::new();
    let (task, design) = plan.rendered_plan();
    let sequence = |record: &Value| {
        let sequence = Value::Array(
            [
                "kind",
                "by",
                "at",
                "content_digest",
                "digest_version",
                "bar",
                "note",
                "excludes",
            ]
            .into_iter()
            .map(|field| record[field].clone())
            .collect(),
        );
        // Every member of the record is there, in order: serde alone would read it as the
        // record, which is exactly what the store's one decoder refuses.
        let decoded: onetaskgraph_core::attestation::Attestation =
            serde_json::from_value(sequence.clone()).expect("the sequence holds every member");
        assert_eq!(
            serde_json::to_value(decoded).expect("a record serializes"),
            *record,
            "the positional fixture encodes the same record"
        );
        let held = std::collections::BTreeMap::from([(
            "onetaskgraph.attestations".to_owned(),
            serde_json::json!({ "plan-review": sequence.clone() }),
        )]);
        let kind = onetaskgraph_core::attestation::AttestationKind::new("plan-review")
            .expect("a kind");
        assert_eq!(
            onetaskgraph_core::attestation::record_of(&held, &kind),
            None,
            "a stored record is a named object, never a sequence"
        );
        sequence
    };
    let record = attest(&plan, "task", &task, "plan-review");
    let positional = sequence(&record);
    let path = plan
        .plan
        .join(format!("tasks/{}.md", task.trim_start_matches("plan:")));
    let text = std::fs::read_to_string(&path).expect("attested source");
    let held = text
        .lines()
        .find(|line| line.contains("onetaskgraph.attestations"))
        .expect("record line");
    let malformed = text.replace(
        held,
        &format!("  onetaskgraph.attestations: {{\"plan-review\":{positional}}}"),
    );
    // Stale wherever it lands: the body moved since the review, so the sequence is carried as it
    // came rather than omitted as one the destination's content would clear.
    std::fs::write(&path, format!("{malformed}\nAn edit since the review.\n"))
        .expect("sequence-shaped source record");
    assert!(
        plan.show("task", &task)["metadata"]["onetaskgraph.attestations"]["plan-review"].is_array()
    );
    let (copied, errors, _) = plan.copy(&["task", "copy", &task, "--to", "linear"], 0);
    assert!(errors.is_empty(), "{errors}");
    let destination = copied["items"][0]["destination"].as_str().expect("task");
    assert_eq!(
        plan.show("task", destination)["metadata"]["onetaskgraph.attestations"]["plan-review"],
        positional
    );
    check_approval(&plan, "task", destination, "plan-review", false);

    let body = plan.sandbox.subdirectory("positional").join("plain.md");
    std::fs::write(&body, "No formatting changes.").expect("plain authored body");
    let plain = plan.printed(&[
        "task",
        "create",
        "plan",
        "--project",
        "goal",
        "--title",
        "Plain positional",
        "--body-file",
        body.to_str().expect("path"),
    ]);
    let record = attest(&plan, "task", &plain, "plan-review");
    let path = plan
        .plan
        .join(format!("tasks/{}.md", plain.trim_start_matches("plan:")));
    let text = std::fs::read_to_string(&path).expect("plain source");
    let held = text
        .lines()
        .find(|line| line.contains("onetaskgraph.attestations"))
        .expect("record line");
    std::fs::write(
        &path,
        text.replace(
            held,
            &format!(
                "  onetaskgraph.attestations: {{\"plan-review\":{}}}",
                sequence(&record)
            ),
        ),
    )
    .expect("positional source with unchanged destination bytes");
    let (copied, _, _) = plan.copy(&["task", "copy", &plain, "--to", "linear"], 0);
    let destination = copied["items"][0]["destination"]
        .as_str()
        .expect("plain task");
    // The sequence holds every member of a record that would clear where it was written, over a
    // body Linear stores as it was sent — and it is no record there or here: the source checks it
    // non-valid, and the copy never re-keys it into a record that reads valid.
    check_approval(&plan, "task", &plain, "plan-review", false);
    assert_eq!(
        plan.show("task", destination)["content"],
        plan.show("task", &plain)["content"]
    );
    assert!(
        !plan.show("task", destination)["metadata"]["onetaskgraph.attestations"]["plan-review"]
            .is_object(),
        "a sequence is never re-keyed into a record"
    );
    check_approval(&plan, "task", destination, "plan-review", false);

    let (copied, _, _) = plan.copy(&["document", "copy", &design, "--to", "linear"], 0);
    let destination = copied["items"][0]["destination"]
        .as_str()
        .expect("document");
    let record = attest(&plan, "document", destination, "design-approval");
    let native = destination.split_once(':').expect("qualified").1;
    let text = plan
        .workspace
        .long_form("documents", native)
        .expect("held document");
    let malformed = text.replace(&record.to_string(), &sequence(&record).to_string());
    assert_ne!(malformed, text, "replace the stored record");
    plan.workspace.edit_document_content(native, &malformed);
    assert!(plan.show("document", destination)["metadata"]["onetaskgraph.attestations"]["design-approval"].is_array());
    plan.copy(&["document", "copy", &design, "--to", "linear"], 0);
    check_approval(&plan, "document", destination, "design-approval", false);
}
