//! The batched store calls on a Linear team, through the binary against the loopback Linear, each
//! held to what it answers and to the requests the loopback was sent: `task find` answered in one
//! aliased search per round of pages, a page Linear refuses ending that search alone; held copies,
//! comments and multi-field updates written each on its own terms, in one aliased request each,
//! with exactly the item Linear refuses sent alone; a project's tasks created in one request and
//! an unchanged re-copy of it reading no item on its own; a settlement held to a version a cache
//! holds sent as one request; and the team's vocabulary read once for two source instances.

use std::path::PathBuf;

use onetaskgraph_core::{ConfiguredSource, Engine, GlobalId, ResolvedSource};
use onetaskgraph_plugin_api::{SourceName, SourcePlugin as _, TaskUpdate};
use serde_json::{Value, json};

use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{LinearWorkspace, document, linear_workspace};

/// One issue held before anything runs.
fn issue(id: &str, title: &str, status: (&str, &str), extra: Value) -> Value {
    let mut issue = json!({"id": id, "title": title, "content": format!("The body of {id}."),
        "status": {"category": status.0, "name": status.1}, "labels": []});
    for (key, value) in extra.as_object().into_iter().flatten() {
        issue[key] = value.clone();
    }
    issue
}

fn todo() -> (&'static str, &'static str) {
    ("todo", "Todo")
}

struct Team {
    sandbox: Sandbox,
    workspace: LinearWorkspace,
    notes: PathBuf,
    batches: PathBuf,
}

/// What one command printed and how it exited, and what the loopback was sent while it ran.
struct Ran {
    code: Option<i32>,
    json: Value,
    sent: Vec<(String, Value)>,
}

impl Team {
    fn holding(tasks: Vec<Value>, cache: bool) -> Self {
        let sandbox = Sandbox::new();
        let held = json!({"tasks": tasks, "projects": [], "documents": [], "labels": [],
                          "task_dependencies": [], "project_dependencies": []});
        let (config, workspace) = linear_workspace(&sandbox, held);
        let notes = sandbox.subdirectory("notes");
        std::fs::create_dir_all(notes.join("tasks")).expect("the tasks folder");
        std::fs::create_dir_all(notes.join("projects")).expect("the projects folder");
        let mut team = json!({"plugin": "linear", "config": config});
        if cache {
            team["cache"] = json!({"enabled": true, "dir": sandbox.subdirectory("cache")});
        }
        let mut configuration: Value = serde_json::from_str(&document(&json!({
            "team": team,
            "notes": {"plugin": "local-md", "config": {"root": notes}},
        })))
        .expect("a configuration document");
        configuration["page_size"] = json!(2);
        sandbox.project_document(&configuration.to_string());
        let batches = sandbox.subdirectory("batches");
        Self {
            sandbox,
            workspace,
            notes,
            batches,
        }
    }

    fn run(&self, arguments: &[&str]) -> Ran {
        let mark = self.workspace.served_count();
        let output = self
            .sandbox
            .command()
            .args(arguments)
            .arg("--json")
            .write_stdin("")
            .assert()
            .get_output()
            .clone();
        let json = serde_json::from_str(&stdout(&output)).unwrap_or_else(|error| {
            panic!(
                "`onetaskgraph {}` wrote no JSON ({error}):\n{}{}",
                arguments.join(" "),
                stdout(&output),
                stderr(&output)
            )
        });
        Ran {
            code: output.status.code(),
            json,
            sent: self.workspace.served_since(mark),
        }
    }

    fn ok(&self, arguments: &[&str]) -> Ran {
        let ran = self.run(arguments);
        assert_eq!(ran.code, Some(0), "`{}`: {}", arguments.join(" "), ran.json);
        ran
    }

    fn batch(&self, name: &str, document: &Value) -> String {
        let path = self.batches.join(name);
        std::fs::write(&path, document.to_string()).expect("a batch");
        path.to_str().expect("a UTF-8 path").to_owned()
    }

    fn version(&self, id: &str) -> String {
        self.ok(&["task", "show", id]).json["items"][0]["item"]["version"]
            .as_str()
            .expect("a version")
            .to_owned()
    }

    fn task(&self, id: &str) -> Value {
        self.ok(&["task", "show", id]).json["items"][0]["item"].clone()
    }

    fn note(&self, id: &str, front: &str, body: &str) {
        std::fs::write(
            self.notes.join("tasks").join(format!("{id}.md")),
            format!("---\n{front}---\n{body}"),
        )
        .expect("a task file");
    }
}

/// How many of `sent` are write requests — a batched one counted once, however many aliases it holds.
fn mutations(sent: &[(String, Value)]) -> usize {
    sent.iter()
        .filter(|(query, _)| query.trim_start().starts_with("mutation"))
        .count()
}

