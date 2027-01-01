//! A document titled through a template, on a GitHub board: the shared journeys of
//! `onetaskgraph_e2e_support::titled_documents` over the loopback board, and what only this
//! source owes — a dependency on an issue that is a document, and a cache an earlier release
//! filled by reading titles.

use onetaskgraph_core::cache::{ENTRY_SCHEMA, KIND_ENTRY_SCHEMA};
use onetaskgraph_e2e_support::onevcs::{BoundaryCommand, OnevcsHome};
use onetaskgraph_e2e_support::titled_documents::{
    self as journeys, DocumentTracker, TITLE_TEMPLATE, TitledPlan,
};
use serde_json::{Value, json};

use crate::cache::{Cached, served_by};
use crate::cache_kinds::{listed, show};
use crate::common::{Sandbox, SourceBoundary, stderr, stdout};
use crate::fixtures::{GitHubBoardFields, document, github_projects_with_board};
use crate::plan_copy::background;

fn plan() -> TitledPlan<GitHubBoardFields> {
    let sandbox = Sandbox::new();
    let (config, board) = github_projects_with_board(&sandbox);
    TitledPlan::new(sandbox, "github-projects", &config, board)
}

/// The items the board holds beside the plan whose documents are read.
pub(crate) const OTHER_ITEMS: usize = 2_000;

#[test]
fn a_plan_copied_with_four_titled_documents_reads_them_back() {
    let plan = plan();
    plan.tracker
        .add_items((0..OTHER_ITEMS).map(background).collect());
    let reads = journeys::four_documents_are_titled_and_read_back(&plan);
    crate::budget_runner::record_plan_document_reads(&reads);
}

#[test]
fn a_task_titled_as_a_document_stays_a_task() {
    journeys::a_task_titled_as_a_document_stays_a_task(&plan());
}

#[test]
fn a_changed_title_template_retitles_the_same_issue() {
    journeys::a_changed_title_template_retitles_the_same_issue(&plan());
}

#[test]
fn a_label_moved_out_of_the_title_retitles_the_same_issue() {
    journeys::a_label_moved_out_of_the_title_retitles_the_same_issue(&plan());
}

#[test]
fn an_edited_title_leaves_a_document_one() {
    journeys::an_edited_title_leaves_a_document_one(&plan());
}

#[test]
fn a_migration_records_each_document_and_nothing_else() {
    journeys::a_migration_records_each_document_and_nothing_else(&plan());
}

#[test]
fn a_migration_repeats_and_reports_what_it_could_not_record() {
    journeys::a_migration_repeats_and_reports_what_it_could_not_record(&plan());
}

#[test]
fn a_copy_over_an_unrecorded_document_is_refused() {
    journeys::a_copy_over_an_unrecorded_document_is_refused(&plan());
}

#[test]
fn records_stand_when_a_title_template_is_given() {
    journeys::records_stand_when_a_title_template_is_given(&plan());
}

#[test]
fn a_document_made_in_the_tracker_follows_its_template() {
    journeys::a_document_made_in_the_tracker_follows_its_template(&plan());
}

#[test]
fn a_malformed_title_template_is_refused_wherever_one_is_taken() {
    journeys::a_malformed_title_template_is_refused_wherever_one_is_taken(&plan());
}

#[test]
fn a_dependency_on_a_document_is_refused_by_what_the_issue_records_and_never_by_its_title() {
    let plan = plan();
    let blocked = plan.task("Build it");
    let named_alike = plan.task("DESIGN: a task all the same");
    let blocked_by_it = plan.task("Ship it");
    let document = plan.document("Rollout", None);
    let landed = plan.copy();
    let at = |id: &str| landed.at(id);
    let native = |id: &str| journeys::native(&at(id)).to_owned();
    plan.tracker.block(&native(&blocked), &[native(&document)]);
    plan.tracker
        .block(&native(&blocked_by_it), &[native(&named_alike)]);

    let (said, _) = plan.refused(&["task", "deps", &at(&blocked)]);
    assert!(
        said.contains(&native(&document)) && said.contains("a document"),
        "{said}"
    );
    let edges = plan.ok(&["task", "deps", &at(&blocked_by_it)]);
    let blocker = &edges["items"][0]["to"];
    assert_eq!(
        *blocker,
        json!({"id": at(&named_alike), "kind": "task"}),
        "{edges:#}"
    );
}

