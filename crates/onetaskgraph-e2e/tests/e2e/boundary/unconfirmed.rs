//! A repository whose visibility the write policy could not confirm public, told apart from one
//! it answers private, at every refusal an item's own `repositories` raise.
//!
//! Every store here is the parent's folders — `plan` and `vault` declared private, `site`
//! declared public — under a `write_policy` whose commands are small Python doubles: a check
//! (and, where a journey says so, a sanitisation) passing every write unchanged, and a visibility
//! command answering per repository by its owner — `pubco` public, `privco` private, `unkco`
//! `unknown`, and `failco` not at all (it exits non-zero with nothing on standard output). So
//! the one thing a journey varies is each repository's answer, and every refusal is held to the
//! kind, `predates_write` and text it gives, and to having written nothing.
//!
//! An item private only because its own repositories' visibility is unconfirmed is refused as
//! `repository-visibility-unconfirmed`; one with a `private` answer anywhere in its list, or
//! private by its own record or by what it inherits, keeps `not-private-destination` and its
//! text.
//!
//! One path the refusal is wired into is not driven here: the public projection project a copy
//! creates for its views. Its repositories are exactly its views' tasks' repositories, and a
//! task has a view only once every repository it names answered `public` — an answer the engine
//! holds for the rest of the copy — so no copy through the binary can put a repository that is
//! not confirmed public to that project's preflight. `onetaskgraph-core`'s
//! `projection_project_preflight` unit tests drive that raise point directly instead.

use serde_json::{Value, json};

use super::{PLAIN, Store, folder};
use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{github_number, github_projects_with_items};

/// A repository whose visibility the policy answers `public`.
const PUBLIC: &str = "github.com/pubco/widget";
/// A repository the policy answers `private`.
const PRIVATE: &str = "github.com/privco/vault";
/// A repository the policy answers `unknown` — as onevcs does when GitHub's quota is spent.
const UNKNOWN: &str = "github.com/unkco/service";
/// A repository the policy's command fails to answer for.
const FAILING: &str = "github.com/failco/flaky";

/// The visibility command: each repository answered by its owner, `failco`'s not at all.
const VISIBILITY: &str = "import json, sys\n\
    asked = json.loads(sys.stdin.read())['repository']\n\
    answers = {'pubco': 'public', 'privco': 'private', 'unkco': 'unknown', 'failco': None}\n\
    owner = asked.split('/')[1]\n\
    if answers.get(owner, 'public') is None:\n\
    \x20   sys.exit(3)\n\
    print(json.dumps({'visibility': answers.get(owner, 'public')}))\n";

const PASSING: &str =
    "import json, sys\nsys.stdin.read()\nprint(json.dumps({'verdict': 'pass'}))\n";

/// A sanitisation passing every write and rewriting nothing.
const UNCHANGED: &str = r#"
import json, sys
sent = json.loads(sys.stdin.read())
answer = {surface: list(sent.get(surface, [])) for surface in ("text", "paths", "metadata")}
answer.update(verdict="pass", replaced=0, unfixed=[],
              locators=[locator["value"] for locator in sent.get("locators", [])])
print(json.dumps(answer))
"#;

const SAYS_PRIVATE: &str = "is private, and source site is not declared private";
const PREDATES: &str = "already named a private repository before this write";
const UNCONFIRMED: &str = "could not be confirmed public";

/// The policy: the visibility double and a passing check, and — `sanitizing` — a sanitisation
/// that rewrites nothing, which makes a narrow write to a task screen the task as stored first.
fn policy(sanitizing: bool) -> Value {
    let python = crate::document_store::interpreter();
    let python = python.to_string_lossy();
    let mut policy = json!({
        "visibility_command": [python, "-c", VISIBILITY],
        "check_command": [python, "-c", PASSING],
    });
    if sanitizing {
        policy["sanitize_command"] = json!([python, "-c", UNCHANGED]);
    }
    policy
}

fn policed(sanitizing: bool) -> Store {
    let store = Store::with_policy(Some(policy(sanitizing)));
    store.public_project_p();
    store
}

fn naming(repositories: &[&str]) -> String {
    format!("repositories: [{}]", repositories.join(", "))
}

/// A refusal through the binary: exit 1, a failure document on standard output, and every
/// folder of the store byte for byte as it was.
struct Refusal {
    failure: Value,
    said: String,
}

