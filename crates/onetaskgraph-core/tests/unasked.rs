//! A project's graph as a **Rust caller** loads it when a source declared private stops
//! answering part way: what that source answered stands, it is named once, it is not asked
//! again, and a caller asking for a complete graph is refused.
//!
//! The source that stops answering is real `in-memory` work behind a wrapper that fails its
//! reads from the second on — a fault at the plugin boundary, which is the one thing a test
//! cannot ask a real hosted source for on cue. The graph is the real `Engine::project_graph`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use onetaskgraph_core::config::{Routes, SourceVisibility};
use onetaskgraph_core::{
    Completeness, ConfiguredSource, Engine, EngineError, GlobalId, ProjectGraphRequest,
    ResolvedSource,
};
use onetaskgraph_plugin_api::{
    Capabilities, DependencyEdge, Health, Label, NativeId, Page, PageRequest, Project,
    ProjectQuery, SecretResolver, SourceError, SourceName, SourcePlugin, Support, Task, TaskQuery,
    TaskSource,
};
use secrecy::SecretString;
use serde_json::{Value, json};

/// No source here needs a credential.
struct NoSecrets;
impl SecretResolver for NoSecrets {
    fn get(&self, _var: &str) -> Option<SecretString> {
        None
    }
}

fn name(value: &str) -> SourceName {
    SourceName::new(value).expect("a valid source name")
}

fn id(value: &str) -> GlobalId {
    value.parse().expect("a qualified id")
}

fn built(source: &str, config: &Value) -> Box<dyn TaskSource> {
    onetaskgraph_in_memory::Plugin
        .build(&name(source), config, &NoSecrets)
        .expect("the in-memory plugin builds")
}

/// A source that answers its first `answers` task reads and is unreachable for every one
/// after, counting every task read it is asked.
struct StopsAnswering {
    inner: Box<dyn TaskSource>,
    answers: u32,
    asked: Arc<AtomicU32>,
    /// How many tasks a page of it holds at most, when a test says.
    page: Option<u32>,
    /// Whether it leaves a metadata predicate to the engine, answering every task.
    unfiltered: bool,
}

#[async_trait::async_trait]
impl TaskSource for StopsAnswering {
    fn kind(&self) -> &'static str {
        "stops-answering"
    }

    fn capabilities(&self) -> Capabilities {
        let mut capabilities = self.inner.capabilities();
        if let Some(page) = self.page {
            capabilities.max_page_size = page;
        }
        if self.unfiltered {
            capabilities.filter_by_metadata = Support::Unsupported;
        }
        capabilities
    }

    async fn health(&self) -> Result<Health, SourceError> {
        self.inner.health().await
    }

    async fn get_task(&self, id: &NativeId) -> Result<Option<Task>, SourceError> {
        self.inner.get_task(id).await
    }

    async fn get_project(&self, id: &NativeId) -> Result<Option<Project>, SourceError> {
        self.inner.get_project(id).await
    }

    async fn query_tasks(
        &self,
        query: &TaskQuery,
        page: &PageRequest,
    ) -> Result<Page<Task>, SourceError> {
        if self.asked.fetch_add(1, Ordering::Relaxed) >= self.answers {
            return Err(SourceError::Unavailable {
                message: "the vault stopped answering".to_owned(),
            });
        }
        let mut query = query.clone();
        if self.unfiltered {
            query.metadata.clear();
        }
        self.inner.query_tasks(&query, page).await
    }

    async fn query_projects(
        &self,
        query: &ProjectQuery,
        page: &PageRequest,
    ) -> Result<Page<Project>, SourceError> {
        self.inner.query_projects(query, page).await
    }

    async fn labels(&self, page: &PageRequest) -> Result<Page<Label>, SourceError> {
        self.inner.labels(page).await
    }

    async fn task_dependencies(
        &self,
        id: &NativeId,
        direction: onetaskgraph_plugin_api::Direction,
        page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        self.inner.task_dependencies(id, direction, page).await
    }

    async fn project_dependencies(
        &self,
        id: &NativeId,
        direction: onetaskgraph_plugin_api::Direction,
        page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        self.inner.project_dependencies(id, direction, page).await
    }
}

