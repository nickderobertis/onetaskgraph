//! A listing narrowed by a projected board field, through the binary against the loopback
//! board: `task list --projected` and `task comments --since --projected` keep the tickets whose
//! `Host` field names this host *now* — a person's hand edit of the field included, the stored
//! metadata notwithstanding — and answer each one's projected field values from the reads the
//! listing already made.
//!
//! The board answers its own field filter as spike `spike-field-filtered-listing` measured
//! GitHub answering it: the whole value compared ignoring case, the field named lowercased and
//! hyphenated, and a `no:<field>` bucket that holds an item the field index left out. A match
//! on a location projecting an array is refused, naming it; a value the filter cannot spell is
//! answered from the whole board; and a match the board projects nothing for is held to the
//! stored metadata beside one it does.

use onetaskgraph_github_projects::graphql;
use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{GitHubBoardFields, github_projects_with_items};

/// This host, as its follow-up tickets' `Host` field names it.
const HOST: &str = "lima-hp";
/// Another host sharing the board.
const OTHER: &str = "shulgin";
const NARROWING: &str = "orchestrator.follow-up/host=lima-hp";

/// The five tickets, by board id:
///
/// - `F-1` — its `Host` field hand-edited to this host while its metadata names another;
/// - `F-2` — its field edited away from this host while its metadata still names it;
/// - `F-3` — the upper-case spelling of this host, which GitHub's filter matches and an exact
///   comparison does not;
/// - `F-4` — this host, left out of the field index and answered under `no:host`;
/// - `F-5` — this host, on a closed issue.
const TICKETS: [&str; 5] = ["F-1", "F-2", "F-3", "F-4", "F-5"];

/// The tickets a narrowing to this host keeps.
const KEPT: [&str; 3] = ["F-1", "F-4", "F-5"];

/// The copy origin `F-1`, `F-2` and `F-4` record, so a listing by origin reads those three.
const ORIGIN: &str = "plan:follow-ups";
/// The tickets recording [`ORIGIN`].
const ORIGINATED: [&str; 3] = ["F-1", "F-2", "F-4"];

/// How many runs `F-1` records as owning it: more than its `Owning runs` field holds whole.
const RUNS: usize = 120;

fn ticket(id: &str, closed: bool) -> Value {
    json!({"item":format!("ITEM-{id}"),"id":id,"type":"Issue",
        "title":format!("Follow-up {id}"),"body":format!("The follow-up {id}."),
        "state":if closed { "CLOSED" } else { "OPEN" },
        "reason":if closed { json!("COMPLETED") } else { Value::Null },
        "parent":null,"repo":"nickderobertis/onetaskgraph",
        "status":if closed { "Done" } else { "Todo" },
        "origin":if ORIGINATED.contains(&id) { ORIGIN } else { "" },"labels":[]})
}

struct Board {
    sandbox: Sandbox,
    board: GitHubBoardFields,
}

impl Board {
    /// The board holding the five tickets, each ticket's metadata written through the binary —
    /// which projects `host` onto `Host` and `owning_runs` onto `Owning runs` — and then each
    /// field a person edited set by hand.
    fn new() -> Self {
        Self::build(false)
    }

    /// [`Self::new`], with the source's local cache on when `cache` says so.
    fn build(cache: bool) -> Self {
        let runs: Vec<String> = (0..RUNS)
            .map(|n| format!("run-{n:04}-of-the-nightly-follow-up-pass"))
            .collect();
        let this = Self::holding(
            cache,
            &[
                ("F-1", OTHER, json!(runs)),
                ("F-2", HOST, json!(["run-F-2"])),
                ("F-3", "LIMA-HP", json!(["run-F-3"])),
                ("F-4", HOST, json!(["run-F-4"])),
                ("F-5", HOST, json!(["run-F-5"])),
            ],
        );
        // A person reassigns F-1 to this host and F-2 away from it, on the board alone.
        this.board.set_text_of("F-1", "Host", Some(HOST));
        this.board.set_text_of("F-2", "Host", Some(OTHER));
        this.board.omit_from_field_index("F-4", "Host");
        this
    }

