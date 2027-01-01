//! `document list` and `project list` naming no project, through the binary against the loopback
//! board: the very items a read of the whole board answers, found without reading it — on a board
//! of more than a thousand issues that also holds drafts, an item GitHub's index left out, one
//! added a moment ago, and one the board's own items are behind on — and a refusal saying so where
//! GitHub cannot give them all.
//!
//! [`the_two_unscoped_lists_cost_what_their_requests_were_recorded_at`] records what the slower of
//! the two takes as the `github-unscoped-list-seconds` budget's telemetry, which
//! `budget_runner::report_unscoped_list` hands to onebudgetspec, the one judge of it. The loopback
//! answers at once, so the seconds from spawn to exit are the binary's own, and each request is
//! then charged what GitHub took for one of its kind and size, once, those sent side by side as
//! the longest of them. Nothing sleeps for a charged second, so none is counted twice.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::num::NonZeroU32;
use std::process::Output;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use onetaskgraph_e2e_support::loopback::{self, After, Upstream};
use onetaskgraph_github_projects::graphql;
use serde_json::{Value, json};

use super::follow_up_cycle::points_of;
use crate::budget_runner::directory;
use crate::common::{Sandbox, stderr, stdout};
use crate::fixtures::{GitHubBoardFields, document, github_projects_with_items};

/// The budget this journey records.
pub(crate) const BUDGET: &str = "github-unscoped-list-seconds";
/// The workload the budget states, which its report refuses any other recording of.
pub(crate) const WORKLOAD: &str = "a loopback board of 2,000 items holding 150 projects and 150 \
    documents, the rest tasks; one document list and one project list naming no project, each a \
    fresh process with nothing cached";

/// The items of that board the shared fixture's own dataset does not already hold.
const ITEMS: usize = 2_000;
const PROJECTS: usize = 150;
const DOCUMENTS: usize = 150;
/// Of the projects, those nobody has filed a task under yet, told by the marker in their body.
const EMPTY: usize = 15;
/// Of the tasks, those filed under no project.
const LOOSE: usize = 45;
/// The title template most documents of a board record.
const DESIGN: &str = "DESIGN: {{ title }}";

/// What GitHub took to answer each kind of request a listing sends, at the size it sends it: the
/// document, the most rows or ids it asks for, and the milliseconds. Read from this host's
/// request log for the four listings of a public board of 4,458 items this task sent on
/// 2027-01-01. Where a kind is sent side by side, the figure is the mean of the slowest of each
/// group, which is what the group waited for.
// llmlint: ignore[contracts_have_one_source_or_a_drift_gate] A record of what one host saw GitHub take, which nothing offline can re-take: no check may spend the shared board token. A document sent at a size or of a kind it does not name fails the journey, so it cannot be priced by a stale or missing row.
const RECORDED: [(&str, u64, u64); 8] = [
    (graphql::LISTED_ITEMS, 100, 3_247),
    (graphql::LISTED_NEWEST, 100, 2_273),
    (graphql::LISTED_DOCUMENTS, 100, 3_580),
    (graphql::LISTED_DOCUMENTS_PAGE, 100, 2_877),
    (graphql::LISTED_FORWARD, 100, 1_235),
    (graphql::LISTED_BACKWARD, 100, 1_235),
    (graphql::LISTED_BODIES, 100, 6_457),
    (graphql::LISTED_DETAILS, 25, 2_244),
];

/// `body` ending in the metadata slot this source writes, holding `slot`.
fn slotted(body: &str, slot: &Value) -> String {
    format!("{body}\n\n<!-- onetaskgraph.metadata\n{slot}\n-->")
}

/// `issue` with `slot` in place of the metadata its body records.
fn recording(mut issue: Value, slot: &Value) -> Value {
    let body = issue["body"].as_str().expect("a body");
    let text = body
        .split_once("\n\n<!-- onetaskgraph.metadata")
        .map_or(body, |(text, _)| text);
    issue["body"] = json!(slotted(text, slot));
    issue
}

/// `issue`, recorded as the document it is by the title template its title is made from.
fn titled(issue: Value, template: &str) -> Value {
    recording(issue, &json!({"onetaskgraph.title_template": template}))
}

/// One issue of a generated board as this source writes one: its body about 2 KB, as a plan's
/// are at least, and ending in a metadata slot, as 4,456 of a public board's 4,458 did.
fn issue(id: &str, title: &str, parent: Option<&str>) -> Value {
    let sentence = format!("{title}, as its author wrote it for whoever picks it up. ");
    json!({"item":format!("ITEM-{id}"),"id":id,"type":"Issue","title":title,
           "body":slotted(&sentence.repeat(2_048 / sentence.len() + 1), &json!({"plan.size": "s"})),
           "state":"OPEN","reason":null,
           "parent":parent,"repo":"nickderobertis/onetaskgraph","status":"Todo","origin":"",
           "labels":[]})
}

fn draft(id: &str, title: &str) -> Value {
    json!({"item":format!("ITEM-{id}"),"id":id,"type":"DraftIssue","title":title,"body":"a draft",
           "state":"OPEN","reason":null,"parent":null,"repo":null,"status":"Todo","origin":"",
           "labels":[]})
}

/// `issue`, marked in its body as the project it is before any task is filed under it.
fn marked(issue: Value) -> Value {
    recording(issue, &json!({"onetaskgraph.item_kind": "project"}))
}