fn task(id: &str, title: &str, extra: Value) -> Value {
    let mut task = json!({
        "id": id,
        "title": title,
        "status": {"category": "todo", "name": "Todo"},
        "labels": [],
    });
    task.as_object_mut()
        .expect("a task")
        .extend(extra.as_object().expect("extra keys").clone());
    task
}

/// A task of `vault` recording `site:<dependent>` as depending on it, at [`vault_location`].
fn recorder(id: &str, dependent: &str) -> Value {
    let dependent = format!("site:{dependent}");
    task(
        id,
        id,
        json!({"location": vault_location(id), "metadata": {"onetaskgraph.depended_on_by": {
            dependent.clone(): {"id": dependent, "kind": "task"},
        }}}),
    )
}

/// Where `vault` reports its task `id` is.
fn vault_location(id: &str) -> Value {
    json!({"url": format!("https://vault.example/{id}")})
}

/// Each node's `(id, location)`, from the graph's JSON form.
fn locations(graph: &onetaskgraph_core::ProjectGraph) -> Vec<(String, Value)> {
    let document = serde_json::to_value(graph).expect("a graph renders as JSON");
    document["nodes"]
        .as_array()
        .expect("the nodes")
        .iter()
        .map(|node| {
            let id = node["id"].as_str().expect("an id").to_owned();
            (id, node["location"].clone())
        })
        .collect()
}

/// The public `site`, holding project `P-1` and its tasks `T-1`, `T-2` and `T-3` — each landed
/// there by a copy that left an edge of it on the private side, so it carries a copy's record and
/// not the mark of one whose edges are all its own — beside the private `vault`, whose `V-1`,
/// `V-2` and `V-3` each record one of them depending on it, and which answers its first
/// `answers` task reads alone.
fn engine(answers: u32) -> (Engine, Arc<AtomicU32>) {
    engine_marked(answers, json!({}))
}

/// [`engine`], with `site`'s tasks carrying `metadata` beside a copy's record.
fn engine_marked(answers: u32, metadata: Value) -> (Engine, Arc<AtomicU32>) {
    engine_paged(answers, metadata, None, false)
}

/// [`engine_marked`], `vault` answering at most `page` tasks at a time and, when `unfiltered`
/// says so, leaving a metadata predicate to the engine.
fn engine_paged(
    answers: u32,
    metadata: Value,
    page: Option<u32>,
    unfiltered: bool,
) -> (Engine, Arc<AtomicU32>) {
    let mut recorded = json!({"onetaskgraph.copied_destination_version": "sha256:00"});
    recorded
        .as_object_mut()
        .expect("an object")
        .extend(metadata.as_object().expect("metadata").clone());
    let tasks: Vec<Value> = ["T-1", "T-2", "T-3"]
        .map(|id| task(id, id, json!({"project": "P-1", "metadata": recorded})))
        .into();
    let site = built(
        "site",
        &json!({
            "projects": [{"id": "P-1", "title": "Plan",
                          "status": {"category": "todo", "name": "Todo"}, "labels": []}],
            "tasks": tasks,
        }),
    );
    let vault = built(
        "vault",
        &json!({"tasks": match page {
            None => vec![recorder("V-1", "T-1"), recorder("V-2", "T-2"), recorder("V-3", "T-3")],
            // Two that record one task, so what it waits on is past the first page of them.
            Some(_) => vec![recorder("V-1", "T-1"), recorder("V-2", "T-2"), recorder("V-3", "T-1")],
        }}),
    );
    let asked = Arc::new(AtomicU32::new(0));
    let vault = StopsAnswering {
        inner: vault,
        answers,
        asked: Arc::clone(&asked),
        page,
        unfiltered,
    };
    let engine = Engine::new(
        vec![
            ConfiguredSource::Ready(ResolvedSource::adopt(name("site"), site)),
            ConfiguredSource::Ready(ResolvedSource::adopt(name("vault"), Box::new(vault))),
        ],
        vec![name("site"), name("vault")],
    )
    .with_routes(Routes::default().with_visibility(BTreeMap::from([
        (name("site"), SourceVisibility::Public),
        (name("vault"), SourceVisibility::Private),
    ])));
    (engine, asked)
}

