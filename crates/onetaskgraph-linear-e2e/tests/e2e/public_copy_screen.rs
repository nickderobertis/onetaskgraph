//! A public copy screens a private Linear source by asking it only about what the copied text
//! names.
//!
//! A task in a private folder of Markdown is copied into a public one while a Linear team is
//! declared private. Every journey drives the binary against the loopback Linear workspace and
//! asserts on what landed in the public folder and on what the workspace was sent: a body naming
//! nothing Linear could hold sends Linear nothing, a body naming Linear records sends the one
//! addressed-records lookup and never a listing, and [`measure_bytes_per_public_copy`] records
//! `linear-bytes-per-public-copy` over a team of 1,000 projects, 2,000 issues and 100 documents.

use std::path::PathBuf;
use std::process::Output;

use onetaskgraph_linear::graphql;
use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{LinearWorkspace, linear_default_mapping, linear_workspace};
use crate::telemetry;

/// A private folder `drafts`, a private Linear source `team` holding `held`, and a public folder
/// `public`, under a write policy passing everything.
struct Setup {
    sandbox: Sandbox,
    workspace: LinearWorkspace,
    drafts: PathBuf,
    public: PathBuf,
}

impl Setup {
    fn new(held: Value) -> Self {
        Self::configured(held, json!({}))
    }

    /// [`Setup::new`], with `extra` set on the Linear source's configuration.
    fn configured(held: Value, extra: Value) -> Self {
        let sandbox = Sandbox::new();
        let (mut config, workspace) = linear_workspace(&sandbox, held);
        config["status_mapping"] = linear_default_mapping();
        merge(&mut config, extra);
        let drafts = sandbox.subdirectory("drafts");
        let public = sandbox.subdirectory("public");
        std::fs::create_dir_all(drafts.join("tasks")).expect("a folder");
        std::fs::create_dir_all(public.join("tasks")).expect("a folder");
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
        Self {
            sandbox,
            workspace,
            drafts,
            public,
        }
    }

    /// Record the draft `id`, `front` its front matter beside its status.
    fn draft(&self, id: &str, front: &str, body: &str) {
        std::fs::write(
            self.drafts.join("tasks").join(format!("{id}.md")),
            format!("---\n{front}\nstatus: todo\n---\n{body}\n"),
        )
        .expect("a record");
    }

    /// `task copy drafts:<id> --to public --json`, and the requests the workspace was sent.
    fn copy(&self, id: &str) -> (Output, Vec<(String, Value)>) {
        self.copy_all(&[id])
    }

    /// One `task copy` of every draft of `ids` into `public`, and the requests the workspace was
    /// sent.
    fn copy_all(&self, ids: &[&str]) -> (Output, Vec<(String, Value)>) {
        let mark = self.workspace.served_count();
        let qualified: Vec<String> = ids.iter().map(|id| format!("drafts:{id}")).collect();
        let output = self
            .sandbox
            .command()
            .args(["task", "copy"])
            .args(&qualified)
            .args(["--to", "public", "--json"])
            .assert()
            .get_output()
            .clone();
        (output, self.workspace.served_since(mark))
    }

    /// [`Setup::copy`], which must succeed: the public copy's content and the requests sent.
    fn copied(&self, id: &str) -> (String, Vec<(String, Value)>) {
        let (output, served) = self.copy(id);
        assert_eq!(
            output.status.code(),
            Some(0),
            "copying drafts:{id}\n{}{}",
            stdout(&output),
            stderr(&output)
        );
        let report: Value = serde_json::from_str(&stdout(&output)).expect("JSON");
        let destination = report["items"][0]["destination"]
            .as_str()
            .unwrap_or_else(|| panic!("a destination: {report}"))
            .to_owned();
        let shown = self
            .sandbox
            .command()
            .args(["task", "show", &destination, "--json"])
            .assert()
            .success()
            .get_output()
            .clone();
        let shown: Value = serde_json::from_str(&stdout(&shown)).expect("JSON");
        let content = shown["items"][0]["item"]["content"]
            .as_str()
            .unwrap_or_else(|| panic!("a content: {shown}"))
            .to_owned();
        (content, served)
    }

    /// [`Setup::copy`], which must be refused naming `field`, writing nothing public.
    fn refused(&self, id: &str, field: &str) {
        let before = self.public_files();
        let (output, _) = self.copy(id);
        assert_eq!(
            output.status.code(),
            Some(1),
            "copying drafts:{id} was expected to be refused\n{}{}",
            stdout(&output),
            stderr(&output)
        );
        let failure: Value = serde_json::from_str(&stdout(&output)).expect("a failure document");
        assert_eq!(
            failure["failure"]["kind"], "boundary-refused",
            "drafts:{id}: {failure}"
        );
        let said = stderr(&output);
        assert!(
            said.contains(field) && said.contains("names a private record"),
            "drafts:{id} is refused naming {field}: {said}"
        );
        assert!(
            !said.contains("linear.app") && !said.contains("team:"),
            "the refusal names the field, never the address: {said}"
        );
        assert_eq!(
            self.public_files(),
            before,
            "drafts:{id}: nothing is written"
        );
    }

