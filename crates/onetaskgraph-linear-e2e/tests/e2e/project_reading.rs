//! A plan in Linear read whole — `Engine::read_project`, `held_project` and `check_reading` — is
//! what the separate reads and the single checks say of it, with its local cache off and on, and
//! so is an approval of its design: one comment on the design's project.

use onetaskgraph_core::attestation::{AttestationKind, AttestationLabel, AttestationRequirement};
use onetaskgraph_e2e_support::{entries_told, reading_told, readings};
use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{LinearWorkspace, document, linear_workspace};

const KINDS: [(&str, &str); 2] = [("plan-review", "bar-1"), ("design-approval", "bar-1")];

struct Host {
    sandbox: Sandbox,
    workspace: LinearWorkspace,
}

impl Host {
    /// A workspace holding one plan: a project, three tasks waiting one on another, and a design.
    fn new(cached: bool) -> Self {
        let sandbox = Sandbox::new();
        let task = |n: usize| {
            json!({"id": format!("T-{n}"), "title": format!("Step {n}"),
                   "content": format!("Do step {n}."), "project": "P-1",
                   "status": {"category": "todo", "name": "Todo"}, "labels": []})
        };
        let (config, workspace) = linear_workspace(
            &sandbox,
            json!({
                "tasks": [task(1), task(2), task(3)],
                "projects": [{"id": "P-1", "title": "A plan", "content": "What it is for.",
                              "status": {"category": "todo", "name": "Planned"}, "labels": []}],
                "documents": [{"id": "D-1", "title": "The design", "content": "How it is done.",
                               "project": "P-1", "labels": []}],
                "labels": [],
                "task_dependencies": [
                    {"from": {"id": "T-2", "kind": "task"}, "to": {"id": "T-1", "kind": "task"},
                     "kind": "blocks"},
                    {"from": {"id": "T-3", "kind": "task"}, "to": {"id": "T-2", "kind": "task"},
                     "kind": "blocks"},
                ],
                "project_dependencies": [],
            }),
        );
        let cache = sandbox.subdirectory("linear-cache");
        sandbox.project_document(&document(&json!({
            "linear": {"plugin": "linear", "config": config,
                       "cache": {"enabled": cached, "dir": cache}},
        })));
        sandbox.secrets_file("LINEAR_API_KEY=fixture-key\n");
        Self { sandbox, workspace }
    }

    fn engine(&self) -> onetaskgraph_core::Engine {
        let environment = onetaskgraph_core::Environment::from_pairs([(
            "XDG_CONFIG_HOME".to_owned(),
            self.sandbox.config_home().to_string_lossy().into_owned(),
        )]);
        let loaded = onetaskgraph_core::config::load(
            &self.sandbox.project(),
            &environment,
            &onetaskgraph_core::config::Layer::default(),
        )
        .expect("the configuration loads");
        onetaskgraph_core::Engine::build(&loaded.config, &loaded.secrets)
    }

    /// What the command `arguments` printed, `input` on its standard input.
    fn run(&self, arguments: &[&str], input: &str) -> Value {
        let output = self
            .sandbox
            .command()
            .args(arguments)
            .arg("--json")
            .write_stdin(input)
            .assert()
            .get_output()
            .clone();
        serde_json::from_str(&stdout(&output))
            .unwrap_or_else(|error| panic!("{arguments:?}: {error}: {}", stderr(&output)))
    }

    /// The design approved as it stands, or its approval undone.
    fn approve(&self, verb: &str, key: &Value) -> Value {
        let request = json!({"board_copy": key["board_copy"], "key": key["key"], "actor": "ada",
                             "on_behalf_of": null})
        .to_string();
        let mut arguments = vec!["document", "approval", verb, "--kind", "design-approval"];
        if verb == "record" {
            arguments.extend(["--bar", "bar-1"]);
        }
        self.run(&arguments, &request)
    }

    fn snapshot(&self, more: &[&str]) -> Value {
        let mut arguments = vec![
            "document",
            "approval",
            "snapshot",
            "linear:D-1",
            "--kind",
            "design-approval",
            "--bar",
            "bar-1",
        ];
        arguments.extend(more);
        self.run(&arguments, "")
    }