fn request(completeness: Completeness) -> ProjectGraphRequest {
    ProjectGraphRequest {
        project: id("site:P-1"),
        direction: None,
        group_by: None,
        completeness,
    }
}

/// The `(prerequisite, dependent)` pairs a graph draws, from its JSON form.
fn edges(graph: &onetaskgraph_core::ProjectGraph) -> Vec<(String, String)> {
    let document = serde_json::to_value(graph).expect("a graph renders as JSON");
    let mut edges: Vec<(String, String)> = document["edges"]
        .as_array()
        .expect("the edges")
        .iter()
        .map(|edge| {
            (
                edge["from"].as_str().expect("a prerequisite").to_owned(),
                edge["to"].as_str().expect("a dependent").to_owned(),
            )
        })
        .collect();
    edges.sort();
    edges
}

#[tokio::test]
async fn a_private_source_that_answers_every_read_draws_every_edge_it_records() {
    let (engine, asked) = engine(u32::MAX);
    let graph = engine
        .project_graph(&request(Completeness::Required))
        .await
        .expect("every source answers");
    assert!(graph.is_complete());
    assert_eq!(
        edges(&graph),
        [
            ("vault:V-1", "site:T-1"),
            ("vault:V-2", "site:T-2"),
            ("vault:V-3", "site:T-3")
        ]
        .map(|(from, to)| (from.to_owned(), to.to_owned()))
    );
    assert_eq!(asked.load(Ordering::Relaxed), 3, "one read per task");
    // Each external node carries where `vault` reports its task is, read by the one read that
    // gave it its title; `site`'s own tasks report none.
    assert_eq!(
        locations(&graph),
        [
            ("site:T-1", Value::Null),
            ("site:T-2", Value::Null),
            ("site:T-3", Value::Null),
            ("vault:V-1", vault_location("V-1")),
            ("vault:V-2", vault_location("V-2")),
            ("vault:V-3", vault_location("V-3")),
        ]
        .map(|(id, location)| (id.to_owned(), location))
    );
}

#[tokio::test]
async fn a_private_source_that_stops_answering_keeps_what_it_answered_and_is_not_asked_again() {
    let (engine, asked) = engine(1);
    let graph = engine
        .project_graph(&request(Completeness::NamingUnasked))
        .await
        .expect("a graph without what vault could not be asked");

    assert!(!graph.is_complete());
    let unanswered: Vec<(&str, &SourceError)> = graph
        .unanswered()
        .iter()
        .map(|entry| {
            let failure = entry.source().expect("a private source not asked");
            (failure.source.as_str(), &failure.error)
        })
        .collect();
    assert_eq!(
        unanswered,
        [(
            "vault",
            &SourceError::Unavailable {
                message: "the vault stopped answering".to_owned()
            }
        )],
        "named once, however many tasks it was not asked about"
    );
    assert_eq!(
        edges(&graph),
        [("vault:V-1".to_owned(), "site:T-1".to_owned())],
        "the edge it answered before it stopped is drawn"
    );
    // That edge's prerequisite is drawn under its qualified id, nothing having been read of
    // it, so it names no location although `vault` holds one for it.
    assert_eq!(
        locations(&graph).last(),
        Some(&("vault:V-1".to_owned(), Value::Null))
    );
    assert_eq!(
        asked.load(Ordering::Relaxed),
        2,
        "asked for the first task, failing the second, and not asked for the third"
    );
}