    /// The board holding the five tickets, each ticket's `host` and `owning_runs` written through
    /// the binary in one batch, so the binary projects each onto its field.
    fn holding(cache: bool, follow_ups: &[(&str, &str, Value)]) -> Self {
        let sandbox = Sandbox::new();
        let items = TICKETS.iter().map(|id| ticket(id, *id == "F-5")).collect();
        let (mut config, board) = github_projects_with_items(&sandbox, items);
        board.with_text_field("Host");
        board.with_text_field("Owning runs");
        config["metadata_fields"] = json!([
            {"field": "Host", "key": "orchestrator.follow-up", "path": ["host"]},
            {"field": "Owning runs", "key": "orchestrator.follow-up", "path": ["owning_runs"]},
        ]);
        sandbox.project_document(
            &serde_json::to_string_pretty(&json!({
                "sources": {"board": {"plugin": "github-projects", "config": config,
                                      "cache": {"enabled": cache}}},
            }))
            .expect("a document"),
        );
        let this = Self { sandbox, board };
        let writes: Vec<(&str, &str, Value)> = follow_ups
            .iter()
            .map(|(id, host, runs)| {
                (
                    *id,
                    "orchestrator.follow-up",
                    json!({"host": host, "owning_runs": runs}),
                )
            })
            .collect();
        this.set_metadata(&writes);
        this
    }

    /// Write each `(ticket, key, value)` through the binary, in one process: one
    /// `task update-many`, every update `written`.
    fn set_metadata(&self, writes: &[(&str, &str, Value)]) {
        let updates: Vec<Value> = writes
            .iter()
            .map(|(id, key, value)| {
                json!({"item": format!("board:{id}"), "metadata": {*key: value}})
            })
            .collect();
        let output = self
            .sandbox
            .command()
            .args(["task", "update-many", "board", "--input", "-", "--json"])
            .write_stdin(json!({"schema_version": 1, "updates": updates}).to_string())
            .assert()
            .get_output()
            .clone();
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let answered: Value = serde_json::from_str(&stdout(&output)).expect("a JSON answer");
        for result in answered["results"].as_array().expect("results") {
            assert_eq!(result["outcome"], "written", "{answered:#}");
        }
    }

    /// Run one command to success, answering what it printed as JSON and every request the
    /// board was sent for it.
    fn run(&self, arguments: &[&str]) -> (Value, Vec<(String, Value)>) {
        let before = self.board.served_count();
        let output = self
            .sandbox
            .command()
            .args(arguments)
            .assert()
            .get_output()
            .clone();
        assert_eq!(
            output.status.code(),
            Some(0),
            "`onetaskgraph {}` failed\n{}",
            arguments.join(" "),
            stderr(&output)
        );
        (
            serde_json::from_str(&stdout(&output)).expect("a JSON answer"),
            self.board.served_since(before),
        )
    }

    /// What `item`'s `projected` answer should be: each field's text on the board now.
    fn projected(&self, id: &str) -> Value {
        let runs = self.board.text_of(id, "Owning runs");
        let shortened = runs
            .as_deref()
            .is_some_and(|text| text.contains("more lines in this item's metadata"));
        json!([
            {"key": "orchestrator.follow-up", "path": ["host"],
             "text": self.board.text_of(id, "Host"), "shortened": false},
            {"key": "orchestrator.follow-up", "path": ["owning_runs"],
             "text": runs, "shortened": shortened},
        ])
    }
}

/// The board ids an answer's `items[].id` or `tasks[].item` name, in order.
fn ids(listed: &[Value], at: &str) -> Vec<String> {
    listed
        .iter()
        .map(|entry| {
            entry[at]
                .as_str()
                .and_then(|id| id.strip_prefix("board:"))
                .expect("a board id")
                .to_owned()
        })
        .collect()
}

