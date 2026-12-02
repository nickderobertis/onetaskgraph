//! The sentinel journey: nothing of a user's work is written down anywhere.
//!
//! This is the second of the three mechanisms that hold the invariant `AGENTS.md` states
//! — `deny.toml` refuses every store, index and cache crate, and
//! `crates/onetaskgraph-core/tests/no_reuse.rs` catches an in-process cache a filesystem
//! scan cannot see. This one catches everything else, because it asserts on the
//! *observable effect* rather than on the technique: whatever a future change reaches for
//! to keep a page around, if it lands in a file, this fails and names the file.
//!
//! So `HOME`, every `XDG_*` and the temporary directory are all redirected into one tree
//! this run owns, unique strings are planted where a user's work would be, every verb is
//! driven, and the tree is compared with itself.
//!
//! `copy` is driven too, and it is the one verb that writes — so this journey is where the
//! difference between a destination write and a cache is *enforced* rather than stated. A
//! destination write is at the user's explicit request, names its destination, and goes
//! into that source's own store: exactly the files under the named destination's own root
//! may change, and every other path in the sandbox is held to the same rule as before.
//!
//! That destination routes: an item whose repositories it sends elsewhere lands in a second
//! folder, and a project's home there gains a member project. Both stores are named by the
//! configuration the user wrote and the copy they asked for, so both may change — and the
//! read of a home with its members, which learns them from the home on every request, is
//! held to the rule every other read is.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::common::{SOURCE_BOUNDARIES, Sandbox, SourceBoundary, stdout};
use crate::fixtures::{document, qualified};
use assert_cmd::Command;
use serde_json::json;

/// Strings that appear nowhere but in this run's source data.
///
/// Distinctive on purpose: a fragment that could occur in a path, a timestamp or a
/// clap-generated help line would make this journey fail for reasons that are not the
/// invariant.
const SENTINELS: [&str; 5] = [
    "sentinel-title-Qb7xK2",
    "sentinel-body-Vn4pR9",
    "sentinel-label-Zt6mW1",
    "sentinel-project-Hs3jL8",
    "sentinel-status-Dy5cF0",
];

/// Every file under `root`, by path, with what it held.
///
/// Contents rather than a modification time: a cache rewritten within the same clock tick
/// would leave the time unchanged, and it is what a file *holds* that this journey is
/// about.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            // LLVM's coverage runtime, rather than the engine, writes these profiler
            // artifacts. Match only its two exact extensions so every other file remains
            // evidence of a product write.
            } else if matches!(
                path.extension().and_then(|extension| extension.to_str()),
                Some("profraw" | "profdata")
            ) {
                continue;
            } else if let Ok(contents) = std::fs::read(&path) {
                found.insert(path, contents);
            }
        }
    }
    found
}

/// The one source a copy in this journey is allowed to write into.
///
/// A folder of Markdown under the sandbox, so the write really lands on this filesystem
/// and this journey really has to tell it apart from a cache rather than being unable to
/// see either.
const DESTINATION: &str = "notes";

/// Where [`DESTINATION`] routes widgetco work: the second store a routed copy writes into.
const ROUTED: &str = "team";

