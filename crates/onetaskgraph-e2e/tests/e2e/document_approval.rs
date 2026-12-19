//! `document approval snapshot`, `record` and `undo`, driven through the binary against a
//! folder of Markdown — which holds a write to the document it read — and against the loopback
//! GitHub board and the loopback Linear workspace, which cannot, and so keep an approval as one
//! comment — on the board's issue, and on the project of a Linear document — never writing the
//! document's body.
//!
//! A snapshot writes nothing. A record under the key a snapshot answered writes one attestation
//! that checks `valid`, naming who approved and whom they approved for; under a key the content
//! or the bar has moved past it answers the current key and writes nothing. An undo removes the
//! record its key names whatever the document and the bar have become since, is repeatable,
//! and leaves a different approval, every other kind and every other key as they were. A
//! change made while either write is on its way refuses the write, and a request that is not
//! one is refused before any source is read.

use std::path::PathBuf;
use std::process::Output;

use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::document_store::interpreter;
use crate::fixtures::{
    GitHubBoardFields, LinearWorkspace, document, github_projects_with_board, linear_workspace,
};
use crate::machine::{bundle, validates};
use crate::onevcs::OnevcsHome;
use onetaskgraph_core::attestation::approval_comment::ApprovalComment;

const KIND: &str = "design-approval";

const BAR: &str = "bar-1";
/// Another kind recorded beside the approval, which no approval verb may touch.
const OTHER_KIND: &str = "plan-review";

/// The stores whose backend holds a write to the document it read, by the source name each is
/// configured under: an approval is recorded and undone there.
const STORES: [&str; 1] = ["notes"];

/// The hosted stores, whose backends take no precondition on a write: an approval is one
/// comment on the board's issue or on the Linear document's project.
const HOSTS: [&str; 2] = ["board", "linear"];

/// A write-policy check that passes every write and, while the file its first argument names
/// exists, first removes it and appends a line to the file its second names: an edit made by
/// somebody else while a write is being admitted.
const EDITING_CHECK: &str = "import json, os, sys\n\
    json.load(sys.stdin)\n\
    if os.path.exists(sys.argv[1]):\n\
    \x20   os.remove(sys.argv[1])\n\
    \x20   with open(sys.argv[2], 'a', encoding='utf-8') as edited:\n\
    \x20       edited.write('\\nAdded while the approval was on its way.\\n')\n\
    print(json.dumps({'verdict': 'pass'}))\n";

/// A write-policy check that passes every write and, while the file its first argument names
/// exists, first creates that name with `.entered` after it and — only when it was the one to
/// create it — then waits for the first to be removed: a write held, by the test, at its
/// admission, after the read it was decided on.
const WAITING_CHECK: &str = "import json, os, sys, time\n\
    json.load(sys.stdin)\n\
    if os.path.exists(sys.argv[1]):\n\
    \x20   try:\n\
    \x20       os.close(os.open(sys.argv[1] + '.entered', os.O_CREAT | os.O_EXCL | os.O_WRONLY))\n\
    \x20   except FileExistsError:\n\
    \x20       pass\n\
    \x20   else:\n\
    \x20       while os.path.exists(sys.argv[1]):\n\
    \x20           time.sleep(0.01)\n\
    print(json.dumps({'verdict': 'pass'}))\n";

/// A sandbox holding the folder of Markdown `notes` and, when it is hosted, the loopback board
/// `board` and the loopback Linear `linear`.
struct Store {
    sandbox: Sandbox,
    notes: PathBuf,
    board: Option<GitHubBoardFields>,
    linear: Option<LinearWorkspace>,
}

impl Store {
    /// The folder, the board and the workspace, nothing screened.
    fn hosted() -> Self {
        Self::hosted_with(false, |_| None)
    }

    /// [`Self::hosted`], each hosted source keeping its local cache when `cached` says so and,
    /// when `policy` answers a `write_policy` for the sandbox, every source declared public and
    /// each write admitted by that policy.
    fn hosted_with(cached: bool, policy: impl FnOnce(&Sandbox) -> Option<Value>) -> Self {
        let sandbox = Sandbox::new();
        let notes = sandbox.subdirectory("notes");
        let (board, fields) = github_projects_with_board(&sandbox);
        let (linear, workspace) = linear_workspace(
            &sandbox,
            json!({"tasks": [], "projects": [], "documents": [], "labels": [],
                   "task_dependencies": [], "project_dependencies": []}),
        );
        sandbox
            .secrets_file("GITHUB_PROJECTS_FIXTURE_TOKEN=test-token\nLINEAR_API_KEY=fixture-key\n");
        let cache = sandbox.subdirectory("cache");
        let mut sources = json!({
            "notes": {"plugin": "local-md", "config": {"root": notes}},
            "board": {"plugin": "github-projects", "config": board,
                      "cache": {"enabled": cached, "dir": cache.join("board")}},
            "linear": {"plugin": "linear", "config": linear,
                       "cache": {"enabled": cached, "dir": cache.join("linear")}},
        });
        let configured = match policy(&sandbox) {
            None => document(&sources),
            Some(policy) => {
                for source in ["notes", "board", "linear"] {
                    sources[source]["visibility"] = json!("public");
                }
                json!({"sources": sources, "write_policy": policy}).to_string()
            }
        };
        sandbox.project_document(&configured);
        Self {
            sandbox,
            notes,
            board: Some(fields),
            linear: Some(workspace),
        }
    }

    /// The folder alone, declared public, every write to it admitted by [`EDITING_CHECK`]; and
    /// the file whose presence arms that check's edit of the design document.
    fn screened() -> (Self, PathBuf) {
        Self::screened_by(EDITING_CHECK)
    }

    /// [`Self::screened`], every write admitted by `check` instead.
    fn screened_by(check: &str) -> (Self, PathBuf) {
        let sandbox = Sandbox::new();
        let notes = sandbox.subdirectory("notes");
        let armed = sandbox.subdirectory("inputs").join("armed");
        let design = notes.join("documents").join("design.md");
        let configured = json!({
            "sources": {"notes": {"plugin": "local-md", "visibility": "public",
                                  "config": {"root": notes}}},
            "write_policy": {"check_command": [interpreter(), "-c", check, armed, design]},
        });
        sandbox.project_document(&configured.to_string());
        let store = Self {
            sandbox,
            notes,
            board: None,
            linear: None,
        };
        (store, armed)
    }

    fn run(&self, arguments: &[&str], input: Option<&str>) -> Output {
        let mut command = self.sandbox.command();
        command.args(arguments);
        if let Some(input) = input {
            command.write_stdin(input.to_owned());
        }
        command.assert().get_output().clone()
    }

    fn exits(&self, arguments: &[&str], input: Option<&str>, code: i32) -> Output {
        let output = self.run(arguments, input);
        assert_eq!(
            output.status.code(),
            Some(code),
            "`onetaskgraph {}` exited {:?}\nstdout:\n{}\nstderr:\n{}",
            arguments.join(" "),
            output.status.code(),
            stdout(&output),
            stderr(&output)
        );
        output
    }

    fn json(&self, arguments: &[&str]) -> Value {
        let mut arguments = arguments.to_vec();
        arguments.push("--json");
        answer(&self.exits(&arguments, None, 0))
    }

    /// A project and its design document in the folder, the document carrying one caller key
    /// and a record of [`OTHER_KIND`]; answering the document's id.
    fn seed(&self) -> String {
        let body = self.sandbox.subdirectory("inputs").join("design.md");
        std::fs::write(&body, "The design, as drafted.\n").expect("a body file");
        let body = body.to_str().expect("a UTF-8 path").to_owned();
        self.exits(
            &[
                "project",
                "create",
                "notes",
                "--id",
                "plan-1",
                "--title",
                "The plan",
                "--body-file",
                &body,
                "--no-interactive",
            ],
            None,
            0,
        );
        self.exits(
            &[
                "document",
                "create",
                "notes",
                "--project",
                "plan-1",
                "--id",
                "design",
                "--title",
                "Design",
                "--body-file",
                &body,
                "--metadata",
                "myapp.size=1",
                "--no-interactive",
            ],
            None,
            0,
        );
        "notes:design".to_owned()
    }

    /// The design document's id in `store`: the folder's own, or its copy with its project.
    fn design_in(&self, store: &str) -> String {
        if store == "notes" {
            return "notes:design".to_owned();
        }
        self.json(&["project", "copy", "notes:plan-1", "--to", store]);
        let copied = self.json(&["document", "copy", "notes:design", "--to", store]);
        copied["items"][0]["destination"]
            .as_str()
            .unwrap_or_else(|| panic!("the design landed in {store}: {copied}"))
            .to_owned()
    }

    /// Record [`OTHER_KIND`] on `id` the ordinary way, answering its record.
    fn attest_other(&self, id: &str) -> Value {
        self.json(&[
            "document", "attest", id, "--kind", OTHER_KIND, "--by", "ada", "--bar", BAR,
        ])["record"]
            .clone()
    }

    /// `document attestation check ID --kind KIND [--bar BAR]`, whatever it exits.
    fn check(&self, id: &str, kind: &str, bar: Option<&str>) -> Value {
        let mut arguments = vec![
            "document",
            "attestation",
            "check",
            id,
            "--kind",
            kind,
            "--json",
        ];
        if let Some(bar) = bar {
            arguments.extend(["--bar", bar]);
        }
        answer(&self.run(&arguments, None))
    }

    fn shown(&self, id: &str) -> Value {
        self.json(&["document", "show", id])["items"][0]["item"].clone()
    }

    fn snapshot(&self, id: &str, bar: &str) -> Value {
        self.json(&[
            "document", "approval", "snapshot", id, "--kind", KIND, "--bar", bar,
        ])
    }

    /// `document approval record --kind KIND --bar BAR` given `request`, held to exit 0.
    fn record(&self, request: &Value, bar: &str) -> Value {
        answer(&self.exits(&record(bar), Some(&request.to_string()), 0))
    }

    /// `document approval undo --kind KIND` given `request`, held to exit 0.
    fn undo(&self, request: &Value) -> Value {
        answer(&self.exits(&UNDO, Some(&request.to_string()), 0))
    }

    /// Run `arguments` under `--json` given `input`, held to exit 1 and to answering the
    /// failure document alone: its kind and its message.
    fn refused(&self, arguments: &[&str], input: Option<&str>) -> (String, String) {
        let mut arguments = arguments.to_vec();
        arguments.push("--json");
        let failed = answer(&self.exits(&arguments, input, 1));
        assert!(
            failed.get("key").is_none() && failed.get("board_copy").is_none(),
            "a refusal answers no approval: {failed}"
        );
        let text = |member: &str| {
            failed["failure"][member]
                .as_str()
                .unwrap_or_else(|| panic!("a failure's {member}: {failed}"))
                .to_owned()
        };
        (text("kind"), text("message"))
    }

    /// Change the design document in `store` as a person editing it there would, by hand.
    fn edit_by_hand(&self, store: &str, id: &str) {
        edit(&self.editor(store), id);
    }

    /// A flag the hosted `store` raises on the next mutation it is sent.
    fn watch_for_a_write(&self, store: &str) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        let wrote = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let raised = std::sync::Arc::clone(&wrote);
        let writes = |sent: &str, _: &Value| sent.contains("mutation");
        let raise = move || raised.store(true, std::sync::atomic::Ordering::SeqCst);
        match store {
            "board" => {
                self.board
                    .as_ref()
                    .expect("a hosted store")
                    .after_request(writes, 0, move |_| raise())
            }
            _ => {
                self.linear
                    .as_ref()
                    .expect("a hosted store")
                    .after_request(writes, 0, move |_| raise())
            }
        }
        wrote
    }

    /// What edits the design document in `store` outside this product.
    fn editor(&self, store: &str) -> Editor {
        match store {
            "notes" => Editor::Folder(self.notes.join("documents").join("design.md")),
            "board" => Editor::Board(self.board.clone().expect("a hosted store")),
            _ => Editor::Linear(self.linear.clone().expect("a hosted store")),
        }
    }
}