#[tokio::test]
async fn a_complete_graph_is_refused_once_a_private_source_stops_answering() {
    let (engine, _) = engine(1);
    let refused = engine
        .project_graph(&request(Completeness::Required))
        .await
        .expect_err("a complete graph is refused");
    assert!(
        matches!(
            &refused,
            EngineError::SourceFailed { name, error: SourceError::Unavailable { .. } }
                if name == "vault"
        ),
        "{refused:?}"
    );
}

/// A task whose copy marked every edge of it as on its own record is never asked about of a
/// private source: the graph draws nothing the vault records, and the vault is sent nothing.
#[tokio::test]
async fn a_task_whose_edges_are_on_its_record_is_not_asked_about_of_a_private_source() {
    let (engine, asked) = engine_marked(u32::MAX, json!({"onetaskgraph.edges_on_record": 1}));
    let graph = engine
        .project_graph(&request(Completeness::Required))
        .await
        .expect("a graph that asks the vault nothing");
    assert!(graph.is_complete());
    assert_eq!(edges(&graph), Vec::<(String, String)>::new());
    assert_eq!(
        asked.load(Ordering::Relaxed),
        0,
        "the vault was sent nothing"
    );
}

#[tokio::test]
async fn a_whole_reading_draws_what_a_private_source_records_or_names_it_for_every_task() {
    // Answering: each task's edge is the one `vault` records for it, and nothing is missing.
    let (answering, asked) = engine(u32::MAX);
    let reading = answering
        .read_project(&id("site:P-1"))
        .await
        .expect("the plan reads");
    assert!(reading.unanswered.is_empty(), "{:?}", reading.unanswered);
    for (task, far) in [("T-1", "V-1"), ("T-2", "V-2"), ("T-3", "V-3")] {
        let edges = reading.edges_of(&id(&format!("site:{task}")));
        assert_eq!(edges.len(), 1, "{task}: {edges:?}");
        assert_eq!(edges[0].to.id, id(&format!("vault:{far}")));
    }
    assert!(asked.load(Ordering::Relaxed) > 0);

    // A check of its reviews turns on none of that, so it asks `vault` nothing.
    let before = asked.load(Ordering::Relaxed);
    answering
        .check_project_attestations_batch(&id("site:P-1"), &[], &Default::default(), &[])
        .await
        .expect("nothing to check");
    assert_eq!(asked.load(Ordering::Relaxed), before);

    // Stopping part way, it is named for every task: a launch holds each of them back.
    let (stopping, _) = engine(1);
    let reading = stopping
        .read_project(&id("site:P-1"))
        .await
        .expect("the plan reads without what vault could not be asked");
    for task in ["T-1", "T-2", "T-3"] {
        let unanswered = &reading.unanswered[&id(&format!("site:{task}"))];
        assert_eq!(unanswered.len(), 1, "{task}: {unanswered:?}");
        assert_eq!(
            unanswered[0].source().map(|failure| failure.source.clone()),
            Some(name("vault"))
        );
    }

    // And a caller whose copy marked every edge as on its own record costs `vault` nothing.
    let (marked, asked) = engine_marked(0, json!({"onetaskgraph.edges_on_record": true}));
    let reading = marked
        .read_project(&id("site:P-1"))
        .await
        .expect("the plan reads");
    assert!(reading.unanswered.is_empty());
    assert_eq!(asked.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn what_a_private_source_records_is_read_past_its_first_page_however_it_filters() {
    for unfiltered in [false, true] {
        let (engine, _) = engine_paged(u32::MAX, json!({}), Some(1), unfiltered);
        let reading = engine
            .read_project(&id("site:P-1"))
            .await
            .expect("the plan reads");
        let waits = |task: &str| -> Vec<String> {
            reading
                .edges_of(&id(task))
                .iter()
                .map(|edge| edge.to.id.to_string())
                .collect()
        };
        assert_eq!(
            waits("site:T-1"),
            ["vault:V-1", "vault:V-3"],
            "unfiltered: {unfiltered}"
        );
        assert_eq!(waits("site:T-2"), ["vault:V-2"]);
        assert!(waits("site:T-3").is_empty());
        assert!(reading.unanswered.is_empty());
    }
}