/// A board reached over the stdio plugin protocol titles a copied document through its template
/// too; the migration, which that protocol does not carry, is refused by name rather than answered
/// as having nothing to record.
#[test]
fn a_board_behind_the_stdio_protocol_titles_a_copied_document() {
    let sandbox = Sandbox::new();
    let (config, board) = github_projects_with_board(&sandbox);
    let secrets = [config["token_env"].as_str().expect("a token's variable")];
    let hosted =
        SourceBoundary::Subprocess.source_with_secrets("github-projects", config.clone(), &secrets);
    let plugin = hosted["plugin"].as_str().expect("a plugin");
    let plan = TitledPlan::new(sandbox, plugin, &hosted["config"], board);
    let stated = plan.document("Queue depth", Some("SPIKE: {{ title }}"));
    let silent = plan.document("Overview", None);
    let landed = plan.copy();
    assert_eq!(plan.shown(&landed.at(&stated)), "SPIKE: Queue depth");
    assert_eq!(plan.shown(&landed.at(&silent)), "Overview");
    assert_eq!(
        plan.listed("document", &landed.at("notes:launch")),
        [
            (landed.at(&stated), "Queue depth".to_owned()),
            (landed.at(&silent), "Overview".to_owned()),
        ]
        .into()
    );
    let mark = plan.tracker.served_count();
    plan.copy();
    assert_eq!(plan.writes_since(mark), Vec::new());

    let (said, sent) = plan.refused(&[
        "sources",
        "migrate",
        "board",
        "--document-title",
        "DESIGN: {{ title }}",
    ]);
    assert!(
        said.contains("board") && said.contains("stdio plugin protocol"),
        "{said}"
    );
    assert_eq!(journeys::writes(sent), Vec::new());
}

/// Take the title template out of the issue `id` on the board, which leaves it as release 0.22.0
/// wrote one.
fn unrecorded(cached: &Cached, id: &str) {
    let board = &cached.board;
    let body = board.body(id).as_str().expect("a body").to_owned();
    let (text, slot) = body
        .rsplit_once("<!-- onetaskgraph.metadata\n")
        .expect("a slot");
    let mut slot: Value = serde_json::from_str(slot.strip_suffix("\n-->").expect("a closed slot"))
        .expect("the slot is JSON");
    slot.as_object_mut()
        .expect("an object")
        .remove(TITLE_TEMPLATE);
    board.edit_body(
        id,
        &format!("{text}<!-- onetaskgraph.metadata\n{slot}\n-->"),
    );
}

/// A migration takes what the cache holds out of service before it writes, so a read pinned to
/// the version the issue was cached at as a task is not answered from that entry; a dry run,
/// which writes nothing, leaves the entry serving.
#[test]
fn a_migration_retires_what_the_cache_held_and_a_dry_run_leaves_it() {
    let cached = Cached::new();
    unrecorded(&cached, "D-1");
    cached.board.edit_title("D-1", "DESIGN: Rollout");
    let (shown, _) = show(&cached, "task", "board:D-1", None);
    let pin = shown["items"][0]["item"]["version"]
        .as_str()
        .expect("a version")
        .to_owned();
    let served_from_the_cache = || {
        let (shown, sent) = show(&cached, "task", "board:D-1", Some(&pin));
        assert_eq!(served_by(&shown)["served"], "cache");
        assert!(sent.is_empty(), "{sent:?}");
    };
    served_from_the_cache();
    let migrate = [
        "sources",
        "migrate",
        "board",
        "--document-title",
        "DESIGN: {{ title }}",
        "--json",
    ];
    let (dry, _) = cached.ok(&[&migrate[..], &["--dry-run"]].concat());
    assert_eq!(dry["rewritten"][0]["id"], "board:D-1", "{dry:#}");
    served_from_the_cache();

    cached.ok(&migrate);
    let as_a_task = cached.run_with(
        &["task", "show", "board:D-1", "--pin", &pin, "--json"],
        None,
    );
    assert!(!as_a_task.status.success(), "{}", stdout(&as_a_task));
    let (shown, _) = show(&cached, "document", "board:D-1", Some(&pin));
    assert_eq!(shown["items"][0]["item"]["title"], "Rollout");
}