    /// One reading, and its checks, are what the separate reads and the single checks say.
    #[track_caller]
    fn agrees(&self, what: &str) {
        let run = |arguments: &[&str]| self.run(arguments, "");
        let separate = readings::separately(&run, "linear:P-1");
        let checks = readings::checked_separately(&run, "linear:P-1", &separate, &KINDS);
        let engine = self.engine();
        let reading = block_on(engine.read_project(&project())).expect("the plan reads");
        readings::assert_told_alike(what, &reading_told!(reading), &separate);
        let checked =
            block_on(engine.check_reading(&reading, &requirements(), &Default::default(), &[]))
                .expect("the reading checks");
        readings::assert_told_alike(
            what,
            &Value::from(entries_told!(checked)),
            &Value::from(checks),
        );
    }

    fn approval(&self) -> Value {
        self.run(
            &[
                "document",
                "attestation",
                "check",
                "linear:D-1",
                "--kind",
                "design-approval",
                "--bar",
                "bar-1",
            ],
            "",
        )["state"]
            .clone()
    }
}

fn project() -> onetaskgraph_core::GlobalId {
    "linear:P-1".parse().expect("a qualified id")
}

fn requirements() -> Vec<AttestationRequirement> {
    KINDS
        .iter()
        .map(|(kind, bar)| AttestationRequirement {
            kind: AttestationKind::new(*kind).unwrap(),
            bar: Some(AttestationLabel::new("bar", *bar).unwrap()),
        })
        .collect()
}

fn block_on<T>(work: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Runtime::new()
        .expect("a runtime")
        .block_on(work)
}

#[test]
fn a_plan_in_linear_is_read_checked_and_approved_as_its_separate_reads_say() {
    for cached in [false, true] {
        let host = Host::new(cached);
        host.agrees("before anything is reviewed");
        for (what, id) in [
            ("project", "linear:P-1"),
            ("task", "linear:T-1"),
            ("task", "linear:T-2"),
            ("document", "linear:D-1"),
        ] {
            host.run(
                &[
                    what,
                    "attest",
                    id,
                    "--kind",
                    "plan-review",
                    "--by",
                    "ada",
                    "--bar",
                    "bar-1",
                ],
                "",
            );
        }
        let key = host.snapshot(&[]);
        assert_eq!(host.approve("record", &key)["key"], key["key"]);
        assert_eq!(host.approval(), "valid", "cached: {cached}");
        host.agrees("reviewed and approved");

        // Approved again: another comment, and the newest counts.
        assert_eq!(host.approve("record", &key)["key"], key["key"]);
        assert_eq!(host.approval(), "valid");
        host.agrees("approved twice");

        // What this host holds is the last reading, and asks Linear nothing.
        let engine = host.engine();
        let read = block_on(engine.read_project(&project())).expect("the plan reads");
        let before = host.workspace.served().len();
        let held = block_on(engine.held_project(&project())).expect("nothing is asked");
        assert_eq!(host.workspace.served().len(), before, "nothing was asked");
        assert_eq!(held.is_some(), cached, "held only where the cache is on");
        if let Some(held) = held {
            assert_eq!(reading_told!(held), reading_told!(read));
            let digest = held
                .document_digest(&"linear:D-1".parse().unwrap())
                .expect("the design is held")
                .to_string();
            let before = host.workspace.served().len();
            assert_eq!(host.snapshot(&["--content-digest", &digest]), key);
            assert_eq!(host.workspace.served().len(), before, "nothing was asked");
        }

        // An undo takes back every one.
        host.approve("undo", &key);
        assert_eq!(host.approval(), "absent");
        host.agrees("undone");

        // The design moved on since it was read: its old key approves nothing.
        host.run(
            &[
                "document",
                "metadata",
                "set",
                "linear:D-1",
                "plan.area",
                "\"reads\"",
            ],
            "",
        );
        let now = host.approve("record", &key);
        assert_ne!(now["key"], key["key"], "answered its current key");
        assert_eq!(host.approval(), "absent");
        host.agrees("changed since");
    }
}