    fn public_files(&self) -> Vec<String> {
        let mut files: Vec<String> = std::fs::read_dir(self.public.join("tasks"))
            .expect("the public folder")
            .map(|entry| {
                let entry = entry.expect("an entry");
                let text = std::fs::read_to_string(entry.path()).expect("a record");
                format!("{}\n{text}", entry.file_name().to_string_lossy())
            })
            .collect();
        files.sort();
        files
    }
}

fn issue(id: &str, extra: Value) -> Value {
    let mut row = json!({"id": id, "title": format!("Issue {id}"), "content": "Private work.",
                         "status": {"category": "todo", "name": "Todo"}, "labels": []});
    merge(&mut row, extra);
    row
}

fn merge(row: &mut Value, extra: Value) {
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            row[key] = value;
        }
    }
}

/// Where the loopback workspace says one of its records is.
fn url(kind: &str, id: &str) -> String {
    format!("https://linear.app/fixture/{kind}/{id}")
}

/// Every request is the addressed-records lookup: no issue, project or document listing.
fn only_lookups(served: &[(String, Value)], what: &str) {
    assert!(
        !served.is_empty(),
        "{what}: the private records named were asked about"
    );
    for (document, _) in served {
        assert_eq!(
            document,
            graphql::ADDRESSED,
            "{what}: only the addressed-records lookup is sent, never a listing"
        );
        assert!(
            ![graphql::ISSUES, graphql::PROJECTS, graphql::DOCUMENTS].contains(&document.as_str()),
            "{what}: no listing"
        );
    }
}

#[test]
fn a_body_naming_nothing_linear_holds_sends_linear_nothing() {
    let setup = Setup::new(json!({
        "tasks": [issue("I-1", json!({}))], "projects": [], "documents": [], "labels": [],
        "task_dependencies": [], "project_dependencies": []
    }));
    setup.draft(
        "copied",
        "title: The copied task",
        "Read [the reading list](notes/reading-list.md), [the upstream issue]\
         (https://github.com/nickderobertis/onetaskgraph/issues/1) and \
         [the guide](https://example.com/guide).",
    );
    assert!(
        !setup.drafts.join("tasks/notes/reading-list.md").exists()
            && !setup.drafts.join("notes/reading-list.md").exists(),
        "the relative path names no record of the private folder"
    );
    let (content, served) = setup.copied("copied");
    assert!(
        served.is_empty(),
        "a body naming nothing Linear could hold sends Linear no request: {served:?}"
    );
    for kept in [
        "[the reading list](notes/reading-list.md)",
        "[the upstream issue](https://github.com/nickderobertis/onetaskgraph/issues/1)",
        "[the guide](https://example.com/guide)",
    ] {
        assert!(
            content.contains(kept),
            "a link naming no private record is written intact, {kept}: {content}"
        );
    }
}