/// The configuration this journey runs against: one source whose every field is a
/// sentinel, and one writable folder to copy into.
fn planted(sandbox: &Sandbox, boundary: SourceBoundary) -> String {
    document(&json!({
        DESTINATION: {
            "plugin": "local-md",
            "config": {
                "root": sandbox.subdirectory(DESTINATION),
                // `todo` too, the word a created task is written with when none is given.
                "status_mapping": {SENTINELS[4]: "todo", "todo": "todo"},
            },
            "routes": [{"repositories": ["github.com/widgetco/*"], "to": ROUTED}],
        },
        ROUTED: {"plugin": "local-md", "config": {
            "root": sandbox.subdirectory(ROUTED),
            "status_mapping": {SENTINELS[4]: "todo", "todo": "todo"},
        }},
        "work": boundary.source("in-memory", json!({
                "capabilities": {"documents": "native", "max_page_size": 2},
                "tasks": [
                    {"id": "T-1", "title": SENTINELS[0], "content": SENTINELS[1],
                     "status": {"category": "todo", "name": SENTINELS[4]},
                     "labels": [{"id": "L-1", "name": SENTINELS[2]}], "project": "P-1"},
                    {"id": "T-2", "title": "second", "content": SENTINELS[1],
                     "status": {"category": "done", "name": "Shipped"}, "labels": []},
                    // Routed: a project copy of P-1 lands it beside the home's member.
                    {"id": "T-3", "title": "routed", "content": SENTINELS[1],
                     "status": {"category": "todo", "name": SENTINELS[4]}, "labels": [],
                     "project": "P-1", "repositories": ["github.com/widgetco/sentinel"]}
                ],
                "projects": [
                    // The sentinel status, at the one category this journey's destination
                    // maps it to: a source that would read a written status back as
                    // something else refuses the write, which is right and is not what
                    // this journey is about.
                    {"id": "P-1", "title": SENTINELS[3], "content": SENTINELS[1],
                     "status": {"category": "todo", "name": SENTINELS[4]},
                     "labels": [], "metadata": {"myapp.kind": SENTINELS[2]}},
                    {"id": "P-2", "title": "second project", "content": SENTINELS[1],
                     "status": {"category": "todo", "name": "Todo"}, "labels": []}
                ],
                "documents": [
                    {"id": "D-1", "title": SENTINELS[0], "content": SENTINELS[1],
                     "project": "P-1",
                     "labels": [{"id": "L-1", "name": SENTINELS[2]}],
                     "location": {"path": SENTINELS[1]},
                     "metadata": {"myapp.kind": SENTINELS[2]}},
                    {"id": "D-2", "title": "second document", "content": SENTINELS[1],
                     "project": null, "labels": []}
                ],
                "labels": [{"id": "L-1", "name": SENTINELS[2]}],
                "task_dependencies": [{"from": "T-1", "to": "T-2", "kind": "blocks"}],
                "project_dependencies": [{"from": "P-1", "to": "P-2", "kind": "blocks"}]
        }))
    }))
}