/// `total` items: `projects` of them projects, the last `empty` with no task, `documents` of them
/// documents filed under those projects in turn, `loose` tasks under none, and every other item a
/// task under one of the projects — scattered, so no kind is a run of the board.
fn plans(
    total: usize,
    projects: usize,
    empty: usize,
    documents: usize,
    loose: usize,
) -> Vec<Value> {
    let under = |n: usize| format!("BP-{}", n % (projects - empty));
    let tasks = total - projects - documents;
    let mut kinds: Vec<Value> = Vec::with_capacity(total);
    for n in 0..projects {
        let project = issue(&format!("BP-{n}"), &format!("Board plan {n}"), None);
        kinds.push(if n >= projects - empty {
            marked(project)
        } else {
            project
        });
    }
    for n in 0..documents {
        let (title, template) = match n % 3 {
            0 => (format!("DESIGN: Board plan {n}"), "DESIGN: {{ title }}"),
            1 => (format!("Board plan {n} (review)"), "{{ title }} (review)"),
            _ => (format!("Board plan {n}"), "{{ title }}"),
        };
        kinds.push(titled(
            issue(&format!("BD-{n}"), &title, Some(&under(n))),
            template,
        ));
    }
    for n in 0..tasks {
        let parent = (n >= loose).then(|| under(n));
        kinds.push(issue(
            &format!("BT-{n}"),
            &format!("Board task {n}"),
            parent.as_deref(),
        ));
    }
    // A stride coprime to any total this is called with.
    let mut scattered: Vec<Option<Value>> = kinds.into_iter().map(Some).collect();
    (0..total)
        .map(|at| scattered[(at * 1_009) % total].take().expect("each once"))
        .collect()
}

/// A request for every document of the board, `limit` to a page.
fn every_document(limit: u32) -> onetaskgraph_core::DocumentRequest {
    onetaskgraph_core::DocumentRequest {
        sources: vec![onetaskgraph_plugin_api::SourceName::new("board").expect("a name")],
        filters: onetaskgraph_core::DocumentFilters::default(),
        project: onetaskgraph_core::ProjectSelector::Any,
        paging: onetaskgraph_core::Paging {
            limit: NonZeroU32::new(limit).expect("a page"),
            token: None,
        },
    }
}

struct Board {
    sandbox: Sandbox,
    github: GitHubBoardFields,
    /// The board source's configuration, for a journey that puts something in front of the board.
    config: Value,
}

/// Requests of one kind, held on their way to the board until enough of them are there at once:
/// what only a client sending them side by side ever satisfies. One sent alone goes on after ten
/// seconds, and the meeting then never happened.
struct Meeting {
    /// What the text of each such request holds one of.
    kinds: &'static [&'static str],
    together: usize,
    /// How many are waiting now, and whether enough ever were at once.
    waiting: Mutex<(usize, bool)>,
    met: Condvar,
}

impl Meeting {
    /// A proxy in front of the board `config` names, holding `together` requests of `kinds` for
    /// each other, and the configuration that goes through it.
    fn before(
        config: &Value,
        kinds: &'static [&'static str],
        together: usize,
    ) -> (Value, Arc<Self>) {
        let meeting = Arc::new(Self {
            kinds,
            together,
            waiting: Mutex::new((0, false)),
            met: Condvar::new(),
        });
        let upstream: SocketAddr = config["endpoint"]
            .as_str()
            .and_then(|endpoint| endpoint.strip_prefix("http://"))
            .and_then(|endpoint| endpoint.strip_suffix("/graphql"))
            .and_then(|address| address.parse().ok())
            .expect("the board's loopback address");
        let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
        let mut through = config.clone();
        through["endpoint"] = json!(format!(
            "http://{}/graphql",
            listener.local_addr().expect("an address")
        ));
        let held = Arc::clone(&meeting);
        loopback::serve_each(listener, move || {
            let held = Arc::clone(&held);
            let mut upstream = Upstream::new(upstream);
            move |sent: &loopback::Request, stream: &mut TcpStream| {
                held.arrive(&String::from_utf8_lossy(sent.body()));
                // A client gone before its answer is the client's to report.
                let _ = stream.write_all(&upstream.forward(&sent.bytes()));
                After::KeepOpen
            }
        });
        (through, meeting)
    }

    fn arrive(&self, request: &str) {
        if !self.kinds.iter().any(|kind| request.contains(kind)) {
            return;
        }
        let mut waiting = self.waiting.lock().expect("not poisoned");
        waiting.0 += 1;
        if waiting.0 >= self.together {
            waiting.1 = true;
            self.met.notify_all();
        }
        let (mut waiting, _) = self
            .met
            .wait_timeout_while(waiting, Duration::from_secs(10), |waiting| !waiting.1)
            .expect("not poisoned");
        waiting.0 -= 1;
    }

    fn happened(&self) -> bool {
        self.waiting.lock().expect("not poisoned").1
    }
}

impl Board {
    fn holding(items: Vec<Value>) -> Self {
        let sandbox = Sandbox::new();
        let (config, github) = github_projects_with_items(&sandbox, items);
        github.stop_the_search_at_its_limit(true);
        let board = Self {
            sandbox,
            github,
            config,
        };
        board.configure(&board.config);
        board
    }

    fn configure(&self, config: &Value) {
        self.sandbox.project_document(&document(&json!({
            "board": {"plugin": "github-projects", "config": config}
        })));
    }