/// A person's way into one store, outside this product.
#[derive(Clone)]
enum Editor {
    Folder(PathBuf),
    Board(GitHubBoardFields),
    Linear(LinearWorkspace),
}

/// Add a line to the body of the document `id` names, keeping everything else it holds.
fn edit(editor: &Editor, id: &str) {
    let native = id.split_once(':').expect("a qualified id").1;
    let added = "Added by a person, by hand.";
    match editor {
        Editor::Folder(file) => {
            let text = std::fs::read_to_string(file).expect("the document's file");
            std::fs::write(file, format!("{text}\n{added}\n")).expect("an edit");
        }
        Editor::Board(board) => {
            let body = board.body(native);
            let body = body.as_str().expect("the issue's body");
            board.edit_body(native, &format!("{added}\n\n{body}"));
        }
        Editor::Linear(linear) => linear.prepend_long_form("documents", native, added),
    }
}

const UNDO: [&str; 5] = ["document", "approval", "undo", "--kind", KIND];

fn record(bar: &str) -> [&str; 7] {
    [
        "document", "approval", "record", "--kind", KIND, "--bar", bar,
    ]
}

fn answer(output: &Output) -> Value {
    serde_json::from_str(&stdout(output)).unwrap_or_else(|error| {
        panic!(
            "the command wrote no JSON ({error})\nstdout:\n{}\nstderr:\n{}",
            stdout(output),
            stderr(output)
        )
    })
}

fn request(snapshot: &Value, actor: &str, on_behalf_of: Option<&str>) -> Value {
    json!({"board_copy": snapshot["board_copy"], "key": snapshot["key"], "actor": actor,
           "on_behalf_of": on_behalf_of})
}

#[test]
fn an_approval_is_snapshotted_recorded_checked_and_undone_on_every_store_that_holds_its_write() {
    let store = Store::hosted();
    store.seed();
    let schemas = bundle(&store.sandbox);
    for (round, name) in STORES.into_iter().enumerate() {
        let id = store.design_in(name);
        let other = store.attest_other(&id);
        // A copy carries the caller's key as the store before left it, so each store moves it
        // to a value of its own.
        let size = (round + 2).to_string();

        // A snapshot answers the document and its key, twice the same, and writes nothing.
        let before = store.shown(&id);
        let snapshot = store.snapshot(&id, BAR);
        validates(&schemas, "DocumentApproval", &snapshot, "approval snapshot");
        assert_eq!(snapshot["board_copy"], json!(id), "{name}");
        assert_eq!(store.snapshot(&id, BAR), snapshot, "{name}");
        assert_ne!(
            store.snapshot(&id, "bar-2")["key"],
            snapshot["key"],
            "{name}"
        );
        assert_eq!(
            store.shown(&id),
            before,
            "{name}: a snapshot writes nothing"
        );
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");

        // Recorded under that key, it is a valid attestation naming both identities.
        let approved = request(&snapshot, "ada", Some("grace"));
        validates(
            &schemas,
            "DocumentApprovalRequest",
            &approved,
            "approval request",
        );
        assert_eq!(store.record(&approved, BAR), snapshot, "{name}");
        let checked = store.check(&id, KIND, Some(BAR));
        assert_eq!(checked["state"], "valid", "{name}: {checked}");
        let recorded = checked["record"].clone();
        validates(&schemas, "Attestation", &recorded, "the approval's record");
        assert_eq!(
            (&recorded["by"], &recorded["bar"]),
            (&json!("ada"), &json!(BAR))
        );
        let note: Value = serde_json::from_str(recorded["note"].as_str().expect("a note"))
            .expect("the note is JSON");
        validates(&schemas, "ApprovalNote", &note, "the approval's note");
        assert_eq!(
            note,
            json!({"actor": "ada", "on_behalf_of": "grace"}),
            "{name}"
        );
        assert_eq!(
            store.snapshot(&id, BAR),
            snapshot,
            "{name}: an approval moves no key"
        );

        // The bar moved: the current key comes back, and nothing is written.
        let rebarred = store.record(&approved, "bar-2");
        assert_eq!(rebarred, store.snapshot(&id, "bar-2"), "{name}");
        assert_ne!(rebarred["key"], snapshot["key"], "{name}");
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["record"],
            recorded,
            "{name}"
        );

        // The content moved: the same, and the record stands as it was, now void.
        store.exits(
            &["document", "metadata", "set", &id, "myapp.size", &size],
            None,
            0,
        );
        let moved = store.record(&approved, BAR);
        assert_eq!(moved, store.snapshot(&id, BAR), "{name}");
        assert_ne!(moved["key"], snapshot["key"], "{name}");
        let voided = store.check(&id, KIND, Some(BAR));
        assert_eq!(
            (&voided["state"], &voided["reason"], &voided["record"]),
            (&json!("void"), &json!("content-moved"), &recorded),
            "{name}"
        );

        // Undone by the key it was recorded under, whatever the document has become since;
        // undone again, it is still undone. The other kind and the caller's key are untouched.
        assert_eq!(store.undo(&approved), snapshot, "{name}");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");
        assert_eq!(store.undo(&approved), snapshot, "{name}: undone twice");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");
        assert_eq!(
            store.check(&id, OTHER_KIND, None)["record"],
            other,
            "{name}"
        );
        assert_eq!(
            store.shown(&id)["metadata"]["myapp.size"].to_string(),
            size,
            "{name}"
        );

        // Approved by the actor for nobody else, the note says so.
        let again = store.snapshot(&id, BAR);
        assert_eq!(
            store.record(&request(&again, "ada", None), BAR),
            again,
            "{name}"
        );
        let checked = store.check(&id, KIND, Some(BAR));
        assert_eq!(checked["state"], "valid", "{name}: {checked}");
        let note: Value =
            serde_json::from_str(checked["record"]["note"].as_str().expect("a note")).unwrap();
        assert_eq!(
            note,
            json!({"actor": "ada", "on_behalf_of": null}),
            "{name}"
        );
        // A copy carries an item's records, so the next store starts from a document holding
        // none of this kind.
        store.undo(&request(&again, "ada", None));
    }
}

/// One approval recorded and one undone, each with somebody else changing the document while
/// the write is on its way: `arm` makes that change happen during the next command.
fn raced(store: &Store, name: &str, id: &str, arm: &dyn Fn()) {
    let other = store.attest_other(id);
    let snapshot = store.snapshot(id, BAR);
    let approved = request(&snapshot, "ada", None);
    let input = approved.to_string();

    // The document changed after the read the approval was decided on: nothing is written, the
    // change stands, and no approval is answered.
    arm();
    let (kind, message) = store.refused(&record(BAR), Some(&input));
    assert_eq!(kind, "approval-moved", "{name}: {message}");
    assert_eq!(store.check(id, KIND, None)["state"], "absent", "{name}");
    let edited = store.shown(id);
    assert!(
        edited["content"]
            .as_str()
            .is_some_and(|content| content.contains("Added")),
        "{name}: the change made meanwhile stands: {edited}"
    );
    assert_eq!(store.check(id, OTHER_KIND, None)["record"], other, "{name}");

    // Asked again, the key no longer names what the document holds: the current key, and
    // still nothing written. Approved as it now reads, it is recorded.
    let current = store.record(&approved, BAR);
    assert_ne!(current["key"], snapshot["key"], "{name}");
    assert_eq!(store.check(id, KIND, None)["state"], "absent", "{name}");
    let reapproved = request(&current, "ada", None);
    assert_eq!(store.record(&reapproved, BAR), current, "{name}");
    let recorded = store.check(id, KIND, Some(BAR));
    assert_eq!(recorded["state"], "valid", "{name}: {recorded}");

    // The same change while an undo is on its way: the approval is left where it was.
    arm();
    let (kind, message) = store.refused(&UNDO, Some(&reapproved.to_string()));
    assert_eq!(kind, "approval-moved", "{name}: {message}");
    assert_eq!(
        store.check(id, KIND, None)["record"],
        recorded["record"],
        "{name}: a refused undo removes nothing"
    );
    assert_eq!(store.undo(&reapproved), current, "{name}");
    assert_eq!(store.check(id, KIND, None)["state"], "absent", "{name}");
}

#[test]
fn a_file_edited_while_an_approval_is_being_admitted_is_never_approved() {
    let (store, armed) = Store::screened();
    let id = store.seed();
    raced(&store, "notes", &id, &|| {
        std::fs::write(&armed, "").expect("the check is armed");
    });
    assert!(
        !armed.exists(),
        "the check made its edit each time it was armed"
    );
}

/// What the second of two writers [`in_turn`] is held back from while the first holds the
/// document.
#[derive(Clone, Copy, PartialEq)]
enum Waits {
    /// Its read: it takes the document's hold before anything else, as an approval does.
    BeforeItsRead,
    /// Its write alone: it is read and admitted first, as every other document write is.
    BeforeItsWrite,
}