impl Refusal {
    fn kind(&self) -> &str {
        self.failure["failure"]["kind"].as_str().expect("a kind")
    }

    fn predates(&self) -> Option<&Value> {
        self.failure.get("predates_write")
    }

    /// Refused as unconfirmed, naming `destination`, never saying anything is private.
    fn unconfirmed(&self, destination: &str, case: &str) {
        assert_eq!(
            self.kind(),
            "repository-visibility-unconfirmed",
            "{case}: {}",
            self.said
        );
        assert!(self.said.contains(UNCONFIRMED), "{case}: {}", self.said);
        assert!(
            self.said.contains(&format!("source {destination}")),
            "{case}: {}",
            self.said
        );
        assert!(!self.said.contains(PREDATES), "{case}: {}", self.said);
        assert!(
            !self.said.contains("is private, and source"),
            "{case}: {}",
            self.said
        );
    }

    /// Refused as `not-private-destination`, in the words that refusal always had.
    fn private(&self, case: &str) {
        assert_eq!(
            self.kind(),
            "not-private-destination",
            "{case}: {}",
            self.said
        );
        assert!(self.said.contains(SAYS_PRIVATE), "{case}: {}", self.said);
        assert!(!self.said.contains(UNCONFIRMED), "{case}: {}", self.said);
    }
}

/// Run `arguments` with `--json` and `environment`, which has to be refused writing nothing.
fn refused_with(store: &Store, arguments: &[&str], environment: &[(&str, &str)]) -> Refusal {
    let before = store.tree();
    let mut command = store.sandbox.command();
    command.args(arguments).arg("--json");
    for (key, value) in environment {
        command.env(key, value);
    }
    let output = command.assert().get_output().clone();
    assert_eq!(
        output.status.code(),
        Some(1),
        "`onetaskgraph {}` was to be refused\n{}{}",
        arguments.join(" "),
        stdout(&output),
        stderr(&output)
    );
    let failure: Value = serde_json::from_str(&stdout(&output))
        .unwrap_or_else(|problem| panic!("a failure document ({problem}): {}", stdout(&output)));
    assert_eq!(
        store.tree(),
        before,
        "`onetaskgraph {}` wrote nothing",
        arguments.join(" ")
    );
    Refusal {
        failure,
        said: stderr(&output),
    }
}

fn refused(store: &Store, arguments: &[&str]) -> Refusal {
    refused_with(store, arguments, &[])
}

#[test]
fn a_narrow_write_to_a_task_whose_repository_is_unconfirmed_is_refused_saying_so() {
    let store = policed(true);
    for (id, repositories) in [
        ("unknown", vec![UNKNOWN]),
        ("failing", vec![FAILING]),
        ("public-unknown", vec![PUBLIC, UNKNOWN]),
        ("unknown-public", vec![UNKNOWN, PUBLIC]),
        ("public-failing", vec![PUBLIC, FAILING]),
        ("failing-public", vec![FAILING, PUBLIC]),
    ] {
        store.record(
            "site",
            "tasks",
            id,
            &format!("title: T\nstatus: todo\n{}", naming(&repositories)),
            PLAIN,
        );
        let task = format!("site:{id}");
        for arguments in [
            vec!["task", "update", &task, "--metadata", "crew.owner=\"ops\""],
            vec!["task", "priority", "set", &task, "high"],
        ] {
            let refusal = refused(&store, &arguments);
            refusal.unconfirmed("site", id);
            assert_eq!(refusal.predates(), Some(&json!(true)), "{id}");
        }
    }
}

#[test]
fn a_narrow_write_to_a_task_with_a_private_answer_anywhere_keeps_the_private_refusal() {
    let store = policed(true);
    for (id, repositories) in [
        ("private", vec![PRIVATE]),
        ("unknown-private", vec![UNKNOWN, PRIVATE]),
        ("private-unknown", vec![PRIVATE, UNKNOWN]),
    ] {
        store.record(
            "site",
            "tasks",
            id,
            &format!("title: T\nstatus: todo\n{}", naming(&repositories)),
            PLAIN,
        );
        let refusal = refused(
            &store,
            &[
                "task",
                "update",
                &format!("site:{id}"),
                "--metadata",
                "crew.owner=\"ops\"",
            ],
        );
        refusal.private(id);
        assert!(refusal.said.contains(PREDATES), "{id}: {}", refusal.said);
        assert_eq!(refusal.predates(), Some(&json!(true)), "{id}");
    }

    // Its only repository answering `public`, the same write lands.
    store.record(
        "site",
        "tasks",
        "public",
        &format!("title: T\nstatus: todo\n{}", naming(&[PUBLIC])),
        PLAIN,
    );
    store.ok(&[
        "task",
        "update",
        "site:public",
        "--metadata",
        "crew.owner=\"ops\"",
    ]);
    let stored =
        std::fs::read_to_string(store.folder("site").join("tasks/public.md")).expect("the task");
    assert!(stored.contains("crew.owner"), "{stored}");
}

