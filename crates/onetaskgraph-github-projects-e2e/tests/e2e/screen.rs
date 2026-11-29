//! `Engine::screen`, driven as a Rust caller links it: where each planned task and comment
//! lands and whether the public boundary refuses it, naming the surface and the terms — sending
//! neither board a request — and verdicts the store's real writes then agree with.
//!
//! The policy is the released onevcs, against a home this run owns holding the invented private
//! identity `widgetco/quietharbor`, whose name is the term it derives. The public board routes
//! that owner's work to a second board declared private, and keeps a local cache, so a comment on
//! one of its items is screened on a source whose requests count.

use std::path::PathBuf;

use onetaskgraph_core::{
    CopyItems, CopyRequest, CopyScope, Engine, EngineError, PlannedWrite, RefusedSurface,
    ScreenRequest, ScreenVerdict, ScreenedWrite, StatusPolicy, config::SourceVisibility,
};
use onetaskgraph_plugin_api::{NewComment, SourceName};
use serde_json::{Value, json};

use crate::common::Sandbox;
use crate::fixtures::{GitHubBoardFields, RepositoryAnswer, document, github_projects_with_items};
use onetaskgraph_e2e_support::onevcs::OnevcsHome;

/// The invented private term: the name of the private identity the policy derives it from.
const TERM: &str = "quietharbor";
/// The public repository the public board files in.
const OPEN: &str = "nickderobertis/openwidget";
/// The invented private repository the public board routes to the private board.
const ROUTED: &str = "widgetco/quietharbor";
/// An invented private repository no route names.
const STRANDED: &str = "hiddenco/vaultkeeper";
/// An issue of the public board whose id carries the term.
const MARKED: &str = "QUIETHARBOR-7";

struct Stores {
    /// Held so the sandbox outlives every board and file the stores use.
    _sandbox: Sandbox,
    site: GitHubBoardFields,
    vault: GitHubBoardFields,
    root: PathBuf,
    engine: Engine,
    runtime: tokio::runtime::Runtime,
}

fn issue(id: &str, repo: &str) -> Value {
    json!({
        "item": format!("ITEM-{id}"), "id": id, "type": "Issue", "title": "Plain",
        "body": "Nothing private here.", "state": "OPEN", "reason": null, "parent": null,
        "repo": repo, "status": "Todo", "origin": "", "labels": [],
    })
}

impl Stores {
    fn new() -> Self {
        let sandbox = Sandbox::new();
        let root = sandbox.subdirectory("drafts");
        let (mut public, site) =
            github_projects_with_items(&sandbox, vec![issue("X-1", OPEN), issue(MARKED, OPEN)]);
        public["repository"] = json!(OPEN);
        site.use_repository(OPEN);
        site.set_repository_visibility(OPEN, RepositoryAnswer::Public);
        let (mut private, vault) = github_projects_with_items(&sandbox, vec![issue("V-1", ROUTED)]);
        private["repository"] = json!(ROUTED);
        vault.use_repository(ROUTED);
        let mut home = OnevcsHome::new(&sandbox);
        home.private("widgetco", TERM)
            .private("hiddenco", "vaultkeeper")
            .public("nickderobertis", "openwidget");
        let cache = sandbox.subdirectory("cache");
        let mut configured: Value = serde_json::from_str(&document(&json!({
            "drafts": {"plugin": "local-md", "config": {"root": root}},
            "site": {
                "plugin": "github-projects", "config": public, "visibility": "public",
                "cache": {"enabled": true, "dir": cache},
                "routes": [{"repositories": ["github.com/widgetco/*"], "to": "vault"}],
            },
            "vault": {"plugin": "github-projects", "config": private, "visibility": "private"},
        })))
        .expect("a configuration document");
        configured["write_policy"] = home.sanitizing_write_policy_naming_home(&sandbox);
        sandbox.project_document(&configured.to_string());
        let environment = onetaskgraph_core::Environment::from_pairs([(
            "XDG_CONFIG_HOME",
            sandbox.config_home().to_string_lossy().into_owned(),
        )]);
        let loaded = onetaskgraph_core::config::load(
            &sandbox.project(),
            &environment,
            &onetaskgraph_core::config::Layer::default(),
        )
        .expect("the configuration loads");
        let engine = Engine::build(&loaded.config, &loaded.secrets);
        Self {
            _sandbox: sandbox,
            site,
            vault,
            root,
            engine,
            runtime: tokio::runtime::Runtime::new().expect("a runtime"),
        }
    }