    /// One command on a fresh process, and every request the board was sent for it.
    fn run(&self, arguments: &[&str]) -> (Output, Vec<(String, Value)>) {
        let before = self.github.served().len();
        let output = self
            .sandbox
            .command()
            .args(arguments)
            .assert()
            .get_output()
            .clone();
        (output, self.github.served()[before..].to_vec())
    }

    /// `<kind> list` naming no project, a page of `limit`, from `page` when one is given.
    fn list(&self, kind: &str, limit: &str, page: Option<&str>) -> (Value, Vec<(String, Value)>) {
        let mut arguments = vec![
            kind, "list", "--source", "board", "--limit", limit, "--json",
        ];
        arguments.extend(page.iter().flat_map(|page| ["--page", *page]));
        let (output, sent) = self.run(&arguments);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        (serde_json::from_str(&stdout(&output)).expect("JSON"), sent)
    }

    /// An engine linked as a long-lived caller links one.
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

    /// Every document the board holds, listed by a linked engine, `limit` at most.
    fn documents_of_an_engine(&self, limit: u32) -> Vec<Value> {
        let request = every_document(limit);
        tokio::runtime::Runtime::new()
            .expect("a runtime")
            .block_on(self.engine().documents(&request))
            .expect("listed")
            .items
            .iter()
            .map(|item| serde_json::to_value(item).expect("JSON"))
            .collect()
    }

    /// Every project, or every document, a process that has read the whole board answers: the
    /// read every listing of either kind used to make.
    fn read_whole(&self, kind: &str) -> Vec<Value> {
        let engine = self.engine();
        let board = vec![onetaskgraph_plugin_api::SourceName::new("board").expect("a name")];
        let paging = onetaskgraph_core::Paging {
            limit: NonZeroU32::new(5_000).expect("a page"),
            token: None,
        };
        let filters = onetaskgraph_core::Filters::default;
        let before = self.github.documents().len();
        let held: Vec<Value> = tokio::runtime::Runtime::new()
            .expect("a runtime")
            .block_on(async {
                engine
                    .tasks_all(&onetaskgraph_core::TaskRequest {
                        sources: board.clone(),
                        filters: filters(),
                        project: onetaskgraph_core::ProjectSelector::Any,
                        priorities: Vec::new(),
                        commented_since: None,
                        metadata: Vec::new(),
                        origin: None,
                        projected: Vec::new(),
                        include_members: false,
                        paging: paging.clone(),
                    })
                    .await
                    .expect("the whole board is read");
                let value = |item: Result<Value, serde_json::Error>| item.expect("JSON");
                if kind == "project" {
                    let request = onetaskgraph_core::ProjectRequest {
                        sources: board,
                        filters: filters(),
                        paging,
                    };
                    let listed = engine.projects(&request).await.expect("listed");
                    listed
                        .items
                        .iter()
                        .map(|item| value(serde_json::to_value(item)))
                        .collect()
                } else {
                    let request = onetaskgraph_core::DocumentRequest {
                        sources: board,
                        filters: onetaskgraph_core::DocumentFilters::default(),
                        project: onetaskgraph_core::ProjectSelector::Any,
                        paging,
                    };
                    let listed = engine.documents(&request).await.expect("listed");
                    listed
                        .items
                        .iter()
                        .map(|item| value(serde_json::to_value(item)))
                        .collect()
                }
            });
        let sent = self.github.documents()[before..].to_vec();
        assert!(
            sent.iter().any(|document| document == graphql::BOARD)
                && !sent
                    .iter()
                    .any(|document| document == graphql::LISTED_ITEMS),
            "the comparison reads the whole board and nothing else"
        );
        held
    }
}

fn items(listed: &Value) -> Vec<Value> {
    listed["items"].as_array().expect("items").clone()
}

/// The ids `listed` names, each once.
fn ids(listed: &[Value]) -> BTreeSet<String> {
    let ids: BTreeSet<String> = listed
        .iter()
        .map(|item| {
            item["id"]
                .as_str()
                .and_then(|id| id.strip_prefix("board:"))
                .expect("a board id")
                .to_owned()
        })
        .collect();
    assert_eq!(ids.len(), listed.len(), "no item is listed twice");
    ids
}

/// `listed` in the order of its ids, so two reads that order a board alike but for the items an
/// index is behind on are compared item for item.
fn by_id(mut listed: Vec<Value>) -> Vec<Value> {
    listed.sort_by_key(|item| item["id"].as_str().map(str::to_owned));
    listed
}