#[test]
fn a_public_copy_asks_linear_only_about_the_records_it_names_and_screens_each() {
    let setup = Setup::new(json!({
        "tasks": [
            issue("I-1", json!({})),
            issue("I-2", json!({})),
            issue("I-3", json!({"metadata": {"onetaskgraph.copies": {"public": "public:existing"}}})),
        ],
        "projects": [
            {"id": "P-1", "title": "Project one", "content": "A project.",
             "status": {"category": "todo", "name": "Todo"}, "labels": []},
            {"id": "P-2", "title": "Project two", "content": "A project.",
             "status": {"category": "todo", "name": "Todo"}, "labels": []},
        ],
        "documents": [
            {"id": "D-1", "title": "Document one", "content": "A document.", "labels": []},
            {"id": "D-2", "title": "Document two", "content": "A document.", "labels": []},
        ],
        "labels": [], "task_dependencies": [], "project_dependencies": []
    }));
    std::fs::write(
        setup.public.join("tasks").join("existing.md"),
        "---\ntitle: The public counterpart\nstatus: todo\n---\nPublic.\n",
    )
    .expect("a record");
    setup.draft(
        "copied",
        "title: The copied task",
        &format!(
            "Follows [the issue]({}), [the project]({}) and [the document]({}).\n\n\
             Also team:I-2, team:P-2 and team:D-2.\n\n\
             Mirrors team:I-3.",
            url("issue", "I-1"),
            url("project", "P-1"),
            url("document", "D-1"),
        ),
    );

    let mut sent = Vec::new();
    for copy in 1..=2 {
        let (content, served) = setup.copied("copied");
        only_lookups(&served, &format!("copy {copy}"));
        sent.push(served.len());
        assert!(
            !content.contains("linear.app")
                && !content.contains("team:I-")
                && !content.contains("team:P-")
                && !content.contains("team:D-"),
            "copy {copy}: every private address without a counterpart is removed: {content}"
        );
        assert!(
            ["the issue", "the project", "the document"]
                .iter()
                .all(|label| content.contains(label)),
            "copy {copy}: each removed link keeps its label: {content}"
        );
        assert!(
            content.contains("Mirrors public:existing"),
            "copy {copy}: a record linked to a public counterpart names it: {content}"
        );
    }
    assert_eq!(
        sent,
        [1, 1],
        "each copy asks its three kinds of record in one request"
    );

    setup.draft(
        "titled",
        &format!("title: \"Port {}\"", url("issue", "I-1")),
        "Plain.",
    );
    setup.refused("titled", "its title");
    setup.draft("project-titled", "title: Follows team:P-2", "Plain.");
    setup.refused("project-titled", "its title");
    setup.draft(
        "noted",
        "title: Noted\nmetadata: {caller.note: team:D-2}",
        "Plain.",
    );
    setup.refused("noted", "its metadata key `caller.note`");

    let unheld_issue = url("issue", "T-404");
    let unheld_project = url("project", "P-404");
    setup.draft(
        "mixed",
        "title: Mixed",
        &format!(
            "See [gone]({unheld_issue}), [elsewhere]({unheld_project}) and [held]({}).",
            url("issue", "I-1")
        ),
    );
    let (content, served) = setup.copied("mixed");
    only_lookups(&served, "the mixed copy");
    assert!(
        content.contains(&format!("[gone]({unheld_issue})"))
            && content.contains(&format!("[elsewhere]({unheld_project})")),
        "links naming nothing the workspace holds are kept: {content}"
    );
    assert!(
        !content.contains(&url("issue", "I-1")) && content.contains("held"),
        "the held issue's link is removed, its label kept: {content}"
    );
}

/// The issue identifiers one addressed-records lookup asked about.
fn asked_issues(variables: &Value) -> Vec<String> {
    variables["issues"]["and"][0]["id"]["in"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_owned))
        .collect()
}

#[test]
fn a_record_named_by_several_items_of_one_copy_is_asked_about_once() {
    let setup = Setup::new(json!({
        "tasks": [issue("I-1", json!({})), issue("I-2", json!({}))],
        "projects": [], "documents": [], "labels": [],
        "task_dependencies": [], "project_dependencies": []
    }));
    setup.draft(
        "first",
        "title: First",
        &format!("Follows [the issue]({}).", url("issue", "I-1")),
    );
    setup.draft(
        "second",
        "title: Second",
        &format!(
            "Also follows [the issue]({}) and [the next]({}).",
            url("issue", "I-1"),
            url("issue", "I-2")
        ),
    );
    let (output, served) = setup.copy_all(&["first", "second"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}{}",
        stdout(&output),
        stderr(&output)
    );
    only_lookups(&served, "one copy of two items");
    let asked: Vec<String> = served
        .iter()
        .flat_map(|(_, variables)| asked_issues(variables))
        .collect();
    let mut once = asked.clone();
    once.sort();
    once.dedup();
    assert_eq!(
        asked.len(),
        once.len(),
        "no issue is asked about twice in one copy: {asked:?}"
    );
    assert!(
        once.contains(&"I-1".to_owned()) && once.contains(&"I-2".to_owned()),
        "each issue named is asked about: {asked:?}"
    );
    let landed = setup.public_files().join("\n");
    assert!(
        !landed.contains("linear.app") && landed.contains("the next"),
        "both items' links are removed, their labels kept: {landed}"
    );
}

#[test]
fn more_records_than_one_lookup_holds_are_asked_in_further_lookups_and_each_screened() {
    const NAMED: usize = 260;
    let tasks: Vec<Value> = (1..=NAMED)
        .map(|n| issue(&format!("I-{n}"), json!({})))
        .collect();
    let projects: Vec<Value> = (1..=NAMED)
        .map(|n| {
            json!({"id": format!("P-{n}"), "title": format!("Project {n}"), "content": "A project.",
                   "status": {"category": "todo", "name": "Todo"}, "labels": []})
        })
        .collect();
    let setup = Setup::new(json!({
        "tasks": tasks, "projects": projects, "documents": [], "labels": [],
        "task_dependencies": [], "project_dependencies": []
    }));
    // Every issue by its URL, and the projects half by URL and half by qualified id, so the
    // project connection's one limit is shared between its slug and its id selectors.
    let mut body = String::new();
    for n in 1..=NAMED {
        body.push_str(&format!(
            "[issue {n}]({}).\n",
            url("issue", &format!("I-{n}"))
        ));
        if n <= NAMED / 2 {
            body.push_str(&format!(
                "[project {n}]({}).\n",
                url("project", &format!("P-{n}"))
            ));
        } else {
            body.push_str(&format!("project team:P-{n}.\n"));
        }
    }
    setup.draft("copied", "title: The copied task", &body);
    let (content, served) = setup.copied("copied");
    only_lookups(&served, "a body naming 520 records");
    assert_eq!(
        served.len(),
        2,
        "260 records of each kind are two lookups of at most 250"
    );
    assert!(
        !content.contains("linear.app") && !content.contains("team:P-"),
        "every named record is removed, those of the second lookup too: {content}"
    );
    assert!(
        content.contains("[issue 260]") || content.contains("issue 260."),
        "the last link's label is kept: {content}"
    );
}