#[test]
fn a_task_list_narrowed_by_a_projected_field_keeps_what_the_field_holds_now() {
    let board = Board::new();
    // The field `F-1` holds is the projection of its long run list, shortened past the limit.
    let runs = board
        .board
        .text_of("F-1", "Owning runs")
        .expect("F-1's runs");
    assert!(
        runs.ends_with("more lines in this item's metadata"),
        "{runs}"
    );

    let (listed, served) = board.run(&[
        "task",
        "list",
        "--source",
        "board",
        "--projected",
        NARROWING,
        "--json",
    ]);
    let items = listed["items"].as_array().expect("items");
    let mut kept = ids(items, "id");
    kept.sort();
    assert_eq!(kept, KEPT, "{listed:#}");
    for item in items {
        let id = item["id"].as_str().unwrap().strip_prefix("board:").unwrap();
        assert_eq!(item["projected"], board.projected(id), "{item:#}");
    }
    let f1 = items.iter().find(|item| item["id"] == "board:F-1").unwrap();
    assert_eq!(f1["projected"][1]["shortened"], true, "{f1:#}");
    // The stored metadata still names the other host: the field is what was matched.
    assert_eq!(
        f1["item"]["metadata"]["orchestrator.follow-up"]["host"], OTHER,
        "{f1:#}"
    );

    // The board's own field filter and its `no:` bucket, and nothing after them.
    let filters: Vec<&str> = served
        .iter()
        .map(|(query, variables)| {
            assert_eq!(query, graphql::FIELD_ITEMS, "only the field-filtered reads");
            variables["filter"].as_str().expect("a filter")
        })
        .collect();
    assert_eq!(filters, ["host:\"lima-hp\"", "no:host"], "{served:#?}");
}

#[test]
fn comments_since_narrowed_by_a_projected_field_answers_the_tickets_the_field_names_now() {
    let board = Board::new();
    let since = board.board.now();
    board.board.pass_time(1);
    for id in TICKETS {
        board
            .board
            .add_comment(id, &format!("A person's question on {id}."));
    }
    board.board.pass_time(1);
    board.board.add_comment("F-1", "And a second one.");

    let (answer, served) = board.run(&[
        "task",
        "comments",
        "board",
        "--since",
        &since,
        "--projected",
        NARROWING,
        "--json",
    ]);
    assert_eq!(answer["schema_version"], 2, "{answer:#}");
    let comments = answer["comments"].as_array().expect("comments");
    let mut commented = ids(comments, "item");
    commented.dedup();
    let mut distinct = commented.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct, KEPT, "{answer:#}");
    assert_eq!(comments.len(), 4, "{answer:#}");
    // Every commented ticket once, in first-comment order, as the listing read it.
    let tasks = answer["tasks"].as_array().expect("tasks");
    let mut first_order: Vec<String> = Vec::new();
    for id in ids(comments, "item") {
        if !first_order.contains(&id) {
            first_order.push(id);
        }
    }
    assert_eq!(ids(tasks, "item"), first_order, "{answer:#}");
    for task in tasks {
        let id = task["item"]
            .as_str()
            .unwrap()
            .strip_prefix("board:")
            .unwrap();
        assert_eq!(task["projected"], board.projected(id), "{task:#}");
        assert_eq!(task["task"]["id"], id, "{task:#}");
        assert!(task["task"]["version"].is_string(), "{task:#}");
    }

    // Candidates come from the issue search over every state, never the board's own
    // `updated:` filter, and no item is read again after the listing's own reads.
    for (query, variables) in &served {
        assert_ne!(query, graphql::FIELD_ITEMS, "{variables:#}");
        assert!(
            !variables["filter"]
                .as_str()
                .is_some_and(|filter| filter.contains("updated:")),
            "{variables:#}"
        );
    }
    // After its search the listing confirms its candidates' comments in one batched read of the
    // kept tickets alone, and that read is the answer: no ticket is read a second time.
    let last_search = served
        .iter()
        .rposition(|(query, _)| query.contains("search(query:$"))
        .expect("the comment-activity search");
    let after = &served[last_search + 1..];
    assert_eq!(after.len(), 1, "one confirmation read: {after:#?}");
    let (query, variables) = &after[0];
    assert!(query.contains("comments(first:$first)"), "{query}");
    let mut confirmed: Vec<&str> = variables
        .as_object()
        .expect("variables")
        .iter()
        .filter(|(name, _)| name.starts_with("id"))
        .filter_map(|(_, id)| id.as_str())
        .collect();
    confirmed.sort();
    confirmed.dedup();
    assert_eq!(confirmed, KEPT, "{variables:#}");
    let detail_reads = served
        .iter()
        .filter(|(query, _)| query.contains("comments(first:$first)"))
        .count();
    assert_eq!(detail_reads, 1, "{served:#?}");

    // A comment whose last change equals the instant exactly is answered, with its ticket.
    let exactly = comments
        .iter()
        .find(|comment| comment["body"].as_str().unwrap().trim_end() == "And a second one.")
        .and_then(|comment| comment["updated_at"].as_str())
        .expect("the second comment's last change")
        .to_owned();
    let (answer, _) = board.run(&[
        "task",
        "comments",
        "board",
        "--since",
        &exactly,
        "--projected",
        NARROWING,
        "--json",
    ]);
    let bodies: Vec<&str> = answer["comments"]
        .as_array()
        .expect("comments")
        .iter()
        .map(|comment| comment["body"].as_str().expect("a body").trim_end())
        .collect();
    assert_eq!(bodies, ["And a second one."], "{answer:#}");
    assert_eq!(ids(answer["tasks"].as_array().unwrap(), "item"), ["F-1"]);
}