#[test]
fn an_unscoped_list_answers_what_a_read_of_the_whole_board_does_however_far_an_index_is_behind() {
    let mut held = plans(1_300, 120, 12, 130, 60);
    let mut naming = issue("BX-6", "How a document is told", None);
    naming["body"] = json!(slotted(
        "An issue is a document when it records `onetaskgraph.title_template`.",
        &json!({"plan.size": "s"})
    ));
    let mut by_hand = issue("BX-12", "Typed in by a person", None);
    by_hand["body"] = json!("No metadata at all.");
    held.extend([
        // A draft recorded as a document is one, and a draft is never a project.
        titled(draft("BX-1", "DESIGN: Sketch of a board"), DESIGN),
        draft("BX-2", "Sketch of a task"),
        // The search's index holds none of this document's body, and never has.
        titled(issue("BX-3", "DESIGN: Left out of the index", None), DESIGN),
        // The index of parents holds none for this task, so it is answered among what is filed
        // nowhere, though it is filed.
        issue("BX-4", "Filed, and not indexed as filed", Some("BP-1")),
        // What is titled like a document and recorded as none, what names the entry in its prose,
        // and what a person wrote by hand.
        issue("BX-5", "DESIGN: how the lights work", None),
        naming,
        by_hand,
        // Added a moment ago: no filter and no search has any of these yet.
        titled(issue("BX-7", "DESIGN: Written a moment ago", None), DESIGN),
        marked(issue("BX-8", "Started a moment ago", None)),
        // And two the search already names while the board's own items are behind on them.
        titled(
            issue("BX-9", "DESIGN: Behind on the board", Some("BP-2")),
            DESIGN,
        ),
        marked(issue("BX-10", "A plan behind on the board", None)),
        // A document nobody filed, which is no project either.
        titled(marked(issue("BX-11", "DESIGN: Of no plan", None)), DESIGN),
    ]);
    let board = Board::holding(held);
    board.github.omit_from_body_index("BX-3");
    board.github.omit_from_parent_index("BX-4");
    for id in ["BX-7", "BX-8"] {
        board.github.leave_unindexed(id);
    }
    for id in ["BX-9", "BX-10"] {
        board.github.leave_out_of_the_items(id);
    }

    for (kind, many, strays, never) in [
        (
            "document",
            130,
            &["BX-1", "BX-3", "BX-7", "BX-9", "BX-11"][..],
            &["BX-5", "BX-6", "BX-12"][..],
        ),
        (
            "project",
            120,
            &["BX-8", "BX-10"][..],
            &["BX-2", "BX-4", "BX-11"][..],
        ),
    ] {
        let (listed, sent) = board.list(kind, "1000", None);
        let listed = items(&listed);
        let held = ids(&listed);
        let prefix = if kind == "project" { "BP-" } else { "BD-" };
        assert_eq!(
            held.iter().filter(|id| id.starts_with(prefix)).count(),
            many,
            "every {kind} of a board of more than a thousand issues"
        );
        for id in strays {
            assert!(held.contains(*id), "{kind} {id} is listed");
        }
        for id in never {
            assert!(!held.contains(*id), "{id} is no {kind}");
        }
        assert!(
            sent.iter()
                .all(|(document, _)| ![graphql::BOARD, graphql::SEARCH_ISSUES]
                    .contains(&document.as_str())),
            "neither the board nor its issue search is read whole"
        );

        if kind == "project" {
            // Newest first, where the board holds its items in the order they were added.
            let plan = |id: &str| id.starts_with("BP-").then(|| id.to_owned());
            let listed: Vec<String> = listed
                .iter()
                .filter_map(|item| plan(item["id"].as_str()?.strip_prefix("board:")?))
                .collect();
            let mut added: Vec<String> = board
                .github
                .issues()
                .iter()
                .filter_map(|item| plan(item["id"].as_str()?))
                .filter(|id| listed.contains(id))
                .collect();
            added.reverse();
            assert_eq!(listed, added, "newest first");
        }

        // The same items, each with the same fields, as a read of the whole board answers.
        // Its search let run past a thousand, or that read would itself leave out what the board's
        // own items are behind on.
        board.github.stop_the_search_at_its_limit(false);
        let whole = board.read_whole(kind);
        board.github.stop_the_search_at_its_limit(true);
        assert_eq!(held, ids(&whole), "{kind}: as a read of the whole board");
        for (listed, whole) in by_id(listed.clone()).iter().zip(&by_id(whole)) {
            assert_eq!(listed, whole, "{kind}: as a read of the whole board");
        }

        // And the same items in the same order a page at a time, on a process of its own each.
        let mut paged = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let (part, _) = board.list(kind, "50", page.as_deref());
            paged.extend(items(&part));
            page = part["next"].as_str().map(str::to_owned);
            if page.is_none() {
                break;
            }
        }
        assert_eq!(paged, listed, "{kind}: paged");
    }
}

/// `kind` listed seven to a page, each page a process of its own.
fn by_sevens(board: &Board, kind: &str) -> Vec<Value> {
    let mut pages = Vec::new();
    let mut page: Option<String> = None;
    loop {
        let (part, _) = board.list(kind, "7", page.as_deref());
        pages.extend(items(&part));
        page = part["next"].as_str().map(str::to_owned);
        if page.is_none() {
            return pages;
        }
    }
}

/// The ids `listed` names, in its order.
fn in_order(listed: &[Value]) -> Vec<String> {
    let id = |item: &Value| {
        item["id"]
            .as_str()?
            .strip_prefix("board:")
            .map(str::to_owned)
    };
    listed.iter().filter_map(id).collect()
}

