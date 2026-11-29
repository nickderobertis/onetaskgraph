//! A routed task copy files each task under its project's counterpart on the board it lands on,
//! making that counterpart once where none exists — and still refuses a copy holding one refused
//! or unplaceable task whole, before any counterpart is made.
//!
//! The store copies a plan's tasks out of a folder of Markdown to a public loopback board whose
//! route sends an invented private owner's work (`widgetco`) to a second loopback board declared
//! private. Neither board holds a counterpart of the plan's project at the start. Every journey
//! spawns the binary and asserts on what it said, on what it reads back, and on every request
//! each board was sent; the screen beside the refusals is the engine a Rust caller links.

use std::path::PathBuf;
use std::process::Output;

use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{GitHubBoardFields, RepositoryAnswer, document, github_projects_with_board};

/// The repository the public board files in, which the policy answers public.
const OPEN: &str = "nickderobertis/openwidget";
/// An invented private repository the public board's route sends to the private board.
const ROUTED: &str = "widgetco/ledger";
/// An invented private repository no route names, so a task naming it has nowhere to go.
const STRANDED: &str = "hiddenco/vaultkeeper";
/// The source project's id: distinctive, so no request naming it can pass unnoticed.
const PLAN: &str = "launch-plan-7q";
/// The invented private term the caller's check refuses wherever it finds it.
const TERM: &str = "Quietharbor";

/// Answer a repository public exactly when it is [`OPEN`].
const VISIBILITY: &str = "import json,sys; r=json.load(sys.stdin)['repository']; \
     print(json.dumps({'visibility': 'public' if r == 'github.com/nickderobertis/openwidget' \
     else 'private'}))";
/// Refuse any write naming [`TERM`], as onevcs refuses — exit 1, naming where — and pass every
/// other.
const CHECK: &str = "import json,sys; t=sys.stdin.read(); r='Quietharbor' in t; \
     print(json.dumps({'verdict': 'refuse', 'surface': 'text'} if r else {'verdict': 'pass'})); \
     sys.exit(1 if r else 0)";

/// One sandbox: the folder `drafts` holding the plan, the public board `site` routing
/// [`ROUTED`]'s owner to the private board `vault`.
struct Setup {
    sandbox: Sandbox,
    site: GitHubBoardFields,
    vault: GitHubBoardFields,
    root: PathBuf,
}

/// What one run sent each board.
struct Sent {
    site: Vec<(String, Value)>,
    vault: Vec<(String, Value)>,
}

impl Sent {
    fn all(&self) -> impl Iterator<Item = &(String, Value)> {
        self.site.iter().chain(&self.vault)
    }
}

impl Setup {
    fn new() -> Self {
        let sandbox = Sandbox::new();
        let root = sandbox.subdirectory("drafts");
        let (mut public, site) = github_projects_with_board(&sandbox);
        public["repository"] = json!(OPEN);
        site.use_repository(OPEN);
        site.set_repository_visibility(OPEN, RepositoryAnswer::Public);
        let (mut private, vault) = github_projects_with_board(&sandbox);
        private["repository"] = json!(ROUTED);
        vault.use_repository(ROUTED);
        let sources = json!({
            "drafts": {"plugin": "local-md", "config": {"root": root}},
            "site": {
                "plugin": "github-projects", "config": public, "visibility": "public",
                "routes": [{"repositories": ["github.com/widgetco/*"], "to": "vault"}],
            },
            "vault": {"plugin": "github-projects", "config": private, "visibility": "private"},
        });
        let mut configured: Value =
            serde_json::from_str(&document(&sources)).expect("a configuration document");
        configured["write_policy"] = json!({
            "visibility_command": ["python3", "-c", VISIBILITY],
            "check_command": ["python3", "-c", CHECK],
        });
        sandbox.project_document(&configured.to_string());
        let setup = Self {
            sandbox,
            site,
            vault,
            root,
        };
        setup.record(
            "projects",
            PLAN,
            "title: Launch plan\nstatus: todo",
            "The plan.",
        );
        setup
    }

    fn record(&self, kind: &str, id: &str, front: &str, body: &str) {
        let path = self.root.join(kind).join(format!("{id}.md"));
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("the folder");
        std::fs::write(&path, format!("---\n{front}\n---\n{body}\n")).expect("a record");
    }

    /// The task `id` of the plan, naming `repository`, with `body` as its content.
    fn task(&self, id: &str, repository: &str, body: &str) {
        self.record(
            "tasks",
            id,
            &format!(
                "title: Step {id}\nstatus: todo\nproject: {PLAN}\n\
                 repositories: [github.com/{repository}]"
            ),
            body,
        );
    }