impl Board {
    /// Run one command expected to fail, answering its exit code and its standard error.
    fn refused(&self, arguments: &[&str]) -> (Option<i32>, String) {
        let output = self
            .sandbox
            .command()
            .args(arguments)
            .assert()
            .get_output()
            .clone();
        (output.status.code(), stderr(&output))
    }
}

#[test]
fn a_projected_match_on_a_list_location_is_refused_and_one_a_filter_cannot_spell_reads_the_board() {
    let board = Board::new();

    // `Owning runs` projects an array: one value names no one of its lines, so it is refused,
    // naming the location, and the command exits non-zero.
    let (code, said) = board.refused(&[
        "task",
        "list",
        "--source",
        "board",
        "--projected",
        "orchestrator.follow-up/owning_runs=run-F-2",
        "--json",
    ]);
    assert_ne!(code, Some(0), "{said}");
    assert!(
        said.contains("orchestrator.follow-up") && said.contains("owning_runs"),
        "the refusal names the location: {said}"
    );
    // So does the comments listing, which decides the match over its candidates in process.
    let since = board.board.now();
    board.board.pass_time(1);
    board
        .board
        .add_comment("F-2", "A person's question on F-2.");
    let (code, said) = board.refused(&[
        "task",
        "comments",
        "board",
        "--since",
        &since,
        "--projected",
        "orchestrator.follow-up/owning_runs=run-F-2",
        "--json",
    ]);
    assert_ne!(code, Some(0), "{said}");
    assert!(
        said.contains("orchestrator.follow-up") && said.contains("owning_runs"),
        "the refusal names the location: {said}"
    );

    // A value the board's filter cannot spell — a quote — is answered from the whole board and
    // confirmed exactly, so the one ticket whose field holds it is kept.
    let quoted = "say \"hi\"";
    board.board.set_text_of("F-3", "Host", Some(quoted));
    let narrowing = format!("orchestrator.follow-up/host={quoted}");
    let (listed, served) = board.run(&[
        "task",
        "list",
        "--source",
        "board",
        "--projected",
        &narrowing,
        "--json",
    ]);
    assert_eq!(
        ids(listed["items"].as_array().expect("items"), "id"),
        ["F-3"],
        "{listed:#}"
    );
    assert!(
        served
            .iter()
            .all(|(query, _)| query != graphql::FIELD_ITEMS),
        "no field-filtered read for a value the filter cannot spell: {served:#?}"
    );

    // A match the board projects and one it does not, together: the board's field narrows, the
    // stored metadata of the rest, and only a ticket holding both is kept.
    board.set_metadata(&[
        ("F-4", "orchestrator.team", json!("red")),
        ("F-5", "orchestrator.team", json!("red")),
        ("F-2", "orchestrator.team", json!("red")),
    ]);
    // A field a person cleared answers `null` text, not shortened.
    board.board.set_text_of("F-5", "Owning runs", None);
    let (both, _) = board.run(&[
        "task",
        "list",
        "--source",
        "board",
        "--projected",
        NARROWING,
        "--projected",
        "orchestrator.team=red",
        "--json",
    ]);
    let items = both["items"].as_array().expect("items");
    let mut kept = ids(items, "id");
    kept.sort();
    assert_eq!(kept, ["F-4", "F-5"], "{both:#}");
    let f5 = items.iter().find(|item| item["id"] == "board:F-5").unwrap();
    assert_eq!(
        f5["projected"][1],
        json!({"key": "orchestrator.follow-up", "path": ["owning_runs"],
               "text": null, "shortened": false}),
        "{f5:#}"
    );
    assert_eq!(
        both["plan"]["per_source"][0]["pushed_down"],
        json!(["projected"]),
        "{both:#}"
    );
}