#[test]
fn an_unscoped_list_keeps_the_order_a_whole_read_had_across_its_pages() {
    let mut held = plans(260, 30, 3, 60, 10);
    let mut at = |id: &str, created: &str| {
        let item = held.iter_mut().find(|item| item["id"] == id);
        item.expect("an item")["createdAt"] = json!(created);
    };
    // Written long before it was put on the board, so its place there is not its age.
    at("BD-20", "2025-01-01T00:00:00Z");
    at("BD-41", "2025-01-02T00:00:00Z");
    at("BP-20", "2025-01-01T00:00:00Z");
    // Started in the same second, which their numbers part: neither their ids nor the board do.
    at("BP-9", "2026-01-01T00:01:00Z");
    at("BP-10", "2026-01-01T00:01:00Z");
    let board = Board::holding(held);

    // Documents, in the order the board holds them — one whose body the index left out among them.
    board.github.omit_from_body_index("BD-7");
    let documents = items(&board.list("document", "1000", None).0);
    assert_eq!(documents, board.read_whole("document"), "the board's order");
    assert_eq!(by_sevens(&board, "document"), documents, "a page at a time");

    // Projects, in the issue search's: the newest first — one the search left out and one the
    // board's own items did, each where it belongs.
    board.github.omit_from_the_search("BP-5");
    board.github.leave_out_of_the_items("BP-12");
    let projects = items(&board.list("project", "1000", None).0);
    let began = chrono::DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z").expect("a time");
    let mut held: Vec<(i64, u64, String)> = (0_i64..)
        .zip(board.github.issues())
        .filter_map(|(second, item)| {
            let id = item["id"].as_str()?;
            let number = id.strip_prefix("BP-")?.parse().ok()?;
            let created = item["createdAt"]
                .as_str()
                .map_or(began.timestamp() + second, |at| {
                    chrono::DateTime::parse_from_rfc3339(at)
                        .expect("a time")
                        .timestamp()
                });
            Some((created, number, id.to_owned()))
        })
        .collect();
    held.sort();
    held.reverse();
    let held: Vec<String> = held.into_iter().map(|(_, _, id)| id).collect();
    let listed: Vec<String> = in_order(&projects);
    let ours: Vec<&String> = listed.iter().filter(|id| id.starts_with("BP-")).collect();
    assert_eq!(ours, held.iter().collect::<Vec<_>>(), "the newest first");
    assert_eq!(by_sevens(&board, "project"), projects, "a page at a time");
}

/// How many requests of `sent` are `document` and hold `text` in the search or filter they send.
fn asking(sent: &[(String, Value)], document: &str, text: &str) -> usize {
    sent.iter()
        .filter(|(held, variables)| {
            held == document
                && ["search", "filter"].iter().any(|name| {
                    variables[name]
                        .as_str()
                        .is_some_and(|asked| asked.contains(text))
                })
        })
        .count()
}

#[test]
fn every_document_the_index_left_out_and_every_draft_is_listed_past_its_first_page() {
    let mut held = vec![titled(draft("BX-1", "DESIGN: The first draft"), DESIGN)];
    held.extend((0..120).map(|n| draft(&format!("BS-{n}"), &format!("Sketch {n}"))));
    held.extend(plans(300, 20, 2, 150, 10));
    let board = Board::holding(held);
    for n in 0..130 {
        board.github.omit_from_body_index(&format!("BD-{n}"));
    }
    let (listed, sent) = board.list("document", "1000", None);
    let held = ids(&items(&listed));
    assert_eq!(held.iter().filter(|id| id.starts_with("BD-")).count(), 150);
    assert!(held.contains("BX-1"), "a draft past its first page");
    let more = |document, text| asking(&sent, document, text);
    assert_eq!(more(graphql::LISTED_DOCUMENTS_PAGE, "NOT"), 1);
    assert_eq!(more(graphql::LISTED_FORWARD, "is:draft"), 1);
}

#[test]
fn a_document_the_search_holds_nothing_of_is_found_by_reading_the_whole_board() {
    let board = Board::holding(plans(400, 20, 2, 60, 10));
    let long_ago = board
        .github
        .issues()
        .iter()
        .filter_map(|item| item["id"].as_str())
        .find(|id| id.starts_with("BD-"))
        .expect("a document")
        .to_owned();
    board.github.omit_from_the_search(&long_ago);
    let (listed, sent) = board.list("document", "1000", None);
    let held = ids(&items(&listed));
    assert!(held.contains(&long_ago));
    assert_eq!(held.iter().filter(|id| id.starts_with("BD-")).count(), 60);
    assert!(
        sent.iter().any(|(document, _)| document == graphql::BOARD),
        "the board counts an issue more than the search does"
    );
}

#[test]
fn a_document_the_search_is_only_yet_to_hear_of_is_listed_without_reading_the_whole_board() {
    let mut held = plans(400, 20, 2, 60, 10);
    held.push(titled(
        issue("BX-1", "DESIGN: Written a moment ago", None),
        DESIGN,
    ));
    let board = Board::holding(held);
    board.github.omit_from_the_search("BX-1");
    let (listed, sent) = board.list("document", "1000", None);
    assert!(ids(&items(&listed)).contains("BX-1"));
    assert!(
        !sent.iter().any(|(document, _)| document == graphql::BOARD),
        "the board counts an issue more than the search does, and its newest items say which"
    );
}

#[test]
fn more_documents_than_one_search_answers_are_all_listed() {
    // From either end a search answers a thousand, so these take one past that from each.
    let held = (0..2_150)
        .map(|n| {
            let mut short = issue(&format!("BD-{n}"), &format!("DESIGN: Note {n}"), None);
            short["body"] = json!("A note.");
            titled(short, DESIGN)
        })
        .collect();
    let board = Board::holding(held);
    let held = ids(&board.documents_of_an_engine(5_000));
    assert_eq!(
        held.iter().filter(|id| id.starts_with("BD-")).count(),
        2_150
    );
}