#[test]
fn an_item_private_by_its_own_record_or_what_it_inherits_keeps_the_private_refusal() {
    let store = policed(true);
    // Explicitly private, its only repository unknown: the narrow write's refusal as before.
    store.record(
        "site",
        "tasks",
        "declared",
        &format!(
            "title: T\nstatus: todo\nclassification: private\n{}",
            naming(&[UNKNOWN])
        ),
        PLAIN,
    );
    let refusal = refused(
        &store,
        &["task", "priority", "set", "site:declared", "high"],
    );
    refusal.private("declared");
    assert!(refusal.said.contains(PREDATES), "{}", refusal.said);
    assert_eq!(refusal.predates(), Some(&json!(true)));

    store.record(
        "site",
        "projects",
        "secret",
        "title: Secret\nstatus: todo\nclassification: private",
        PLAIN,
    );
    store.record(
        "site",
        "documents",
        "filed",
        &format!("title: Filed\nproject: secret\n{}", naming(&[UNKNOWN])),
        PLAIN,
    );
    let refusal = refused(
        &store,
        &[
            "document",
            "metadata",
            "set",
            "site:filed",
            "crew.owner",
            "\"ops\"",
        ],
    );
    refusal.private("a document under a private project");

    // A project whose own repository is unknown, holding a member task declared private, and
    // then one holding a member document whose repository answers private; and a project whose
    // own repository is public, holding a member task whose repository is unknown — privacy a
    // project inherits from what it holds is never its own repositories'.
    for (id, own, member) in [
        (
            "declared-member",
            UNKNOWN,
            (
                "tasks",
                "title: M\nstatus: todo\nclassification: private".to_owned(),
            ),
        ),
        (
            "private-document",
            UNKNOWN,
            ("documents", format!("title: M\n{}", naming(&[PRIVATE]))),
        ),
        (
            "unknown-member",
            PUBLIC,
            (
                "tasks",
                format!("title: M\nstatus: todo\n{}", naming(&[UNKNOWN])),
            ),
        ),
    ] {
        store.record(
            "site",
            "projects",
            id,
            &format!("title: P\nstatus: todo\n{}", naming(&[own])),
            PLAIN,
        );
        let (kind, front) = member;
        store.record(
            "site",
            kind,
            &format!("{id}-member"),
            &format!("{front}\nproject: {id}"),
            PLAIN,
        );
        let refusal = refused(
            &store,
            &[
                "project",
                "metadata",
                "set",
                &format!("site:{id}"),
                "crew.owner",
                "\"ops\"",
            ],
        );
        refusal.private(id);
        assert!(refusal.predates().is_none(), "{id}");
    }
}

/// One row of the table: what a journey stages for a repository, and the command it runs.
struct Row {
    name: &'static str,
    /// Stage the item naming `repository`, and answer the arguments that write it.
    stage: fn(&Store, &str) -> Vec<String>,
    /// The kind the row is refused with when the repository answers `private`, as it always was.
    private_kind: &'static str,
    environment: &'static [(&'static str, &'static str)],
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|&argument| argument.to_owned()).collect()
}

fn task_naming(store: &Store, repository: &str) {
    store.record(
        "site",
        "tasks",
        "held",
        &format!("title: Held\nstatus: todo\n{}", naming(&[repository])),
        PLAIN,
    );
}

fn project_naming(store: &Store, repository: &str) {
    store.record(
        "site",
        "projects",
        "held",
        &format!("title: Held\nstatus: todo\n{}", naming(&[repository])),
        PLAIN,
    );
}

/// The explicitly private project `secret` on `site`.
fn private_project(store: &Store) {
    store.record(
        "site",
        "projects",
        "secret",
        "title: Secret\nstatus: todo\nclassification: private",
        PLAIN,
    );
}