#[test]
fn a_hand_edited_slot_holding_a_mixed_array_or_object_at_a_projected_location_is_refused() {
    let board = Board::new();
    // A person edits each slot on GitHub so `owning_runs` holds a value no projection could have
    // written — an array with a number in it on `F-2`, an object with one on `F-3` — while each
    // board field still reads the single run the binary projected there.
    for (id, runs) in [
        ("F-2", json!(["run-F-2", 7])),
        ("F-3", json!({"nightly": 7})),
    ] {
        board.board.set_metadata(
            id,
            "orchestrator.follow-up",
            json!({"host": HOST, "owning_runs": runs}),
        );
        let narrowing = format!("orchestrator.follow-up/owning_runs=run-{id}");
        let since = board.board.now();
        board.board.pass_time(1);
        board
            .board
            .add_comment(id, &format!("A person's question on {id}."));
        for arguments in [
            vec!["task", "list", "--source", "board"],
            vec!["task", "comments", "board", "--since", since.as_str()],
        ] {
            let mut arguments = arguments;
            arguments.extend(["--projected", narrowing.as_str(), "--json"]);
            let (code, said) = board.refused(&arguments);
            assert_ne!(
                code,
                Some(0),
                "{id}: `{}` answered\n{said}",
                arguments.join(" ")
            );
            assert!(
                said.contains("orchestrator.follow-up") && said.contains("owning_runs"),
                "{id}: the refusal names the location: {said}"
            );
        }
    }
}