/// Run `first` until its admission, start `second` while it is held there, let `first` go, and
/// answer what each printed: two writers of one document, the second arriving after the first
/// has made its last read and before it writes.
fn in_turn(
    store: &Store,
    gate: &std::path::Path,
    first: (&[&str], &Value),
    second: (&[&str], &Value),
    waits: Waits,
) -> (Output, Output) {
    let entered = PathBuf::from(format!("{}.entered", gate.display()));
    let wait = |until: &dyn Fn() -> bool, what: &str| {
        let started = std::time::Instant::now();
        while !until() {
            if started.elapsed() > std::time::Duration::from_secs(60) {
                // Nothing is left waiting on the gate once this fails.
                let _ = std::fs::remove_file(gate);
                panic!("{what}");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    std::fs::write(gate, "").expect("the gate");
    std::thread::scope(|scope| {
        let ahead = scope.spawn(|| store.run(first.0, Some(&first.1.to_string())));
        wait(
            &|| entered.exists(),
            "the first write reaches its admission",
        );
        // Left in place for a writer admitted before it waits, whose check then passes at once.
        if waits == Waits::BeforeItsRead {
            std::fs::remove_file(&entered).expect("the first write's mark");
        }
        let behind = scope.spawn(|| store.run(second.0, Some(&second.1.to_string())));
        // llmlint: ignore-block[tests_hold_no_nonfunctional_thresholds] A writer waiting on a lock emits nothing to synchronise on, so what is observed, decided and asserted here is the absence of its next step for this long. It bounds nothing about speed: under the lock that step cannot happen however slow the machine is, so the wait can never fail a correct build, only give an unheld second writer time to be caught.
        std::thread::sleep(std::time::Duration::from_millis(750));
        let overtook = match waits {
            Waits::BeforeItsRead => entered.exists() || behind.is_finished(),
            Waits::BeforeItsWrite => behind.is_finished(),
        };
        // Let both go before anything is asserted: a writer left waiting on the gate would
        // keep this scope, and so the failing test, from ever ending.
        std::fs::remove_file(gate).expect("the gate");
        let answers = (
            ahead.join().expect("the first writer"),
            behind.join().expect("the second writer"),
        );
        let _ = std::fs::remove_file(&entered);
        assert!(
            !overtook,
            "the second writer got past the first while the first held the document"
        );
        // llmlint: ignore-end[tests_hold_no_nonfunctional_thresholds]
        answers
    })
}

/// Two approvals of the document `id` in `store`, and an undo against a newer approval both
/// ways round, each second writer arriving after the first's last read and before its write.
///
/// An undo is held at its admission only where it writes text: in a folder it rewrites the
/// file, and on a board or in Linear it deletes a comment and admits nothing, so there is no
/// point to hold it at. `undo_admits` says which, and the last case — an undo held while a
/// record arrives — runs only where it does.
fn takes_turns(store: &Store, gate: &std::path::Path, id: &str, undo_admits: bool) {
    let other = store.attest_other(id);
    let before = store.shown(id);
    let ada = request(&store.snapshot(id, BAR), "ada", None);
    let grace = request(&store.snapshot(id, "bar-2"), "grace", None);
    let (record_1, record_2) = (record(BAR), record("bar-2"));
    let untouched = |what: &str| {
        let shown = store.shown(id);
        assert_eq!(shown["content"], before["content"], "{what}");
        assert_eq!(
            shown["metadata"]["myapp.size"], before["metadata"]["myapp.size"],
            "{what}"
        );
        assert_eq!(store.check(id, OTHER_KIND, None)["record"], other, "{what}");
    };

    // A newer approval arriving after ada's last read and before her write waits for her
    // write, is decided on what she left, and stands.
    let (first, second) = in_turn(
        store,
        gate,
        (&record_1, &ada),
        (&record_2, &grace),
        Waits::BeforeItsRead,
    );
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    assert_eq!(second.status.code(), Some(0), "{}", stderr(&second));
    assert_eq!(answer(&first)["key"], ada["key"]);
    assert_eq!(answer(&second)["key"], grace["key"]);
    let held = store.check(id, KIND, Some("bar-2"));
    assert_eq!(held["state"], "valid", "{held}");
    assert_eq!(held["record"]["by"], "grace", "{held}");
    untouched("after two records");

    // A newer approval arriving while an undo of the older one is about to write: the undo
    // has nothing of its own key left to remove — grace's replaced it — so ada's is refused
    // and grace's, recorded again meanwhile, stands.
    let (first, second) = in_turn(
        store,
        gate,
        (&record_2, &grace),
        (&UNDO, &ada),
        Waits::BeforeItsRead,
    );
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    assert_eq!(second.status.code(), Some(1), "{}", stdout(&second));
    assert!(stderr(&second).contains("next:"), "{}", stderr(&second));
    let held = store.check(id, KIND, Some("bar-2"));
    assert_eq!(held["state"], "valid", "{held}");
    assert_eq!(held["record"]["by"], "grace", "{held}");
    untouched("after a refused undo");

    if !undo_admits {
        return;
    }
    // And the other way round: grace's undo is about to write when ada's approval arrives.
    // The undo removes grace's record, and ada's — decided after it — is recorded and stands.
    let (first, second) = in_turn(
        store,
        gate,
        (&UNDO, &grace),
        (&record_1, &ada),
        Waits::BeforeItsRead,
    );
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    assert_eq!(second.status.code(), Some(0), "{}", stderr(&second));
    let held = store.check(id, KIND, Some(BAR));
    assert_eq!(held["state"], "valid", "{held}");
    assert_eq!(held["record"]["by"], "ada", "{held}");
    untouched("after an undo and a record");
}

#[test]
fn two_approvals_of_one_file_take_turns_from_before_the_read_each_is_decided_on() {
    let (store, gate) = Store::screened_by(WAITING_CHECK);
    let id = store.seed();
    takes_turns(&store, &gate, &id, true);
}

#[test]
fn an_ordinary_document_write_waits_for_an_approval_holding_the_file() {
    let (store, gate) = Store::screened_by(WAITING_CHECK);
    let id = store.seed();
    let other = store.attest_other(&id);
    let ada = request(&store.snapshot(&id, BAR), "ada", None);
    let set = [
        "document",
        "metadata",
        "set",
        &id,
        "myapp.note",
        "\"later\"",
    ];

    // The key is set after the approval's last read and before its write. An ordinary write is
    // read and admitted first, so it is its write that waits for the approval's: the record
    // lands on the document that was read and the key lands beside it.
    let (first, second) = in_turn(
        &store,
        &gate,
        (&record(BAR), &ada),
        (&set, &Value::Null),
        Waits::BeforeItsWrite,
    );
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    assert_eq!(second.status.code(), Some(0), "{}", stderr(&second));
    assert_eq!(answer(&first)["key"], ada["key"]);
    let shown = store.shown(&id);
    assert_eq!(shown["metadata"]["myapp.note"], "later", "{shown}");
    assert_eq!(store.check(&id, KIND, None)["record"]["by"], "ada");
    assert_eq!(store.check(&id, OTHER_KIND, None)["record"], other);
}

/// The opening of the record every approval comment carries.
const APPROVAL_BLOCK: &str = "```json onetaskgraph-approval";

/// The noun `--label` puts on the visible line.
const LABEL: &str = "Design";

/// The actor the hosted journeys approve as, and the name its visible line shows.
const ACTOR: &str = "user:ada";

/// `document approval record --kind KIND --bar BAR --label LABEL`.
fn labelled(bar: &str) -> Vec<&str> {
    let mut verb = record(bar).to_vec();
    verb.extend(["--label", LABEL]);
    verb
}

impl Store {
    /// Every comment on the hosted document `id` names in `store`, oldest first, as
    /// `(comment id, body)` — in Linear, those on the document and then those on its project,
    /// whichever document each is for.
    fn comments(&self, store: &str, id: &str) -> Vec<(String, String)> {
        let native = id.split_once(':').expect("a qualified id").1;
        let held = match store {
            "board" => self
                .board
                .as_ref()
                .expect("a hosted store")
                .comments_on(native),
            _ => {
                let linear = self.linear.as_ref().expect("a hosted store");
                let project = linear.document_project(native).expect("a filed document");
                let mut held = linear.document_comments(native);
                held.extend(linear.project_comments(&project));
                held
            }
        };
        held.iter()
            .map(|comment| {
                (
                    comment["id"].as_str().expect("a comment id").to_owned(),
                    comment["body"].as_str().expect("a comment body").to_owned(),
                )
            })
            .collect()
    }

    /// The approval comments on `id` in `store` — every comment carrying a record — as
    /// `(comment id, body)`.
    fn approval_comments(&self, store: &str, id: &str) -> Vec<(String, String)> {
        self.comments(store, id)
            .into_iter()
            .filter(|(_, body)| body.contains(APPROVAL_BLOCK))
            .collect()
    }

    /// Put a comment saying `body` on `id` in `store` — in Linear, on its project — written by `author` — or, for `None`, by
    /// the account the source's own credential signs in as — answering its id.
    fn comment_as(&self, store: &str, id: &str, body: &str, author: Option<&str>) -> String {
        let native = id.split_once(':').expect("a qualified id").1;
        match store {
            "board" => self.board.as_ref().expect("a hosted store").add_comment_by(
                native,
                body,
                author.unwrap_or(crate::fixtures::GITHUB_COMMENTER),
            ),
            _ => {
                let linear = self.linear.as_ref().expect("a hosted store");
                let project = linear.document_project(native).expect("a filed document");
                let author = author.unwrap_or(crate::fixtures::LINEAR_VIEWER);
                linear.add_project_comment_by(&project, body, author)
            }
        }
    }

    /// What of the document no approval verb may move: its title, content and metadata.
    fn authored(&self, id: &str) -> Value {
        let shown = self.shown(id);
        json!({"title": shown["title"], "content": shown["content"], "metadata": shown["metadata"]})
    }
}

/// What an approval comment of the document titled `Design` says as the engine wrote it: the
/// whole of a board's, and a Linear one's below the line naming and linking the document.
fn rendered<'a>(store: &str, body: &'a str) -> &'a str {
    if store == "board" {
        return body;
    }
    let (line, rest) = body.split_once("\n\n").expect("a line above the approval");
    assert!(
        line.starts_with(
            "onetaskgraph comment on the document [Design](https://linear.app/fixture/document/"
        ) && line.ends_with("):"),
        "{line}"
    );
    rest
}

/// The lines of an approval comment that are not blank and sit outside its collapsed block —
/// `<details>` on GitHub, a `+++` section on Linear.
fn visible(body: &str) -> Vec<&str> {
    let lines: Vec<&str> = body.lines().collect();
    let open = lines
        .iter()
        .position(|line| *line == "<details>" || line.starts_with("+++ "))
        .unwrap_or_else(|| panic!("an approval comment has a collapsed block: {body}"));
    let close = lines
        .iter()
        .rposition(|line| *line == "</details>" || *line == "+++")
        .unwrap_or_else(|| panic!("an approval comment's block is closed: {body}"));
    lines[..open]
        .iter()
        .chain(&lines[close + 1..])
        .copied()
        .filter(|line| !line.trim().is_empty())
        .collect()
}

#[test]
fn a_hosted_approval_is_one_comment_added_edited_in_place_and_deleted_never_the_body() {
    let store = Store::hosted();
    store.seed();
    let line = regex::Regex::new(
        r"^✅ Design approved by ada · [1-9][0-9]? [A-Z][a-z]{2} [0-9]{4}, [0-9]{2}:[0-9]{2} UTC$",
    )
    .expect("a pattern");
    for name in HOSTS {
        let id = store.design_in(name);
        let other = store.attest_other(&id);
        // A person's own note, which no verb may touch.
        store.comment_as(name, &id, "Looks right to me.", None);
        let authored = store.authored(&id);

        // The first record leaves exactly one comment, and nothing of the document moves.
        let first = json!({"board_copy": store.snapshot(&id, BAR)["board_copy"],
            "key": store.snapshot(&id, BAR)["key"], "actor": ACTOR, "on_behalf_of": null});
        let answered = answer(&store.exits(&labelled(BAR), Some(&first.to_string()), 0));
        assert_eq!(answered["key"], first["key"], "{name}");
        let held = store.approval_comments(name, &id);
        let [(comment, body)] = held.as_slice() else {
            panic!("{name}: one approval comment after the first record: {held:?}");
        };
        assert_eq!(store.comments(name, &id).len(), 2, "{name}");
        let shown = visible(rendered(name, body));
        assert_eq!(shown.len(), 1, "{name}: one visible line: {body}");
        assert!(line.is_match(shown[0]), "{name}: {}", shown[0]);
        assert!(!body.contains('@'), "{name}: nobody is mentioned: {body}");
        let block = if name == "board" {
            "<summary>Approval details</summary>"
        } else {
            "+++ Approval details"
        };
        assert!(body.contains(block), "{name}: {body}");
        for field in [
            "Approved content: `sha256:",
            "Approved on: ",
            "Recorded by: `user:ada`",
            "Review bar: `bar-1`",
        ] {
            assert!(
                body.contains(field),
                "{name}: {field} is in the block: {body}"
            );
        }
        // The comment is what the store renders for the record it carries, in the
        // destination's own collapsible form.
        let read = ApprovalComment::read(body).expect("the comment carries its record");
        let kind = if name == "board" {
            "github-projects"
        } else {
            "linear"
        };
        assert_eq!(rendered(name, body), read.body(kind), "{name}");
        assert_eq!(
            store.authored(&id),
            authored,
            "{name}: a record writes no body"
        );

        // It checks valid as any record does, and void against another bar.
        let checked = store.check(&id, KIND, Some(BAR));
        assert_eq!(checked["state"], "valid", "{name}: {checked}");
        assert_eq!(checked["record"]["by"], ACTOR, "{name}: {checked}");
        let other_bar = store.check(&id, KIND, Some("bar-9"));
        assert_eq!(other_bar["state"], "void", "{name}: {other_bar}");
        assert_eq!(other_bar["reason"], "bar-moved", "{name}: {other_bar}");

        // A person edits the document: the approval is void, and the first key is stale —
        // recording under it writes nothing and answers the current key.
        store.edit_by_hand(name, &id);
        let moved = store.check(&id, KIND, Some(BAR));
        assert_eq!(moved["state"], "void", "{name}: {moved}");
        assert_eq!(moved["reason"], "content-moved", "{name}: {moved}");
        let authored = store.authored(&id);
        let current = store.snapshot(&id, BAR);
        let wrote = store.watch_for_a_write(name);
        let stale = answer(&store.exits(&labelled(BAR), Some(&first.to_string()), 0));
        assert_eq!(stale["key"], current["key"], "{name}");
        assert_ne!(stale["key"], first["key"], "{name}");
        assert!(
            !wrote.load(std::sync::atomic::Ordering::SeqCst),
            "{name}: a stale key wrote"
        );
        assert_eq!(store.approval_comments(name, &id), held, "{name}");

        // Approved again: the same comment, edited to name the new content.
        let again = request(&current, ACTOR, Some("grace"));
        answer(&store.exits(&labelled(BAR), Some(&again.to_string()), 0));
        let edited = store.approval_comments(name, &id);
        let [(same, body)] = edited.as_slice() else {
            panic!("{name}: still one approval comment: {edited:?}");
        };
        assert_eq!(
            same, comment,
            "{name}: re-approval edits the comment in place"
        );
        assert!(
            visible(rendered(name, body))[0].starts_with("✅ Design approved by grace · "),
            "{name}"
        );
        assert!(
            body.contains("`user:ada` on behalf of `grace`"),
            "{name}: {body}"
        );
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );
        assert_eq!(
            store.authored(&id),
            authored,
            "{name}: a re-record writes no body"
        );

        // Undone: the comment is gone, the check answers absent; a second undo writes nothing.
        assert_eq!(store.undo(&again)["key"], current["key"], "{name}");
        assert!(store.approval_comments(name, &id).is_empty(), "{name}");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");
        let wrote = store.watch_for_a_write(name);
        assert_eq!(store.undo(&again)["key"], current["key"], "{name}");
        assert!(
            !wrote.load(std::sync::atomic::Ordering::SeqCst),
            "{name}: a second undo wrote"
        );

        // The person's note, the other kind's record and the document stand.
        assert_eq!(store.comments(name, &id).len(), 1, "{name}");
        assert_eq!(
            store.check(&id, OTHER_KIND, None)["record"],
            other,
            "{name}"
        );
        assert_eq!(
            store.authored(&id),
            authored,
            "{name}: an undo writes no body"
        );
    }
}