fn template(store: &Store) -> String {
    let path = store.sandbox.config_home().join("plain-template.md");
    std::fs::write(
        &path,
        "---\nonetaskgraph_template: 1\nvariables: {}\n---\nRendered afresh.\n",
    )
    .expect("a template");
    path.display().to_string()
}

const ROWS: &[Row] = &[
    Row {
        name: "a narrow write to a task under a check-only policy",
        stage: |store, repository| {
            task_naming(store, repository);
            args(&[
                "task",
                "update",
                "site:held",
                "--metadata",
                "crew.owner=\"ops\"",
            ])
        },
        private_kind: "not-private-destination",
        environment: &[],
    },
    Row {
        name: "project metadata set",
        stage: |store, repository| {
            project_naming(store, repository);
            args(&[
                "project",
                "metadata",
                "set",
                "site:held",
                "crew.owner",
                "\"ops\"",
            ])
        },
        private_kind: "not-private-destination",
        environment: &[],
    },
    Row {
        name: "document metadata set",
        stage: |store, repository| {
            store.record(
                "site",
                "documents",
                "held",
                &format!("title: Held\n{}", naming(&[repository])),
                PLAIN,
            );
            args(&[
                "document",
                "metadata",
                "set",
                "site:held",
                "crew.owner",
                "\"ops\"",
            ])
        },
        private_kind: "not-private-destination",
        environment: &[],
    },
    Row {
        name: "task status set",
        stage: |store, repository| {
            task_naming(store, repository);
            args(&["task", "status", "set", "site:held", "done"])
        },
        private_kind: "not-private-destination",
        environment: &[],
    },
    Row {
        name: "project status set",
        stage: |store, repository| {
            project_naming(store, repository);
            args(&["project", "status", "set", "site:held", "done"])
        },
        private_kind: "not-private-destination",
        environment: &[],
    },
    Row {
        name: "task update --repository",
        stage: |store, repository| {
            store.record("site", "tasks", "bare", "title: Bare\nstatus: todo", PLAIN);
            args(&["task", "update", "site:bare", "--repository", repository])
        },
        private_kind: "not-private-destination",
        environment: &[],
    },
    Row {
        name: "task create --repository",
        // Under an explicitly private project, so the task reaches the landing refusal: under a
        // public one it is the relation refusal `private-member`, which
        // `an_unconfirmed_item_under_a_public_project_is_still_a_private_member` holds.
        stage: |store, repository| {
            private_project(store);
            let body = store.body(PLAIN);
            args(&[
                "task",
                "create",
                "site",
                "--project",
                "secret",
                "--title",
                "T",
                "--body-file",
                &body,
                "--repository",
                repository,
            ])
        },
        private_kind: "not-private-destination",
        environment: &[],
    },
    Row {
        name: "project create",
        stage: |_, repository| {
            args(&[
                "project",
                "create",
                "site",
                "--id",
                "fresh",
                "--title",
                "Fresh",
                "--repository",
                repository,
            ])
        },
        private_kind: "not-private-destination",
        environment: &[],
    },
    Row {
        name: "task render",
        stage: |store, repository| {
            task_naming(store, repository);
            let template = template(store);
            args(&["task", "render", "site:held", "--template", &template])
        },
        private_kind: "not-private-destination",
        environment: &[],
    },
    Row {
        name: "task locate",
        stage: |store, repository| {
            store.record(
                "plan",
                "tasks",
                "held",
                &format!("title: Held\nstatus: todo\n{}", naming(&[repository])),
                PLAIN,
            );
            args(&["task", "locate", "plan:held", "--to", "site"])
        },
        private_kind: "not-private-destination",
        environment: &[],
    },
    Row {
        name: "task project-human",
        stage: |store, repository| {
            let request = json!({"schema_version": 1, "item_id": "review",
                "owner": {"session": "session-1", "run": null, "plan": "plan-1"},
                "title": "Approve the release", "body": "Sign off on the release.",
                "priority": "high", "repositories": [repository],
                "project": null, "source": "site", "state": "open", "reason": null});
            let mut document: Value = serde_json::from_str(
                &std::fs::read_to_string(store.sandbox.project().join("onetaskgraph.yaml"))
                    .expect("the project document"),
            )
            .expect("JSON");
            document["sources"]["site"]["task_projection"] = json!({
                "host": "routing-host",
                "directory": store.sandbox.subdirectory("intents"),
                "project": "p",
            });
            store.sandbox.project_document(&document.to_string());
            let path = store.sandbox.config_home().join("human-request.json");
            std::fs::write(&path, request.to_string()).expect("a request");
            args(&[
                "task",
                "project-human",
                "--input",
                &path.display().to_string(),
            ])
        },
        private_kind: "not-private-destination",
        environment: &[("ONETASKGRAPH_HOST", "routing-host")],
    },
];