#[test]
fn two_projected_fields_must_both_hold_and_an_object_projection_is_refused() {
    // Every ticket's `owning_runs` a single string, but that of `F-5` — on the other host, so no
    // narrowing to this one reads it — a list whose last line does not fit, so its field ends
    // in the singular "1 more line" marker.
    let long = vec!["x".repeat(900), "y".repeat(200)];
    let board = Board::holding(
        false,
        &[
            ("F-1", OTHER, json!("run-F-1")),
            ("F-2", HOST, json!("run-F-2")),
            ("F-3", HOST, json!("run-F-3")),
            ("F-4", HOST, json!("run-F-4")),
            ("F-5", OTHER, json!(long)),
        ],
    );
    let shortened = board
        .board
        .text_of("F-5", "Owning runs")
        .expect("F-5's runs");
    assert!(
        shortened.ends_with("\u{2026} 1 more line in this item's metadata"),
        "{shortened}"
    );

    // Both native fields together: `F-2` and `F-3` hold this host but other runs.
    let (listed, served) = board.run(&[
        "task",
        "list",
        "--source",
        "board",
        "--projected",
        NARROWING,
        "--projected",
        "orchestrator.follow-up/owning_runs=run-F-4",
        "--json",
    ]);
    let items = listed["items"].as_array().expect("items");
    assert_eq!(ids(items, "id"), ["F-4"], "{listed:#}");
    assert_eq!(items[0]["projected"], board.projected("F-4"), "{listed:#}");
    assert!(
        served
            .iter()
            .all(|(query, _)| query == graphql::FIELD_ITEMS),
        "{served:#?}"
    );
    // The singular marker reads as shortened too.
    let (mine, _) = board.run(&[
        "task",
        "list",
        "--source",
        "board",
        "--projected",
        "orchestrator.follow-up/host=shulgin",
        "--json",
    ]);
    let f5 = mine["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["id"] == "board:F-5")
        .expect("F-5");
    assert_eq!(f5["projected"][1]["shortened"], true, "{f5:#}");

    // An object at a projected location is several lines, and refused naming the location.
    board.run(&[
        "task",
        "metadata",
        "set",
        "board:F-2",
        "orchestrator.follow-up",
        &json!({"host": HOST, "owning_runs": {"nightly": "run-F-2"}}).to_string(),
        "--json",
    ]);
    let text = board
        .board
        .text_of("F-2", "Owning runs")
        .expect("F-2's runs");
    let narrowing = format!("orchestrator.follow-up/owning_runs={text}");
    let (code, said) = board.refused(&[
        "task",
        "list",
        "--source",
        "board",
        "--projected",
        &narrowing,
        "--json",
    ]);
    assert_ne!(code, Some(0), "{said}");
    assert!(
        said.contains("orchestrator.follow-up") && said.contains("owning_runs"),
        "the refusal names the location: {said}"
    );
}

#[test]
fn a_projected_match_narrows_a_listing_by_project_and_one_by_origin() {
    let board = Board::new();
    // The same three tickets filed under one project: `F-1` and `F-4` hold this host in the
    // field, `F-2` was edited away from it.
    let (created, _) = board.run(&[
        "project",
        "create",
        "board",
        "--id",
        "P-9",
        "--title",
        "Follow-ups",
        "--json",
    ]);
    let project = created["items"][0]["id"]
        .as_str()
        .or_else(|| created["id"].as_str())
        .unwrap_or_else(|| panic!("the project was created: {created:#}"))
        .to_owned();
    let native = project
        .strip_prefix("board:")
        .expect("a board id")
        .to_owned();
    for id in ORIGINATED {
        board.board.file_under(id, Some(&native));
    }
    for selector in [
        vec!["--project", project.as_str()],
        vec!["--origin", ORIGIN],
    ] {
        let mut arguments = vec!["task", "list", "--source", "board"];
        arguments.extend(&selector);
        arguments.extend(["--projected", NARROWING, "--json"]);
        let (listed, _) = board.run(&arguments);
        let items = listed["items"].as_array().expect("items");
        let mut kept = ids(items, "id");
        kept.sort();
        assert_eq!(kept, ["F-1", "F-4"], "{selector:?}: {listed:#}");
        for item in items {
            let id = item["id"].as_str().unwrap().strip_prefix("board:").unwrap();
            assert_eq!(item["projected"], board.projected(id), "{item:#}");
        }
    }
}

impl Board {
    /// The configured engine the binary would build, linked as a long-lived caller.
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
}

/// The board ids a linked engine's projected listing to this host keeps, sorted.
fn listed_by(runtime: &tokio::runtime::Runtime, engine: &onetaskgraph_core::Engine) -> Vec<String> {
    let request = onetaskgraph_core::TaskRequest {
        sources: vec![onetaskgraph_plugin_api::SourceName::new("board").expect("a name")],
        filters: onetaskgraph_core::Filters::default(),
        project: onetaskgraph_core::ProjectSelector::Any,
        priorities: Vec::new(),
        commented_since: None,
        metadata: Vec::new(),
        origin: None,
        projected: vec![
            onetaskgraph_plugin_api::MetadataMatch::new(
                "orchestrator.follow-up",
                vec!["host".to_owned()],
                HOST,
            )
            .expect("a match"),
        ],
        include_members: false,
        paging: onetaskgraph_core::Paging {
            limit: std::num::NonZeroU32::new(50).expect("a page"),
            token: None,
        },
    };
    let mut kept: Vec<String> = runtime
        .block_on(engine.tasks_all(&request))
        .expect("listed")
        .items
        .into_iter()
        .map(|task| task.id.native.0)
        .collect();
    kept.sort();
    kept
}

#[test]
fn a_projected_listing_in_the_process_that_wrote_a_field_answers_what_it_wrote() {
    let board = Board::new();
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let engine = board.engine();
    // This process writes F-2's follow-up record, moving its `Host` field back to this host;
    // the board's read then lags behind, still naming the other host, as a read of an item
    // written moments ago can.
    runtime
        .block_on(engine.set_task_metadata(
            &onetaskgraph_core::GlobalId {
                source: onetaskgraph_plugin_api::SourceName::new("board").expect("a name"),
                native: onetaskgraph_plugin_api::NativeId("F-2".to_owned()),
            },
            &onetaskgraph_plugin_api::MetadataKey::new("orchestrator.follow-up").expect("a key"),
            &json!({"host": HOST, "owning_runs": ["run-F-2", "run-F-2-again"]}),
        ))
        .expect("written");
    assert_eq!(board.board.text_of("F-2", "Host").as_deref(), Some(HOST));
    board.board.set_text_of("F-2", "Host", Some(OTHER));

    assert_eq!(
        listed_by(&runtime, &engine),
        ["F-1", "F-2", "F-4", "F-5"],
        "the writing process answers its own write over the lagging read"
    );
    assert_eq!(
        listed_by(&runtime, &board.engine()),
        ["F-1", "F-4", "F-5"],
        "another process answers what the board reads"
    );
}

/// A board draft on the same board, its `Host` field set by hand.
fn draft(id: &str) -> Value {
    json!({"item":format!("ITEM-{id}"),"id":id,"type":"DraftIssue","title":format!("Draft {id}"),
        "body":"a draft","state":"OPEN","reason":null,"parent":null,"repo":null,
        "status":"Todo","origin":"","labels":[]})
}

#[test]
fn a_cached_board_walked_page_by_page_answers_its_drafts_and_a_value_holding_a_line_break() {
    let board = Board::build(true);
    board.board.add_items(vec![draft("DR-1"), draft("DR-2")]);
    board.board.set_text_of("DR-1", "Host", Some(HOST));
    board.board.set_text_of("DR-2", "Host", Some(OTHER));

    // Every page of the listing, one item a page: the field's two filtered reads are made once
    // for the command and every later page answered from them.
    let (listed, served) = board.run(&[
        "task",
        "list",
        "--source",
        "board",
        "--projected",
        NARROWING,
        "--all",
        "--limit",
        "1",
        "--json",
    ]);
    let items = listed["items"].as_array().expect("items");
    let mut kept = ids(items, "id");
    kept.sort();
    assert_eq!(kept, ["DR-1", "F-1", "F-4", "F-5"], "{listed:#}");
    for item in items {
        let id = item["id"].as_str().unwrap().strip_prefix("board:").unwrap();
        assert_eq!(item["projected"], board.projected(id), "{item:#}");
    }
    let filtered = served
        .iter()
        .filter(|(query, _)| query == graphql::FIELD_ITEMS)
        .count();
    assert_eq!(filtered, 2, "{served:#?}");

    // A value holding a line break, which the board's filter cannot spell either, is answered
    // from the whole board and confirmed exactly.
    let broken = "lima-hp\nshulgin";
    board.board.set_text_of("F-3", "Host", Some(broken));
    let narrowing = format!("orchestrator.follow-up/host={broken}");
    let (listed, served) = board.run(&[
        "task",
        "list",
        "--source",
        "board",
        "--projected",
        &narrowing,
        "--json",
    ]);
    assert_eq!(
        ids(listed["items"].as_array().expect("items"), "id"),
        ["F-3"],
        "{listed:#}"
    );
    assert!(
        served
            .iter()
            .all(|(query, _)| query != graphql::FIELD_ITEMS),
        "{served:#?}"
    );
}