/// The ids of a find answer's items, in order.
fn found(answer: &Value) -> Vec<String> {
    answer["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_str().expect("an id").to_owned())
        .collect()
}

fn searches() -> Vec<Value> {
    let mut tasks = Vec::new();
    for (at, letter) in ["A", "B", "C"].iter().enumerate() {
        let status = if at == 2 { ("done", "Shipped") } else { todo() };
        tasks.push(issue(
            &format!("W-{at}"),
            &format!("Widget {letter}"),
            status,
            json!({}),
        ));
        tasks.push(issue(
            &format!("M-{at}"),
            &format!("Gadget {letter}"),
            todo(),
            json!({"metadata": {"team.kind": "alpha"}}),
        ));
        tasks.push(issue(
            &format!("O-{at}"),
            &format!("Copied {letter}"),
            todo(),
            json!({"metadata": {"onetaskgraph.origin": "notes:src"}}),
        ));
    }
    for at in 0..10 {
        tasks.push(issue(
            &format!("F-{at}"),
            &format!("Other {at}"),
            todo(),
            json!({}),
        ));
    }
    tasks
}

fn five_queries() -> Value {
    json!({"schema_version": 1, "queries": [
        {"key": "by-text", "text": "Widget", "in": "title"},
        {"key": "by-metadata", "metadata": {"team.kind": "alpha"}},
        {"key": "by-origin", "origin": "notes:src"},
        {"key": "by-text-and-status", "text": "Widget", "status": ["done"]},
        {"key": "matching-nothing", "text": "nothing holds this"},
    ]})
}

#[test]
fn five_searches_are_answered_together_one_request_per_round_of_pages() {
    for cache in [false, true] {
        let team = Team::holding(searches(), cache);
        let queries = team.batch("find.json", &five_queries());
        let ran = team.ok(&["task", "find", "team", "--queries", &queries]);
        let answers = ran.json["answers"].as_array().expect("answers");
        let by_key = |key: &str| {
            answers
                .iter()
                .find(|answer| answer["key"] == key)
                .unwrap_or_else(|| panic!("{key} is answered: {}", ran.json))
        };
        let mut expected = [
            ("by-text", vec!["team:W-0", "team:W-1", "team:W-2"]),
            ("by-metadata", vec!["team:M-0", "team:M-1", "team:M-2"]),
            ("by-origin", vec!["team:O-0", "team:O-1", "team:O-2"]),
            ("by-text-and-status", vec!["team:W-2"]),
            ("matching-nothing", vec![]),
        ];
        for (key, ids) in &mut expected {
            let answer = by_key(key);
            let mut held = found(answer);
            held.sort();
            ids.sort_unstable();
            assert_eq!(held, *ids, "{key}: {answer}");
            assert_eq!(answer["complete"], true, "{answer}");
            assert_eq!(answer["reason"], Value::Null, "{answer}");
        }
        // Three of the searches hold more than a page of two: two rounds, each one request carrying
        // every search still walking — never one request per search.
        let searched: Vec<&(String, Value)> = ran
            .sent
            .iter()
            .filter(|(query, _)| query.contains("issues("))
            .collect();
        assert_eq!(searched.len(), 2, "one request per round: {searched:#?}");
        assert_eq!(
            onetaskgraph_linear::graphql::unaliased(&searched[0].0).map(|(_, count)| count),
            Some(5),
            "the first round carries all five"
        );
    }
}

#[test]
fn searches_linear_would_be_sent_alike_are_sent_once_and_each_answers_as_it_does_alone() {
    for cache in [false, true] {
        let team = Team::holding(searches(), cache);
        let queries = [
            json!({"key": "first", "metadata": {"team.kind": "alpha"}}),
            json!({"key": "again", "metadata": {"team.kind": "alpha"}}),
            json!({"key": "by-origin", "origin": "notes:src"}),
            json!({"key": "once-more", "metadata": {"team.kind": "alpha"}}),
            json!({"key": "nothing", "text": "nothing holds this"}),
        ];
        let find = |queries: &[Value]| {
            let batch = team.batch(
                "find.json",
                &json!({"schema_version": 1, "queries": queries}),
            );
            team.ok(&["task", "find", "team", "--queries", &batch])
        };
        let together = find(&queries);
        let asked: Vec<usize> = together
            .sent
            .iter()
            .filter(|(query, _)| query.contains("issues("))
            .map(|(query, _)| {
                onetaskgraph_linear::graphql::unaliased(query).map_or(1, |(_, count)| count)
            })
            .collect();
        assert_eq!(
            asked,
            [3, 2],
            "cache {cache}: three searches, then the two with more, each sent once a round"
        );
        for (query, answer) in queries
            .iter()
            .zip(together.json["answers"].as_array().expect("answers"))
        {
            let alone = find(std::slice::from_ref(query));
            assert_eq!(*answer, alone.json["answers"][0], "cache {cache}: {query}");
        }
    }
}

#[test]
fn more_searches_than_one_request_holds_are_sent_in_as_few_as_hold_them() {
    let team = Team::holding(searches(), true);
    let queries: Vec<Value> = (0..120)
        .map(|n| json!({"key": format!("q-{n}"), "metadata": {"team.ticket": format!("t-{n}")}}))
        .collect();
    let batch = team.batch(
        "find.json",
        &json!({"schema_version": 1, "queries": queries}),
    );
    let ran = team.ok(&["task", "find", "team", "--queries", &batch]);
    assert_eq!(ran.json["answers"].as_array().map(Vec::len), Some(120));
    let held: Vec<usize> = ran
        .sent
        .iter()
        .map(|(query, _)| {
            onetaskgraph_linear::graphql::unaliased(query).map_or(1, |(_, count)| count)
        })
        .collect();
    assert_eq!(held, [50, 50, 20], "no request holds more than Linear runs");
}

#[test]
fn more_tickets_than_one_request_holds_are_each_read_and_each_updated() {
    for cache in [false, true] {
        let tickets: Vec<Value> = (0..120)
            .map(|n| issue(&format!("N-{n}"), &format!("Ticket {n}"), todo(), json!({})))
            .collect();
        let team = Team::holding(tickets, cache);
        let ids: Vec<String> = (0..120).map(|n| format!("team:N-{n}")).collect();
        let held = |ran: &Ran| -> Vec<usize> {
            ran.sent
                .iter()
                .filter(|(query, _)| query.contains("issue(id:"))
                .map(|(query, _)| {
                    onetaskgraph_linear::graphql::unaliased(query).map_or(1, |(_, count)| count)
                })
                .collect()
        };

        // Each with its comments, in the order asked.
        let mut show = vec!["task", "show-many"];
        show.extend(ids.iter().map(String::as_str));
        let shown = team.ok(&show);
        assert_eq!(held(&shown), [50, 50, 20], "cache {cache}");
        let titles: Vec<&Value> = shown.json["details"]
            .as_array()
            .expect("details")
            .iter()
            .map(|detail| {
                assert_eq!(detail["comments"], json!([]), "{detail}");
                &detail["items"][0]["item"]["title"]
            })
            .collect();
        let expected: Vec<String> = (0..120).map(|n| format!("Ticket {n}")).collect();
        assert_eq!(titles, expected.iter().collect::<Vec<_>>(), "cache {cache}");

        // And each read before it is updated, one that is not there failing alone.
        let mut updates: Vec<Value> = ids
            .iter()
            .take(119)
            .map(|id| json!({"item": id, "priority": "high"}))
            .collect();
        updates.insert(70, json!({"item": "team:N-900", "priority": "high"}));
        let batch = team.batch(
            "updates.json",
            &json!({"schema_version": 1, "updates": updates}),
        );
        let ran = team.run(&["task", "update-many", "team", "--input", &batch]);
        let results = ran.json["results"].as_array().expect("results");
        for (update, result) in updates.iter().zip(results) {
            let missing = update["item"] == "team:N-900";
            let outcome = if missing { "error" } else { "written" };
            assert_eq!(result["item"], update["item"]);
            assert_eq!(result["outcome"], outcome, "cache {cache}: {result}");
        }
        assert_eq!(results.len(), 120);
        assert!(
            held(&ran).iter().all(|count| *count <= 50),
            "cache {cache}: {:?}",
            held(&ran)
        );
    }
}

/// Every file under `directory`, by its path there, as JSON.
fn kept(directory: &std::path::Path) -> std::collections::BTreeMap<String, Value> {
    fn walk(
        root: &std::path::Path,
        at: &std::path::Path,
        into: &mut std::collections::BTreeMap<String, Value>,
    ) {
        for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, into);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                let name = path.strip_prefix(root).expect("inside").to_string_lossy();
                let text = std::fs::read_to_string(&path).expect("an entry");
                into.insert(
                    name.replace('\\', "/"),
                    serde_json::from_str(&text).expect("an entry is JSON"),
                );
            }
        }
    }
    let mut files = std::collections::BTreeMap::new();
    walk(directory, directory, &mut files);
    files
}

#[test]
fn what_batched_reads_leave_in_the_cache_is_what_single_reads_leave() {
    let team = Team::holding(searches(), true);
    let queries = team.batch("find.json", &five_queries());
    let ids = ["team:W-0", "team:M-1", "team:O-2"];
    let into = |name: &str| team.sandbox.subdirectory(name);
    let set = |directory: &std::path::Path| {
        format!("sources.team.cache.dir={}", directory.to_string_lossy())
    };

    let (together, alone) = (into("together"), into("alone"));
    let setting = set(&together);
    team.ok(&[
        "--set",
        &setting,
        "task",
        "find",
        "team",
        "--queries",
        &queries,
    ]);
    assert!(kept(&together).is_empty(), "a search fills no entry");
    let ran = team.ok(&[
        "--set",
        &setting,
        "task",
        "show-many",
        ids[0],
        ids[1],
        ids[2],
    ]);
    assert_eq!(ran.sent.len(), 1, "read together: {:?}", ran.sent);

    let setting = set(&alone);
    for (at, id) in ids.iter().enumerate() {
        let shown = team.ok(&["--set", &setting, "task", "show", id]);
        assert_eq!(
            shown.json["items"], ran.json["details"][at]["items"],
            "{id} reads alike either way"
        );
    }
    let (together, alone) = (kept(&together), kept(&alone));
    assert_eq!(together.len(), ids.len(), "{:?}", together.keys());
    assert_eq!(together, alone);

    // And each is served to a read pinned at the version it holds.
    let version = ran.json["details"][0]["items"][0]["item"]["version"]
        .as_str()
        .expect("a version");
    let setting = set(&team.sandbox.subdirectory("together"));
    let pinned = team.ok(&["--set", &setting, "task", "show", ids[0], "--pin", version]);
    assert!(pinned.sent.is_empty(), "{:?}", pinned.sent);
}