#[test]
fn every_path_refuses_an_unconfirmed_repository_as_unconfirmed_and_a_private_one_as_before() {
    for row in ROWS {
        let run = |repository: &str| {
            let store = policed(false);
            let arguments = (row.stage)(&store, repository);
            let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
            refused_with(&store, &arguments, row.environment)
        };
        let private = run(PRIVATE);
        assert_eq!(
            private.kind(),
            row.private_kind,
            "{}: {}",
            row.name,
            private.said
        );
        assert!(
            !private.said.contains(UNCONFIRMED),
            "{}: {}",
            row.name,
            private.said
        );
        if row.private_kind == "not-private-destination" {
            assert!(
                private.said.contains("is private, and source"),
                "{}: {}",
                row.name,
                private.said
            );
        }
        let unknown = run(UNKNOWN);
        unknown.unconfirmed("site", row.name);
        assert_eq!(unknown.predates(), private.predates(), "{}", row.name);
    }
}

#[test]
fn task_status_complete_refuses_an_issue_whose_repository_is_unconfirmed() {
    for (owner, kind) in [
        ("unkco", "repository-visibility-unconfirmed"),
        ("privco", "not-private-destination"),
    ] {
        let sandbox = Sandbox::new();
        let repo = format!("{owner}/service");
        let (mut board_config, board) = github_projects_with_items(
            &sandbox,
            vec![
                json!({"item":"ITEM-U-1","id":"U-1","type":"Issue","title":"Landed work",
                "body":"Closed by a landing.","state":"OPEN","reason":null,"parent":null,
                "repo":repo,"status":"Todo","origin":"","labels":[]}),
            ],
        );
        board_config["priority_mapping"] = json!({});
        let mut sources = json!({
            "board": {"plugin": "github-projects", "config": board_config,
                      "visibility": "public"},
            "vault": folder(&sandbox, "vault", "private"),
        });
        sources["board"]["cache"] = json!({"dir": sandbox.subdirectory("cache")});
        sandbox.project_document(
            &json!({"sources": sources, "write_policy": policy(false)}).to_string(),
        );
        let mutations = || {
            board
                .served()
                .iter()
                .filter(|(query, _)| query.trim_start().starts_with("mutation"))
                .count()
        };
        let before = mutations();
        let reference = format!("{repo}#{}", github_number("U-1"));
        let output = sandbox
            .command()
            .args([
                "--json", "task", "status", "complete", "--issue", &reference,
            ])
            .env("GITHUB_PROJECTS_FIXTURE_TOKEN", "test-token")
            .output()
            .expect("the binary runs");
        let answer: Value = serde_json::from_str(&stdout(&output)).unwrap_or_else(|problem| {
            panic!(
                "an answer ({problem}): {}{}",
                stdout(&output),
                stderr(&output)
            )
        });
        // `task status complete` is a batch verb: a refused item is answered in its completion
        // report and the command exits 4, exactly as the private refusal already does on this
        // path; exit 1 is kept for a command refused whole.
        assert_eq!(
            output.status.code(),
            Some(4),
            "{owner}: {}{}",
            stdout(&output),
            stderr(&output)
        );
        assert_eq!(mutations(), before, "{owner}: the board was sent no write");
        let text = answer.to_string();
        assert!(text.contains(kind), "{owner}: {answer:#}");
        if owner == "unkco" {
            assert!(text.contains(UNCONFIRMED), "{answer:#}");
            assert!(!text.contains("is private, and source"), "{answer:#}");
        } else {
            assert!(!text.contains(UNCONFIRMED), "{answer:#}");
        }
    }
}