    /// The task `id` of the folder, naming `repository`, with `front` added to its front matter.
    fn task(&self, id: &str, title: &str, repository: &str, front: &str, body: &str) {
        let path = self.root.join("tasks").join(format!("{id}.md"));
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("the folder");
        std::fs::write(
            &path,
            format!(
                "---\ntitle: {title}\nstatus: todo\nrepositories: [github.com/{repository}]\n\
                 {front}---\n{body}\n"
            ),
        )
        .expect("a task");
    }

    fn served(&self) -> (usize, usize) {
        (self.site.served_count(), self.vault.served_count())
    }

    /// Every request both boards were sent since `mark`.
    fn sent_since(&self, mark: (usize, usize)) -> Vec<(String, Value)> {
        let mut sent = self.site.served_since(mark.0);
        sent.extend(self.vault.served_since(mark.1));
        sent
    }

    fn copy(&self, tasks: &[&str]) -> Result<onetaskgraph_core::CopyReport, EngineError> {
        let request = CopyRequest {
            items: CopyItems::new(tasks.iter().map(|task| qualified(task)).collect())
                .expect("at least one task"),
            scope: CopyScope::Tasks,
            status_policy: StatusPolicy::Source,
            destination: name("site"),
            match_by: None,
            target_task: None,
            recreate: false,
            create: false,
            dry_run: false,
            comments: false,
            no_link: false,
            expect: None,
            statuses: Vec::new(),
            conditions: Default::default(),
        };
        self.runtime.block_on(self.engine.copy(&request))
    }

    fn comment(&self, on: &str, body: &str, author: Option<&str>) -> Result<(), EngineError> {
        let comment = NewComment {
            body: onetaskgraph_plugin_api::CommentBody::new(body.to_owned()).expect("a body"),
            author: author.map(str::to_owned),
        };
        self.runtime
            .block_on(
                self.engine
                    .add_comment(&on.parse().expect("an id"), &comment),
            )
            .map(|_| ())
    }
}

fn name(source: &str) -> SourceName {
    SourceName::new(source).expect("a source name")
}

fn qualified(task: &str) -> onetaskgraph_core::GlobalId {
    format!("drafts:{task}").parse().expect("a qualified id")
}

fn is_mutation(document: &str) -> bool {
    document.trim_start().starts_with("mutation")
}

fn refused(write: &ScreenedWrite) -> (RefusedSurface, Vec<String>) {
    match &write.verdict {
        ScreenVerdict::Refused(refusal) => {
            assert!(!refusal.reason.is_empty(), "{write:#?}");
            assert!(
                !refusal.reason.to_lowercase().contains(TERM),
                "the reason names the term: {write:#?}"
            );
            (refusal.surface, refusal.terms.clone())
        }
        other => panic!("refused, not {other:?}: {write:#?}"),
    }
}