#[test]
fn a_search_narrowed_by_nothing_is_refused_by_its_key_reading_nothing() {
    let team = Team::holding(searches(), false);
    let queries = team.batch(
        "find.json",
        &json!({"schema_version": 1, "queries": [
            {"key": "fine", "text": "Widget"},
            {"key": "everything", "status": ["todo"]},
        ]}),
    );
    let ran = team.run(&["task", "find", "team", "--queries", &queries]);
    assert_eq!(ran.code, Some(1), "{}", ran.json);
    assert_eq!(ran.json["failure"]["kind"], "unnarrowed-query");
    assert!(
        ran.json["failure"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("\"everything\"")),
        "{}",
        ran.json
    );
    assert!(ran.sent.is_empty(), "nothing is read: {:?}", ran.sent);
}

#[test]
fn a_refused_later_page_ends_that_search_alone() {
    for cache in [false, true] {
        let team = Team::holding(searches(), cache);
        // The plugin narrows by a metadata value as its spelling in the issue's slot.
        team.workspace.refuse_later_pages_of("alpha");
        let queries = team.batch("find.json", &five_queries());
        let ran = team.run(&["task", "find", "team", "--queries", &queries]);
        assert_eq!(ran.code, Some(4), "{}", ran.json);
        for answer in ran.json["answers"].as_array().expect("answers") {
            if answer["key"] == "by-metadata" {
                assert_eq!(answer["complete"], false, "{answer}");
                assert!(
                    answer["reason"]
                        .as_str()
                        .is_some_and(|reason| reason.contains("page 2")),
                    "the reason names the refused page: {answer}"
                );
                assert_eq!(found(answer).len(), 2, "the first page stands: {answer}");
            } else {
                assert_eq!(answer["complete"], true, "{answer}");
            }
        }
    }
}

#[test]
fn a_search_answering_a_cursor_it_already_followed_is_stopped_there_alone() {
    for cache in [false, true] {
        let team = Team::holding(searches(), cache);
        // Every later page of the metadata search answers the cursor it was asked from.
        team.workspace.stall_later_pages_of("alpha");
        let queries = team.batch("find.json", &five_queries());
        let ran = team.run(&["task", "find", "team", "--queries", &queries]);
        assert_eq!(ran.code, Some(4), "{}", ran.json);
        for answer in ran.json["answers"].as_array().expect("answers") {
            if answer["key"] == "by-metadata" {
                assert_eq!(answer["complete"], false, "{answer}");
                assert!(
                    answer["reason"]
                        .as_str()
                        .is_some_and(|reason| reason.contains("page 2")
                            && reason.contains("already followed")),
                    "the reason names the page and its repeated cursor: {answer}"
                );
                // Both pages' rows stand: the second's own rows were read, and only its cursor
                // was not followed.
                assert_eq!(found(answer).len(), 3, "both pages' rows stand: {answer}");
            } else {
                assert_eq!(answer["complete"], true, "{answer}");
            }
        }
    }
}

fn writable() -> Vec<Value> {
    (1..=4)
        .map(|at| {
            let priority = if at == 3 { "high" } else { "low" };
            issue(
                &format!("U-{at}"),
                &format!("Update {at}"),
                todo(),
                json!({"priority": priority}),
            )
        })
        .collect()
}