    /// The source project's file, byte for byte.
    fn plan_file(&self) -> Vec<u8> {
        std::fs::read(self.root.join("projects").join(format!("{PLAN}.md"))).expect("the plan")
    }

    fn run(&self, arguments: &[&str]) -> (Output, Sent) {
        let (site, vault) = (self.site.served_count(), self.vault.served_count());
        let output = self
            .sandbox
            .command()
            .args(arguments)
            .assert()
            .get_output()
            .clone();
        let sent = Sent {
            site: self.site.served_since(site),
            vault: self.vault.served_since(vault),
        };
        (output, sent)
    }

    fn ok(&self, arguments: &[&str]) -> (Value, Sent) {
        let mut with_json = arguments.to_vec();
        with_json.push("--json");
        let (output, sent) = self.run(&with_json);
        assert_eq!(
            output.status.code(),
            Some(0),
            "`onetaskgraph {}` failed\n{}{}",
            arguments.join(" "),
            stdout(&output),
            stderr(&output)
        );
        (
            serde_json::from_str(&stdout(&output)).expect("a JSON answer"),
            sent,
        )
    }

    /// The failure kind of a run that had to be refused, having sent no mutation to either
    /// board and written nothing to the source project.
    fn refused(&self, arguments: &[&str]) -> (String, String, Sent) {
        let plan = self.plan_file();
        let (site, vault) = (self.site.issues(), self.vault.issues());
        let mut with_json = arguments.to_vec();
        with_json.push("--json");
        let (output, sent) = self.run(&with_json);
        assert_ne!(
            output.status.code(),
            Some(0),
            "`onetaskgraph {}` was expected to be refused\n{}",
            arguments.join(" "),
            stdout(&output)
        );
        assert!(
            !sent.all().any(|(document, _)| is_mutation(document)),
            "a refused copy sent a mutation: {:#?}",
            sent.all().collect::<Vec<_>>()
        );
        assert_eq!(
            self.site.issues(),
            site,
            "the public board holds what it held"
        );
        assert_eq!(
            self.vault.issues(),
            vault,
            "the private board holds what it held"
        );
        assert_eq!(
            self.plan_file(),
            plan,
            "the source project's links are unchanged"
        );
        let failure: Value = serde_json::from_str(&stdout(&output))
            .unwrap_or_else(|_| panic!("a failure document: {}", stderr(&output)));
        (
            failure["failure"]["kind"]
                .as_str()
                .expect("a kind")
                .to_owned(),
            failure["failure"]["message"]
                .as_str()
                .expect("a message")
                .to_owned(),
            sent,
        )
    }

    /// One item read back through the binary.
    fn shown(&self, kind: &str, id: &str) -> Value {
        let (shown, _) = self.ok(&[kind, "show", id]);
        shown["items"][0]["item"].clone()
    }

    /// Where the source project's link says its counterpart on `to` is, if anywhere.
    fn counterpart_on(&self, to: &str) -> Option<String> {
        self.shown("project", &format!("drafts:{PLAN}"))["metadata"]["onetaskgraph.copies"][to]
            .as_str()
            .map(str::to_owned)
    }

    /// The landed id of each item of a copy's report, by its source id.
    fn landed(report: &Value, id: &str) -> String {
        report["items"]
            .as_array()
            .expect("the copy's items")
            .iter()
            .find(|outcome| outcome["source"] == json!(format!("drafts:{id}")))
            .and_then(|outcome| outcome["destination"].as_str())
            .unwrap_or_else(|| panic!("drafts:{id} landed: {report:#}"))
            .to_owned()
    }