#[test]
fn only_the_source_s_own_comments_count_and_two_of_them_are_ambiguous() {
    let store = Store::hosted();
    store.seed();
    for name in HOSTS {
        let id = store.design_in(name);
        let approved = request(&store.snapshot(&id, BAR), ACTOR, None);
        store.record(&approved, BAR);
        let held = store.approval_comments(name, &id);
        let [(_, body)] = held.as_slice() else {
            panic!("{name}: one approval comment");
        };
        let body = body.clone();
        store.undo(&approved);

        // The very same block, written by somebody else, is text: nothing is approved, and a
        // record writes its own comment beside it.
        let foreign = store.comment_as(name, &id, &body, Some("someone-else"));
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");
        store.record(&approved, BAR);
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );
        assert_eq!(store.approval_comments(name, &id).len(), 2, "{name}");

        // A second comment of the kind by the source's own account: which stands cannot be
        // told, so a check and a record refuse, writing nothing.
        store.comment_as(name, &id, &body, None);
        let (kind, message) = store.refused(
            &["document", "attestation", "check", &id, "--kind", KIND],
            None,
        );
        assert_eq!(kind, "approval-ambiguous", "{name}: {message}");
        assert!(message.contains("next:"), "{name}: {message}");
        let wrote = store.watch_for_a_write(name);
        let (kind, message) = store.refused(&record(BAR), Some(&approved.to_string()));
        assert_eq!(kind, "approval-ambiguous", "{name}: {message}");
        assert!(
            !wrote.load(std::sync::atomic::Ordering::SeqCst),
            "{name}: refused, it wrote"
        );

        // An undo removes both, and leaves the foreign comment as it was.
        store.undo(&approved);
        let left = store.approval_comments(name, &id);
        assert_eq!(left, vec![(foreign, body)], "{name}");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");
    }
}

#[test]
fn an_approval_comment_past_the_first_page_is_read_edited_and_deleted() {
    let store = Store::hosted();
    store.seed();
    let notes = |from: usize| (from..from + 120).map(|n| format!("Note {n}."));
    for name in HOSTS {
        let id = store.design_in(name);
        let native = id.split_once(':').expect("a qualified id").1;
        // 120 comments before the approval and 120 after it, so it is past the first page of
        // 100 whichever end the source lists from.
        let seed = |bodies: Vec<String>| match name {
            "board" => store
                .board
                .as_ref()
                .expect("a hosted store")
                .seed_comments(native, bodies),
            _ => {
                for body in bodies {
                    store.comment_as(name, &id, &body, None);
                }
            }
        };
        seed(notes(0).collect());
        let approved = request(&store.snapshot(&id, BAR), ACTOR, None);
        store.record(&approved, BAR);
        seed(notes(120).collect());
        let held = store.approval_comments(name, &id);
        let [(comment, _)] = held.as_slice() else {
            panic!("{name}: one approval comment");
        };
        let comment = comment.clone();
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );

        store.edit_by_hand(name, &id);
        let again = request(&store.snapshot(&id, BAR), ACTOR, None);
        store.record(&again, BAR);
        let held = store.approval_comments(name, &id);
        assert_eq!(held.len(), 1, "{name}: no second comment: {held:?}");
        assert_eq!(
            held[0].0, comment,
            "{name}: the far comment was edited in place"
        );
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );

        store.undo(&again);
        assert!(store.approval_comments(name, &id).is_empty(), "{name}");
        assert_eq!(store.comments(name, &id).len(), 240, "{name}");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");
    }
}

#[test]
fn an_older_key_never_deletes_a_newer_approval_comment() {
    let store = Store::hosted();
    store.seed();
    for name in HOSTS {
        let id = store.design_in(name);
        let first = request(&store.snapshot(&id, BAR), ACTOR, None);
        store.record(&first, BAR);

        // Edited and approved again: the one comment now names the new content.
        store.edit_by_hand(name, &id);
        let newer = request(&store.snapshot(&id, BAR), ACTOR, Some("grace"));
        store.record(&newer, BAR);
        let held = store.approval_comments(name, &id);
        assert_eq!(held.len(), 1, "{name}: {held:?}");

        // The first key is not the comment's: the undo is refused, deleting nothing.
        let wrote = store.watch_for_a_write(name);
        let (kind, message) = store.refused(&UNDO, Some(&first.to_string()));
        assert_eq!(kind, "approval-superseded", "{name}: {message}");
        assert!(
            !wrote.load(std::sync::atomic::Ordering::SeqCst),
            "{name}: a refused undo wrote"
        );
        assert_eq!(store.approval_comments(name, &id), held, "{name}");
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );

        // Its own key deletes it.
        store.undo(&newer);
        assert!(store.approval_comments(name, &id).is_empty(), "{name}");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");
    }
}

#[test]
fn an_approval_comment_answers_a_check_before_a_record_of_the_kind_in_the_body() {
    // `document attest` still writes its record into a hosted document's body; an approval
    // never does. Where both are held the comment is the approval a check reads, and once the
    // comment is undone the body's record — which no approval verb writes or removes — reads
    // again.
    let store = Store::hosted();
    store.seed();
    for name in HOSTS {
        let id = store.design_in(name);
        let in_body = store.json(&[
            "document", "attest", &id, "--kind", KIND, "--by", "carol", "--bar", "bar-0",
        ])["record"]
            .clone();
        assert_eq!(
            store.check(&id, KIND, None)["record"],
            in_body,
            "{name}: with no comment the body's record answers"
        );
        let authored = store.authored(&id);

        let approved = request(&store.snapshot(&id, BAR), ACTOR, None);
        store.record(&approved, BAR);
        let checked = store.check(&id, KIND, Some(BAR));
        assert_eq!(checked["state"], "valid", "{name}: {checked}");
        assert_eq!(
            checked["record"]["by"], ACTOR,
            "{name}: the comment answers first: {checked}"
        );
        assert_eq!(
            store.authored(&id),
            authored,
            "{name}: the body's record is left as it was"
        );

        store.undo(&approved);
        assert!(store.approval_comments(name, &id).is_empty(), "{name}");
        assert_eq!(
            store.check(&id, KIND, None)["record"],
            in_body,
            "{name}: the body's record answers again"
        );
        assert_eq!(store.authored(&id), authored, "{name}");
    }
}

/// The file whose presence arms a check [`checked_by`] runs, under `sandbox`.
fn gate_in(sandbox: &Sandbox) -> PathBuf {
    sandbox.subdirectory("inputs").join("armed")
}

/// A `write_policy` admitting every write by the Python `check`, handed [`gate_in`] the sandbox.
fn checked_by(check: &str) -> impl FnOnce(&Sandbox) -> Option<Value> + '_ {
    move |sandbox| Some(json!({"check_command": [interpreter(), "-c", check, gate_in(sandbox)]}))
}

/// A check passing every write but one naming `Forbidden`, which it refuses by its text.
const FORBIDDEN_REFUSED: &str = "import json, sys\n\
    if 'Forbidden' in sys.stdin.read():\n\
    \x20   print(json.dumps({'verdict': 'refuse', 'surface': 'text'}))\n\
    \x20   sys.exit(1)\n\
    print(json.dumps({'verdict': 'pass'}))\n";

#[test]
fn a_hosted_approval_comment_is_put_to_the_write_policy_before_it_is_written() {
    let store = Store::hosted_with(false, checked_by(FORBIDDEN_REFUSED));
    store.seed();
    for name in HOSTS {
        let id = store.design_in(name);
        let approved = request(&store.snapshot(&id, BAR), ACTOR, None);
        let wrote = store.watch_for_a_write(name);
        let mut verb = record(BAR).to_vec();
        verb.extend(["--label", "Forbidden design"]);
        let (kind, message) = store.refused(&verb, Some(&approved.to_string()));
        assert_eq!(kind, "boundary-refused", "{name}: {message}");
        assert!(
            !wrote.load(std::sync::atomic::Ordering::SeqCst),
            "{name}: a refused comment was written"
        );
        assert!(store.comments(name, &id).is_empty(), "{name}");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");

        // A label the check passes is written as one comment.
        store.exits(&labelled(BAR), Some(&approved.to_string()), 0);
        assert_eq!(store.approval_comments(name, &id).len(), 1, "{name}");
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );
    }
}

/// The invented private term the rewriting policy below replaces, and what it writes instead.
const PRIVATE_TERM: &str = "quietharbor";
const REPLACED_BY: &str = "harbor-x";

#[test]
fn a_hosted_approval_comment_a_policy_rewrites_is_written_and_confirmed_as_rewritten() {
    let store = Store::hosted_with(false, |sandbox| {
        let mut home = OnevcsHome::new(sandbox);
        home.private("hiddenco", PRIVATE_TERM);
        let mut policy = home.sanitizing_write_policy_naming_home(sandbox);
        policy["replacements"] = json!([{"term": PRIVATE_TERM, "with": REPLACED_BY}]);
        Some(policy)
    });
    store.seed();
    let label = format!("{PRIVATE_TERM} design");
    for name in HOSTS {
        let id = store.design_in(name);
        let approved = request(&store.snapshot(&id, BAR), ACTOR, None);
        let mut verb = record(BAR).to_vec();
        verb.extend(["--label", &label]);
        let recorded = answer(&store.exits(&verb, Some(&approved.to_string()), 0));
        assert_eq!(recorded["key"], approved["key"], "{name}");

        // What landed is what the policy passed: the term replaced in the line and the record.
        let held = store.approval_comments(name, &id);
        let [(_, body)] = held.as_slice() else {
            panic!("{name}: one approval comment: {held:?}");
        };
        assert!(!body.contains(PRIVATE_TERM), "{name}: {body}");
        assert!(
            visible(rendered(name, body))[0]
                .starts_with(&format!("✅ {REPLACED_BY} design approved by ada")),
            "{name}: {body}"
        );
        let read = ApprovalComment::read(body).expect("the comment carries its record");
        assert_eq!(
            read.label.as_str(),
            format!("{REPLACED_BY} design"),
            "{name}"
        );
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );
        store.undo(&approved);
        assert!(store.approval_comments(name, &id).is_empty(), "{name}");

        // A bar the policy would rewrite is what the approval is of: refused, writing nothing.
        let bar = format!("{PRIVATE_TERM}-bar");
        let approved = request(&store.snapshot(&id, &bar), ACTOR, None);
        let wrote = store.watch_for_a_write(name);
        let (kind, message) = store.refused(&record(&bar), Some(&approved.to_string()));
        assert!(
            message.contains("rewrote what"),
            "{name}: {kind}: {message}"
        );
        assert!(message.contains("next:"), "{name}: {message}");
        assert!(
            !wrote.load(std::sync::atomic::Ordering::SeqCst),
            "{name}: a refused record wrote"
        );
        assert!(store.approval_comments(name, &id).is_empty(), "{name}");
    }
}

// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] This journey drives one engine hold across both hosted plugins, the GitHub board and Linear, in one store; AGENTS.md puts a journey that crosses more than one plugin in `onetaskgraph-e2e`, and splitting it per plugin suite would leave the engine's own hold, which neither plugin owns, with no journey of its own.
#[test]
fn two_hosted_approvals_of_one_document_take_turns_from_before_the_read_each_is_decided_on() {
    let store = Store::hosted_with(false, checked_by(WAITING_CHECK));
    store.seed();
    let gate = gate_in(&store.sandbox);
    for name in HOSTS {
        let id = store.design_in(name);
        takes_turns(&store, &gate, &id, false);
        assert_eq!(store.approval_comments(name, &id).len(), 1, "{name}");
    }
}

#[test]
fn a_stored_approval_comment_that_does_not_read_as_a_record_is_text_to_every_verb() {
    let store = Store::hosted();
    store.seed();
    for name in HOSTS {
        let id = store.design_in(name);
        let approved = request(&store.snapshot(&id, BAR), ACTOR, None);
        store.record(&approved, BAR);
        let body = store.approval_comments(name, &id)[0].1.clone();
        store.undo(&approved);

        // The source's own account, holding a block of another version and one that does not
        // parse: neither is an approval.
        let unread = [
            body.replace("\"schema\":1", "\"schema\":2"),
            body.replace("\"kind\":", "\"kinds\":"),
        ];
        for text in &unread {
            assert_ne!(*text, body, "{name}: the record was altered");
            store.comment_as(name, &id, text, None);
        }
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");

        // A record writes its own beside them, and an undo removes only that.
        store.record(&approved, BAR);
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );
        assert_eq!(store.approval_comments(name, &id).len(), 3, "{name}");
        store.undo(&approved);
        let left: Vec<String> = store
            .approval_comments(name, &id)
            .into_iter()
            .map(|(_, text)| text)
            .collect();
        assert_eq!(left, unread.to_vec(), "{name}");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");
    }
}

#[test]
fn a_hosted_approval_with_the_cache_on_reads_and_writes_its_comment_at_the_source() {
    let store = Store::hosted_with(true, |_| None);
    store.seed();
    for name in HOSTS {
        let id = store.design_in(name);
        // The source really keeps its cache: a read of the document leaves entries in it.
        store.shown(&id);
        let kept = store.sandbox.subdirectory("cache").join(name);
        let entries = std::fs::read_dir(&kept).map_or(0, Iterator::count);
        assert!(entries > 0, "{name}: nothing cached in {}", kept.display());
        let approved = request(&store.snapshot(&id, BAR), ACTOR, None);
        store.record(&approved, BAR);
        let held = store.approval_comments(name, &id);
        assert_eq!(held.len(), 1, "{name}");
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );

        // A comment the source's own account adds meanwhile is seen at once: nothing of the
        // comments is served from the cache.
        store.comment_as(name, &id, &held[0].1, None);
        let (kind, message) = store.refused(
            &["document", "attestation", "check", &id, "--kind", KIND],
            None,
        );
        assert_eq!(kind, "approval-ambiguous", "{name}: {message}");
        store.undo(&approved);
        assert!(store.approval_comments(name, &id).is_empty(), "{name}");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");

        store.edit_by_hand(name, &id);
        let again = request(&store.snapshot(&id, BAR), ACTOR, None);
        store.record(&again, BAR);
        assert_eq!(store.approval_comments(name, &id).len(), 1, "{name}");
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );
    }
}

/// Whether a request sent to a hosted store is the mutation that adds a comment.
fn adds_a_comment(sent: &str, _: &Value) -> bool {
    sent.contains("addComment") || sent.contains("commentCreate")
}

/// Whether a request sent to a hosted store is the mutation that deletes a comment.
fn deletes_a_comment(sent: &str, _: &Value) -> bool {
    sent.contains("deleteIssueComment") || sent.contains("commentDelete")
}

#[test]
fn a_document_edited_while_its_approval_comment_is_written_is_not_answered_approved() {
    let store = Store::hosted();
    store.seed();
    for name in HOSTS {
        let id = store.design_in(name);
        let approved = request(&store.snapshot(&id, BAR), ACTOR, None);
        let edited = id.clone();
        match store.editor(name) {
            Editor::Board(board) => board.after_request(adds_a_comment, 0, move |board| {
                edit(&Editor::Board(board.clone()), &edited);
            }),
            Editor::Linear(linear) => linear.after_request(adds_a_comment, 0, move |linear| {
                edit(&Editor::Linear(linear.clone()), &edited);
            }),
            Editor::Folder(_) => unreachable!("a hosted store"),
        }
        let (kind, message) = store.refused(&record(BAR), Some(&approved.to_string()));
        assert_eq!(kind, "approval-overtaken", "{name}: {message}");
        let content = store.shown(&id)["content"].clone();
        assert!(
            content
                .as_str()
                .is_some_and(|text| text.contains("by hand")),
            "{name}: the edit stands: {content}"
        );
        let moved = store.check(&id, KIND, Some(BAR));
        assert_eq!(moved["state"], "void", "{name}: {moved}");
        assert_eq!(moved["reason"], "content-moved", "{name}: {moved}");
        store.undo(&approved);
        assert!(store.approval_comments(name, &id).is_empty(), "{name}");
    }
}

#[test]
fn an_undo_that_leaves_an_approval_comment_behind_says_so_and_is_finished_by_repeating_it() {
    let store = Store::hosted();
    store.seed();
    for name in HOSTS {
        let id = store.design_in(name);
        let approved = request(&store.snapshot(&id, BAR), ACTOR, None);
        store.record(&approved, BAR);
        let body = store.approval_comments(name, &id)[0].1.clone();
        // The source's own account puts the approval back as the delete lands.
        let native = id.split_once(':').expect("a qualified id").1.to_owned();
        match name {
            "board" => store.board.as_ref().expect("a hosted store").after_request(
                deletes_a_comment,
                0,
                move |board| {
                    board.add_comment_by(&native, &body, crate::fixtures::GITHUB_COMMENTER);
                },
            ),
            _ => store
                .linear
                .as_ref()
                .expect("a hosted store")
                .after_request(deletes_a_comment, 0, move |linear| {
                    let project = linear.document_project(&native).expect("a filed document");
                    linear.add_project_comment_by(&project, &body, crate::fixtures::LINEAR_VIEWER);
                }),
        }
        let (kind, message) = store.refused(&UNDO, Some(&approved.to_string()));
        assert_eq!(kind, "approval-unconfirmed", "{name}: {message}");
        assert_eq!(store.approval_comments(name, &id).len(), 1, "{name}");

        store.undo(&approved);
        assert!(store.approval_comments(name, &id).is_empty(), "{name}");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");
    }
}

/// Whether a request sent to a hosted store is the read that lists an approval comment: a
/// board issue's comments, or a Linear project's.
fn lists_comments(sent: &str, _: &Value) -> bool {
    !sent.contains("mutation")
        && (sent.contains("comments(first:$first") || sent.contains("comments(filter:"))
        && !sent.contains("documentContentId")
}

impl Store {
    /// Delete the comment `comment` on `store` the moment the next verb has listed the
    /// document's comments: somebody else removing it between that listing and its write.
    fn delete_after_listing(&self, store: &str, comment: &str) {
        let comment = comment.to_owned();
        match store {
            "board" => self.board.as_ref().expect("a hosted store").after_request(
                lists_comments,
                0,
                move |board| board.delete_comment(&comment),
            ),
            _ => self.linear.as_ref().expect("a hosted store").after_request(
                lists_comments,
                0,
                move |linear| linear.delete_comment(&comment),
            ),
        }
    }
}

#[test]
fn an_approval_comment_somebody_else_deletes_mid_verb_is_never_answered_recorded() {
    let store = Store::hosted();
    store.seed();
    for name in HOSTS {
        let id = store.design_in(name);
        store.record(&request(&store.snapshot(&id, BAR), ACTOR, None), BAR);
        let held = store.approval_comments(name, &id);
        let [(comment, _)] = held.as_slice() else {
            panic!("{name}: one approval comment: {held:?}");
        };

        // Approved again, but the comment it would edit is deleted once it was listed: the
        // edit finds nothing, nothing is answered recorded, and nothing stands.
        store.edit_by_hand(name, &id);
        let again = request(&store.snapshot(&id, BAR), ACTOR, None);
        store.delete_after_listing(name, comment);
        let (kind, message) = store.refused(&record(BAR), Some(&again.to_string()));
        assert_eq!(kind, "approval-unconfirmed", "{name}: {message}");
        assert!(store.approval_comments(name, &id).is_empty(), "{name}");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");

        // Asked again, it is recorded as a comment of its own.
        store.record(&again, BAR);
        let held = store.approval_comments(name, &id);
        let [(comment, _)] = held.as_slice() else {
            panic!("{name}: one approval comment: {held:?}");
        };
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );

        // An undo whose comment is deleted once it was listed has nothing left to do.
        store.delete_after_listing(name, comment);
        store.undo(&again);
        assert!(store.approval_comments(name, &id).is_empty(), "{name}");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");
    }
}

#[test]
fn an_approval_comment_naming_another_document_is_not_this_one_s_approval() {
    let store = Store::hosted();
    store.seed();
    for name in HOSTS {
        let id = store.design_in(name);
        let approved = request(&store.snapshot(&id, BAR), ACTOR, None);
        store.record(&approved, BAR);
        let body = store.approval_comments(name, &id)[0].1.clone();
        store.undo(&approved);

        // The source's own account, carrying a record of the same kind for another document.
        let elsewhere = body.replace(
            &format!("\"board_copy\":\"{id}\""),
            &format!("\"board_copy\":\"{name}:ELSEWHERE-1\""),
        );
        assert_ne!(elsewhere, body, "{name}: the record names its document");
        store.comment_as(name, &id, &elsewhere, None);
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");

        // A record of its own is written beside it, and stands alone.
        store.record(&approved, BAR);
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );
        store.undo(&approved);
        let left = store.approval_comments(name, &id);
        assert_eq!(
            left.len(),
            1,
            "{name}: the other document's record stays: {left:?}"
        );
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");
    }
}

#[test]
fn a_hosted_approval_comment_says_its_label_and_name_literally() {
    let store = Store::hosted();
    store.seed();
    let label = "[Design](https://example.com) *now*";
    for name in HOSTS {
        let id = store.design_in(name);
        let approved = request(&store.snapshot(&id, BAR), ACTOR, Some("@grace_b"));
        let mut verb = record(BAR).to_vec();
        verb.extend(["--label", label]);
        store.exits(&verb, Some(&approved.to_string()), 0);
        let held = store.approval_comments(name, &id);
        let [(_, body)] = held.as_slice() else {
            panic!("{name}: one approval comment: {held:?}");
        };
        // Neither a link, emphasis nor a mention: every such character is escaped.
        let shown = visible(rendered(name, body));
        assert!(
            shown[0].starts_with(
                "✅ \\[Design\\]\\(https://example.com\\) \\*now\\* approved by \\@grace\\_b · "
            ),
            "{name}: {}",
            shown[0]
        );
        // The record keeps both as they were given.
        let read = ApprovalComment::read(body).expect("the comment carries its record");
        assert_eq!(read.label.as_str(), label, "{name}");
        assert_eq!(
            read.on_behalf_of
                .as_ref()
                .map(|principal| principal.as_str()),
            Some("@grace_b"),
            "{name}"
        );
        assert_eq!(
            store.check(&id, KIND, Some(BAR))["state"],
            "valid",
            "{name}"
        );
    }
}