#[test]
fn documents_github_cannot_tell_apart_past_its_search_limit_are_refused_as_incomplete() {
    let held = (0..2_150)
        .map(|n| {
            let mut at_once = issue(&format!("BD-{n}"), &format!("DESIGN: Note {n}"), None);
            at_once["body"] = json!("A note.");
            at_once["createdAt"] = json!("2026-02-01T00:00:00Z");
            titled(at_once, DESIGN)
        })
        .collect();
    let board = Board::holding(held);
    let (output, _) = board.run(&["document", "list", "--source", "board", "--json"]);
    assert_eq!(output.status.code(), Some(4), "{}", stdout(&output));
    assert!(
        stderr(&output).contains("this list would be incomplete"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_list_narrowed_by_a_label_or_by_no_project_reads_what_it_narrows() {
    let mut held = plans(300, 30, 3, 30, 10);
    for item in &mut held {
        if ["BP-4", "BD-5"].contains(&item["id"].as_str().unwrap()) {
            item["labels"] = json!([["L-urgent", "urgent"]]);
        }
    }
    held.push(titled(issue("BX-1", "DESIGN: Of no plan", None), DESIGN));
    let board = Board::holding(held);
    let listed = |arguments: &[&str]| {
        let (output, _) = board.run(arguments);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        ids(&items(&serde_json::from_str(&stdout(&output)).unwrap()))
    };
    let generated = |ids: BTreeSet<String>| -> Vec<String> {
        ids.into_iter().filter(|id| id.starts_with('B')).collect()
    };
    for (kind, id) in [("project", "BP-4"), ("document", "BD-5")] {
        let arguments = [
            kind, "list", "--source", "board", "--label", "urgent", "--json",
        ];
        assert_eq!(generated(listed(&arguments)), [id], "{kind}");
    }
    assert_eq!(
        generated(listed(&[
            "document",
            "list",
            "--source",
            "board",
            "--no-project",
            "--json"
        ])),
        ["BX-1"]
    );
}

#[test]
fn a_text_more_issues_hold_than_the_search_answers_is_still_answered_whole() {
    let held = (0..1_050)
        .map(|n| {
            marked(issue(
                &format!("BP-{n}"),
                &format!("Quarterly plan {n}"),
                None,
            ))
        })
        .collect();
    let board = Board::holding(held);
    let (output, sent) = board.run(&[
        "project",
        "list",
        "--source",
        "board",
        "--search",
        "quarterly",
        "--in",
        "title",
        "--limit",
        "2000",
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let listed = items(&serde_json::from_str(&stdout(&output)).unwrap());
    assert_eq!(ids(&listed).len(), 1_050, "the search alone answers 1,000");
    assert!(
        sent.iter()
            .any(|(document, _)| document == graphql::LISTED_ITEMS),
        "what the search could not answer is listed instead"
    );
}

#[test]
fn a_list_github_cannot_give_whole_is_refused_saying_it_would_be_incomplete() {
    // More projects than the search answers, and the board's own items behind on every one: what
    // lies past the search's last result can be read nowhere.
    let held: Vec<Value> = (0..1_001)
        .map(|n| marked(issue(&format!("BP-{n}"), &format!("Board plan {n}"), None)))
        .collect();
    let board = Board::holding(held);
    for n in 0..1_001 {
        board.github.leave_out_of_the_items(&format!("BP-{n}"));
    }
    let (output, _) = board.run(&["project", "list", "--source", "board", "--json"]);
    assert_eq!(output.status.code(), Some(4), "{}", stdout(&output));
    let said = stderr(&output);
    assert!(
        said.contains("this list would be incomplete") && said.contains("stops at 1000"),
        "{said}"
    );
    let answer: Value = serde_json::from_str(&stdout(&output)).expect("JSON");
    assert_eq!(answer["items"], json!([]), "nothing passes for the whole");
}

#[test]
fn an_item_gone_by_the_time_it_is_read_is_left_out_and_one_read_refused_fails_the_list() {
    let board = Board::holding(plans(120, 30, 3, 30, 10));
    board.github.vanish_before_it_is_read("BD-7");
    let (listed, _) = board.list("document", "100", None);
    let held = ids(&items(&listed));
    assert!(!held.contains("BD-7") && held.contains("BD-8"), "{held:?}");

    // One a person made a task of in between is no document any more.
    board
        .github
        .rewrite_before_it_is_read("BD-9", "No longer a design.");
    let (listed, _) = board.list("document", "100", None);
    let held = ids(&items(&listed));
    assert!(!held.contains("BD-9") && held.contains("BD-8"), "{held:?}");

    board.github.refuse_once("fragment ListedItem");
    let (output, _) = board.run(&["document", "list", "--source", "board", "--json"]);
    assert_eq!(output.status.code(), Some(4), "{}", stdout(&output));
    assert!(
        stderr(&output).contains("Something went wrong"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_long_lived_engine_lists_the_board_afresh_once_its_command_is_over() {
    let board = Board::holding(plans(120, 30, 3, 30, 10));
    let engine = board.engine();
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let documents = || -> Vec<(String, String)> {
        let request = every_document(100);
        runtime
            .block_on(engine.documents(&request))
            .expect("listed")
            .items
            .into_iter()
            .map(|document| (document.id.native.0, document.item.title))
            .collect()
    };
    let title = |listed: &[(String, String)], wanted: &str| {
        listed
            .iter()
            .find(|(id, _)| id == wanted)
            .map(|(_, title)| title.clone())
    };
    let first = documents();
    assert!(title(&first, "BD-0").is_some() && title(&first, "BT-3").is_none());

    // A person renames one document, makes a task of another and a document of a task. Within the
    // command nothing else is taken to write the board, so what it found stands.
    board.github.edit_title("BD-0", "DESIGN: Renamed since");
    board.github.edit_body("BD-2", "No longer a design.");
    board.github.edit_title("BT-3", "DESIGN: Written up since");
    let recorded = slotted(
        "Written up.",
        &json!({"onetaskgraph.title_template": DESIGN}),
    );
    board.github.edit_body("BT-3", &recorded);
    assert_eq!(documents(), first);

    runtime
        .block_on(engine.end_command())
        .expect("the command ends");
    let after = documents();
    assert_eq!(title(&after, "BD-0").as_deref(), Some("Renamed since"));
    assert_eq!(title(&after, "BD-2"), None);
    assert_eq!(title(&after, "BT-3").as_deref(), Some("Written up since"));
}

/// How many requests of one kind a listing has under way at once.
fn side_by_side(document: &str) -> usize {
    match document {
        // The walk's two ends.
        graphql::LISTED_FORWARD | graphql::LISTED_BACKWARD | graphql::LISTED_DOCUMENTS_PAGE => 2,
        // The board's half of a document listing's beginning, and the search's.
        graphql::LISTED_NEWEST | graphql::LISTED_DOCUMENTS => 2,
        graphql::LISTED_BODIES | graphql::LISTED_DETAILS => 4,
        _ => 1,
    }
}

#[test]
fn a_page_s_items_are_read_side_by_side_and_so_are_the_two_ends_of_a_walk() {
    // A page of a hundred is four reads of it.
    let board = Board::holding(plans(400, 30, 3, 130, 10));
    let (config, reads) = Meeting::before(
        &board.config,
        &["fragment ListedItem"],
        side_by_side(graphql::LISTED_DETAILS),
    );
    board.configure(&config);
    let (listed, _) = board.list("document", "100", None);
    assert_eq!(items(&listed).len(), 100);
    assert!(reads.happened(), "four reads under way at once");

    // The board's half of a document listing and the search's.
    let (config, halves) = Meeting::before(
        &board.config,
        &["newest:items(last:$first)", "unslotted:search("],
        side_by_side(graphql::LISTED_DOCUMENTS),
    );
    board.configure(&config);
    board.list("document", "1", None);
    assert!(halves.happened(), "both halves under way at once");

    // Three hundred and fifty of either kind: a first page, then a pair from both ends, then the
    // rest.
    for (kind, prefix, board, ends, pages) in [
        (
            "document",
            "BD-",
            Board::holding(plans(500, 30, 3, 350, 10)),
            &["type:$type,first:$first,after:$after"][..],
            (
                graphql::LISTED_DOCUMENTS_PAGE,
                graphql::LISTED_DOCUMENTS_PAGE,
                3,
            ),
        ),
        (
            "project",
            "BP-",
            Board::holding(plans(500, 350, 240, 30, 10)),
            &["after:$after,query:$filter", "before:$before,query:$filter"][..],
            (graphql::LISTED_FORWARD, graphql::LISTED_BACKWARD, 3),
        ),
    ] {
        let (config, ends) = Meeting::before(&board.config, ends, 2);
        board.configure(&config);
        let (listed, sent) = board.list(kind, "1000", None);
        assert!(ends.happened(), "{kind}: both ends under way at once");
        let held = ids(&items(&listed));
        assert_eq!(held.iter().filter(|id| id.starts_with(prefix)).count(), 350);
        let (one, other, expected) = pages;
        assert_eq!(
            sent.iter()
                .filter(|(document, _)| document == one || document == other)
                .count(),
            expected,
            "{kind}: each page is read once, from one end or the other"
        );
    }
}

/// What one request was recorded taking, by its kind and how many rows or ids it asks for.
///
/// # Errors
///
/// Names the kind of a request nothing was recorded for.
fn recorded_millis(document: &str, variables: &Value) -> Result<u64, String> {
    let asked = variables["first"].as_u64().unwrap_or_else(|| {
        (0..100)
            .filter(|slot| variables[format!("send{slot}")] == json!(true))
            .count() as u64
    });
    RECORDED
        .iter()
        .find(|(kind, most, _)| *kind == document && asked <= *most)
        .map(|(_, _, millis)| *millis)
        .ok_or_else(|| {
            let kind = graphql::DOCUMENTS
                .iter()
                .find(|(known, _)| *known == document)
                .map_or("an unknown document", |(_, doing)| doing);
            format!("no latency is recorded for {kind:?} asking for {asked}")
        })
}

/// One phase of a listing: what it does, its requests, and the milliseconds it waited for them.
struct PhaseCost {
    doing: &'static str,
    requests: u64,
    points: u64,
    millis: u64,
}

/// Whether `next` was under way beside `one`, which was sent just before it: one of the same kind,
/// but for a walk, whose lone last page is no pair — a pair is a request from either end — and for
/// a document listing's two halves.
fn beside(one: &(String, Value), next: &(String, Value)) -> bool {
    let kinds = [one.0.as_str(), next.0.as_str()];
    let both_of = |pair: [&str; 2]| pair.iter().all(|kind| kinds.contains(kind));
    let oldest_first = |sent: &(String, Value)| {
        sent.1["search"]
            .as_str()
            .is_some_and(|search| search.ends_with("sort:created-asc"))
    };
    match one.0.as_str() {
        graphql::LISTED_FORWARD | graphql::LISTED_BACKWARD => {
            both_of([graphql::LISTED_FORWARD, graphql::LISTED_BACKWARD])
        }
        graphql::LISTED_NEWEST | graphql::LISTED_DOCUMENTS => {
            both_of([graphql::LISTED_NEWEST, graphql::LISTED_DOCUMENTS])
        }
        graphql::LISTED_DOCUMENTS_PAGE => {
            one.0 == next.0 && oldest_first(one) != oldest_first(next)
        }
        _ => one.0 == next.0,
    }
}

/// What `sent` waited for, phase by phase: each request at its recorded latency, those of one kind
/// sent side by side as the longest of them.
fn charged(sent: &[(String, Value)]) -> Result<Vec<PhaseCost>, String> {
    let doing = |document: &str| match document {
        graphql::LISTED_ITEMS | graphql::LISTED_NEWEST | graphql::LISTED_DOCUMENTS => "first page",
        graphql::LISTED_FORWARD | graphql::LISTED_BACKWARD | graphql::LISTED_DOCUMENTS_PAGE => {
            "later pages"
        }
        graphql::LISTED_BODIES => "kinds",
        graphql::LISTED_DETAILS => "items of the page",
        _ => "other",
    };
    let mut phases: Vec<PhaseCost> = Vec::new();
    let mut at = 0;
    while at < sent.len() {
        let phase = doing(&sent[at].0);
        let mut together = 1;
        while together < side_by_side(&sent[at].0)
            && sent
                .get(at + together)
                .is_some_and(|next| beside(&sent[at], next))
        {
            together += 1;
        }
        let mut longest = 0;
        let mut points = 0;
        for (document, variables) in &sent[at..at + together] {
            longest = longest.max(recorded_millis(document, variables)?);
            points += points_of(document, variables);
        }
        if phases.last().is_none_or(|last| last.doing != phase) {
            phases.push(PhaseCost {
                doing: phase,
                requests: 0,
                points: 0,
                millis: 0,
            });
        }
        let last = phases.last_mut().expect("just pushed");
        last.requests += together as u64;
        last.points += points;
        last.millis += longest;
        at += together;
    }
    Ok(phases)
}

#[test]
fn a_request_of_a_kind_no_latency_was_recorded_for_is_named_and_never_priced() {
    let sent = |document: &str, variables: Value| vec![(document.to_owned(), variables)];
    let refused = |sent: Vec<(String, Value)>| charged(&sent).err().expect("nothing to charge it");
    let whole = refused(sent(graphql::BOARD, json!({"first": 100})));
    assert!(whole.contains("reading the board"), "{whole}");
    let larger = refused(sent(graphql::LISTED_ITEMS, json!({"first": 250})));
    assert!(larger.contains("asking for 250"), "{larger}");
}

#[test]
fn the_two_unscoped_lists_cost_what_their_requests_were_recorded_at() {
    let board = Board::holding(plans(ITEMS, PROJECTS, EMPTY, DOCUMENTS, LOOSE));
    let mut commands = Vec::new();
    let mut slowest: f64 = 0.0;
    let mut details = Vec::new();
    for (kind, prefix) in [("document", "BD-"), ("project", "BP-")] {
        let started = Instant::now();
        let (output, sent) = board.run(&[kind, "list", "--source", "board", "--json"]);
        let own = started.elapsed().as_secs_f64();
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let listed: Value = serde_json::from_str(&stdout(&output)).expect("JSON");
        assert!(listed["next"].is_string(), "one page of more than one");
        let held = ids(&items(&listed));
        assert_eq!(held.len(), 50, "a page of the default size");
        assert!(
            held.iter().filter(|id| id.starts_with(prefix)).count() >= 45,
            "the generated {kind}s, beside the shared dataset's own"
        );

        let phases = charged(&sent).unwrap_or_else(|unpriced| panic!("{kind} list: {unpriced}"));
        assert!(
            phases.iter().all(|phase| phase.doing != "other"),
            "every request is one a listing sends"
        );
        let waited: u64 = phases.iter().map(|phase| phase.millis).sum();
        let seconds = own + waited as f64 / 1_000.0;
        slowest = slowest.max(seconds);
        // The rows GitHub was asked for: each page of each connection, and each item by its id.
        let rows: u64 = sent
            .iter()
            .map(|(document, variables)| {
                let pages = document.matches("first:$first").count()
                    + document.matches("last:$first").count();
                variables["first"].as_u64().map_or_else(
                    || {
                        (0..100)
                            .filter(|slot| variables[format!("send{slot}")] == json!(true))
                            .count() as u64
                    },
                    |first| first * pages as u64,
                )
            })
            .sum();
        details.push(format!(
            "{kind} list {seconds:.1} s, {own:.2} of them its own: {}; {rows} rows asked for, {} \
             points",
            phases
                .iter()
                .map(|phase| format!(
                    "{} {} requests {:.1} s",
                    phase.doing,
                    phase.requests,
                    phase.millis as f64 / 1_000.0
                ))
                .collect::<Vec<_>>()
                .join(", "),
            phases.iter().map(|phase| phase.points).sum::<u64>(),
        ));
        commands.push(json!({
            "command": format!("{kind} list"), "own_seconds": own, "seconds": seconds,
            "rows": rows,
            "phases": phases.iter().map(|phase| json!({"phase": phase.doing,
                "requests": phase.requests, "points": phase.points, "millis": phase.millis}))
                .collect::<Vec<_>>(),
        }));
    }
    let directory = directory();
    std::fs::create_dir_all(&directory).expect("the telemetry directory");
    std::fs::write(
        onetaskgraph_e2e_support::telemetry::file_in(&directory, BUDGET),
        json!({"budget": BUDGET, "value": slowest, "workload": WORKLOAD, "commands": commands,
               "detail": details.join(". ")})
        .to_string(),
    )
    .expect("the telemetry file");
}
