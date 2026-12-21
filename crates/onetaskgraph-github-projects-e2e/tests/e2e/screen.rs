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

/// A real write's answer, its refusal boxed as a caller holding several would hold it.
type Written<T> = Result<T, Box<EngineError>>;

/// One refused write, named for its assertion, and the call that makes it.
type Refusal<'a> = (&'a str, Box<dyn Fn() -> Written<()> + 'a>);

struct Stores {
    /// Held so the sandbox outlives every board and file the stores use.
    _sandbox: Sandbox,
    site: GitHubBoardFields,
    vault: GitHubBoardFields,
    root: PathBuf,
    /// The configuration document the engine was built from.
    configured: Value,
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
        Self::with(json!("unknown"), "drafts")
    }

    /// The stores, the folder declared `visibility` and kept in the directory `folder`.
    fn with(visibility: Value, folder: &str) -> Self {
        let sandbox = Sandbox::new();
        let root = sandbox.subdirectory(folder);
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
        // A public folder whose own place on this machine carries the term, so a reference a copy
        // points at a record there names it.
        let published = sandbox.subdirectory("quietharbor-published");
        let mut configured: Value = serde_json::from_str(&document(&json!({
            "drafts": {"plugin": "local-md", "config": {"root": root}, "visibility": visibility},
            "site": {
                "plugin": "github-projects", "config": public, "visibility": "public",
                "cache": {"enabled": true, "dir": cache},
                "routes": [{"repositories": ["github.com/widgetco/*"], "to": "vault"}],
            },
            "vault": {"plugin": "github-projects", "config": private, "visibility": "private"},
            "published": {"plugin": "local-md", "config": {"root": published}, "visibility": "public"},
        })))
        .expect("a configuration document");
        configured["write_policy"] = home.sanitizing_write_policy_naming_home(&sandbox);
        let engine = linked(&sandbox, &configured);
        Self {
            _sandbox: sandbox,
            site,
            vault,
            root,
            configured,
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

    fn copy(&self, tasks: &[&str]) -> Written<onetaskgraph_core::CopyReport> {
        self.runtime
            .block_on(self.engine.copy(&copy_request(tasks)))
            .map_err(Box::new)
    }

    fn comment(&self, on: &str, body: &str, author: Option<&str>) -> Written<()> {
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
            .map_err(Box::new)
    }
}

/// The engine a Rust caller links over `configured`, written as this sandbox's configuration.
fn linked(sandbox: &Sandbox, configured: &Value) -> Engine {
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
    Engine::build(&loaded.config, &loaded.secrets)
}

/// A linking caller's policy that answers every repository public and cannot decide any write.
struct Undecided;

#[async_trait::async_trait]
impl onetaskgraph_core::boundary::WritePolicy for Undecided {
    async fn repository_visibility(
        &self,
        _repository: &onetaskgraph_plugin_api::Repository,
    ) -> Result<
        onetaskgraph_core::boundary::RepositoryVisibility,
        onetaskgraph_core::boundary::PolicyError,
    > {
        Ok(onetaskgraph_core::boundary::RepositoryVisibility::Public)
    }

    async fn check_public_write(
        &self,
        _input: &onetaskgraph_core::boundary::PublicWriteInput,
    ) -> Result<onetaskgraph_core::boundary::WriteVerdict, onetaskgraph_core::boundary::PolicyError>
    {
        Ok(onetaskgraph_core::boundary::WriteVerdict::Unavailable {
            reason: "undecided".to_owned(),
        })
    }
}

/// A task copy of `tasks` of the folder to `site`.
fn copy_request(tasks: &[&str]) -> CopyRequest {
    CopyRequest {
        items: CopyItems::new(tasks.iter().map(|task| qualified(task)).collect())
            .expect("at least one task"),
        scope: CopyScope::Tasks,
        status_policy: StatusPolicy::Source,
        destination: name("site"),
        match_by: None,
        target_task: None,
        into: None,
        recreate: false,
        create: false,
        dry_run: false,
        comments: false,
        no_link: false,
        expect: None,
        statuses: Vec::new(),
        conditions: Default::default(),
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
    let error = remote.expect_err("the screen refuses");
    assert_eq!(
        onetaskgraph_core::Failure::from(&error).kind(),
        "screen-reads-remote"
    );
    assert_eq!(stores.served(), mark, "the screen sent a board a request");

    // A policy that cannot decide never passes, so the screen fails as the write would; and with
    // no `write_policy` and no source declaring a visibility the boundary is inactive, so the
    // same task is admitted.
    let in_text = || ScreenRequest {
        destination: name("site"),
        writes: vec![task("in-text")],
    };
    let undecided = linked(&stores._sandbox, &stores.configured)
        .with_write_policy(std::sync::Arc::new(Undecided));
    let answer = stores.runtime.block_on(undecided.screen(&in_text()));
    assert!(
        matches!(answer, Err(EngineError::BoundaryUnavailable { .. })),
        "{answer:?}"
    );
    let mut inactive = stores.configured.clone();
    inactive
        .as_object_mut()
        .expect("a document")
        .remove("write_policy");
    for source in inactive["sources"]
        .as_object_mut()
        .expect("the sources")
        .values_mut()
    {
        source
            .as_object_mut()
            .expect("a source")
            .remove("visibility");
    }
    let open = linked(&stores._sandbox, &inactive);
    let answer = stores
        .runtime
        .block_on(open.screen(&in_text()))
        .expect("the screen answers");
    assert_eq!(answer.writes[0].verdict, ScreenVerdict::Admitted);
    linked(&stores._sandbox, &stores.configured);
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
    let refusals: Vec<Refusal<'_>> = vec![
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
                matches!(*error, EngineError::NotPrivateDestination { .. }),
                "{what}: {error}"
            );
        } else {
            assert!(
                matches!(*error, EngineError::BoundaryRefused { .. }),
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

/// A private folder kept in `folder`, holding the plan `plan` with the private task `notes` and
/// the public task `link-only`, whose content names `notes` by its place on this machine.
fn naming_a_private_record(folder: &str) -> (Stores, String) {
    let stores = Stores::with(json!("private"), folder);
    let plan = stores.root.join("projects");
    std::fs::create_dir_all(&plan).expect("the folder");
    std::fs::write(
        plan.join("plan.md"),
        "---\ntitle: Plan\nstatus: todo\n---\nThe plan.\n",
    )
    .expect("a project");
    stores.task(
        "notes",
        "Notes",
        ROUTED,
        "project: plan\n",
        "Private notes.",
    );
    // The place the folder reports: its canonical path, which on Windows is not the joined one.
    let notes = std::fs::canonicalize(stores.root.join("tasks").join("notes.md"))
        .expect("the task's place")
        .display()
        .to_string();
    stores.task(
        "link-only",
        "Plain step",
        OPEN,
        "project: plan\n",
        &format!("Read `{notes}` first."),
    );
    (stores, notes)
}

/// What the screen answers for `link-only` copied to `site`, and whether it read a board.
fn screen_link_only(stores: &Stores) -> (ScreenVerdict, bool) {
    let mark = stores.served();
    let screened = stores
        .runtime
        .block_on(stores.engine.screen(&ScreenRequest {
            destination: name("site"),
            writes: vec![PlannedWrite::Task {
                item: qualified("link-only"),
            }],
        }))
        .expect("the screen answers");
    assert_eq!(screened.writes[0].lands_on, Some(name("site")));
    (screened.writes[0].verdict.clone(), stores.served() != mark)
}

#[test]
fn a_screen_judges_the_body_its_copy_writes_after_the_copy_rewrites_its_links() {
    // A body naming a private record by its place: the copy takes the place out before it is
    // screened, reading the private sources' places to know it, and the screen does the same.
    let (stores, notes) = naming_a_private_record("drafts");
    let (verdict, read) = screen_link_only(&stores);
    assert_eq!(verdict, ScreenVerdict::Admitted);
    assert!(
        read,
        "the screen made none of the reads its copy's rewrite makes"
    );
    let mark = stores.served();
    let landed = stores.copy(&["link-only"]).expect("the copy lands");
    assert!(landed.items[0].destination().is_some(), "{landed:?}");
    let written: Vec<String> = stores
        .site
        .served_since(mark.0)
        .iter()
        .filter(|(document, _)| is_mutation(document))
        .map(|(document, variables)| format!("{document}{variables}"))
        .collect();
    assert!(!written.is_empty());
    assert!(
        written.iter().all(|write| !write.contains(&notes)),
        "a write named the private record's place: {written:#?}"
    );

    // Where that place itself carries a term, the copy refuses it — it screens what it rewrote
    // from, so what it writes is what the policy passed — and the screen says so first.
    let (stores, _) = naming_a_private_record("quietharbor-drafts");
    let (verdict, _) = screen_link_only(&stores);
    let ScreenVerdict::Refused(refusal) = verdict else {
        panic!("refused, not {verdict:?}");
    };
    assert_eq!(
        (refusal.surface, refusal.terms),
        (RefusedSurface::Text, vec![TERM.to_owned()])
    );
    let mark = stores.served();
    let error = stores
        .copy(&["link-only"])
        .expect_err("the copy is refused");
    assert!(
        matches!(*error, EngineError::BoundaryRefused { .. }),
        "{error}"
    );
    assert!(
        !stores
            .sent_since(mark)
            .iter()
            .any(|(document, _)| is_mutation(document)),
        "a refused copy wrote"
    );

    // And the screen judges what the rewriting writes rather than what it read: a body naming a
    // record already copied to a folder whose own place carries the term is clean as read, and
    // carries the term once its reference points at that copy — which the copy refuses, and so
    // does the screen.
    let stores = Stores::new();
    let plan = stores.root.join("projects");
    std::fs::create_dir_all(&plan).expect("the folder");
    std::fs::write(
        plan.join("plan.md"),
        "---\ntitle: Plan\nstatus: todo\n---\nThe plan.\n",
    )
    .expect("a project");
    stores.task(
        "referent",
        "Referent",
        OPEN,
        "project: plan\n",
        "Public work.",
    );
    // The place the folder reports: its canonical path, which on Windows is not the joined one.
    let referent = std::fs::canonicalize(stores.root.join("tasks").join("referent.md"))
        .expect("the task's place")
        .display()
        .to_string();
    stores.task(
        "pointing",
        "Plain step",
        OPEN,
        "project: plan\n",
        &format!("Read `{referent}` first."),
    );
    let to_published = |tasks: &[&str]| {
        let request = CopyRequest {
            destination: name("published"),
            ..copy_request(tasks)
        };
        stores
            .runtime
            .block_on(stores.engine.copy(&request))
            .map_err(Box::new)
    };
    to_published(&["referent"]).expect("the referent is copied");
    let screened = stores
        .runtime
        .block_on(stores.engine.screen(&ScreenRequest {
            destination: name("published"),
            writes: vec![PlannedWrite::Task {
                item: qualified("pointing"),
            }],
        }))
        .expect("the screen answers");
    let ScreenVerdict::Refused(refusal) = &screened.writes[0].verdict else {
        panic!("refused, not {screened:#?}");
    };
    assert_eq!(
        (refusal.surface, refusal.terms.clone()),
        (RefusedSurface::Text, vec![TERM.to_owned()])
    );
    let pointing = stores.root.join("tasks").join("pointing.md");
    let before = std::fs::read(&pointing).expect("the task");
    let error = to_published(&["pointing"]).expect_err("the copy is refused");
    assert!(
        matches!(*error, EngineError::BoundaryRefused { .. }),
        "{error}"
    );
    assert_eq!(std::fs::read(&pointing).expect("the task"), before);
}

/// A linking caller's policy that only checks: it answers every repository public, refuses a
/// write any entry of which — text, path or short field — names the term, says nothing of
/// which entry that was, and cannot list the terms it judges by.
struct Unlisted;

#[async_trait::async_trait]
impl onetaskgraph_core::boundary::WritePolicy for Unlisted {
    async fn repository_visibility(
        &self,
        _repository: &onetaskgraph_plugin_api::Repository,
    ) -> Result<
        onetaskgraph_core::boundary::RepositoryVisibility,
        onetaskgraph_core::boundary::PolicyError,
    > {
        Ok(onetaskgraph_core::boundary::RepositoryVisibility::Public)
    }

    async fn check_public_write(
        &self,
        input: &onetaskgraph_core::boundary::PublicWriteInput,
    ) -> Result<onetaskgraph_core::boundary::WriteVerdict, onetaskgraph_core::boundary::PolicyError>
    {
        let entries = input.text.iter().chain(&input.paths).chain(&input.metadata);
        Ok(
            if entries
                .into_iter()
                .any(|entry| entry.to_lowercase().contains(TERM))
            {
                onetaskgraph_core::boundary::WriteVerdict::Refuse {
                    reason: "an entry".to_owned(),
                }
            } else {
                onetaskgraph_core::boundary::WriteVerdict::Pass
            },
        )
    }

    async fn declared_terms(
        &self,
        _request: &onetaskgraph_core::boundary::TermsRequest,
    ) -> Result<
        Option<Vec<onetaskgraph_core::boundary::DeclaredTerm>>,
        onetaskgraph_core::boundary::PolicyError,
    > {
        Err(onetaskgraph_core::boundary::PolicyError {
            message: "the terms cannot be listed".to_owned(),
        })
    }
}

#[test]
fn a_screen_refuses_naming_no_term_a_policy_cannot_list_and_refuses_an_empty_comment() {
    let stores = Stores::new();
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
    let unlisted = linked(&stores._sandbox, &stores.configured)
        .with_write_policy(std::sync::Arc::new(Unlisted));
    let mark = stores.served();
    let comment = |on: &str, body: &str, author: Option<&str>| PlannedWrite::Comment {
        on: on.parse().expect("an id"),
        body: body.to_owned(),
        author: author.map(str::to_owned),
    };
    let report = stores
        .runtime
        .block_on(unlisted.screen(&ScreenRequest {
            destination: name("site"),
            writes: vec![
                PlannedWrite::Task {
                    item: qualified("in-text"),
                },
                PlannedWrite::Task {
                    item: qualified("in-path"),
                },
                PlannedWrite::Task {
                    item: qualified("in-metadata"),
                },
                comment("site:X-1", "Ask quietharbor first.", None),
                comment("site:X-1", "Fine.", Some("quietharbor-bot")),
                comment(&format!("site:{MARKED}"), "Fine.", None),
            ],
        }))
        .expect("the screen answers");
    // A policy that only checks names no entry, so the surface is the first it refuses asked
    // about that surface alone — and no term is named that it could not list.
    let surfaces: Vec<(RefusedSurface, Vec<String>)> = report.writes.iter().map(refused).collect();
    assert_eq!(
        surfaces,
        [
            RefusedSurface::Text,
            RefusedSurface::Paths,
            RefusedSurface::Metadata,
            RefusedSurface::Text,
            RefusedSurface::Metadata,
            RefusedSurface::Locators,
        ]
        .map(|surface| (surface, Vec::new()))
    );

    // A comment no source takes is refused as its write refuses it, not judged.
    let empty = stores
        .runtime
        .block_on(stores.engine.screen(&ScreenRequest {
            destination: name("site"),
            writes: vec![PlannedWrite::Comment {
                on: "site:X-1".parse().expect("an id"),
                body: String::new(),
                author: None,
            }],
        }));
    assert!(
        matches!(&empty, Err(EngineError::SourceFailed { name, .. }) if name == "site"),
        "{empty:?}"
    );
    assert_eq!(stores.served(), mark, "the screen sent a board a request");
}

#[test]
fn tasks_screened_together_are_judged_as_their_copy_together_judges_them() {
    // `pointing` names `referent` by its place in the folder. Screened together they are one
    // copied set, as copying them together is: the reference is judged as pointing where
    // `referent` lands, and both are admitted — and the copy of both then lands both, the
    // reference pointed at `referent`'s issue.
    let stores = Stores::new();
    let plan = stores.root.join("projects");
    std::fs::create_dir_all(&plan).expect("the folder");
    std::fs::write(
        plan.join("plan.md"),
        "---\ntitle: Plan\nstatus: todo\n---\nThe plan.\n",
    )
    .expect("a project");
    stores.task(
        "referent",
        "Referent",
        OPEN,
        "project: plan\n",
        "Public work.",
    );
    // The place the folder reports: its canonical path, which on Windows is not the joined one.
    let referent = std::fs::canonicalize(stores.root.join("tasks").join("referent.md"))
        .expect("the task's place")
        .display()
        .to_string();
    stores.task(
        "pointing",
        "Plain step",
        OPEN,
        "project: plan\n",
        &format!("Read `{referent}` first."),
    );
    let screened = stores
        .runtime
        .block_on(stores.engine.screen(&ScreenRequest {
            destination: name("site"),
            writes: vec![
                PlannedWrite::Task {
                    item: qualified("referent"),
                },
                PlannedWrite::Task {
                    item: qualified("pointing"),
                },
            ],
        }))
        .expect("the screen answers");
    for write in &screened.writes {
        assert_eq!(write.lands_on, Some(name("site")), "{write:#?}");
        assert_eq!(write.verdict, ScreenVerdict::Admitted, "{write:#?}");
    }
    let mark = stores.served();
    let landed = stores
        .copy(&["referent", "pointing"])
        .expect("the copy of both lands");
    let at: Vec<String> = landed
        .items
        .iter()
        .map(|outcome| outcome.destination().expect("landed").to_string())
        .collect();
    assert!(at.iter().all(|id| id.starts_with("site:")), "{at:?}");
    let written: Vec<String> = stores
        .site
        .served_since(mark.0)
        .iter()
        .filter(|(document, _)| is_mutation(document))
        .map(|(document, variables)| format!("{document}{variables}"))
        .collect();
    assert!(
        written.iter().all(|write| !write.contains(&referent)),
        "a write named the folder's place rather than where it landed: {written:#?}"
    );
}

#[test]
fn a_write_whose_term_a_replacement_rewrites_is_admitted_and_lands_rewritten() {
    // With a replacement declared for the term, the sanitisation passes the text rewritten: the
    // screen admits it, and the copy then writes the replacement and never the term.
    let stores = Stores::new();
    stores.task(
        "in-text",
        "Plain step",
        OPEN,
        "",
        "Retry the way quietharbor does.",
    );
    let mut configured = stores.configured.clone();
    configured["write_policy"]["replacements"] = json!([{"term": TERM, "with": "the-service"}]);
    let replacing = linked(&stores._sandbox, &configured);
    let mark = stores.served();
    let screened = stores
        .runtime
        .block_on(replacing.screen(&ScreenRequest {
            destination: name("site"),
            writes: vec![PlannedWrite::Task {
                item: qualified("in-text"),
            }],
        }))
        .expect("the screen answers");
    assert_eq!(screened.writes[0].verdict, ScreenVerdict::Admitted);
    assert_eq!(stores.served(), mark, "the screen sent a board a request");

    let landed = stores
        .runtime
        .block_on(replacing.copy(&copy_request(&["in-text"])))
        .expect("the copy lands");
    assert!(landed.items[0].destination().is_some(), "{landed:?}");
    let written: Vec<String> = stores
        .site
        .served_since(mark.0)
        .iter()
        .filter(|(document, _)| is_mutation(document))
        .map(|(document, variables)| format!("{document}{variables}").to_lowercase())
        .collect();
    assert!(
        written.iter().any(|write| write.contains("the-service")),
        "no write carried the replacement: {written:#?}"
    );
    assert!(
        written.iter().all(|write| !write.contains(TERM)),
        "a write carried the term: {written:#?}"
    );
}