/// Every verb this binary answers, with arguments that make each of them return work.
fn every_verb() -> Vec<Vec<String>> {
    let task = qualified("work", "T-1");
    let project = qualified("work", "P-1");
    let held_document = qualified("work", "D-1");
    // The id `task create` below files its task under: its title, in lower case.
    let created = qualified(DESTINATION, &SENTINELS[0].to_lowercase());
    let owned = |arguments: &[&str]| arguments.iter().map(|part| (*part).to_owned()).collect();
    vec![
        // The write, twice: once creating and once updating, so both halves of the verb
        // are held to the rule below. `T-1` is the sentinel-bearing task, so what a copy
        // writes is a user's work rather than a placeholder.
        owned(&["task", "copy", &task, "--to", DESTINATION]),
        owned(&["task", "copy", &task, "--to", DESTINATION]),
        owned(&["task", "copy", &task, "--to", DESTINATION, "--dry-run"]),
        // A task holding no assets writes no files, even when asked to export them.
        owned(&["task", "assets", &task, "--output-dir", ".", "--json"]),
        owned(&[
            "project",
            "copy",
            &project,
            "--to",
            DESTINATION,
            "--no-tasks",
        ]),
        // The routed copy: the home stays in the destination, the widgetco task lands in the
        // routed store under a member project, and a dry run of it writes nothing at all.
        owned(&[
            "project",
            "copy",
            &project,
            "--to",
            DESTINATION,
            "--dry-run",
        ]),
        owned(&["project", "copy", &project, "--to", DESTINATION]),
        owned(&["project", "copy", &project, "--to", DESTINATION]),
        owned(&[
            "task",
            "list",
            "--project",
            &qualified(DESTINATION, "P-1"),
            "--members",
        ]),
        owned(&[
            "sources",
            "route",
            DESTINATION,
            "--repository",
            "github.com/widgetco/sentinel",
        ]),
        owned(&["sources", "list"]),
        owned(&["task", "list"]),
        owned(&["task", "list", "--explain", "--json"]),
        owned(&["task", "list", "--label", SENTINELS[2]]),
        owned(&["task", "list", "--status", "todo"]),
        owned(&["task", "list", "--search", SENTINELS[0], "--in", "title"]),
        owned(&["task", "list", "--search", SENTINELS[1], "--in", "content"]),
        owned(&["task", "list", "--no-project"]),
        owned(&["task", "list", "--limit", "1"]),
        owned(&["task", "show", &task]),
        // A status write lands in the source's own store — an in-memory one here, which holds
        // it in the process that wrote it — and nowhere else.
        owned(&["task", "status", "set", &task, "todo"]),
        // So does a metadata write, of each kind of record.
        owned(&["task", "metadata", "set", &task, "myapp.review", "true"]),
        owned(&[
            "project",
            "metadata",
            "set",
            &project,
            "myapp.review",
            "true",
        ]),
        owned(&[
            "document",
            "metadata",
            "set",
            &held_document,
            "myapp.review",
            "true",
        ]),
        owned(&["task", "deps", &task]),
        vec![
            "task".to_owned(),
            "deps".to_owned(),
            qualified("work", "T-2"),
            "--direction".to_owned(),
            "depended-on-by".to_owned(),
        ],
        owned(&["project", "list"]),
        vec![
            "project".to_owned(),
            "list".to_owned(),
            "--metadata".to_owned(),
            format!("myapp.kind={}", SENTINELS[2]),
        ],
        owned(&["project", "show", &project]),
        owned(&["project", "deps", &project]),
        // The document verbs read a user's work exactly as the task verbs do, so they are
        // held to the same rule. There is no `document copy` here because the one
        // destination this journey configures is a folder of Markdown, which declares it
        // has no documents and refuses such a copy before anything is read.
        owned(&["document", "list"]),
        owned(&["document", "list", "--explain", "--json"]),
        owned(&["document", "list", "--label", SENTINELS[2]]),
        owned(&[
            "document",
            "list",
            "--search",
            SENTINELS[0],
            "--in",
            "title",
        ]),
        owned(&["document", "list", "--no-project"]),
        vec![
            "document".to_owned(),
            "list".to_owned(),
            "--metadata".to_owned(),
            format!("myapp.kind={}", SENTINELS[2]),
        ],
        owned(&["document", "list", "--limit", "1"]),
        owned(&["document", "show", &held_document]),
        owned(&["label", "list"]),
        owned(&["search", SENTINELS[1]]),
        owned(&["config", "show"]),
        owned(&["schema"]),
        // A template rendered from a user's words writes them nowhere but standard output.
        // llmlint: ignore-block[expensive_tests_stay_behind_their_own_edge] Two sub-second
        // subprocesses that read one file in the sandbox and reach no source: this journey's
        // claim is about every verb, so a verb it does not drive is a verb it proves nothing
        // about, and it can only drive one through the binary that answers it.
        owned(&["template", "variables", TEMPLATE]),
        owned(&[
            "template",
            "render",
            TEMPLATE,
            "--var",
            &format!("title={}", SENTINELS[0]),
            "--no-interactive",
        ]),
        // Validating answers renders nothing and writes them nowhere at all.
        owned(&[
            "template",
            "validate",
            TEMPLATE,
            "--var",
            &format!("title={}", SENTINELS[0]),
            "--json",
        ]),
        // llmlint: ignore-end[expensive_tests_stay_behind_their_own_edge]
        // A task and a document created from that template, regenerated, and their answers
        // read: each writes into the named destination's own store — the item's file, which is
        // where its answers are kept — and nowhere else.
        owned(&[
            "task",
            "create",
            DESTINATION,
            "--project",
            "P-1",
            "--title",
            SENTINELS[0],
            "--template",
            TEMPLATE,
            "--var",
            &format!("title={}", SENTINELS[0]),
            "--no-interactive",
        ]),
        owned(&[
            "task",
            "render",
            &created,
            "--var",
            &format!("title={}", SENTINELS[1]),
            "--no-interactive",
        ]),
        owned(&["task", "answers", &created]),
        owned(&[
            "document",
            "create",
            DESTINATION,
            "--project",
            "P-1",
            "--title",
            SENTINELS[0],
            "--id",
            "sentinel-document",
            "--template",
            TEMPLATE,
            "--var",
            &format!("title={}", SENTINELS[0]),
            "--no-interactive",
        ]),
        owned(&[
            "document",
            "render",
            &qualified(DESTINATION, "sentinel-document"),
            "--var",
            &format!("title={}", SENTINELS[1]),
            "--no-interactive",
        ]),
        owned(&[
            "document",
            "answers",
            &qualified(DESTINATION, "sentinel-document"),
        ]),
    ]
}

/// The template the `template` verbs above read, written into the project tree before the
/// tree is first looked at, so the file itself is part of what the run may not change.
const TEMPLATE: &str = "task-template.md";

