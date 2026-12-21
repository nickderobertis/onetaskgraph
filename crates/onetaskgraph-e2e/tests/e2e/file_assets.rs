//! A file that is not an image, stored as an asset beside a record, driven through the binary.
//!
//! A folder of Markdown keeps `report.html` beside the record whose content links it as
//! `[report](./report.html)`, shows it typed by its extension and carries it byte for byte on a
//! copy; a link to a file nobody gave as an asset is a person's own link and is left exactly as
//! written; and a GitHub board, which stores images alone, and a plugin over the stdio protocol,
//! which is sent images alone, each refuse the record naming the file before any write.

use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{document, github_projects_with_board};

/// The evidence a report file holds: an HTML page, not an image.
const REPORT: &str =
    "<!doctype html>\n<html><body><h1>Full report</h1><p>Every figure.</p></body></html>\n";

fn run(sandbox: &Sandbox, arguments: &[&str]) -> Output {
    sandbox
        .command()
        .args(arguments)
        .assert()
        .get_output()
        .clone()
}

fn succeeded(sandbox: &Sandbox, arguments: &[&str]) -> String {
    let output = run(sandbox, arguments);
    assert!(
        output.status.success(),
        "`onetaskgraph {}` failed\nstdout:\n{}\nstderr:\n{}",
        arguments.join(" "),
        stdout(&output),
        stderr(&output)
    );
    stdout(&output)
}