#[test]
fn a_label_that_is_not_one_is_refused_before_any_source_is_read() {
    let store = Store::hosted();
    store.seed();
    let id = store.design_in("board");
    let approved = request(&store.snapshot(&id, BAR), ACTOR, None).to_string();
    let wrote = store.watch_for_a_write("board");
    for bad in ["", "   ", "Design\nApproved"] {
        let mut verb = record(BAR).to_vec();
        verb.extend(["--label", bad]);
        let (kind, message) = store.refused(&verb, Some(&approved));
        assert_eq!(kind, "invalid-attestation", "{bad:?}: {message}");
        assert!(message.contains("--label"), "{bad:?}: {message}");
    }
    assert!(!wrote.load(std::sync::atomic::Ordering::SeqCst));
    assert!(store.approval_comments("board", &id).is_empty());
}

#[test]
fn a_source_hosted_over_stdio_answers_a_snapshot_and_refuses_both_writes_unconditional() {
    let sandbox = Sandbox::new();
    let root = sandbox.subdirectory("hosted");
    sandbox.project_document(&document(&json!({
        "notes": {"plugin": "subprocess", "config": {
            "command": onetaskgraph_e2e_support::source_binary(),
            "settings": {"kind": "local-md", "config": {"root": root}}}},
    })));
    let store = Store {
        notes: root,
        sandbox,
        board: None,
        linear: None,
    };
    let id = store.seed();
    let before = std::fs::read(store.notes.join("documents").join("design.md")).expect("the file");
    let approved = request(&store.snapshot(&id, BAR), "ada", None).to_string();
    for verb in [record(BAR).to_vec(), UNDO.to_vec()] {
        let (kind, message) = store.refused(&verb, Some(&approved));
        assert_eq!(kind, "approval-unconditional", "{message}");
        assert!(message.contains("next:"), "{message}");
    }
    assert_eq!(
        std::fs::read(store.notes.join("documents").join("design.md")).expect("the file"),
        before,
        "a refused approval writes nothing"
    );
}

#[test]
fn an_older_key_never_undoes_a_newer_approval() {
    let store = Store::hosted();
    store.seed();
    for name in STORES {
        let id = store.design_in(name);
        let other = store.attest_other(&id);
        let first = request(&store.snapshot(&id, BAR), "ada", None);
        store.record(&first, BAR);

        // The document is edited and approved again, as it now reads, by somebody else.
        store.edit_by_hand(name, &id);
        let newer = store.snapshot(&id, BAR);
        assert_ne!(newer["key"], first["key"], "{name}");
        assert_eq!(
            store.record(&request(&newer, "grace", Some("ada")), BAR),
            newer
        );
        let standing = store.check(&id, KIND, Some(BAR));
        assert_eq!(
            (&standing["state"], &standing["record"]["by"]),
            (&json!("valid"), &json!("grace")),
            "{name}"
        );
        let before = store.shown(&id);

        let (kind, message) = store.refused(&UNDO, Some(&first.to_string()));
        assert_eq!(kind, "approval-superseded", "{name}: {message}");
        assert_eq!(
            store.shown(&id),
            before,
            "{name}: a refused undo writes nothing"
        );
        assert_eq!(store.check(&id, KIND, Some(BAR)), standing, "{name}");
        assert_eq!(
            store.check(&id, OTHER_KIND, None)["record"],
            other,
            "{name}"
        );

        // Its own key undoes it, and the other kind and the caller's key still stand.
        let own = request(&newer, "grace", Some("ada"));
        assert_eq!(store.undo(&own), newer, "{name}");
        assert_eq!(store.check(&id, KIND, None)["state"], "absent", "{name}");
        assert_eq!(
            store.check(&id, OTHER_KIND, None)["record"],
            other,
            "{name}"
        );
        assert_eq!(store.shown(&id)["metadata"]["myapp.size"], 1, "{name}");
    }
}

#[test]
fn a_record_written_by_document_attest_is_undone_by_the_key_of_what_it_holds() {
    // The record an approval writes is the one every attestation reader reads, so the other
    // way round holds too: a record `document attest` wrote is under the key a snapshot of the
    // same content, kind and bar answers.
    let store = Store::hosted();
    let id = store.seed();
    let snapshot = store.snapshot(&id, BAR);
    store.json(&[
        "document", "attest", &id, "--kind", KIND, "--by", "ada", "--bar", BAR,
    ]);
    assert_eq!(store.undo(&request(&snapshot, "ada", None)), snapshot);
    assert_eq!(store.check(&id, KIND, None)["state"], "absent");
}

#[test]
fn a_request_that_is_not_one_is_refused_before_any_source_is_read() {
    let store = Store::hosted();
    let id = store.seed();
    let file = store.notes.join("documents").join("design.md");
    let before = std::fs::read(&file).expect("the document's file");
    let snapshot = store.snapshot(&id, BAR);
    let key = snapshot["key"].as_str().expect("a key");
    let hex = &key["v1:".len()..];
    let with = |member: &str, value: Value| {
        let mut request = request(&snapshot, "ada", Some("grace"));
        request[member] = value;
        request.to_string()
    };
    let mut without_a_key = request(&snapshot, "ada", None);
    without_a_key
        .as_object_mut()
        .expect("an object")
        .remove("key");
    let malformed = [
        (String::new(), "the request"),
        ("not JSON".to_owned(), "the request"),
        ("[]".to_owned(), "the request"),
        // Its members in order, as an array: a request is an object alone.
        (
            json!([snapshot["board_copy"], snapshot["key"], "ada", null]).to_string(),
            "the request",
        ),
        (without_a_key.to_string(), "the request"),
        (with("approved", json!(true)), "the request"),
        (with("actor", json!(7)), "the request"),
        (with("actor", json!("  ")), "actor"),
        (with("actor", json!("ada\nlovelace")), "actor"),
        (with("on_behalf_of", json!("")), "on_behalf_of"),
        (with("board_copy", json!("design")), "board_copy"),
        (with("key", json!(hex)), "key"),
        (with("key", json!(format!("v2:{hex}"))), "key"),
        (
            with("key", json!(format!("v1:{}", hex.to_uppercase()))),
            "key",
        ),
        (with("key", json!(format!("v1:{hex}0"))), "key"),
    ];
    let undo = UNDO.to_vec();
    for (input, names) in &malformed {
        for verb in [record(BAR).to_vec(), undo.clone()] {
            let (kind, message) = store.refused(&verb, Some(input));
            assert_eq!(kind, "invalid-approval", "{input}: {message}");
            assert!(message.starts_with(names), "{input}: {message}");
            assert!(message.contains("next:"), "{input}: {message}");
        }
    }
    // A kind and a bar are held to the attestation's own syntax.
    let good = request(&snapshot, "ada", None).to_string();
    for (arguments, input) in [
        (
            vec![
                "document",
                "approval",
                "snapshot",
                &id,
                "--kind",
                "two words",
                "--bar",
                BAR,
            ],
            None,
        ),
        (
            vec![
                "document", "approval", "snapshot", &id, "--kind", KIND, "--bar", "  ",
            ],
            None,
        ),
        (
            vec![
                "document", "approval", "record", "--kind", KIND, "--bar", " ",
            ],
            Some(&good),
        ),
        (
            vec!["document", "approval", "undo", "--kind", "a/b"],
            Some(&good),
        ),
    ] {
        let (kind, message) = store.refused(&arguments, input.map(String::as_str));
        assert_eq!(kind, "invalid-attestation", "{arguments:?}: {message}");
    }
    // An unqualified id, a source nothing configures and a document the source does not hold.
    let (kind, _) = store.refused(
        &[
            "document", "approval", "snapshot", "design", "--kind", KIND, "--bar", BAR,
        ],
        None,
    );
    assert_eq!(kind, "invalid-id");
    let elsewhere = with("board_copy", json!("nowhere:design"));
    let missing = with("board_copy", json!("notes:no-such-document"));
    for verb in [record(BAR).to_vec(), undo] {
        assert_eq!(store.refused(&verb, Some(&elsewhere)).0, "unknown-source");
        assert_eq!(store.refused(&verb, Some(&missing)).0, "no-such-item");
    }
    assert_eq!(
        std::fs::read(&file).expect("the file"),
        before,
        "nothing was written"
    );
    assert_eq!(store.check(&id, KIND, None)["state"], "absent");
}

#[test]
fn a_source_with_no_write_side_answers_a_snapshot_and_refuses_both_writes() {
    let sandbox = Sandbox::new();
    sandbox.project_document(&document(&json!({
        "frozen": {"plugin": "in-memory", "config": {
            "capabilities": {"documents": "native", "writes": "unsupported"},
            "documents": [{"id": "D-1", "title": "Design", "content": "The design.",
                           "project": null, "labels": []}]}},
    })));
    let store = Store {
        notes: sandbox.subdirectory("notes"),
        sandbox,
        board: None,
        linear: None,
    };
    let approved = request(&store.snapshot("frozen:D-1", BAR), "ada", None).to_string();
    for verb in [record(BAR).to_vec(), UNDO.to_vec()] {
        let (kind, message) = store.refused(&verb, Some(&approved));
        assert_eq!(kind, "not-writable", "{message}");
        assert!(message.contains("next:"), "{message}");
    }
}

#[test]
fn a_snapshot_reads_as_text_and_a_record_and_an_undo_answer_json_without_the_flag() {
    let store = Store::hosted();
    let id = store.seed();
    let snapshot = store.snapshot(&id, BAR);
    let printed = stdout(&store.exits(
        &[
            "document", "approval", "snapshot", &id, "--kind", KIND, "--bar", BAR,
        ],
        None,
        0,
    ));
    assert_eq!(
        printed.trim_end(),
        format!("{id}\t{}", snapshot["key"].as_str().expect("a key"))
    );
    // What a caller hands back is JSON whatever the output format, and a refusal without
    // `--json` leaves standard output empty.
    let approved = request(&snapshot, "ada", None).to_string();
    assert_eq!(
        answer(&store.exits(&record(BAR), Some(&approved), 0)),
        snapshot
    );
    assert_eq!(answer(&store.exits(&UNDO, Some(&approved), 0)), snapshot);
    let refused = store.exits(&record(BAR), Some("{}"), 1);
    assert_eq!(stdout(&refused), "");
    assert!(
        stderr(&refused).contains("the request"),
        "{}",
        stderr(&refused)
    );
}

#[test]
fn a_request_named_by_input_is_read_from_that_file_and_a_missing_one_is_refused() {
    let store = Store::hosted();
    let id = store.seed();
    let snapshot = store.snapshot(&id, BAR);
    let file = store.notes.join("../approval.json");
    std::fs::write(&file, request(&snapshot, "ada", Some("grace")).to_string())
        .expect("the request file is written");
    let path = file.to_str().expect("a path in UTF-8");

    // Standard input is closed and empty: the request is the file's alone.
    let mut recording = record(BAR).to_vec();
    recording.extend(["--input", path]);
    assert_eq!(answer(&store.exits(&recording, None, 0)), snapshot);
    assert_eq!(store.check(&id, KIND, Some(BAR))["state"], "valid");
    let mut undoing = UNDO.to_vec();
    undoing.extend(["--input", path]);
    assert_eq!(answer(&store.exits(&undoing, None, 0)), snapshot);
    assert_eq!(store.check(&id, KIND, None)["state"], "absent");

    // `-` is standard input, as leaving the option out is.
    let approved = request(&snapshot, "ada", None).to_string();
    let mut piped = record(BAR).to_vec();
    piped.extend(["--input", "-"]);
    assert_eq!(answer(&store.exits(&piped, Some(&approved), 0)), snapshot);
    assert_eq!(answer(&store.exits(&UNDO, Some(&approved), 0)), snapshot);

    let missing = store.notes.join("../no-such-request.json");
    let missing = missing.to_str().expect("a path in UTF-8");
    for verb in [&record(BAR)[..], &UNDO[..]] {
        let mut arguments = verb.to_vec();
        arguments.extend(["--input", missing]);
        let (kind, message) = store.refused(&arguments, None);
        assert_eq!(kind, "invalid-approval");
        assert!(
            message.contains("--input") && message.contains("no-such-request.json"),
            "{message}"
        );
    }
    assert_eq!(store.check(&id, KIND, None)["state"], "absent");
}