#[test]
fn held_comments_and_updates_are_written_each_on_its_own_terms_in_one_request_each() {
    let team = Team::holding(writable(), false);
    let versions: Vec<String> = (1..=4)
        .map(|at| team.version(&format!("team:U-{at}")))
        .collect();
    // Another writer moves U-2 after its version was read.
    team.workspace
        .retitle("tasks", "U-2", "Another writer's title");

    let comments = team.batch(
        "comments.json",
        &json!({"schema_version": 1, "comments": (1..=4).map(|at| json!({
            "item": format!("team:U-{at}"), "body": format!("A note on {at}."),
            "if_version": versions[at - 1]})).collect::<Vec<_>>()}),
    );
    let ran = team.run(&["task", "comment", "add-many", "team", "--input", &comments]);
    assert_eq!(ran.code, Some(4), "{}", ran.json);
    let results = ran.json["results"].as_array().expect("results");
    for (at, result) in results.iter().enumerate() {
        if at == 1 {
            assert_eq!(result["outcome"], "version-moved", "{result}");
            assert!(result["current_version"].is_string(), "{result}");
        } else {
            assert_eq!(result["outcome"], "written", "{result}");
            assert!(result["comment"]["id"].is_string(), "{result}");
        }
    }
    assert_eq!(
        mutations(&ran.sent),
        1,
        "the three comments go in one request: {:#?}",
        ran.sent
    );
    assert_eq!(ran.sent.len(), 2, "one read deciding every hold, one write");

    let versions: Vec<String> = (1..=4)
        .map(|at| team.version(&format!("team:U-{at}")))
        .collect();
    team.workspace
        .retitle("tasks", "U-2", "Another writer's title, again");
    let updates = team.batch(
        "updates.json",
        &json!({"schema_version": 1, "updates": (1..=4).map(|at| json!({
            "item": format!("team:U-{at}"), "if_version": versions[at - 1],
            "body": format!("New body {at}.\n"), "status": "in-progress",
            "priority": "urgent", "when_priority": ["low"],
            "metadata": {"team.state": format!("updated-{at}")}})).collect::<Vec<_>>()}),
    );
    let ran = team.run(&["task", "update-many", "team", "--input", &updates]);
    assert_eq!(ran.code, Some(4), "{}", ran.json);
    let outcomes: Vec<&str> = ran.json["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|result| result["outcome"].as_str().expect("an outcome"))
        .collect();
    assert_eq!(
        outcomes,
        ["written", "version-moved", "held", "written"],
        "{}",
        ran.json
    );
    assert_eq!(
        mutations(&ran.sent),
        1,
        "the two written updates go in one request: {:#?}",
        ran.sent
    );
    for at in [1, 4] {
        let task = team.task(&format!("team:U-{at}"));
        assert_eq!(task["content"], format!("New body {at}.\n"), "{task}");
        assert_eq!(task["status"]["category"], "in-progress", "{task}");
        assert_eq!(task["priority"], "urgent", "{task}");
        assert_eq!(task["metadata"]["team.state"], format!("updated-{at}"));
    }
    for at in [2, 3] {
        let task = team.task(&format!("team:U-{at}"));
        assert_eq!(task["content"], format!("The body of U-{at}."), "{task}");
        assert_eq!(task["status"]["category"], "todo", "{task}");
        assert!(task["metadata"].get("team.state").is_none(), "{task}");
    }
    assert_eq!(
        team.task("team:U-2")["title"],
        "Another writer's title, again",
        "the moved task is left as the other writer left it"
    );
}

#[test]
fn later_updates_of_one_issue_are_each_written_on_what_the_earlier_one_left() {
    let team = Team::holding(writable(), false);
    // U-1 is at `low` priority.
    let before = team.version("team:U-1");
    let updates = team.batch(
        "updates.json",
        &json!({"schema_version": 1, "updates": [
            {"item": "team:U-1", "if_version": before, "priority": "high",
             "metadata": {"team.first": true}},
            {"item": "team:U-2", "title": "Beside them"},
            // Held to the version the first update moved the issue past.
            {"item": "team:U-1", "if_version": before, "body": "Overwritten.\n"},
            // Guarded on the priority the first update replaced.
            {"item": "team:U-1", "priority": "urgent", "when_priority": ["low"]},
            // Guarded on the priority it now holds, and keeping the key the first one set.
            {"item": "team:U-1", "body": "Settled.\n", "when_priority": ["high"],
             "metadata": {"team.last": true}},
        ]}),
    );
    let ran = team.run(&["task", "update-many", "team", "--input", &updates]);
    assert_eq!(ran.code, Some(4), "{}", ran.json);
    let outcomes: Vec<&str> = ran.json["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|result| result["outcome"].as_str().expect("an outcome"))
        .collect();
    assert_eq!(
        outcomes,
        ["written", "written", "version-moved", "held", "written"],
        "{}",
        ran.json
    );
    let task = team.task("team:U-1");
    assert_eq!(task["content"], "Settled.\n", "{task}");
    assert_eq!(task["priority"], "high", "{task}");
    assert_eq!(task["metadata"]["team.first"], true, "{task}");
    assert_eq!(task["metadata"]["team.last"], true, "{task}");
    assert_eq!(team.task("team:U-2")["title"], "Beside them");
}

#[test]
fn a_guarded_update_writes_all_three_only_while_the_guard_holds() {
    let team = Team::holding(writable(), false);
    let body = team.batches.join("body.md");
    std::fs::write(&body, "Guarded body.\n").expect("a body");
    let path = body.to_str().expect("a path");
    let held = team.ok(&[
        "task",
        "update",
        "team:U-3",
        "--body-file",
        path,
        "--metadata",
        "team.guarded=true",
        "--priority",
        "urgent",
        "--when-priority",
        "low",
    ]);
    assert_eq!(held.json["guard"]["outcome"], "held", "{}", held.json);
    assert_eq!(mutations(&held.sent), 0);
    let task = team.task("team:U-3");
    assert_eq!(task["priority"], "high");
    assert!(task["metadata"].get("team.guarded").is_none());

    let written = team.ok(&[
        "task",
        "update",
        "team:U-1",
        "--body-file",
        path,
        "--metadata",
        "team.guarded=true",
        "--priority",
        "urgent",
        "--when-priority",
        "low",
    ]);
    assert_eq!(
        written.json["guard"]["outcome"], "written",
        "{}",
        written.json
    );
    let task = team.task("team:U-1");
    assert_eq!(task["content"], "Guarded body.\n");
    assert_eq!(task["priority"], "urgent");
    assert_eq!(task["metadata"]["team.guarded"], true);
}

#[test]
fn a_missing_item_and_a_refused_one_fail_alone_and_the_rest_are_written() {
    let team = Team::holding(writable(), false);
    team.workspace.refuse_writes_of("U-4");
    let updates = team.batch(
        "updates.json",
        &json!({"schema_version": 1, "updates": [
            {"item": "team:U-1", "title": "One"},
            {"item": "team:U-2", "title": "Two"},
            {"item": "team:NOPE", "title": "Nothing"},
            {"item": "team:U-3", "title": "Three"},
            {"item": "team:U-4", "title": "Four"},
        ]}),
    );
    let ran = team.run(&["task", "update-many", "team", "--input", &updates]);
    assert_eq!(ran.code, Some(4), "{}", ran.json);
    let results = ran.json["results"].as_array().expect("results");
    for (at, title) in [(0, "One"), (1, "Two"), (3, "Three")] {
        assert_eq!(results[at]["outcome"], "written", "{}", results[at]);
        let id = results[at]["item"].as_str().expect("an item");
        assert_eq!(team.task(id)["title"], title);
    }
    for at in [2, 4] {
        assert_eq!(results[at]["outcome"], "error", "{}", results[at]);
        let item = results[at]["item"].as_str().expect("an item");
        assert!(
            results[at]["reason"]
                .as_str()
                .is_some_and(|reason| reason.contains(item.trim_start_matches("team:"))),
            "the reason names {item}: {}",
            results[at]
        );
    }
    // Linear refuses the batch at U-4's alias, landing nothing: U-4 alone, the rest together.
    let writes: Vec<usize> = ran
        .sent
        .iter()
        .filter(|(query, _)| query.trim_start().starts_with("mutation"))
        .map(|(query, _)| {
            onetaskgraph_linear::graphql::unaliased(query).map_or(1, |(_, count)| count)
        })
        .collect();
    assert_eq!(writes, [4, 1, 3], "{:#?}", ran.sent);

    let comments = team.batch(
        "comments.json",
        &json!({"schema_version": 1, "comments": [
            {"item": "team:U-1", "body": "One."},
            {"item": "team:NOPE", "body": "Nothing."},
            {"item": "team:U-2", "body": "Two."},
            {"item": "team:U-3", "body": "Three."},
        ]}),
    );
    let ran = team.run(&["task", "comment", "add-many", "team", "--input", &comments]);
    assert_eq!(ran.code, Some(4), "{}", ran.json);
    let outcomes: Vec<&str> = ran.json["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|result| result["outcome"].as_str().expect("an outcome"))
        .collect();
    assert_eq!(outcomes, ["written", "error", "written", "written"]);
    assert!(
        ran.json["results"][1]["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("NOPE"))
    );
}

#[test]
fn held_copies_write_every_item_but_the_one_another_writer_moved() {
    let team = Team::holding(Vec::new(), false);
    for at in 1..=4 {
        team.note(
            &format!("C-{at}"),
            "title: Copied\nstatus: todo\n",
            &format!("First {at}.\n"),
        );
    }
    let first = team.ok(&[
        "task",
        "copy",
        "notes:C-1",
        "notes:C-2",
        "notes:C-3",
        "notes:C-4",
        "--to",
        "team",
    ]);
    let landed = |report: &Value, source: &str| -> (String, String) {
        let item = report["items"]
            .as_array()
            .expect("items")
            .iter()
            .find(|item| item["source"] == source)
            .unwrap_or_else(|| panic!("{source}: {report}"))
            .clone();
        (
            item["destination"]
                .as_str()
                .expect("a destination")
                .to_owned(),
            item["result"]["version"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        )
    };
    let (c1, v1) = landed(&first.json, "notes:C-1");
    let (c2, v2) = landed(&first.json, "notes:C-2");
    for at in 1..=4 {
        team.note(
            &format!("C-{at}"),
            "title: Copied\nstatus: todo\n",
            &format!("Second {at}.\n"),
        );
    }
    team.workspace.retitle(
        "tasks",
        c2.trim_start_matches("team:"),
        "Another writer's title",
    );
    // C-1's counterpart is still at the version the first copy answered with.
    assert_eq!(team.version(&c1), v1);
    let held_1 = format!("notes:C-1={v1}");
    let held_2 = format!("notes:C-2={v2}");
    let ran = team.run(&[
        "task",
        "copy",
        "notes:C-1",
        "notes:C-2",
        "notes:C-3",
        "notes:C-4",
        "--to",
        "team",
        "--if-version",
        &held_1,
        "--if-version",
        &held_2,
    ]);
    assert_eq!(ran.code, Some(4), "{}", ran.json);
    let items = ran.json["items"].as_array().expect("items");
    for item in items {
        if item["source"] == "notes:C-2" {
            assert_eq!(item["action"], "failed", "{item}");
            assert_eq!(item["error"]["kind"], "version-moved", "{item}");
            assert!(item["held"]["version"].is_string(), "{item}");
        } else {
            assert_eq!(item["action"], "updated", "{item}");
        }
    }
    let moved = team.task(&c2);
    assert_eq!(moved["title"], "Another writer's title");
    assert_eq!(moved["content"], "First 2.", "{moved}");
    assert_eq!(team.task(&c1)["content"], "Second 1.");
}

#[test]
fn a_five_task_project_is_created_in_one_request_and_re_copied_reading_no_item_alone() {
    let team = Team::holding(Vec::new(), false);
    std::fs::write(
        team.notes.join("projects").join("P.md"),
        "---\ntitle: The plan\nstatus: todo\n---\nThe plan.\n",
    )
    .expect("a project");
    for at in 1..=5 {
        team.note(
            &format!("T-{at}"),
            "title: Task {at}\nstatus: todo\nproject: P\n"
                .replace("{at}", &at.to_string())
                .as_str(),
            &format!("What task {at} does.\n"),
        );
    }
    let copy = ["project", "copy", "notes:P", "--to", "team"];
    let first = team.ok(&copy);
    let creates: Vec<usize> = first
        .sent
        .iter()
        .filter(|(query, _)| query.contains("issueCreate("))
        .map(|(query, _)| {
            onetaskgraph_linear::graphql::unaliased(query).map_or(1, |(_, count)| count)
        })
        .collect();
    assert_eq!(
        creates,
        [5],
        "the five creates go in one request: {:#?}",
        first.sent
    );
    for at in 1..=5 {
        let landed = first.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .find(|item| item["source"] == format!("notes:T-{at}"))
            .expect("the task landed")["destination"]
            .as_str()
            .expect("a destination")
            .to_owned();
        let task = team.task(&landed);
        assert_eq!(task["title"], format!("Task {at}"), "{task}");
        assert_eq!(task["content"], format!("What task {at} does."), "{task}");
        assert_eq!(task["status"]["category"], "todo", "{task}");
        let edges = team.ok(&["task", "deps", &landed]).json;
        let ends: Vec<&str> = edges["items"]
            .as_array()
            .expect("edges")
            .iter()
            .map(|edge| edge["to"]["id"].as_str().expect("an end"))
            .collect();
        assert!(
            ends.is_empty(),
            "task {at} depends on nothing, as at its source: {ends:?}"
        );
    }

    let again = team.ok(&copy);
    for item in again.json["items"].as_array().expect("items") {
        assert_eq!(item["action"], "unchanged", "{item}");
    }
    assert_eq!(mutations(&again.sent), 0, "{:#?}", again.sent);
    let alone: Vec<&String> = again
        .sent
        .iter()
        .map(|(query, _)| query)
        .filter(|query| {
            [
                onetaskgraph_linear::graphql::ISSUE,
                onetaskgraph_linear::graphql::ISSUE_DEPENDS_ON,
                onetaskgraph_linear::graphql::ISSUE_DETAIL,
            ]
            .contains(&query.as_str())
        })
        .collect();
    assert!(alone.is_empty(), "no task is read on its own: {alone:#?}");
}

/// A settlement — a status and a metadata key — of a task whose version the caller holds, sent
/// through a long-lived engine whose source's cache holds the task at that version and has read
/// the team's vocabulary already: one request, the update, and no read of the task first.
#[test]
fn a_settlement_at_a_version_the_caller_holds_is_one_request() {
    let team = Team::holding(writable(), true);
    let environment = onetaskgraph_core::Environment::from_pairs([
        (
            "XDG_CONFIG_HOME",
            team.sandbox.config_home().to_string_lossy().into_owned(),
        ),
        (
            "XDG_CACHE_HOME",
            team.sandbox
                .subdirectory("cache")
                .to_string_lossy()
                .into_owned(),
        ),
        ("LINEAR_API_KEY", "fixture-key".to_owned()),
    ]);
    let loaded = onetaskgraph_core::config::load(
        &team.sandbox.project(),
        &environment,
        &onetaskgraph_core::config::Layer::default(),
    )
    .expect("the configuration loads");
    let engine = Engine::build(&loaded.config, &loaded.secrets);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let settle = |key: &str| {
        let mut update = TaskUpdate {
            status: Some(onetaskgraph_plugin_api::Status {
                category: onetaskgraph_plugin_api::StatusCategory::Done,
                name: "done".to_owned(),
            }),
            ..TaskUpdate::default()
        };
        update.metadata_set.insert(
            onetaskgraph_plugin_api::MetadataKey::new(key).unwrap(),
            json!(true),
        );
        update
    };
    // An earlier settlement in the same engine has read the team's vocabulary.
    let earlier: GlobalId = "team:U-2".parse().unwrap();
    runtime
        .block_on(engine.update_task(&earlier, &settle("team.settled")))
        .expect("the earlier settlement lands");
    runtime
        .block_on(engine.end_command())
        .expect("the command ends");
    let task: GlobalId = "team:U-1".parse().unwrap();
    let read = runtime
        .block_on(engine.task(&task))
        .expect("the task reads");
    let version = read.items[0].item.version.clone().expect("a version");
    // A read pinned to that version fills the cache's entry, as a caller holding it has read it.
    engine.pin(&task, &version);
    runtime
        .block_on(engine.task(&task))
        .expect("the task reads");
    runtime
        .block_on(engine.end_command())
        .expect("the command ends");
    let mark = team.workspace.served_count();
    engine.pin(&task, &version);
    engine.expect(&task, &version).expect("the cache holds it");
    runtime
        .block_on(engine.update_task(&task, &settle("team.settled")))
        .expect("the settlement lands");
    let sent = team.workspace.served_since(mark);
    assert_eq!(sent.len(), 1, "the settlement alone: {sent:#?}");
    assert_eq!(mutations(&sent), 1);
    let held = team.task("team:U-1");
    assert_eq!(held["status"]["category"], "done");
    assert_eq!(held["metadata"]["team.settled"], true);
}

/// Two Linear sources over one team in one process — two instances of one tracker — resolve the
/// team's vocabulary once between them, across a write through each.
#[test]
fn two_instances_of_one_tracker_read_its_vocabulary_once_across_two_writes() {
    let sandbox = Sandbox::new();
    let held = json!({"tasks": writable(), "projects": [], "documents": [], "labels": [],
                      "task_dependencies": [], "project_dependencies": []});
    let (config, workspace) = linear_workspace(&sandbox, held);
    let secrets = crate::linear_budget::secrets();
    let mut sources = Vec::new();
    let mut selection = Vec::new();
    for name in ["north", "south"] {
        let name = SourceName::new(name).unwrap();
        let source = onetaskgraph_linear::Plugin
            .build(&name, &config, &secrets)
            .expect("the Linear source builds");
        sources.push(ConfiguredSource::Ready(ResolvedSource::adopt(
            name.clone(),
            source,
        )));
        selection.push(name);
    }
    let engine = Engine::new(sources, selection);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let mark = workspace.served_count();
    for (source, id) in [("north", "U-1"), ("south", "U-2")] {
        let task: GlobalId = format!("{source}:{id}").parse().unwrap();
        let update = TaskUpdate {
            status: Some(onetaskgraph_plugin_api::Status {
                category: onetaskgraph_plugin_api::StatusCategory::Done,
                name: "done".to_owned(),
            }),
            title: Some(format!("Settled {id}")),
            ..TaskUpdate::default()
        };
        runtime
            .block_on(engine.update_task(&task, &update))
            .expect("the update lands");
    }
    let resolutions = workspace
        .served_since(mark)
        .iter()
        .filter(|(query, _)| query.contains("teams(first:2"))
        .count();
    assert_eq!(resolutions, 1, "{:#?}", workspace.served_since(mark));
}

/// Two Linear sources over one team in one process share the ids of the labels their writes
/// name: the first create looks both labels up in one request and the second looks up neither;
/// a create Linear refuses drops what the tracker holds, so the next create, through the other
/// instance, looks them up again rather than sending an id that may be what was refused.
#[test]
fn two_instances_of_one_tracker_share_label_ids_until_a_refused_write_drops_them() {
    use onetaskgraph_core::{Body, TaskCreate};
    let sandbox = Sandbox::new();
    let held = json!({"tasks": writable(), "documents": [], "labels": [],
                      "projects": [{"id": "P-1", "title": "Plans", "content": "The plans.",
                                    "status": {"category": "todo", "name": "Todo"},
                                    "labels": []}],
                      "task_dependencies": [], "project_dependencies": []});
    let (config, workspace) = linear_workspace(&sandbox, held);
    let secrets = crate::linear_budget::secrets();
    let mut sources = Vec::new();
    let mut selection = Vec::new();
    for name in ["east", "west"] {
        let name = SourceName::new(name).unwrap();
        let source = onetaskgraph_linear::Plugin
            .build(&name, &config, &secrets)
            .expect("the Linear source builds");
        sources.push(ConfiguredSource::Ready(ResolvedSource::adopt(
            name.clone(),
            source,
        )));
        selection.push(name);
    }
    let engine = Engine::new(sources, selection);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let create = |source: &str, title: &str| TaskCreate {
        source: SourceName::new(source).unwrap(),
        project: onetaskgraph_plugin_api::NativeId::from("P-1"),
        title: title.to_owned(),
        body: Body::plain("A labelled task."),
        status: None,
        labels: vec!["triage".to_owned(), "ops".to_owned()],
        repositories: Vec::new(),
        depends_on: Vec::new(),
        delivers: Vec::new(),
        metadata: std::collections::BTreeMap::new(),
        assets: Vec::new(),
        classification: Default::default(),
        assignee: None,
    };
    let lookups = |mark: usize| -> usize {
        workspace
            .served_since(mark)
            .iter()
            .filter(|(query, _)| query.contains("issueLabels("))
            .count()
    };

    let mark = workspace.served_count();
    runtime
        .block_on(engine.create_task(&create("east", "First")))
        .expect("the first create lands");
    assert_eq!(lookups(mark), 1, "both labels in one lookup");
    let mark = workspace.served_count();
    runtime
        .block_on(engine.create_task(&create("west", "Second")))
        .expect("the second create lands");
    assert_eq!(lookups(mark), 0, "the other instance's ids are used");

    workspace.refuse_creates_titled("Refused");
    runtime
        .block_on(engine.create_task(&create("west", "Refused")))
        .expect_err("Linear refuses the create");
    let mark = workspace.served_count();
    let created = runtime
        .block_on(engine.create_task(&create("east", "Third")))
        .expect("the third create lands");
    assert_eq!(lookups(mark), 1, "looked up again after the refusal");
    let mut labels: Vec<String> = created
        .task
        .item
        .labels
        .iter()
        .map(|label| label.name.clone())
        .collect();
    labels.sort();
    assert_eq!(labels, ["ops", "triage"]);
}

#[test]
fn a_comment_linear_refuses_in_a_batch_fails_alone_and_every_other_lands_once() {
    let team = Team::holding(writable(), false);
    team.workspace.refuse_writes_of("U-2");
    let comments = team.batch(
        "comments.json",
        &json!({"schema_version": 1, "comments": (1..=4).map(|at| json!({
            "item": format!("team:U-{at}"), "body": format!("A note on {at}.")
        })).collect::<Vec<_>>()}),
    );
    let ran = team.run(&["task", "comment", "add-many", "team", "--input", &comments]);
    assert_eq!(ran.code, Some(4), "{}", ran.json);
    let outcomes: Vec<&str> = ran.json["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|result| result["outcome"].as_str().expect("an outcome"))
        .collect();
    assert_eq!(
        outcomes,
        ["written", "error", "written", "written"],
        "{}",
        ran.json
    );
    for at in 1..=4 {
        let listed = team.ok(&["task", "comment", "list", &format!("team:U-{at}")]);
        let bodies: Vec<&str> = listed.json["comments"]
            .as_array()
            .expect("comments")
            .iter()
            .filter_map(|comment| comment["body"].as_str())
            .collect();
        let expected: Vec<String> = if at == 2 {
            Vec::new()
        } else {
            vec![format!("A note on {at}.")]
        };
        assert_eq!(bodies, expected, "U-{at}");
    }
}

#[test]
fn a_guarded_update_is_held_to_the_version_its_guard_read_and_refused_once_it_moves() {
    let team = Team::holding(writable(), false);
    // Another writer retitles U-1 straight after the guard has read it.
    team.workspace.after_request(
        |_, variables| variables["id"] == "U-1",
        0,
        |workspace| workspace.retitle("tasks", "U-1", "Another writer's title"),
    );
    let ran = team.run(&[
        "task",
        "update",
        "team:U-1",
        "--title",
        "Guarded title",
        "--when-priority",
        "low",
    ]);
    assert_eq!(ran.code, Some(1), "{}", ran.json);
    assert_eq!(ran.json["failure"]["kind"], "version-moved", "{}", ran.json);
    assert_eq!(mutations(&ran.sent), 0, "nothing was written");
    assert_eq!(team.task("team:U-1")["title"], "Another writer's title");
}

#[test]
fn an_issue_a_batch_reads_back_malformed_fails_alone_and_the_rest_are_written() {
    let team = Team::holding(writable(), false);
    let reads: &'static str = Box::leak(
        onetaskgraph_linear::graphql::aliased(onetaskgraph_linear::graphql::ISSUE, 3)
            .into_boxed_str(),
    );
    // The batch's one read of its three issues answers the second without a title, twice: once
    // for the updates and once for the comments.
    team.workspace.bend_answers(
        move |operation, _| operation == reads,
        2,
        |_, data| {
            data["a1"]
                .as_object_mut()
                .expect("an issue")
                .remove("title");
        },
    );
    let updates = team.batch(
        "updates.json",
        &json!({"schema_version": 1, "updates": (1..=3).map(|at| json!({
            "item": format!("team:U-{at}"), "title": format!("Retitled {at}")
        })).collect::<Vec<_>>()}),
    );
    let comments = team.batch(
        "comments.json",
        &json!({"schema_version": 1, "comments": (1..=3).map(|at| json!({
            "item": format!("team:U-{at}"), "body": format!("A note on {at}.")
        })).collect::<Vec<_>>()}),
    );
    let batches: [&[&str]; 2] = [
        &["task", "update-many", "team", "--input", &updates],
        &["task", "comment", "add-many", "team", "--input", &comments],
    ];
    for batch in batches {
        let ran = team.run(batch);
        assert_eq!(ran.code, Some(4), "{}", ran.json);
        let outcomes: Vec<&str> = ran.json["results"]
            .as_array()
            .expect("results")
            .iter()
            .map(|result| result["outcome"].as_str().expect("an outcome"))
            .collect();
        assert_eq!(outcomes, ["written", "error", "written"], "{}", ran.json);
    }
    for at in [1, 3] {
        assert_eq!(
            team.task(&format!("team:U-{at}"))["title"],
            format!("Retitled {at}")
        );
    }
    assert_eq!(team.task("team:U-2")["title"], "Update 2");
}

#[test]
fn a_batched_write_answered_without_an_alias_fails_that_item_alone_saying_it_may_be_done() {
    let team = Team::holding(writable(), false);
    for (single, file, document) in [
        (
            onetaskgraph_linear::graphql::ISSUE_UPDATE_READ,
            "updates.json",
            json!({"schema_version": 1, "updates": (1..=3).map(|at| json!({
                "item": format!("team:U-{at}"), "title": format!("Retitled {at}")
            })).collect::<Vec<_>>()}),
        ),
        (
            onetaskgraph_linear::graphql::COMMENT_CREATE,
            "comments.json",
            json!({"schema_version": 1, "comments": (1..=3).map(|at| json!({
                "item": format!("team:U-{at}"), "body": format!("A note on {at}.")
            })).collect::<Vec<_>>()}),
        ),
    ] {
        let writes: &'static str =
            Box::leak(onetaskgraph_linear::graphql::aliased(single, 3).into_boxed_str());
        team.workspace.bend_answers(
            move |operation, _| operation == writes,
            1,
            |_, data| {
                data.as_object_mut().expect("data").remove("a1");
            },
        );
        let input = team.batch(file, &document);
        let verb: &[&str] = if file == "updates.json" {
            &["task", "update-many", "team", "--input"]
        } else {
            &["task", "comment", "add-many", "team", "--input"]
        };
        let mut arguments = verb.to_vec();
        arguments.push(&input);
        let ran = team.run(&arguments);
        assert_eq!(ran.code, Some(4), "{}", ran.json);
        let results = ran.json["results"].as_array().expect("results");
        let outcomes: Vec<&str> = results
            .iter()
            .map(|result| result["outcome"].as_str().expect("an outcome"))
            .collect();
        assert_eq!(outcomes, ["written", "error", "written"], "{}", ran.json);
        let reason = results[1]["reason"].as_str().unwrap_or_default();
        assert!(reason.contains("may have been done"), "{reason}");
    }
    // Linear applied each document whole: the write its answer left out landed too.
    assert_eq!(team.task("team:U-2")["title"], "Retitled 2");
    let listed = team.ok(&["task", "comment", "list", "team:U-2"]);
    assert_eq!(
        listed.json["comments"].as_array().map(Vec::len),
        Some(1),
        "{}",
        listed.json
    );
}

#[test]
fn a_second_held_comment_on_one_issue_is_decided_on_the_version_the_first_left() {
    // On a Linear source with no cache a comment does not move its issue's `updatedAt`
    // version, so a second comment held to it still lands; another writer's edit in between
    // moves it, and the comment after that edit is refused.
    let team = Team::holding(writable(), false);
    let version = team.version("team:U-1");
    let comments = team.batch(
        "comments.json",
        &json!({"schema_version": 1, "comments": [
            {"item": "team:U-1", "body": "First.", "if_version": version},
            {"item": "team:U-1", "body": "Second.", "if_version": version},
            {"item": "team:U-2", "body": "Beside them."},
        ]}),
    );
    let ran = team.run(&["task", "comment", "add-many", "team", "--input", &comments]);
    assert_eq!(ran.code, Some(0), "{}", ran.json);
    let listed = team.ok(&["task", "comment", "list", "team:U-1"]);
    let bodies: Vec<&str> = listed.json["comments"]
        .as_array()
        .expect("comments")
        .iter()
        .filter_map(|comment| comment["body"].as_str())
        .collect();
    assert_eq!(bodies, ["First.", "Second."]);

    // The second is decided on a read made after the first was sent: an edit landing between
    // the batch's first read and that one refuses it.
    let version = team.version("team:U-3");
    team.workspace.after_request(
        |document, _| document.trim_start().starts_with("mutation"),
        0,
        |workspace| workspace.retitle("tasks", "U-3", "Another writer's title"),
    );
    let comments = team.batch(
        "again.json",
        &json!({"schema_version": 1, "comments": [
            {"item": "team:U-3", "body": "First.", "if_version": version},
            {"item": "team:U-3", "body": "Second.", "if_version": version},
        ]}),
    );
    let ran = team.run(&["task", "comment", "add-many", "team", "--input", &comments]);
    assert_eq!(ran.code, Some(4), "{}", ran.json);
    let outcomes: Vec<&str> = ran.json["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|result| result["outcome"].as_str().expect("an outcome"))
        .collect();
    assert_eq!(outcomes, ["written", "version-moved"], "{}", ran.json);
}

/// Every hosted Linear source shares one endpoint, and two workspaces may each have a team
/// spelled the same: two sources whose API keys differ are two trackers, each reading its own
/// vocabulary and its own label ids, never the other's.
#[test]
fn two_sources_of_one_endpoint_with_different_keys_share_no_vocabulary_or_label_ids() {
    use onetaskgraph_core::{Body, TaskCreate};
    let sandbox = Sandbox::new();
    let held = json!({"tasks": writable(), "documents": [], "labels": [],
                      "projects": [{"id": "P-1", "title": "Plans", "content": "The plans.",
                                    "status": {"category": "todo", "name": "Todo"},
                                    "labels": []}],
                      "task_dependencies": [], "project_dependencies": []});
    let (config, workspace) = linear_workspace(&sandbox, held);
    let mut sources = Vec::new();
    let mut selection = Vec::new();
    for (name, key) in [("north", "workspace-a-key"), ("south", "workspace-b-key")] {
        let name = SourceName::new(name).unwrap();
        let secrets = onetaskgraph_core::Secrets::load(onetaskgraph_core::Environment::from_pairs(
            [("LINEAR_API_KEY", key)],
        ))
        .expect("an environment with no credentials file");
        let source = onetaskgraph_linear::Plugin
            .build(&name, &config, &secrets)
            .expect("the Linear source builds");
        sources.push(ConfiguredSource::Ready(ResolvedSource::adopt(
            name.clone(),
            source,
        )));
        selection.push(name);
    }
    let engine = Engine::new(sources, selection);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let create = |source: &str| TaskCreate {
        source: SourceName::new(source).unwrap(),
        project: onetaskgraph_plugin_api::NativeId::from("P-1"),
        title: format!("Labelled in {source}"),
        body: Body::plain("A labelled task."),
        status: None,
        labels: vec!["triage".to_owned()],
        repositories: Vec::new(),
        depends_on: Vec::new(),
        delivers: Vec::new(),
        metadata: std::collections::BTreeMap::new(),
        assets: Vec::new(),
        classification: Default::default(),
        assignee: None,
    };
    for source in ["north", "south"] {
        let mark = workspace.served_count();
        runtime
            .block_on(engine.create_task(&create(source)))
            .expect("the create lands");
        let sent = workspace.served_since(mark);
        let counted = |needle: &str| {
            sent.iter()
                .filter(|(query, _)| query.contains(needle))
                .count()
        };
        assert_eq!(
            counted("teams(first:2"),
            1,
            "{source} reads its own vocabulary"
        );
        assert_eq!(
            counted("issueLabels("),
            1,
            "{source} looks up its own label"
        );
    }
}

fn no_errors(detail: &Value) -> bool {
    detail
        .get("errors")
        .is_none_or(|errors| errors.as_array().is_some_and(Vec::is_empty))
}

/// Linear resolves `issue(id:)` by an issue's uuid or by its key and answers with the uuid either
/// way, so an issue a batch names by its key is that alias's answer. Each id's entry of a
/// `show-many` by keys, and by a key beside a uuid, is what `task show` of that id answers, and
/// the batch costs exactly the requests the same batch named by uuids does.
#[test]
fn issues_shown_together_by_their_keys_are_each_answered_as_task_show_answers_them() {
    let team = Team::holding(writable(), false);
    team.workspace.resolve_identifiers();
    team.workspace.add_comment("U-1", "A note on U-1.");
    let key = |id: &str| format!("team:{}", crate::fixtures::linear_identifier(id));
    let by_uuids = team.ok(&["task", "show-many", "team:U-1", "team:U-2"]);
    for ids in [
        vec![key("U-1"), key("U-2")],
        vec![key("U-1"), "team:U-2".to_owned()],
    ] {
        let mut arguments = vec!["task", "show-many"];
        arguments.extend(ids.iter().map(String::as_str));
        let ran = team.ok(&arguments);
        assert_eq!(
            ran.sent.len(),
            by_uuids.sent.len(),
            "the batch by {ids:?} costs what it costs by uuids: {:#?}",
            ran.sent
        );
        let details = ran.json["details"].as_array().expect("details");
        assert_eq!(details.len(), 2, "{}", ran.json);
        for (detail, id) in details.iter().zip(&ids) {
            assert!(no_errors(detail), "{id}: {detail}");
            assert_eq!(
                detail["items"].as_array().map(Vec::len),
                Some(1),
                "{detail}"
            );
            assert_eq!(
                detail["comments"].as_array().map(Vec::len),
                Some(usize::from(id.ends_with("U1"))),
                "{id}: {detail}"
            );
            assert_eq!(
                *detail,
                team.ok(&["task", "show", id]).json,
                "{id}: the detail is what `task show` prints, item and comments"
            );
        }
    }
}

/// A batched update of issues named by their keys reads them back together and writes both, in
/// exactly the requests the same update named by uuids sends.
#[test]
fn issues_updated_together_by_their_keys_are_each_written() {
    let team = Team::holding(writable(), false);
    team.workspace.resolve_identifiers();
    let update = |name: &str, ids: [String; 2], tag: &str| {
        let input = team.batch(
            name,
            &json!({"schema_version": 1, "updates": ids.iter().map(|id| json!({
                "item": id, "title": format!("Retitled {tag}")
            })).collect::<Vec<_>>()}),
        );
        team.ok(&["task", "update-many", "team", "--input", &input])
    };
    let by_uuids = update(
        "by-uuids.json",
        ["team:U-1".to_owned(), "team:U-2".to_owned()],
        "by uuid",
    );
    let key = |id: &str| format!("team:{}", crate::fixtures::linear_identifier(id));
    let ran = update("by-keys.json", [key("U-3"), key("U-4")], "by key");
    for result in ran.json["results"].as_array().expect("results") {
        assert_eq!(result["outcome"], "written", "{result}");
        assert!(result.get("reason").is_none(), "{result}");
    }
    assert_eq!(
        ran.sent.len(),
        by_uuids.sent.len(),
        "the update by keys costs what it costs by uuids: {:#?}",
        ran.sent
    );
    for id in ["U-3", "U-4"] {
        assert_eq!(team.task(&format!("team:{id}"))["title"], "Retitled by key");
    }
}

/// A comment batch on issues named by their keys lands every comment on the issue it names, in
/// exactly the requests the same batch named by uuids sends.
#[test]
fn comments_added_together_on_issues_named_by_their_keys_each_land_on_their_issue() {
    let team = Team::holding(writable(), false);
    team.workspace.resolve_identifiers();
    let add = |name: &str, ids: [String; 2], tag: &str| {
        let input = team.batch(
            name,
            &json!({"schema_version": 1, "comments": ids.iter().map(|id| json!({
                "item": id, "body": format!("A note {tag}.")
            })).collect::<Vec<_>>()}),
        );
        team.ok(&["task", "comment", "add-many", "team", "--input", &input])
    };
    let by_uuids = add(
        "by-uuids.json",
        ["team:U-1".to_owned(), "team:U-2".to_owned()],
        "by uuid",
    );
    let key = |id: &str| format!("team:{}", crate::fixtures::linear_identifier(id));
    let ran = add("by-keys.json", [key("U-3"), key("U-4")], "by key");
    for result in ran.json["results"].as_array().expect("results") {
        assert_eq!(result["outcome"], "written", "{result}");
        assert!(result.get("reason").is_none(), "{result}");
    }
    assert_eq!(
        ran.sent.len(),
        by_uuids.sent.len(),
        "the comment batch by keys costs what it costs by uuids: {:#?}",
        ran.sent
    );
    for id in ["U-3", "U-4"] {
        let listed = team.ok(&["task", "comment", "list", &format!("team:{id}")]);
        let bodies: Vec<&str> = listed.json["comments"]
            .as_array()
            .expect("comments")
            .iter()
            .map(|comment| comment["body"].as_str().expect("a body"))
            .collect();
        assert_eq!(bodies, ["A note by key."], "{id}: {}", listed.json);
    }
}

/// An alias a batch by keys asked for one issue and was answered with a third is not that
/// alias's answer: that id alone fails, naming the id asked for and the issue answered, and the
/// other id still carries its item.
#[test]
fn an_alias_answered_with_another_issue_fails_that_key_alone() {
    let team = Team::holding(writable(), false);
    team.workspace.resolve_identifiers();
    let reads: &'static str = Box::leak(
        onetaskgraph_linear::graphql::aliased(onetaskgraph_linear::graphql::ISSUE_DETAIL, 2)
            .into_boxed_str(),
    );
    team.workspace.bend_answers(
        move |operation, _| operation == reads,
        1,
        |_, data| {
            data["a1"]["id"] = json!("U-3");
            data["a1"]["identifier"] = json!(crate::fixtures::linear_identifier("U-3"));
        },
    );
    let first = crate::fixtures::linear_identifier("U-1");
    let second = crate::fixtures::linear_identifier("U-2");
    let ran = team.run(&[
        "task",
        "show-many",
        &format!("team:{first}"),
        &format!("team:{second}"),
    ]);
    assert_ne!(ran.code, Some(0), "{}", ran.json);
    let details = ran.json["details"].as_array().expect("details");
    assert_eq!(details[0]["items"][0]["item"]["id"], "U-1", "{}", ran.json);
    assert!(no_errors(&details[0]), "{}", ran.json);
    assert_eq!(details[1]["items"], json!([]), "{}", ran.json);
    let error = &details[1]["errors"][0]["error"];
    assert_eq!(error["kind"], "malformed", "{}", ran.json);
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains(&format!("asking for {second}")) && message.contains("another item, U-3"),
        "{}",
        ran.json
    );
}

/// A copy's read-ahead of issues named by their keys, through the plugin's own trait: every
/// answer is taken, in exactly the requests the same read-ahead named by uuids sends, and held
/// under the key it was asked by, so the later read of each by its key sends nothing.
#[test]
fn a_read_ahead_by_keys_is_held_for_the_later_read_of_each_by_its_key() {
    use onetaskgraph_plugin_api::{MetadataRecord, NativeId};
    let sandbox = Sandbox::new();
    let held = json!({"tasks": writable(), "projects": [], "documents": [], "labels": [],
                      "task_dependencies": [], "project_dependencies": []});
    let (config, workspace) = linear_workspace(&sandbox, held);
    workspace.resolve_identifiers();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let name = SourceName::new("team").unwrap();
    let source = || {
        let secrets = onetaskgraph_core::Secrets::load(onetaskgraph_core::Environment::from_pairs(
            [("LINEAR_API_KEY", "a-key")],
        ))
        .expect("an environment with no credentials file");
        onetaskgraph_linear::Plugin
            .build(&name, &config, &secrets)
            .expect("the Linear source builds")
    };
    let read_ahead = |ids: [String; 2]| {
        let source = source();
        let records: Vec<(MetadataRecord, NativeId)> = ids
            .iter()
            .map(|id| (MetadataRecord::Task, NativeId::from(id.as_str())))
            .collect();
        let mark = workspace.served_count();
        runtime
            .block_on(source.read_ahead_records_for_copy(&records))
            .expect("the read-ahead is accepted");
        let sent = workspace.served_since(mark).len();
        (source, ids, sent)
    };
    let (_, _, by_uuids) = read_ahead(["U-1".to_owned(), "U-2".to_owned()]);
    let key = crate::fixtures::linear_identifier;
    let (source, ids, by_keys) = read_ahead([key("U-1"), key("U-2")]);
    assert_eq!(
        by_keys, by_uuids,
        "the read-ahead by keys costs what it costs by uuids"
    );
    for (id, uuid) in ids.iter().zip(["U-1", "U-2"]) {
        let mark = workspace.served_count();
        let task = runtime
            .block_on(source.get_task(&NativeId::from(id.as_str())))
            .expect("the read")
            .expect("the issue is held");
        assert_eq!(task.id.0, uuid);
        assert_eq!(
            workspace.served_since(mark),
            Vec::<(String, Value)>::new(),
            "{id} is served from what the read-ahead held"
        );
    }
}