#[test]
fn driving_every_verb_writes_nothing_of_a_users_work_anywhere() {
    for boundary in SOURCE_BOUNDARIES {
        let sandbox = Sandbox::new();
        // Instrumented binaries write LLVM coverage data on exit. Keep that tool-owned
        // output outside the observed tree so the assertion below retains its literal
        // meaning: every file created under the sandbox is an engine write.
        let coverage = tempfile::tempdir().expect("a directory for coverage runtime output");
        let document = sandbox.project_document(&planted(&sandbox, boundary));
        let root = document
            .parent()
            .and_then(Path::parent)
            .expect("the project tree sits under the sandbox root")
            .to_path_buf();

        // Everywhere a program conventionally writes, redirected into this one tree. A cache
        // put anywhere a running process could reach lands here rather than on the machine.
        let mut homes = Vec::new();
        for relative in ["home", "cache", "data", "state", "runtime", "tmp"] {
            let path = root.join(relative);
            std::fs::create_dir_all(&path).expect("a sandboxed directory");
            homes.push(path);
        }

        std::fs::write(
            sandbox.project().join(TEMPLATE),
            "---\nonetaskgraph_template: 1\nvariables:\n  title: {description: The title}\n---\n# {{ title }}\n",
        )
        .expect("the template is written");
        let before = snapshot(&root);
        assert!(
            before
                .values()
                .any(|contents| { String::from_utf8_lossy(contents).contains(SENTINELS[0]) }),
            "the sentinels must actually be planted, or this journey proves nothing"
        );

        let mut answered = 0;
        for arguments in every_verb() {
            let mut command = Command::new(onetaskgraph_e2e_support::binary());
            for (name, _) in std::env::vars() {
                if name.starts_with("ONETASKGRAPH_") {
                    command.env_remove(name);
                }
            }
            let output = command
                .current_dir(sandbox.project())
                .env("HOME", &homes[0])
                .env("XDG_CONFIG_HOME", sandbox.config_home())
                .env("XDG_CACHE_HOME", &homes[1])
                .env("XDG_DATA_HOME", &homes[2])
                .env("XDG_STATE_HOME", &homes[3])
                .env("XDG_RUNTIME_DIR", &homes[4])
                .env("TMPDIR", &homes[5])
                .env("TEMP", &homes[5])
                .env("TMP", &homes[5])
                .env(
                    "LLVM_PROFILE_FILE",
                    coverage.path().join("onetaskgraph-%p-%m.profraw"),
                )
                .args(&arguments)
                .assert()
                .success()
                .get_output()
                .clone();
            // Not a vacuous pass: each verb has to have answered with something.
            assert!(
                !stdout(&output).trim().is_empty(),
                "`onetaskgraph {}` printed nothing, so this journey drove no work through it",
                arguments.join(" ")
            );
            answered += 1;
        }
        assert_eq!(answered, every_verb().len());

        // The places a file may have changed: the store of the source the copy named, and the
        // store its routes send to. Everything else in the tree is held to exactly the rule it
        // was held to before.
        let stores = [
            sandbox.project().join(DESTINATION),
            sandbox.project().join(ROUTED),
        ];
        let after = snapshot(&root);
        let mut offences = Vec::new();
        let mut written = 0;
        for (path, contents) in &after {
            let text = String::from_utf8_lossy(contents);
            let changed = match before.get(path) {
                Some(original) if original == contents => continue,
                Some(_) => "changed",
                None => "was created",
            };
            if let Some(store) = stores.iter().position(|store| path.starts_with(store)) {
                written |= 1 << store;
                continue;
            }
            let held: Vec<&str> = SENTINELS
                .iter()
                .copied()
                .filter(|sentinel| text.contains(sentinel))
                .collect();
            offences.push(format!(
                "{} {changed} during the run{}",
                path.display(),
                if held.is_empty() {
                    String::new()
                } else {
                    format!(", holding {}", held.join(", "))
                }
            ));
        }

        assert!(
            offences.is_empty(),
            "nothing of a user's work is kept outside the plugin that owns it, and the \
             only files a run may write are the named destination's own. These say \
             otherwise:\n  {}",
            offences.join("\n  ")
        );
        // Not vacuous in the other direction either: the copy really did write into the
        // destination's own store, so the exemption above is exempting something real.
        assert_eq!(
            written, 0b11,
            "the copy verb wrote into both stores, or this journey proved nothing about a \
             routed write"
        );
    }
}