#[test]
fn a_copy_refuses_an_unconfirmed_repository_as_unconfirmed_and_a_private_answer_as_before() {
    let store = policed(true);
    for (id, repositories) in [
        ("unknown", vec![UNKNOWN]),
        ("unknown-private", vec![UNKNOWN, PRIVATE]),
        ("private-unknown", vec![PRIVATE, UNKNOWN]),
    ] {
        store.record(
            "plan",
            "tasks",
            id,
            &format!("title: T\nstatus: todo\n{}", naming(&repositories)),
            PLAIN,
        );
        let refusal = refused(
            &store,
            &["task", "copy", &format!("plan:{id}"), "--to", "site"],
        );
        if id == "unknown" {
            refusal.unconfirmed("site", id);
        } else {
            refusal.private(id);
        }
        assert!(refusal.predates().is_none(), "{id}");
    }
    for (repository, unconfirmed) in [(UNKNOWN, true), (PRIVATE, false)] {
        let store = policed(true);
        store.record(
            "plan",
            "documents",
            "held",
            &format!("title: Held\n{}", naming(&[repository])),
            PLAIN,
        );
        store.record(
            "plan",
            "projects",
            "held",
            &format!("title: Held\nstatus: todo\n{}", naming(&[repository])),
            PLAIN,
        );
        for arguments in [
            ["document", "copy", "plan:held", "--to", "site"],
            ["project", "copy", "plan:held", "--to", "site"],
        ] {
            let refusal = refused(&store, &arguments);
            if unconfirmed {
                refusal.unconfirmed("site", arguments[0]);
            } else {
                refusal.private(arguments[0]);
            }
        }
    }
}

#[test]
fn a_screen_reports_a_task_whose_repository_is_unconfirmed_unplaceable_saying_so() {
    use onetaskgraph_core::{PlannedWrite, ScreenRequest, ScreenVerdict};
    let store = policed(false);
    store.record(
        "plan",
        "tasks",
        "unknown",
        &format!("title: T\nstatus: todo\n{}", naming(&[UNKNOWN])),
        PLAIN,
    );
    let document: Value = serde_json::from_str(
        &std::fs::read_to_string(store.sandbox.project().join("onetaskgraph.yaml"))
            .expect("the project document"),
    )
    .expect("JSON");
    let config = onetaskgraph_core::Config::from_document(document).expect("a configuration");
    let secrets = onetaskgraph_core::Secrets::load(onetaskgraph_core::Environment::from_pairs(
        Vec::<(String, String)>::new(),
    ))
    .expect("no credentials");
    let engine = onetaskgraph_core::Engine::build(&config, &secrets);
    let before = store.tree();
    let report = tokio::runtime::Runtime::new()
        .expect("a runtime")
        .block_on(engine.screen(&ScreenRequest {
            destination: onetaskgraph_plugin_api::SourceName::new("site").expect("a name"),
            writes: vec![PlannedWrite::Task {
                item: "plan:unknown".parse().expect("an id"),
            }],
        }))
        .expect("the screen answers");
    assert_eq!(store.tree(), before, "a screen writes nothing");
    let ScreenVerdict::Unplaceable { reason } = &report.writes[0].verdict else {
        panic!("unplaceable: {:#?}", report.writes[0]);
    };
    assert!(reason.contains(UNCONFIRMED), "{reason}");
    assert!(!reason.contains("is private, and source"), "{reason}");
}

/// `document create` has no row in the landing table, because it cannot reach the landing
/// refusal: a document is always filed under a project, and that filing is held first. Under a
/// public project an item private by anything — an unconfirmed repository included — is refused
/// as a private member, which is a refusal of the relation and keeps its kind; under a private
/// project a document inherits that privacy and keeps `not-private-destination`. This holds the
/// first: an unconfirmed task or document under the public project `p` is still `private-member`.
#[test]
fn an_unconfirmed_item_under_a_public_project_is_still_a_private_member() {
    for (noun, repository) in [
        ("task", UNKNOWN),
        ("task", FAILING),
        ("document", UNKNOWN),
        ("document", FAILING),
    ] {
        let store = policed(false);
        let body = store.body(PLAIN);
        let refusal = refused(
            &store,
            &[
                noun,
                "create",
                "site",
                "--project",
                "p",
                "--title",
                "T",
                "--body-file",
                &body,
                "--repository",
                repository,
            ],
        );
        assert_eq!(
            refusal.kind(),
            "private-member",
            "{noun} {repository}: {}",
            refusal.said
        );
    }
}