#[test]
fn a_screen_places_and_judges_each_planned_write_as_its_write_then_does_reading_no_board() {
    let stores = Stores::new();
    stores.task("ok-public", "Plain step", OPEN, "", "Public work.");
    stores.task(
        "ok-private",
        "Secret step",
        ROUTED,
        "",
        "How quietharbor works inside.",
    );
    stores.task(
        "in-text",
        "Plain step",
        OPEN,
        "",
        "Retry the way quietharbor does.",
    );
    stores.task(
        "in-path",
        "Plain step",
        OPEN,
        "metadata:\n  myapp.doc: docs/quietharbor\n",
        "Public work.",
    );
    stores.task(
        "in-metadata",
        "Wire quietharbor in",
        OPEN,
        "",
        "Public work.",
    );
    stores.task("quietharbor-notes", "Plain step", OPEN, "", "Public work.");
    stores.task(
        "stranded",
        "Lost step",
        STRANDED,
        "",
        "Work nothing routes.",
    );

    let comment = |on: &str, body: &str, author: Option<&str>| PlannedWrite::Comment {
        on: on.parse().expect("an id"),
        body: body.to_owned(),
        author: author.map(str::to_owned),
    };
    let task = |id: &str| PlannedWrite::Task {
        item: qualified(id),
    };
    let request = ScreenRequest {
        destination: name("site"),
        writes: vec![
            task("ok-public"),
            task("ok-private"),
            task("in-text"),
            task("in-path"),
            task("in-metadata"),
            task("quietharbor-notes"),
            task("stranded"),
            comment("site:X-1", "Looks good.", None),
            comment("site:X-1", "Ask quietharbor first.", None),
            comment("site:X-1", "Fine.", Some("quietharbor-bot")),
            comment(&format!("site:{MARKED}"), "Fine.", None),
            comment("vault:V-1", "The quietharbor details.", None),
        ],
    };
    let mark = stores.served();
    let report = stores
        .runtime
        .block_on(stores.engine.screen(&request))
        .expect("the screen answers");
    assert_eq!(stores.served(), mark, "the screen sent a board a request");
    let writes = report.writes;
    assert_eq!(writes.len(), request.writes.len());
    assert!(
        writes
            .iter()
            .enumerate()
            .all(|(at, write)| write.index == at)
    );

    let site = (Some(name("site")), Some(SourceVisibility::Public));
    let vault = (Some(name("vault")), Some(SourceVisibility::Private));
    let placed = |write: &ScreenedWrite| (write.lands_on.clone(), write.visibility);
    for at in [0, 2, 3, 4, 5, 7, 8, 9, 10] {
        assert_eq!(placed(&writes[at]), site, "{:#?}", writes[at]);
    }
    for at in [1, 11] {
        assert_eq!(placed(&writes[at]), vault, "{:#?}", writes[at]);
    }
    for at in [0, 1, 7, 11] {
        assert_eq!(
            writes[at].verdict,
            ScreenVerdict::Admitted,
            "{:#?}",
            writes[at]
        );
    }
    let named = vec![TERM.to_owned()];
    assert_eq!(refused(&writes[2]), (RefusedSurface::Text, named.clone()));
    assert_eq!(refused(&writes[3]), (RefusedSurface::Paths, named.clone()));
    assert_eq!(
        refused(&writes[4]),
        (RefusedSurface::Metadata, named.clone())
    );
    // A task copy names its item by its source id, which a create screens as rewritable metadata.
    assert_eq!(
        refused(&writes[5]),
        (RefusedSurface::Metadata, named.clone())
    );
    assert_eq!(refused(&writes[8]), (RefusedSurface::Text, named.clone()));
    assert_eq!(
        refused(&writes[9]),
        (RefusedSurface::Metadata, named.clone())
    );
    // A comment names the item it is written on, which a refusal of it would print.
    assert_eq!(refused(&writes[10]), (RefusedSurface::Locators, named));
    assert_eq!(placed(&writes[6]), (None, None));
    assert!(
        matches!(
            &writes[6].verdict,
            ScreenVerdict::Unplaceable { reason } if reason.contains("drafts:stranded")
        ),
        "{:#?}",
        writes[6]
    );

    // A task held by a source that counts its requests is not read: the screen says so.
    let remote = stores
        .runtime
        .block_on(stores.engine.screen(&ScreenRequest {
            destination: name("site"),
            writes: vec![PlannedWrite::Task {
                item: "site:X-1".parse().expect("an id"),
            }],
        }));
    assert!(
        matches!(remote, Err(EngineError::ScreenReadsRemote { .. })),
        "{remote:?}"
    );
    assert_eq!(stores.served(), mark, "the screen sent a board a request");

    // The store's real writes agree. The admitted tasks land — the private one on the private
    // board — and so does the admitted comment.
    let landed = stores
        .copy(&["ok-public", "ok-private"])
        .expect("the admitted tasks are copied");
    let destinations: Vec<String> = landed
        .items
        .iter()
        .map(|outcome| outcome.destination().expect("landed").to_string())
        .collect();
    assert!(destinations[0].starts_with("site:"), "{destinations:?}");
    assert!(destinations[1].starts_with("vault:"), "{destinations:?}");
    let before = stores.site.comments_on("X-1").len();
    stores
        .comment("site:X-1", "Looks good.", None)
        .expect("the admitted comment is written");
    assert_eq!(stores.site.comments_on("X-1").len(), before + 1);

    // Each refused task and comment is refused by its own write, which writes nothing — and
    // sends neither board the term.
    let issues = (stores.site.issues(), stores.vault.issues());
    let comments = stores.site.comments_on("X-1").len();
    let refusals: Vec<(&str, Box<dyn Fn() -> Result<(), EngineError> + '_>)> = vec![
        (
            "in-text",
            Box::new(|| stores.copy(&["in-text"]).map(|_| ())),
        ),
        (
            "in-path",
            Box::new(|| stores.copy(&["in-path"]).map(|_| ())),
        ),
        (
            "in-metadata",
            Box::new(|| stores.copy(&["in-metadata"]).map(|_| ())),
        ),
        (
            "quietharbor-notes",
            Box::new(|| stores.copy(&["quietharbor-notes"]).map(|_| ())),
        ),
        (
            "stranded",
            Box::new(|| stores.copy(&["stranded"]).map(|_| ())),
        ),
        (
            "comment body",
            Box::new(|| stores.comment("site:X-1", "Ask quietharbor first.", None)),
        ),
        (
            "comment author",
            Box::new(|| stores.comment("site:X-1", "Fine.", Some("quietharbor-bot"))),
        ),
        (
            "comment locator",
            Box::new(|| stores.comment(&format!("site:{MARKED}"), "Fine.", None)),
        ),
    ];
    for (what, write) in refusals {
        let mark = stores.served();
        let error = write().expect_err(what);
        if what == "stranded" {
            assert!(
                matches!(error, EngineError::NotPrivateDestination { .. }),
                "{what}: {error}"
            );
        } else {
            assert!(
                matches!(error, EngineError::BoundaryRefused { .. }),
                "{what}: {error}"
            );
        }
        // A copy's refusal names its task by the source id its caller gave, which here carries
        // the term; every other refusal prints none.
        if what != "quietharbor-notes" {
            assert!(
                !error.to_string().to_lowercase().contains(TERM),
                "{what}: {error}"
            );
        }
        let sent = stores.sent_since(mark);
        assert!(
            !sent.iter().any(|(document, _)| is_mutation(document)),
            "{what} sent a mutation"
        );
        // The public board is sent nothing of the term — but by two reads a refused write makes
        // before it is screened: a copy looks its counterpart up by its origin, which here is a
        // task id carrying the term, and a comment's write reads the item it names, which the
        // board already holds under that id. The private board holds its own repository's name.
        let public: Vec<String> = stores
            .site
            .served_since(mark.0)
            .iter()
            .map(|(document, variables)| format!("{document}{variables}").to_lowercase())
            .filter(|request| request.contains(TERM))
            .collect();
        if !matches!(what, "quietharbor-notes" | "comment locator") {
            assert!(
                public.is_empty(),
                "{what} sent the public board the term: {public:#?}"
            );
        }
    }
    assert_eq!(
        (stores.site.issues(), stores.vault.issues()),
        issues,
        "a refused write landed"
    );
    assert_eq!(stores.site.comments_on("X-1").len(), comments);
    assert!(stores.site.comments_on(MARKED).is_empty());
}