/// What `task show --json` prints for `id`: the task under `items`, its assets beside it.
fn shown(sandbox: &Sandbox, id: &str) -> Value {
    let text = succeeded(sandbox, &["--json", "task", "show", id]);
    serde_json::from_str::<Value>(&text).expect("one JSON document")
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

struct Stores {
    sandbox: Sandbox,
    notes: PathBuf,
    back: PathBuf,
    inputs: PathBuf,
    board: onetaskgraph_e2e_support::fixtures::GitHubBoardFields,
    /// What the stdio asset store was asked to write, one line per write.
    peer_log: PathBuf,
}

impl Stores {
    fn new() -> Self {
        let sandbox = Sandbox::new();
        let notes = sandbox.subdirectory("notes");
        let back = sandbox.subdirectory("back");
        let inputs = sandbox.subdirectory("inputs");
        let (board_config, board) = github_projects_with_board(&sandbox);
        let peer_log = sandbox.subdirectory("peer").join("writes.log");
        sandbox.secrets_file("GITHUB_PROJECTS_FIXTURE_TOKEN=test-token\n");
        for root in [&notes, &back] {
            std::fs::create_dir_all(root.join("projects")).expect("a projects folder");
        }
        std::fs::write(
            notes.join("projects/launch.md"),
            "---\ntitle: Launch\nstatus: todo\n---\nThe launch.\n",
        )
        .expect("a project");
        sandbox.project_document(&document(&json!({
            "notes": {"plugin": "local-md", "config": {"root": notes}},
            "back": {"plugin": "local-md", "config": {"root": back}},
            "board": {"plugin": "github-projects", "config": board_config},
            "peer": crate::assets::store(
                &peer_log.with_file_name("records.json"),
                &peer_log,
                json!({"assets": "native"}),
            ),
        })));
        Self {
            sandbox,
            notes,
            back,
            inputs,
            board,
            peer_log,
        }
    }

    fn input(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.inputs.join(name);
        std::fs::write(&path, bytes).expect("an input");
        path.to_str().expect("a UTF-8 path").to_owned()
    }

    /// Create the task titled `title` in `notes` from `body`, with `assets`; its qualified id.
    fn create(&self, title: &str, body: &str, assets: &[&str]) -> String {
        let body = self.input(&format!("{title}.md"), body.as_bytes());
        let mut arguments = vec![
            "--json",
            "task",
            "create",
            "notes",
            "--project",
            "launch",
            "--title",
            title,
            "--body-file",
            &body,
        ];
        for asset in assets {
            arguments.extend(["--asset", asset]);
        }
        let created: Value =
            serde_json::from_str(&succeeded(&self.sandbox, &arguments)).expect("JSON");
        created["id"]
            .as_str()
            .or_else(|| created["items"][0]["id"].as_str())
            .unwrap_or_else(|| panic!("an id: {created:#}"))
            .to_owned()
    }
}

fn assets_of(item: &Value) -> Vec<(String, String, String)> {
    item["assets"]
        .as_array()
        .unwrap_or_else(|| panic!("an asset list: {item:#}"))
        .iter()
        .map(|asset| {
            (
                asset["name"].as_str().unwrap_or_default().to_owned(),
                asset["content_type"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                asset["sha256"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

#[test]
fn a_folder_keeps_an_html_file_beside_its_record_and_a_copy_carries_it_byte_for_byte() {
    let stores = Stores::new();
    let report = stores.input("report.html", REPORT.as_bytes());
    let content = "# Evidence\n\nThe [full report](./report.html) and [my notes](./notes.txt).\n";
    let id = stores.create("Evidence", content, &[&report]);

    let item = shown(&stores.sandbox, &id);
    assert_eq!(
        item["items"][0]["item"]["content"], content,
        "the content is stored as written"
    );
    assert_eq!(
        assets_of(&item),
        vec![(
            "report.html".to_owned(),
            "text/html".to_owned(),
            sha256(REPORT.as_bytes())
        )]
    );
    let path = item["assets"][0]["path"].as_str().expect("a path");
    // `local-md` reports the path under its canonicalized root, which on Windows is a `\\?\`
    // verbatim path with `\` separators, so both halves are compared as paths in that spelling.
    let notes = std::fs::canonicalize(&stores.notes).expect("the folder resolves");
    let stored = Path::new(path);
    assert!(
        stored.starts_with(&notes)
            && stored.file_name() == Some("report.html".as_ref())
            && stored
                .parent()
                .and_then(Path::extension)
                .is_some_and(|extension| extension == "assets"),
        "{path}"
    );
    assert_eq!(
        std::fs::read(path).expect("the stored file"),
        REPORT.as_bytes()
    );

    // A copy into another folder carries the file byte for byte, the content unchanged.
    succeeded(&stores.sandbox, &["task", "copy", &id, "--to", "back"]);
    let copied = std::fs::read_dir(stores.back.join("tasks"))
        .expect("the copy's folder")
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|x| x == "md"))
        .expect("the copied task");
    let beside = copied.with_extension("assets").join("report.html");
    assert_eq!(
        std::fs::read(&beside).expect("the copied file"),
        REPORT.as_bytes()
    );
    // The asset folder is never read as records, though a file in it could be Markdown.
    let listed = succeeded(
        &stores.sandbox,
        &["--json", "task", "list", "--source", "back"],
    );
    let listed: Value = serde_json::from_str(&listed).expect("JSON");
    assert_eq!(
        listed["items"].as_array().map(Vec::len),
        Some(1),
        "{listed:#}"
    );
}

#[test]
fn a_link_to_a_file_nobody_gave_is_left_as_written_and_asks_for_nothing() {
    let stores = Stores::new();
    let content = "See [the notes](./notes.txt) and [the export](./export.html).\n";
    let id = stores.create("Links", content, &[]);
    let item = shown(&stores.sandbox, &id);
    assert_eq!(item["items"][0]["item"]["content"], content);
    assert_eq!(item["assets"], json!([]));
    // Copied, it is carried as written, and nothing asks for a file.
    succeeded(&stores.sandbox, &["task", "copy", &id, "--to", "back"]);

    // A path that is not a regular file is refused by name.
    let directory = stores.inputs.join("folder.html");
    std::fs::create_dir_all(&directory).expect("a directory");
    let body = stores.input("refused.md", b"[f](./folder.html)\n");
    let output = run(
        &stores.sandbox,
        &[
            "task",
            "create",
            "notes",
            "--project",
            "launch",
            "--title",
            "Refused",
            "--body-file",
            &body,
            "--asset",
            directory.to_str().expect("a path"),
        ],
    );
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("not a regular file"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_github_board_refuses_a_file_that_is_not_an_image_by_name_before_any_write() {
    let stores = Stores::new();
    let report = stores.input("report.html", REPORT.as_bytes());
    let id = stores.create(
        "Evidence",
        "The [full report](./report.html).\n",
        &[&report],
    );
    let before = stores.board.served().len();
    let output = run(&stores.sandbox, &["task", "copy", &id, "--to", "board"]);
    let said = stderr(&output);
    assert!(!output.status.success(), "{}", stdout(&output));
    for part in [
        "report.html",
        "stores image assets only",
        "nothing was written",
    ] {
        assert!(said.contains(part), "refused without {part:?}:\n{said}");
    }
    let mutations: Vec<String> = stores.board.served()[before..]
        .iter()
        .filter(|(query, _)| query.trim_start().starts_with("mutation"))
        .map(|(query, _)| query.clone())
        .collect();
    assert_eq!(mutations, Vec::<String>::new(), "nothing was sent to write");
}

#[test]
fn a_plugin_over_the_stdio_protocol_is_refused_a_file_by_name_and_sent_no_write() {
    let stores = Stores::new();
    let report = stores.input("report.html", REPORT.as_bytes());
    let id = stores.create(
        "Evidence",
        "The [full report](./report.html).\n",
        &[&report],
    );
    let output = run(&stores.sandbox, &["task", "copy", &id, "--to", "peer"]);
    let said = stderr(&output);
    assert!(!output.status.success(), "{}", stdout(&output));
    for part in [
        "peer",
        "report.html",
        "image assets only",
        "nothing was written",
    ] {
        assert!(said.contains(part), "refused without {part:?}:\n{said}");
    }
    let writes = std::fs::read_to_string(&stores.peer_log).unwrap_or_default();
    assert_eq!(writes, "", "the peer was sent no write");
    // The same record with an image in place of the file lands there.
    let png = onetaskgraph_e2e_support::images::png(3, 50_000);
    let shot = stores.input("shot.png", &png);
    let id = stores.create("Pictured", "![shot](./shot.png)\n", &[&shot]);
    succeeded(&stores.sandbox, &["task", "copy", &id, "--to", "peer"]);
}