    /// The engine a Rust caller links, over this sandbox's configuration.
    fn engine(&self) -> onetaskgraph_core::Engine {
        let environment = onetaskgraph_core::Environment::from_pairs([(
            "XDG_CONFIG_HOME",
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

    /// What the engine's screen answers for these tasks copied to `site`, sending neither board
    /// anything.
    fn screened(&self, tasks: &[&str]) -> Vec<onetaskgraph_core::ScreenedWrite> {
        let (site, vault) = (self.site.served_count(), self.vault.served_count());
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let report = runtime
            .block_on(
                self.engine().screen(&onetaskgraph_core::ScreenRequest {
                    destination: onetaskgraph_plugin_api::SourceName::new("site")
                        .expect("a source name"),
                    writes: tasks
                        .iter()
                        .map(|task| onetaskgraph_core::PlannedWrite::Task {
                            item: format!("drafts:{task}").parse().expect("a qualified id"),
                        })
                        .collect(),
                }),
            )
            .expect("the screen answers");
        assert_eq!(
            self.site.served_count(),
            site,
            "the screen asked the public board"
        );
        assert_eq!(
            self.vault.served_count(),
            vault,
            "the screen asked the private board"
        );
        report.writes
    }
}

fn is_mutation(document: &str) -> bool {
    document.trim_start().starts_with("mutation")
}

/// Whether any request of `sent` names `value` as a whole JSON string — a variable, or a quoted
/// argument of the document itself.
fn names(sent: &[(String, Value)], value: &str) -> bool {
    let quoted = format!("\"{value}\"");
    sent.iter().any(|(document, variables)| {
        document.contains(&quoted) || variables.to_string().contains(&quoted)
    })
}

#[test]
fn a_routed_task_copy_files_each_task_under_a_counterpart_made_once_where_it_lands() {
    let setup = Setup::new();
    setup.task("open-a", OPEN, "Public work.");
    let qualified = |id: &str| id.split_once(':').expect("qualified").1.to_owned();

    // The plan's first public task makes the project's counterpart on the public board, which
    // holds none, and records it on the source project.
    let (report, mut vault_sent) = setup.ok(&["task", "copy", "drafts:open-a", "--to", "site"]);
    let open_a = Setup::landed(&report, "open-a");
    let on_site = setup
        .counterpart_on("site")
        .expect("a counterpart on the public board");
    assert_eq!(
        setup.shown("task", &open_a)["project"],
        json!(qualified(&on_site))
    );
    assert_eq!(setup.site.items_titled("Launch plan").len(), 1);

    // Then the plan grows private work. One copy of its public tasks and a private one lands
    // each on the board its repositories route it to, under its project's counterpart there:
    // the private board's, which it held none of, made once.
    setup.task("open-b", OPEN, "More public work.");
    setup.task("secret-a", ROUTED, "Private work.");
    setup.task("secret-b", ROUTED, "More private work.");
    let (report, sent) = setup.ok(&[
        "task",
        "copy",
        "drafts:open-a",
        "drafts:open-b",
        "drafts:secret-a",
        "--to",
        "site",
    ]);
    vault_sent.vault.extend(sent.vault);
    let open_b = Setup::landed(&report, "open-b");
    let secret_a = Setup::landed(&report, "secret-a");
    assert_eq!(Setup::landed(&report, "open-a"), open_a);
    assert!(open_b.starts_with("site:"), "{report:#}");
    assert!(secret_a.starts_with("vault:"), "{report:#}");
    for task in [&open_a, &open_b] {
        assert_eq!(
            setup.shown("task", task)["project"],
            json!(qualified(&on_site)),
            "{task} is filed under the public counterpart"
        );
    }
    let on_vault = setup
        .counterpart_on("vault")
        .expect("the private counterpart, recorded on the source project's links");
    assert_eq!(setup.counterpart_on("site"), Some(on_site.clone()));
    assert_eq!(
        setup.shown("task", &secret_a)["project"],
        json!(qualified(&on_vault)),
        "{secret_a} is filed under the private counterpart"
    );
    let counterpart = setup.shown("project", &on_vault);
    assert_eq!(
        counterpart["classification"],
        json!("private"),
        "{counterpart:#}"
    );
    assert_eq!(counterpart["title"], json!("Launch plan"));
    assert_eq!(setup.vault.items_titled("Launch plan").len(), 1);
    assert_eq!(setup.site.items_titled("Launch plan").len(), 1);

    // A later copy of another private task of the project files it under that counterpart,
    // making no second one.
    let (report, sent) = setup.ok(&["task", "copy", "drafts:secret-b", "--to", "site"]);
    vault_sent.vault.extend(sent.vault);
    let secret_b = Setup::landed(&report, "secret-b");
    assert!(secret_b.starts_with("vault:"), "{report:#}");
    assert_eq!(
        setup.shown("task", &secret_b)["project"],
        json!(qualified(&on_vault))
    );
    assert_eq!(
        setup.vault.items_titled("Launch plan").len(),
        1,
        "a second counterpart"
    );
    assert_eq!(setup.counterpart_on("vault"), Some(on_vault));

    // No copy asked the private board about the source project's own id.
    assert!(!vault_sent.vault.is_empty());
    assert!(
        !names(&vault_sent.vault, PLAN),
        "the private board was asked for {PLAN}"
    );
}

#[test]
fn a_routed_copy_holding_a_refused_or_unplaceable_task_is_refused_whole_making_no_counterpart() {
    let setup = Setup::new();
    setup.task("open-a", OPEN, "Public work.");
    setup.task("open-b", OPEN, "More public work.");
    setup.task("open-term", OPEN, &format!("Retry the way {TERM} does."));
    setup.task("secret-a", ROUTED, "Private work.");
    setup.task("stranded", STRANDED, "Work nothing routes.");

    // A public task carrying a private term refuses the whole copy, its routed private task
    // included, and nothing of the term reaches either board.
    let (kind, message, sent) = setup.refused(&[
        "task",
        "copy",
        "drafts:open-a",
        "drafts:open-term",
        "drafts:secret-a",
        "drafts:open-b",
        "--to",
        "site",
    ]);
    assert_eq!(kind, "boundary-refused", "{message}");
    assert!(
        !message.contains(TERM),
        "the refusal printed the term: {message}"
    );
    assert!(
        !sent.all().any(|(document, variables)| {
            document.contains(TERM) || variables.to_string().contains(TERM)
        }),
        "the term reached a board"
    );
    assert_eq!(setup.counterpart_on("vault"), None);
    assert!(setup.vault.items_titled("Launch plan").is_empty());

    // A task its routes leave nowhere to go refuses the whole copy the same way.
    let (kind, message, _) = setup.refused(&[
        "task",
        "copy",
        "drafts:secret-a",
        "drafts:open-a",
        "drafts:stranded",
        "drafts:open-b",
        "--to",
        "site",
    ]);
    assert_eq!(kind, "not-private-destination", "{message}");
    assert!(message.contains("drafts:stranded"), "{message}");
    assert_eq!(setup.counterpart_on("vault"), None);
    assert!(setup.vault.items_titled("Launch plan").is_empty());
    assert!(setup.site.items_titled("Launch plan").is_empty());

    // The screen over the same writes says so of exactly those tasks, asking neither board.
    let screened = setup.screened(&["open-a", "open-term", "secret-a", "open-b"]);
    let verdicts: Vec<_> = screened.iter().map(|write| &write.verdict).collect();
    assert_eq!(verdicts[0], &onetaskgraph_core::ScreenVerdict::Admitted);
    assert!(
        matches!(
            verdicts[1],
            onetaskgraph_core::ScreenVerdict::Refused(refusal)
                if refusal.surface == onetaskgraph_core::RefusedSurface::Text
        ),
        "{screened:#?}"
    );
    assert_eq!(verdicts[2], &onetaskgraph_core::ScreenVerdict::Admitted);
    assert_eq!(
        screened[2].lands_on,
        Some(onetaskgraph_plugin_api::SourceName::new("vault").expect("a name"))
    );
    assert_eq!(verdicts[3], &onetaskgraph_core::ScreenVerdict::Admitted);
    let screened = setup.screened(&["secret-a", "open-a", "stranded", "open-b"]);
    assert!(
        matches!(
            &screened[2].verdict,
            onetaskgraph_core::ScreenVerdict::Unplaceable { reason } if reason.contains("drafts:stranded")
        ),
        "{screened:#?}"
    );
    assert_eq!(screened[2].lands_on, None);
    assert!(
        [0, 1, 3]
            .iter()
            .all(|index| screened[*index].verdict == onetaskgraph_core::ScreenVerdict::Admitted),
        "{screened:#?}"
    );
}

#[test]
fn without_a_link_a_routed_counterpart_is_found_again_by_its_origin() {
    let setup = Setup::new();
    setup.task("open-a", OPEN, "Public work.");
    setup.task("open-b", OPEN, "More public work.");
    let plan = setup.plan_file();

    // `--no-link` writes nothing to the source, its project included: the counterpart it makes
    // names that project as its origin, and the next copy finds it by that rather than making a
    // second.
    let (first, _) = setup.ok(&["task", "copy", "drafts:open-a", "--to", "site", "--no-link"]);
    let (second, _) = setup.ok(&["task", "copy", "drafts:open-b", "--to", "site", "--no-link"]);
    assert_eq!(
        setup.plan_file(),
        plan,
        "a --no-link copy wrote to the source project"
    );
    assert_eq!(
        setup.site.items_titled("Launch plan").len(),
        1,
        "a second counterpart"
    );
    let filed = |report: &Value, id: &str| {
        setup.shown("task", &Setup::landed(report, id))["project"].clone()
    };
    assert!(filed(&first, "open-a").is_string(), "{first:#}");
    assert_eq!(filed(&first, "open-a"), filed(&second, "open-b"));
}