/// A cache holding what release 0.22.0 read by title — a document known by nothing else kept as
/// one, a document recorded as one kept as a task — is read at the very versions the board still
/// gives, and answers nothing: each item is what its metadata says.
#[test]
fn an_earlier_releases_cache_answers_no_kind_and_no_title() {
    let cached = Cached::new();
    let board = &cached.board;
    // What that release cached of each: D-1 a document titled `Rollout`, D-2 a task titled
    // `SPIKE: Queue depth`, T-1 a task. Read while the board holds each as this build tells that
    // kind, so the entries are the store's own.
    let unrecorded = |id: &str| unrecorded(&cached, id);
    board.edit_title("D-1", "DESIGN: Rollout");
    board.edit_title("D-2", "SPIKE: Queue depth");
    unrecorded("D-2");
    show(&cached, "document", "board:D-1", None);
    show(&cached, "task", "board:D-2", None);
    show(&cached, "task", "board:T-1", None);

    unrecorded("D-1");
    board.set_metadata("D-2", TITLE_TEMPLATE, json!("SPIKE: {{ title }}"));
    let versions = [
        ("D-1", listed(&cached, "task", "board:D-1")),
        ("D-2", listed(&cached, "document", "board:D-2")),
        ("T-1", listed(&cached, "task", "board:T-1")),
    ];
    let directory = cached.default_dir();
    let mut aged = Vec::new();
    for (folder, earlier, member, schema) in [
        ("tasks".to_owned(), "tasks".to_owned(), "task", ENTRY_SCHEMA),
        (
            format!("documents-v{KIND_ENTRY_SCHEMA}"),
            "documents-v7".to_owned(),
            "document",
            KIND_ENTRY_SCHEMA,
        ),
    ] {
        std::fs::create_dir_all(directory.join(&earlier)).expect("the earlier folder");
        for file in std::fs::read_dir(directory.join(&folder)).expect("a folder of entries") {
            let path = file.expect("an entry").path();
            let Ok(mut entry) =
                serde_json::from_slice::<Value>(&std::fs::read(&path).expect("an entry's bytes"))
            else {
                continue;
            };
            let Some((id, version)) = versions
                .iter()
                .find(|(id, _)| entry[member]["id"] == *id)
                .cloned()
            else {
                continue;
            };
            assert_eq!(entry["schema"], schema);
            entry["schema"] = json!(7);
            entry[member]["version"] = json!(version);
            if id == "D-2" {
                entry[member]["metadata"][TITLE_TEMPLATE] = json!("SPIKE: {{ title }}");
            }
            std::fs::remove_file(&path).expect("this build's own entry is gone");
            std::fs::write(
                directory
                    .join(&earlier)
                    .join(path.file_name().expect("a file name")),
                entry.to_string(),
            )
            .expect("an earlier release's entry");
            aged.push(id);
        }
    }
    aged.sort_unstable();
    assert_eq!(aged, ["D-1", "D-2", "T-1"], "every entry was aged");

    for ((id, version), (kind, other, title)) in versions.iter().zip([
        ("task", "document", "DESIGN: Rollout"),
        ("document", "task", "Queue depth"),
        ("task", "document", "Alpha engine"),
    ]) {
        let qualified = format!("board:{id}");
        let (listing, _) = cached.ok(&[
            kind, "list", "--source", "board", "--json", "--limit", "100",
        ]);
        let row = listing["items"]
            .as_array()
            .expect("a listing")
            .iter()
            .find(|row| row["id"] == qualified)
            .unwrap_or_else(|| panic!("{kind} list answers {id}: {listing:#}"));
        assert_eq!(row["item"]["title"], title);
        assert_eq!(row["item"]["version"], json!(version));
        let (shown, sent) = show(&cached, kind, &qualified, Some(version));
        assert_eq!(shown["items"][0]["item"]["title"], title);
        if kind == "task" {
            assert_eq!(served_by(&shown)["served"], "remote", "{id}");
        }
        assert!(!sent.is_empty(), "{id} is read from the board");
        let wrong = cached.run_with(
            &[other, "show", &qualified, "--pin", version, "--json"],
            None,
        );
        assert!(!wrong.status.success(), "{id} is no {other}");
        assert!(
            stderr(&wrong).contains(&format!("no {other} with that id")),
            "{}",
            stderr(&wrong)
        );
    }
}

/// On a public source the title template is put to the write policy before anything is sent: it is
/// the one text a migration adds, beside the source's own name every check carries.
#[test]
fn a_migration_of_a_public_board_asks_the_write_policy_about_the_title_template() {
    let sandbox = Sandbox::new();
    let (config, board) = github_projects_with_board(&sandbox);
    let plan = TitledPlan::new(sandbox, "github-projects", &config, board);
    let overview = plan.document("Overview", None);
    let landed = plan.copy();
    let id = landed.at(&overview);
    plan.set_title_template(&id, None);
    plan.tracker
        .retitle(journeys::native(&id), "SPIKE: Overview");

    let mut home = OnevcsHome::new(&plan.sandbox);
    home.private("widgetco", "vaultkeeper");
    let record = home.recorded(&plan.sandbox);
    let mut configured: Value = serde_json::from_str(&document(&json!({
        "board": {"plugin": "github-projects", "config": config, "visibility": "public"},
    })))
    .expect("a configuration document");
    configured["write_policy"] = record.write_policy().clone();
    plan.sandbox.project_document(&configured.to_string());

    let migrate = |template| ["sources", "migrate", "board", "--document-title", template];
    let run = |template| {
        plan.sandbox
            .command()
            .env("ONEVCS_HOME", home.path())
            .args(migrate(template))
            .arg("--json")
            .assert()
            .get_output()
            .clone()
    };
    let mark = plan.tracker.served_count();
    let refused = run("vaultkeeper: {{ title }}");
    let said = stderr(&refused);
    assert!(!refused.status.success() && !said.is_empty(), "{said}");
    assert!(
        said.contains("the title template") && !said.contains("vaultkeeper"),
        "{said}"
    );
    assert_eq!(plan.tracker.served_since(mark), Vec::new());

    let recorded = run("SPIKE: {{ title }}");
    assert!(recorded.status.success(), "{}", stderr(&recorded));
    let migrated: Value = serde_json::from_str(&stdout(&recorded)).expect("an answer");
    assert_eq!(migrated["rewritten"][0]["id"], json!(id), "{migrated:#}");
    let asked: Vec<_> = record
        .calls()
        .into_iter()
        .filter(|call| call.command == BoundaryCommand::Check)
        .map(|call| call.input["metadata"].clone())
        .collect();
    assert_eq!(
        asked,
        [
            json!(["vaultkeeper: {{ title }}", "board"]),
            json!(["SPIKE: {{ title }}", "board"])
        ]
    );
}