#[test]
fn a_project_scoped_source_answers_only_the_records_filed_under_its_project() {
    let project = |id: &str| {
        json!({"id": id, "title": format!("Project {id}"), "content": "A project.",
               "status": {"category": "todo", "name": "Todo"}, "labels": []})
    };
    let setup = Setup::configured(
        json!({
            "tasks": [
                issue("I-1", json!({"project": "P-1"})),
                issue("I-2", json!({"project": "P-2"})),
            ],
            "projects": [project("P-1"), project("P-2")],
            "documents": [
                {"id": "D-1", "title": "Document one", "content": "A document.", "labels": [],
                 "project": "P-1"},
                {"id": "D-2", "title": "Document two", "content": "A document.", "labels": [],
                 "project": "P-2"},
            ],
            "labels": [], "task_dependencies": [], "project_dependencies": []
        }),
        json!({"project": "P-1"}),
    );
    let outside = [
        url("issue", "I-2"),
        url("project", "P-2"),
        url("document", "D-2"),
    ];
    setup.draft(
        "copied",
        "title: The copied task",
        &format!(
            "In scope: [i1]({}), [p1]({}), [d1]({}).\n\nOutside: [i2]({}), [p2]({}), [d2]({}).",
            url("issue", "I-1"),
            url("project", "P-1"),
            url("document", "D-1"),
            outside[0],
            outside[1],
            outside[2],
        ),
    );
    let (content, _) = setup.copied("copied");
    assert!(
        !content.contains(&url("issue", "I-1"))
            && !content.contains(&url("project", "P-1"))
            && !content.contains(&url("document", "D-1")),
        "the records filed under the source's project are removed: {content}"
    );
    for kept in outside {
        assert!(
            content.contains(&kept),
            "a record outside the source's project is not this source's, so {kept} is kept: \
             {content}"
        );
    }
}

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

/// The generated team: issues, projects and documents, each with a [`BODY`]-byte body, each at
/// the URL and under the identifier or slug id Linear gives it.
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

/// Records `linear-bytes-per-public-copy`: the response bytes the larger of two public copies of
/// one task draws from a private Linear team of [`PROJECTS`] projects, [`ISSUES`] issues and
/// [`DOCUMENTS`] documents, each body [`BODY`] bytes, the task's body naming one issue URL, one
/// project URL and one relative Markdown path.
#[test]
fn measure_bytes_per_public_copy() {
    let setup = Setup::new(corpus());
    setup.draft("other", "title: Another draft", "The other draft.");
    setup.draft(
        "copied",
        "title: The copied task",
        &format!(
            "The work follows [the issue]({}) under [the project]({}), and \
             [the other draft](other.md) says why.",
            issue_url(NAMED_ISSUE),
            project_url(NAMED_PROJECT),
        ),
    );
    let mut copies = Vec::new();
    for copy in 1..=2 {
        let bytes = setup.workspace.sent_bytes();
        let (content, served) = setup.copied("copied");
        only_lookups(&served, &format!("copy {copy}"));
        assert!(
            !content.contains("linear.app") && !content.contains("other.md"),
            "copy {copy}: every private address is removed: {content}"
        );
        assert!(
            content.contains("the issue") && content.contains("the project"),
            "copy {copy}: each link's label is kept: {content}"
        );
        copies.push((setup.workspace.sent_bytes() - bytes, served.len()));
    }
    let larger = copies.iter().map(|(bytes, _)| *bytes).max().unwrap_or(0);
    let detail = copies
        .iter()
        .enumerate()
        .map(|(index, (bytes, requests))| {
            format!("copy {}: {bytes} bytes in {requests} requests", index + 1)
        })
        .collect::<Vec<_>>()
        .join("; ");
    telemetry::record(
        "linear-bytes-per-public-copy",
        larger,
        &format!(
            "response bytes the loopback Linear wrote for the larger of two public copies of one \
             task, over a private team of {PROJECTS} projects, {ISSUES} issues and {DOCUMENTS} \
             documents of {BODY}-byte bodies: {detail}"
        ),
    );
}