/// The README's section on approvals, from its heading to the next section's.
fn readme_section() -> String {
    let readme = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md"),
    )
    .expect("README.md is readable");
    let start = readme
        .find("### Approving the document a person read")
        .expect("the README's section on approvals");
    let end = readme[start..].find("\n## ").expect("a section after it");
    readme[start..start + end].to_owned()
}

#[test]
fn the_readme_s_approval_examples_are_what_the_binary_answers_reads_and_records() {
    // The three JSON documents the README shows are the answer, the request and the note of
    // one real approval: the document `seed` writes, of the README's kind against its bar.
    let section = readme_section();
    let examples: Vec<Value> = section
        .split("```json\n")
        .skip(1)
        .map(|block| {
            let text = block.split("\n```").next().expect("a closed block");
            serde_json::from_str(text).unwrap_or_else(|error| panic!("{error}: {text}"))
        })
        .collect();
    let [answered, asked, noted] = &examples[..] else {
        panic!("the section shows an answer, a request and a note: {examples:?}");
    };

    let store = Store::hosted();
    let schemas = bundle(&store.sandbox);
    validates(
        &schemas,
        "DocumentApproval",
        answered,
        "the README's answer",
    );
    validates(
        &schemas,
        "DocumentApprovalRequest",
        asked,
        "the README's request",
    );
    validates(&schemas, "ApprovalNote", noted, "the README's note");

    let id = store.seed();
    assert_eq!(&store.snapshot(&id, BAR), answered);
    assert_eq!(&store.record(asked, BAR), answered);
    let checked = store.check(&id, KIND, Some(BAR));
    assert_eq!(checked["state"], "valid", "{checked}");
    let note: Value = serde_json::from_str(
        checked["record"]["note"]
            .as_str()
            .expect("the record's note"),
    )
    .expect("the note is JSON");
    assert_eq!(&note, noted);
    assert_eq!(&store.undo(asked), answered);

    // Each verb's synopsis names flags that verb takes, and the refusal a request that is
    // not one answers is the kind the table gives it.
    for line in section
        .lines()
        .filter(|line| line.starts_with("onetaskgraph document approval "))
    {
        let verb = line.split(' ').nth(3).expect("a verb");
        let help = stdout(&store.exits(&["document", "approval", verb, "--help"], None, 0));
        for flag in line
            .split([' ', '[', ']'])
            .filter(|word| word.starts_with("--"))
        {
            assert!(help.contains(flag), "`{verb} --help` names no {flag}");
        }
    }
    let (kind, _) = store.refused(&record(BAR), Some("{}"));
    assert!(
        section.contains(&format!("| `{kind}` |")),
        "the README's table has no row for {kind}"
    );
}

#[test]
fn the_readme_s_approval_comment_is_what_the_store_renders_for_its_record() {
    // The comment the README prints, read for the record it carries and rendered again by the
    // store's own code: the two are one text, so neither can change without the other.
    let section = readme_section();
    let open = "````markdown\n";
    let start = section
        .find(open)
        .expect("the README prints an approval comment")
        + open.len();
    let end = section[start..].find("\n````").expect("a closed example");
    let example = format!("{}\n", &section[start..start + end]);
    let record = ApprovalComment::read(&example).expect("the example carries a record");
    assert_eq!(record.authored(), example);
    assert_eq!(record.body("github-projects"), example);
    assert!(
        record.body("linear").contains("+++ Approval details"),
        "Linear's form is its collapsible section"
    );
    for rule in [
        "never written",
        "approval-ambiguous",
        "account the source's credential signs in as",
    ] {
        assert!(section.contains(rule), "the README states {rule:?}");
    }
}

#[test]
fn a_source_holding_no_documents_refuses_all_three_verbs_naming_it() {
    let sandbox = Sandbox::new();
    sandbox.project_document(&document(&json!({
        "memo": {"plugin": "in-memory", "config": {"capabilities": {"documents": "unsupported"}}},
    })));
    let store = Store {
        notes: sandbox.subdirectory("notes"),
        sandbox,
        board: None,
        linear: None,
    };
    let (kind, message) = store.refused(
        &[
            "document", "approval", "snapshot", "memo:D-1", "--kind", KIND, "--bar", BAR,
        ],
        None,
    );
    assert_eq!(kind, "no-documents", "{message}");
    assert!(
        message.contains("memo") && message.contains("next:"),
        "{message}"
    );
    let key = format!("v1:{}", "0".repeat(64));
    let asked = json!({"board_copy": "memo:D-1", "key": key, "actor": "ada", "on_behalf_of": null})
        .to_string();
    for verb in [record(BAR).to_vec(), UNDO.to_vec()] {
        let (_, message) = store.refused(&verb, Some(&asked));
        assert!(
            message.contains("memo") && message.contains("next:"),
            "{message}"
        );
    }
}

#[test]
fn a_stored_record_that_does_not_read_as_one_is_never_undone() {
    // A record of the kind a person rewrote by hand names no key this product can compute, so
    // no request is the one that made it: it is left byte for byte, never removed.
    let store = Store::hosted();
    let id = store.seed();
    let approved = request(&store.snapshot(&id, BAR), "ada", None);
    store.record(&approved, BAR);
    let file = store.notes.join("documents").join("design.md");
    let recorded = std::fs::read_to_string(&file).expect("the document's file");
    assert!(recorded.contains("content_digest"), "{recorded}");
    let rewritten = recorded.replace("content_digest", "digest_of_content");
    std::fs::write(&file, &rewritten).expect("a hand edit");

    let (kind, message) = store.refused(&UNDO, Some(&approved.to_string()));
    assert_eq!(kind, "approval-superseded", "{message}");
    assert_eq!(
        std::fs::read_to_string(&file).expect("the document's file"),
        rewritten
    );
}

/// A design whose presentation a store may change without changing what it says: a list straight
/// after its paragraph, a nested list of one `-` item and a `~~~` fence.
const PRESENTED: &str = "The design, as drafted.\n\
- Hash what it says.\n  \
  - Keep every word.\n\
\n\
~~~sh\n\
onetaskgraph document approval snapshot\n\
~~~\n";

/// What reformats [`PRESENTED`] alone: a blank line before the list, the one nested `-` bullet
/// as `*`, and the fence in backticks.
const PRESENTATION: [(&str, &str); 4] = [
    ("drafted.\n- Hash", "drafted.\n\n- Hash"),
    ("  - Keep", "  * Keep"),
    ("~~~sh", "```sh"),
    ("\n~~~", "\n```"),
];

/// What changes one word of [`PRESENTED`].
const ONE_WORD: [(&str, &str); 1] = [("every word", "each word")];

impl Store {
    /// The document `id` names in `store`, as that store holds it whole — the folder's file,
    /// the board item's body, Linear's stored content — metadata slot and all.
    fn held(&self, store: &str, id: &str) -> String {
        let native = id.split_once(':').expect("a qualified id").1;
        match self.editor(store) {
            Editor::Folder(file) => std::fs::read_to_string(file).expect("the document's file"),
            Editor::Board(board) => board.body(native).as_str().expect("a body").to_owned(),
            Editor::Linear(linear) => linear
                .long_form("documents", native)
                .expect("the held document"),
        }
    }

    /// Put `held` back as the whole of the document `id` names in `store`, as a person would.
    fn hold(&self, store: &str, id: &str, held: &str) {
        let native = id.split_once(':').expect("a qualified id").1;
        match self.editor(store) {
            Editor::Folder(file) => std::fs::write(file, held).expect("an edit"),
            Editor::Board(board) => board.edit_body(native, held),
            Editor::Linear(linear) => linear.edit_document_content(native, held),
        }
    }

    /// Make each of `edits` once in the document `id` names in `store`, by hand.
    fn rewrite(&self, store: &str, id: &str, edits: &[(&str, &str)]) {
        let mut held = self.held(store, id);
        for (from, to) in edits {
            assert!(held.contains(from), "{store}: {from:?} is in {held}");
            held = held.replacen(from, to, 1);
        }
        self.hold(store, id, &held);
    }

    /// Hold `id`'s check of [`KIND`] against [`BAR`] to `state` and `reason`, answering its
    /// record.
    fn holds(&self, id: &str, state: &str, reason: Value, why: &str) -> Value {
        let checked = self.check(id, KIND, Some(BAR));
        assert_eq!(
            (&checked["state"], &checked["reason"]),
            (&json!(state), &reason),
            "{id}: {why}: {checked}"
        );
        checked["record"].clone()
    }

    /// The version-1 digest of the document `id` as it stands, over its body's bytes, as the
    /// release before `digest_version` took it.
    fn raw_digest(&self, id: &str) -> Value {
        let shown = self.shown(id);
        let metadata: std::collections::BTreeMap<String, Value> =
            serde_json::from_value(shown["metadata"].clone()).expect("a metadata map");
        let digest = onetaskgraph_core::attestation::content_digest(
            &onetaskgraph_core::attestation::Authored {
                title: shown["title"].as_str().expect("a title"),
                content: shown["content"].as_str(),
                repositories: &[],
                metadata: &metadata,
                depends_on: Vec::new(),
            },
            &[],
        );
        serde_json::to_value(digest).expect("a digest")
    }
}

#[test]
fn an_approval_survives_a_reformat_of_its_document_and_not_a_changed_word_on_every_store() {
    let store = Store::hosted();
    let body = store.sandbox.subdirectory("inputs").join("design.md");
    std::fs::write(&body, PRESENTED).expect("a body file");
    let body = body.to_str().expect("a UTF-8 path").to_owned();
    for (noun, extra) in [
        ("project", &["--title", "The plan"][..]),
        (
            "document",
            &["--project", "plan-1", "--title", "Design"][..],
        ),
    ] {
        let id = if noun == "project" {
            "plan-1"
        } else {
            "design"
        };
        let mut arguments = vec![noun, "create", "notes", "--id", id, "--body-file", &body];
        arguments.extend_from_slice(extra);
        arguments.push("--no-interactive");
        store.exits(&arguments, None, 0);
    }
    // Each hosted copy is made before the folder's own approval, so none carries a record.
    let designs: Vec<(&str, String)> = ["board", "linear", "notes"]
        .into_iter()
        .map(|name| (name, store.design_in(name)))
        .collect();

    for (name, id) in &designs {
        let unchanged = store.held(name, id);
        store.record(&request(&store.snapshot(id, BAR), "ada", None), BAR);
        let record = store.holds(id, "valid", Value::Null, "freshly approved");
        assert_eq!(record["digest_version"], 2, "{name}: {record}");
        // Where the record is held says so too: the folder's front matter, a hosted comment.
        if *name == "notes" {
            assert!(
                store.held(name, id).contains("\"digest_version\":2"),
                "{}",
                store.held(name, id)
            );
        } else {
            let comments = store.approval_comments(name, id);
            assert_eq!(comments.len(), 1, "{name}: {comments:?}");
            assert_eq!(
                ApprovalComment::read(&comments[0].1)
                    .expect("a record")
                    .digest_version,
                2,
                "{name}"
            );
        }

        store.rewrite(name, id, &PRESENTATION);
        store.holds(id, "valid", Value::Null, "reformatted, it says the same");
        store.rewrite(name, id, &ONE_WORD);
        store.holds(id, "void", json!("content-moved"), "one word changed");

        if *name == "notes" {
            continue;
        }
        // The comment the release before `digest_version` wrote: version 1, over the bytes.
        store.hold(name, id, &unchanged);
        let (comment, written) = store.approval_comments(name, id).remove(0);
        let mut earlier = ApprovalComment::read(&written).expect("a record");
        earlier.digest_version = 1;
        earlier.content_digest = serde_json::from_value(store.raw_digest(id)).expect("a digest");
        let earlier = earlier.body(if *name == "board" {
            "github-projects"
        } else {
            "linear"
        });
        let earlier = written.replace(rendered(name, &written), &earlier);
        assert!(!earlier.contains("digest_version"), "{earlier}");
        match store.editor(name) {
            Editor::Board(board) => board.edit_comment(&comment, &earlier),
            Editor::Linear(linear) => linear.edit_comment(&comment, &earlier),
            Editor::Folder(_) => unreachable!("only a hosted store holds a comment"),
        }
        let record = store.holds(id, "valid", Value::Null, "an earlier release's approval");
        assert_eq!(record.get("digest_version"), None, "{name}: {record}");
        store.rewrite(name, id, &PRESENTATION);
        store.holds(
            id,
            "void",
            json!("content-moved"),
            "version 1 is over the bytes, so a reformat moves it",
        );
    }
}

/// One GraphQL document posted to the loopback Linear as any client of it would, answering the
/// HTTP status line and the JSON body.
fn posted(store: &Store, query: &str, variables: &Value) -> (String, Value) {
    use std::io::{Read as _, Write as _};
    let configured: Value = serde_json::from_str(
        &std::fs::read_to_string(store.sandbox.project().join("onetaskgraph.yaml"))
            .expect("the configuration"),
    )
    .expect("the configuration is JSON");
    let address = configured["sources"]["linear"]["config"]["endpoint"]
        .as_str()
        .and_then(|endpoint| endpoint.strip_prefix("http://"))
        .and_then(|rest| rest.strip_suffix("/graphql"))
        .expect("a loopback endpoint")
        .to_owned();
    let body = json!({"query": query, "variables": variables}).to_string();
    let mut stream = std::net::TcpStream::connect(&address).expect("the workspace listens");
    write!(
        stream,
        "POST /graphql HTTP/1.1\r\nHost: {address}\r\nAuthorization: fixture-key\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .expect("the request is sent");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("an answer");
    let (head, body) = response.split_once("\r\n\r\n").expect("a response");
    (
        head.lines().next().expect("a status line").to_owned(),
        serde_json::from_str(body).expect("a JSON answer"),
    )
}

#[test]
fn the_loopback_linear_refuses_document_threads_and_hides_project_comments_as_linear_does() {
    use crate::fixtures::{
        LINEAR_DOCUMENT_THREAD_PRESENTABLE, LINEAR_PROJECT_OVERVIEW_COMMENTS, LINEAR_VIEWER,
    };
    use onetaskgraph_linear::graphql;
    let store = Store::hosted();
    store.seed();
    let id = store.design_in("linear");
    let native = id.split_once(':').expect("a qualified id").1;
    let linear = store.linear.as_ref().expect("a hosted store");
    let project = linear.document_project(native).expect("a filed document");
    let (_, read) = posted(
        &store,
        graphql::DOCUMENT_COMMENTS,
        &json!({"id": native, "first": 1, "after": null}),
    );
    let content = &read["data"]["document"]["documentContentId"];
    assert!(content.is_string(), "{read}");

    for quoted in [
        None,
        Some("onetaskgraph metadata"),
        Some("The design, as drafted."),
    ] {
        let mut input = json!({"documentContentId": content, "body": "Approved."});
        if let Some(quoted) = quoted {
            input["quotedText"] = json!(quoted);
        }
        let (status, answer) = posted(
            &store,
            graphql::DOCUMENT_COMMENT_CREATE,
            &json!({"input": input}),
        );
        assert_eq!(status, "HTTP/1.1 200 OK", "{quoted:?}");
        let error = &answer["errors"][0];
        assert_eq!(
            error["message"], "comment thread on document content without a highlight",
            "{quoted:?}"
        );
        assert_eq!(error["extensions"]["code"], "INPUT_ERROR", "{quoted:?}");
        assert_eq!(
            error["extensions"]["userPresentableMessage"], LINEAR_DOCUMENT_THREAD_PRESENTABLE,
            "{quoted:?}"
        );
    }
    assert!(linear.document_comments(native).is_empty());

    let comment = linear.add_project_comment_by(&project, "On the project.", LINEAR_VIEWER);
    let (_, listed) = posted(
        &store,
        graphql::PROJECT_COMMENTS,
        &json!({"projectId": project, "first": 50, "after": null}),
    );
    assert_eq!(listed["data"]["comments"]["nodes"][0]["id"], comment);
    let (_, overview) = posted(
        &store,
        LINEAR_PROJECT_OVERVIEW_COMMENTS,
        &json!({"id": project}),
    );
    assert_eq!(overview["data"]["project"]["id"], project);
    assert_eq!(overview["data"]["project"]["comments"]["nodes"], json!([]));
    assert_eq!(overview.get("errors"), None);
}

#[test]
fn two_linear_documents_of_one_project_each_keep_their_own_approval_comment() {
    let store = Store::hosted();
    store.seed();
    let body = store.sandbox.subdirectory("inputs").join("design.md");
    store.exits(
        &[
            "document",
            "create",
            "notes",
            "--project",
            "plan-1",
            "--id",
            "runbook",
            "--title",
            "Runbook [v2]",
            "--body-file",
            body.to_str().expect("a UTF-8 path"),
            "--no-interactive",
        ],
        None,
        0,
    );
    let design = store.design_in("linear");
    let copied = store.json(&["document", "copy", "notes:runbook", "--to", "linear"]);
    let runbook = copied["items"][0]["destination"]
        .as_str()
        .expect("the runbook landed")
        .to_owned();
    let native = |id: &str| id.split_once(':').expect("a qualified id").1.to_owned();
    let linear = store.linear.as_ref().expect("a hosted store");
    let project = linear
        .document_project(&native(&design))
        .expect("a filed document");
    assert_eq!(
        linear.document_project(&native(&runbook)),
        Some(project.clone())
    );
    // The account's own user, writing about the project by hand.
    let person = store.comment_as("linear", &design, "Both of these are nearly there.", None);
    let person = (person, "Both of these are nearly there.".to_owned());

    let approved = |id: &str| request(&store.snapshot(id, BAR), ACTOR, None);
    let (of_design, of_runbook) = (approved(&design), approved(&runbook));
    store.record(&of_design, BAR);
    assert_eq!(store.check(&runbook, KIND, None)["state"], "absent");
    store.record(&of_runbook, BAR);
    let all = store.comments("linear", &design);
    assert_eq!(all.len(), 3, "{all:?}");
    assert_eq!(all[0], person);
    // Each says which document it is for, and links it.
    for (comment, title, id) in [
        (&all[1].1, "Design", &design),
        (&all[2].1, "Runbook \\[v2\\]", &runbook),
    ] {
        let url = store.shown(id)["url"].clone();
        assert!(
            comment.starts_with(&format!(
                "onetaskgraph comment on the document [{title}]({}):\n\n✅ ",
                url.as_str().expect("a web address")
            )),
            "{comment}"
        );
    }

    // Renamed, the document keeps its approval comment — its title is part of what was
    // approved, so the approval is void — and approving it again edits that comment.
    linear.retitle("documents", &native(&design), "Design, renamed");
    let moved = store.holds(
        &design,
        "void",
        json!("content-moved"),
        "the title is approved content",
    );
    assert_eq!(moved["by"], ACTOR);
    let of_design = approved(&design);
    store.record(&of_design, BAR);
    store.holds(
        &design,
        "valid",
        Value::Null,
        "approved under its new title",
    );
    let renamed = store.comments("linear", &design);
    assert_eq!(renamed.len(), 3, "{renamed:?}");
    assert_eq!(
        (&renamed[0], &renamed[1].0, &renamed[2]),
        (&person, &all[1].0, &all[2])
    );
    assert!(
        renamed[1]
            .1
            .starts_with("onetaskgraph comment on the document [Design, renamed](")
            && renamed[1].1.contains("/design,-renamed-"),
        "{}",
        renamed[1].1
    );

    // Each undo removes its own document's comment and nothing else.
    store.undo(&of_design);
    assert_eq!(store.check(&design, KIND, None)["state"], "absent");
    store.holds(
        &runbook,
        "valid",
        Value::Null,
        "the other document's stands",
    );
    assert_eq!(
        store.comments("linear", &design),
        [person.clone(), all[2].clone()]
    );
    store.undo(&of_runbook);
    assert_eq!(store.comments("linear", &design), [person]);
}

#[test]
fn a_linear_document_s_approval_stays_on_the_project_it_was_approved_in() {
    let store = Store::hosted();
    store.seed();
    let id = store.design_in("linear");
    let native = id.split_once(':').expect("a qualified id").1;
    let linear = store.linear.as_ref().expect("a hosted store");
    let first = linear.document_project(native).expect("a filed document");
    store.exits(
        &[
            "project",
            "create",
            "notes",
            "--id",
            "plan-2",
            "--title",
            "Another plan",
            "--no-interactive",
        ],
        None,
        0,
    );
    let copied = store.json(&["project", "copy", "notes:plan-2", "--to", "linear"]);
    let second = copied["items"][0]["destination"]
        .as_str()
        .expect("the project landed");
    let second = second.split_once(':').expect("a qualified id").1.to_owned();

    let approved = request(&store.snapshot(&id, BAR), ACTOR, None);
    store.record(&approved, BAR);
    linear.refile_document(native, Some(&second));
    assert_eq!(store.check(&id, KIND, None)["state"], "absent");
    store.record(&approved, BAR);
    store.holds(&id, "valid", Value::Null, "recorded again where it is now");
    assert_eq!(linear.project_comments(&first).len(), 1);
    assert_eq!(linear.project_comments(&second).len(), 1);

    // Filed in none, it has nowhere to keep one: refused, saying why, and nothing is written.
    store.undo(&approved);
    linear.refile_document(native, None);
    let wrote = store.watch_for_a_write("linear");
    let (_, message) = store.refused(&record(BAR), Some(&approved.to_string()));
    assert!(
        message.contains("accepts no new comment thread on a document")
            && message.contains("file the document in a Linear project"),
        "{message}"
    );
    assert!(!wrote.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(store.check(&id, KIND, None)["state"], "absent");
    assert!(linear.document_comments(native).is_empty());
    assert!(linear.project_comments(&second).is_empty());
}

#[test]
fn an_approval_an_earlier_release_left_on_a_linear_document_is_edited_and_removed_there() {
    let store = Store::hosted();
    store.seed();
    let id = store.design_in("linear");
    let native = id.split_once(':').expect("a qualified id").1;
    let linear = store.linear.as_ref().expect("a hosted store");
    let project = linear.document_project(native).expect("a filed document");
    let approved = request(&store.snapshot(&id, BAR), ACTOR, None);
    store.record(&approved, BAR);
    let written = store.approval_comments("linear", &id).remove(0).1;
    let body = rendered("linear", &written).to_owned();
    store.undo(&approved);
    let legacy = linear.add_document_comment_by(native, &body, crate::fixtures::LINEAR_VIEWER);
    let authored = store.authored(&id);
    store.holds(&id, "valid", Value::Null, "an earlier release's approval");

    // Nothing of it depends on the project, so it is kept however the document is filed.
    for filed in [Some(project.as_str()), None] {
        linear.refile_document(native, filed);
        let again = request(&store.snapshot(&id, BAR), ACTOR, Some("grace"));
        store.record(&again, BAR);
        let held = linear.document_comments(native);
        assert_eq!(held.len(), 1, "{held:?}");
        assert_eq!(held[0]["id"], legacy);
        let now = held[0]["body"].as_str().expect("a body");
        assert!(
            now.starts_with("✅ ") && now.contains("on behalf of `grace`"),
            "{now}"
        );
        assert!(linear.project_comments(&project).is_empty());
        store.holds(&id, "valid", Value::Null, "edited in place");
    }
    store.undo(&approved);
    assert!(linear.document_comments(native).is_empty());
    assert_eq!(store.check(&id, KIND, None)["state"], "absent");
    assert_eq!(store.authored(&id), authored);
}
