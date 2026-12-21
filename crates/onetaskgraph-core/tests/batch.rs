//! The batched store calls as a **Rust caller** reaches them, through the engine's public API
//! over real folders of Markdown and a real in-memory source: many searches in one call, a copy
//! holding each counterpart to its own version, many comments and many held updates in one
//! call, and one update written only while its priority guard holds — each answered per item,
//! one item's failure never writing or refusing another's.
//!
//! The journeys that drive the same through the binary are in
//! `crates/onetaskgraph-e2e/tests/e2e/batch.rs`.

use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroU32;
use std::path::Path;

use onetaskgraph_core::{
    BATCH_SCHEMA_VERSION, BatchOutcome, CommentBatch, CommentBatchItem, Config, CopyAction,
    CopyItems, CopyRequest, CopyScope, Engine, EngineError, FindIn, FindQuery, FindRequest,
    FoundTasks, GlobalId, GuardOutcome, UpdateBatch, UpdateBatchItem,
};
use onetaskgraph_plugin_api::{
    MetadataKey, Priority, SecretResolver, SourceName, StatusCategory, Task, TaskUpdate,
};
use secrecy::SecretString;
use serde_json::{Value, json};

struct NoSecrets;
impl SecretResolver for NoSecrets {
    fn get(&self, _var: &str) -> Option<SecretString> {
        None
    }
}

fn engine_over(document: Value) -> Engine {
    let config = Config::from_document(document).expect("a valid configuration");
    Engine::build(&config, &NoSecrets)
}

fn id(value: &str) -> GlobalId {
    value.parse().expect("a qualified id")
}

fn name(value: &str) -> SourceName {
    SourceName::new(value).expect("a source name")
}

/// One task of the fixture: its id, title, status, priority, `myapp.colour` and origin.
type Fixture = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
);

/// Every task of the fixture.
const TASKS: [Fixture; 6] = [
    ("a", "Alpha batch", "todo", "high", "red", None),
    (
        "b",
        "Bravo batch",
        "todo",
        "high",
        "red",
        Some("elsewhere:B-1"),
    ),
    ("c", "Charlie batch", "in-progress", "low", "blue", None),
    ("d", "Delta", "todo", "none", "red", Some("elsewhere:B-1")),
    ("e", "Echo batch", "done", "none", "green", None),
    ("f", "Foxtrot", "todo", "none", "red", None),
];

/// A `plan` folder holding [`TASKS`] and an empty `snap` folder copies land in.
fn folders(root: &Path) -> Engine {
    let tasks = root.join("plan").join("tasks");
    std::fs::create_dir_all(&tasks).expect("the task folder");
    for (native, title, status, priority, colour, origin) in TASKS {
        let origin = origin.map_or_else(String::new, |origin| {
            format!("  onetaskgraph.origin: {origin}\n")
        });
        std::fs::write(
            tasks.join(format!("{native}.md")),
            format!(
                "---\ntitle: {title}\nstatus: {status}\npriority: {priority}\nmetadata:\n  \
                 myapp.colour: {colour}\n{origin}---\nThe {native} body.\n"
            ),
        )
        .expect("a task");
    }
    std::fs::create_dir_all(root.join("snap")).expect("a folder");
    engine_over(json!({
        "sources": {
            "plan": {"plugin": "local-md", "config": {"root": root.join("plan")}},
            "snap": {"plugin": "local-md", "config": {"root": root.join("snap")}},
        },
    }))
}

/// An in-memory source `memory` holding [`TASKS`], with comments and priorities.
fn memory() -> Engine {
    let tasks: Vec<Value> = TASKS
        .iter()
        .map(|(native, title, status, priority, colour, origin)| {
            let mut metadata = json!({"myapp.colour": colour});
            if let Some(origin) = origin {
                metadata["onetaskgraph.origin"] = json!(origin);
            }
            json!({"id": native, "title": title, "labels": [], "priority": priority,
                   "content": format!("The {native} body."),
                   "status": {"category": status, "name": status}, "metadata": metadata})
        })
        .collect();
    engine_over(json!({"sources": {"memory": {
        "plugin": "in-memory",
        "config": {"capabilities": {"priority": "native", "comments": "native"},
                   "tasks": tasks},
    }}}))
}

async fn task(engine: &Engine, task: &str) -> Task {
    engine
        .task(&id(task))
        .await
        .expect("read")
        .items
        .into_iter()
        .next()
        .expect("the task is there")
        .item
}

async fn version(engine: &Engine, of: &str) -> String {
    task(engine, of)
        .await
        .version
        .expect("a task carries its version")
}

fn query(key: &str) -> FindQuery {
    FindQuery {
        key: key.to_owned(),
        text: None,
        fields: FindIn::Both,
        metadata: BTreeMap::new(),
        origin: None,
        status: Vec::new(),
        limit: None,
    }
}

/// The five searches every source is asked: by title text, by a metadata value, by origin, by
/// text and status together, and one nothing matches.
fn five_searches() -> FindRequest {
    FindRequest {
        schema_version: BATCH_SCHEMA_VERSION,
        queries: vec![
            FindQuery {
                text: Some("batch".to_owned()),
                fields: FindIn::Title,
                ..query("text")
            },
            FindQuery {
                metadata: BTreeMap::from([("myapp.colour".to_owned(), "red".to_owned())]),
                ..query("colour")
            },
            FindQuery {
                origin: Some(id("elsewhere:B-1")),
                ..query("origin")
            },
            FindQuery {
                text: Some("batch".to_owned()),
                status: vec![StatusCategory::Todo, StatusCategory::InProgress],
                ..query("open")
            },
            FindQuery {
                text: Some("no task holds this".to_owned()),
                ..query("nothing")
            },
        ],
    }
}

async fn assert_five_searches(engine: &Engine, source: &str) {
    let page = NonZeroU32::new(1).expect("a page");
    let found = engine
        .find_tasks(&name(source), &five_searches(), page)
        .await
        .expect("found");
    let answered: Vec<(String, Vec<String>, bool)> = found
        .answers
        .iter()
        .map(|answer| {
            let mut ids: Vec<String> = answer
                .items
                .iter()
                .map(|item| item.id.native.to_string())
                .collect();
            ids.sort();
            (
                answer.key.clone(),
                ids,
                answer.complete && answer.reason.is_none(),
            )
        })
        .collect();
    let owned = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        answered,
        vec![
            ("text".to_owned(), owned(&["a", "b", "c", "e"]), true),
            ("colour".to_owned(), owned(&["a", "b", "d", "f"]), true),
            ("origin".to_owned(), owned(&["b", "d"]), true),
            ("open".to_owned(), owned(&["a", "b", "c"]), true),
            ("nothing".to_owned(), Vec::new(), true),
        ],
        "{source}: each key holds exactly its matches, across one-task pages",
    );
    let unnarrowed = FindRequest {
        schema_version: BATCH_SCHEMA_VERSION,
        queries: vec![query("everything")],
    };
    match engine.find_tasks(&name(source), &unnarrowed, page).await {
        Err(EngineError::UnnarrowedQuery { key }) => assert_eq!(key, "everything"),
        other => panic!("{source}: an unnarrowed query is refused naming its key, not {other:?}"),
    }
}

#[tokio::test]
async fn many_searches_answer_each_key_with_every_match_across_pages() {
    let root = tempfile::tempdir().expect("a folder");
    assert_five_searches(&folders(root.path()), "plan").await;
    assert_five_searches(&memory(), "memory").await;
}

fn copy(items: &[&str], versions: HashMap<GlobalId, String>) -> CopyRequest {
    CopyRequest {
        items: CopyItems::new(items.iter().map(|item| id(item)).collect()).expect("items"),
        scope: CopyScope::Tasks,
        destination: name("snap"),
        target_task: None,
        into: None,
        match_by: None,
        recreate: false,
        create: false,
        dry_run: false,
        comments: false,
        no_link: false,
        expect: None,
        status_policy: onetaskgraph_core::StatusPolicy::Source,
        statuses: Vec::new(),
        conditions: onetaskgraph_core::CopyConditions {
            versions,
            ..Default::default()
        },
    }
}

fn retitle(title: &str) -> TaskUpdate {
    TaskUpdate {
        title: Some(title.to_owned()),
        ..TaskUpdate::default()
    }
}

#[tokio::test]
async fn a_copy_holds_each_counterpart_to_its_own_version() {
    let root = tempfile::tempdir().expect("a folder");
    let engine = folders(root.path());
    let items = ["plan:a", "plan:b", "plan:c", "plan:d"];
    let first = engine
        .copy(&copy(&items, HashMap::new()))
        .await
        .expect("copied");
    let mut counterparts = HashMap::new();
    for outcome in &first.items {
        let CopyAction::Created {
            destination: Some(destination),
            ..
        } = &outcome.action
        else {
            panic!("the first copy creates every counterpart, not {outcome:?}");
        };
        counterparts.insert(outcome.source.to_string(), destination.to_string());
    }
    let mut read = HashMap::new();
    for (source, counterpart) in &counterparts {
        read.insert(source.clone(), version(&engine, counterpart).await);
    }
    // Another writer moves `b`'s counterpart after it was read.
    engine
        .update_task(
            &id(&counterparts["plan:b"]),
            &retitle("Bravo, edited at snap"),
        )
        .await
        .expect("the other writer");
    let moved_to = version(&engine, &counterparts["plan:b"]).await;
    for item in items {
        let title = format!("{}, revised", task(&engine, item).await.title);
        engine
            .update_task(&id(item), &retitle(&title))
            .await
            .expect("revised");
    }

    let held = HashMap::from([
        (id("plan:a"), read["plan:a"].clone()),
        (id("plan:b"), read["plan:b"].clone()),
    ]);
    let second = engine
        .copy(&copy(&items, held))
        .await
        .expect("copied in part");
    for outcome in &second.items {
        let source = outcome.source.to_string();
        let counterpart = task(&engine, &counterparts[&source]).await;
        if source == "plan:b" {
            let CopyAction::Failed { error } = &outcome.action else {
                panic!("the moved counterpart is refused, not {outcome:?}");
            };
            assert_eq!(error.kind(), "version-moved");
            let held = outcome
                .held
                .as_ref()
                .expect("the refusal carries what it found");
            assert_eq!(held.version.as_deref(), Some(moved_to.as_str()));
            assert_eq!(
                counterpart.title, "Bravo, edited at snap",
                "left as the writer left it"
            );
        } else {
            assert!(
                matches!(outcome.action, CopyAction::Updated { .. }),
                "{source} is copied, not {outcome:?}"
            );
            assert!(
                counterpart.title.ends_with(", revised"),
                "{source}: {}",
                counterpart.title
            );
        }
    }
}

#[tokio::test]
async fn many_comments_are_each_answered_on_their_own() {
    let root = tempfile::tempdir().expect("a folder");
    let engine = folders(root.path());
    let stale = version(&engine, "plan:b").await;
    engine
        .update_task(&id("plan:b"), &retitle("Bravo, moved"))
        .await
        .expect("moved");
    let comment = |item: &str, body: &str, if_version: Option<String>| CommentBatchItem {
        item: item.to_owned(),
        body: body.to_owned(),
        if_version,
    };
    let batch = CommentBatch {
        schema_version: BATCH_SCHEMA_VERSION,
        comments: vec![
            comment("plan:a", "first", None),
            comment("plan:b", "held", Some(stale)),
            comment("plan:c", "third", Some(version(&engine, "plan:c").await)),
            comment("plan:nowhere", "lost", None),
            comment("not an id", "malformed", None),
        ],
    };
    let added = engine
        .add_comments(&name("plan"), &batch)
        .await
        .expect("answered");
    let outcomes: Vec<BatchOutcome> = added.results.iter().map(|result| result.outcome).collect();
    assert_eq!(
        outcomes,
        [
            BatchOutcome::Written,
            BatchOutcome::VersionMoved,
            BatchOutcome::Written,
            BatchOutcome::Error,
            BatchOutcome::Error,
        ]
    );
    assert_eq!(
        added.results[1].current_version.as_deref(),
        Some(version(&engine, "plan:b").await.as_str())
    );
    for (at, named) in [(3, "plan:nowhere"), (4, "not an id")] {
        let reason = added.results[at].reason.as_deref().unwrap_or_default();
        assert!(reason.contains(named), "the reason names {named}: {reason}");
    }
    for (at, item, body) in [(0, "plan:a", "first"), (2, "plan:c", "third")] {
        let written = added.results[at]
            .comment
            .as_ref()
            .expect("the comment written");
        let listed = engine.comments(&id(item)).await.expect("listed").comments;
        assert_eq!(listed.len(), 1, "{item} holds the one comment");
        assert_eq!(listed[0].id, written.id);
        assert_eq!(listed[0].body.as_str(), body);
    }
    assert!(
        engine
            .comments(&id("plan:b"))
            .await
            .expect("listed")
            .comments
            .is_empty()
    );
}

fn every_field(item: &str, if_version: Option<String>) -> UpdateBatchItem {
    UpdateBatchItem {
        item: item.to_owned(),
        if_version,
        body: Some("Rewritten.\n".to_owned()),
        status: Some(StatusCategory::Done),
        priority: Some(Priority::Low),
        when_priority: vec![Priority::High, Priority::None],
        metadata: BTreeMap::from([("myapp.colour".to_owned(), json!("black"))]),
        ..UpdateBatchItem::default()
    }
}

/// A task's content, `myapp.colour`, status and priority.
async fn fields(
    engine: &Engine,
    of: &str,
) -> (Option<String>, Option<Value>, StatusCategory, Priority) {
    let task = task(engine, of).await;
    let colour = task.metadata.get("myapp.colour").cloned();
    (task.content, colour, task.status.category, task.priority)
}

async fn assert_many_updates(engine: &Engine, source: &str) {
    let named = |native: &str| format!("{source}:{native}");
    let stale = version(engine, &named("b")).await;
    engine
        .update_task(&id(&named("b")), &retitle("Bravo, moved"))
        .await
        .expect("moved");
    let moved_to = version(engine, &named("b")).await;
    let b_before = fields(engine, &named("b")).await;
    let c_before = fields(engine, &named("c")).await;
    let batch = UpdateBatch {
        schema_version: BATCH_SCHEMA_VERSION,
        updates: vec![
            every_field(&named("a"), Some(version(engine, &named("a")).await)),
            every_field(&named("b"), Some(stale)),
            every_field(&named("c"), None),
            every_field(&named("nowhere"), None),
        ],
    };
    let updated = engine
        .update_tasks(&name(source), &batch)
        .await
        .expect("answered");
    let outcomes: Vec<BatchOutcome> = updated
        .results
        .iter()
        .map(|result| result.outcome)
        .collect();
    assert_eq!(
        outcomes,
        [
            BatchOutcome::Written,
            BatchOutcome::VersionMoved,
            BatchOutcome::Held,
            BatchOutcome::Error,
        ],
        "{source}"
    );
    assert_eq!(
        updated.results[0].version,
        Some(version(engine, &named("a")).await)
    );
    assert_eq!(
        updated.results[1].current_version.as_deref(),
        Some(moved_to.as_str())
    );
    let reason = updated.results[3].reason.as_deref().unwrap_or_default();
    assert!(reason.contains(&named("nowhere")), "{source}: {reason}");

    let (content, colour, status, priority) = fields(engine, &named("a")).await;
    assert_eq!(
        content.as_deref().map(str::trim_end),
        Some("Rewritten."),
        "{source}"
    );
    assert_eq!(
        (colour, status, priority),
        (Some(json!("black")), StatusCategory::Done, Priority::Low),
        "{source}: every field of the written update landed"
    );
    assert_eq!(
        fields(engine, &named("b")).await,
        b_before,
        "{source}: nothing of b"
    );
    assert_eq!(
        fields(engine, &named("c")).await,
        c_before,
        "{source}: nothing of c"
    );
}

#[tokio::test]
async fn many_updates_write_every_field_or_none() {
    let root = tempfile::tempdir().expect("a folder");
    assert_many_updates(&folders(root.path()), "plan").await;
    assert_many_updates(&memory(), "memory").await;
}

#[tokio::test]
async fn a_guarded_update_writes_every_field_only_while_its_guard_holds() {
    let root = tempfile::tempdir().expect("a folder");
    let engine = folders(root.path());
    let update = TaskUpdate {
        content: Some("Guarded.\n".to_owned()),
        priority: Some(Priority::Urgent),
        metadata_set: BTreeMap::from([(
            MetadataKey::new("myapp.colour").expect("a key"),
            json!("black"),
        )]),
        ..TaskUpdate::default()
    };

    let c_before = fields(&engine, "plan:c").await;
    let held = engine
        .update_task_when(&id("plan:c"), &update, &[Priority::High], None)
        .await
        .expect("answered");
    let guard = held.guard.expect("the guard reports");
    assert_eq!(guard.outcome(), GuardOutcome::Held);
    assert_eq!(guard.condition().held, Priority::Low);
    assert!(held.written.is_empty());
    assert_eq!(
        fields(&engine, "plan:c").await,
        c_before,
        "nothing of a held update"
    );

    let written = engine
        .update_task_when(&id("plan:a"), &update, &[Priority::High], None)
        .await
        .expect("written");
    assert_eq!(
        written.guard.expect("the guard reports").outcome(),
        GuardOutcome::Written
    );
    let (content, colour, _, priority) = fields(&engine, "plan:a").await;
    assert_eq!(content.as_deref().map(str::trim_end), Some("Guarded."));
    assert_eq!((colour, priority), (Some(json!("black")), Priority::Urgent));

    // Held to a version the task has moved past, the guard is never reached.
    let stale = version(&engine, "plan:b").await;
    engine
        .update_task(&id("plan:b"), &retitle("Bravo, moved"))
        .await
        .expect("moved");
    let refused = engine
        .update_task_when(&id("plan:b"), &update, &[Priority::High], Some(&stale))
        .await;
    match refused {
        Err(EngineError::VersionMoved { found, .. }) => {
            assert_eq!(found, version(&engine, "plan:b").await);
        }
        other => panic!("a moved task is refused as moved, not {other:?}"),
    }
    assert_eq!(task(&engine, "plan:b").await.priority, Priority::High);
}

/// How a [`Miscounted`] source gets the count of its batched answers wrong.
#[derive(Clone, Copy, Debug)]
enum Miscount {
    /// The last item's answer left out.
    Short,
    /// The first item's answer given twice.
    Long,
    /// Every answer counted right, but each batched search page answered as though it had
    /// asked for a hundred rows, whatever it asked.
    Wide,
}

/// A real folder of Markdown whose batched writes are made as the folder makes them and then
/// answered with one answer too few or too many — a plugin defect only an in-process source can
/// have, since a hosted one is always answered by the trait's defaults.
struct Miscounted {
    inner: Box<dyn onetaskgraph_plugin_api::TaskSource>,
    miscount: Miscount,
}

impl Miscounted {
    fn miscounted<T: Clone>(&self, mut answers: Vec<T>) -> Vec<T> {
        match self.miscount {
            Miscount::Short => {
                answers.pop();
            }
            Miscount::Long => answers.push(answers[0].clone()),
            Miscount::Wide => {}
        }
        answers
    }
}

#[async_trait::async_trait]
impl onetaskgraph_plugin_api::TaskSource for Miscounted {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    fn capabilities(&self) -> onetaskgraph_plugin_api::Capabilities {
        self.inner.capabilities()
    }
    fn writes(&self) -> onetaskgraph_plugin_api::WriteSupport {
        self.inner.writes()
    }
    async fn health(
        &self,
    ) -> Result<onetaskgraph_plugin_api::Health, onetaskgraph_plugin_api::SourceError> {
        self.inner.health().await
    }
    async fn get_task(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
    ) -> Result<Option<Task>, onetaskgraph_plugin_api::SourceError> {
        self.inner.get_task(id).await
    }
    async fn get_project(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
    ) -> Result<Option<onetaskgraph_plugin_api::Project>, onetaskgraph_plugin_api::SourceError>
    {
        self.inner.get_project(id).await
    }
    async fn query_tasks(
        &self,
        query: &onetaskgraph_plugin_api::TaskQuery,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<onetaskgraph_plugin_api::Page<Task>, onetaskgraph_plugin_api::SourceError> {
        self.inner.query_tasks(query, page).await
    }
    async fn query_projects(
        &self,
        query: &onetaskgraph_plugin_api::ProjectQuery,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::Project>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.inner.query_projects(query, page).await
    }
    async fn labels(
        &self,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::Label>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.inner.labels(page).await
    }
    async fn task_dependencies(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
        direction: onetaskgraph_plugin_api::Direction,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::DependencyEdge>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.inner.task_dependencies(id, direction, page).await
    }
    async fn project_dependencies(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
        direction: onetaskgraph_plugin_api::Direction,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::DependencyEdge>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.inner.project_dependencies(id, direction, page).await
    }
    async fn task_comments(
        &self,
        task: &onetaskgraph_plugin_api::NativeId,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        Option<onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::Comment>>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.inner.task_comments(task, page).await
    }
    async fn query_tasks_batch(
        &self,
        asks: &[(
            onetaskgraph_plugin_api::TaskQuery,
            onetaskgraph_plugin_api::PageRequest,
        )],
    ) -> Vec<Result<onetaskgraph_plugin_api::Page<Task>, onetaskgraph_plugin_api::SourceError>>
    {
        if matches!(self.miscount, Miscount::Wide) {
            let wide: Vec<_> = asks
                .iter()
                .map(|(query, page)| {
                    let page = onetaskgraph_plugin_api::PageRequest {
                        cursor: page.cursor.clone(),
                        limit: 100,
                    };
                    (query.clone(), page)
                })
                .collect();
            return self.inner.query_tasks_batch(&wide).await;
        }
        self.miscounted(self.inner.query_tasks_batch(asks).await)
    }
    async fn get_task_details(
        &self,
        ids: &[onetaskgraph_plugin_api::NativeId],
        comments: Option<&onetaskgraph_plugin_api::PageRequest>,
    ) -> Vec<
        Result<
            Option<onetaskgraph_plugin_api::TaskDetailRead>,
            onetaskgraph_plugin_api::SourceError,
        >,
    > {
        self.miscounted(self.inner.get_task_details(ids, comments).await)
    }
    async fn add_comments(
        &self,
        comments: &[onetaskgraph_plugin_api::BatchComment],
    ) -> Vec<
        Result<
            onetaskgraph_plugin_api::BatchAnswer<onetaskgraph_plugin_api::Comment>,
            onetaskgraph_plugin_api::SourceError,
        >,
    > {
        self.miscounted(self.inner.add_comments(comments).await)
    }
    async fn update_tasks(
        &self,
        updates: &[onetaskgraph_plugin_api::BatchUpdate],
    ) -> Vec<
        Result<
            onetaskgraph_plugin_api::BatchAnswer<onetaskgraph_plugin_api::TaskUpdateOutcome>,
            onetaskgraph_plugin_api::SourceError,
        >,
    > {
        self.miscounted(self.inner.update_tasks(updates).await)
    }
    async fn metering(
        &self,
    ) -> Result<Option<onetaskgraph_plugin_api::Metering>, onetaskgraph_plugin_api::SourceError>
    {
        self.inner.metering().await
    }
}

/// The `plan` folder of [`folders`] behind a [`Miscounted`] source.
fn miscounted(root: &Path, miscount: Miscount) -> Engine {
    use onetaskgraph_plugin_api::SourcePlugin as _;
    drop(folders(root));
    let plan = name("plan");
    let inner = onetaskgraph_local_md::Plugin
        .build(&plan, &json!({"root": root.join("plan")}), &NoSecrets)
        .expect("the local-md plugin builds");
    let source = onetaskgraph_core::ResolvedSource::adopt(
        plan.clone(),
        Box::new(Miscounted { inner, miscount }),
    );
    Engine::new(
        vec![onetaskgraph_core::ConfiguredSource::Ready(source)],
        vec![plan],
    )
}

#[tokio::test]
async fn a_source_answering_too_few_batched_answers_leaves_the_last_item_an_error_naming_both_counts()
 {
    let root = tempfile::tempdir().expect("a folder");
    let engine = miscounted(root.path(), Miscount::Short);
    let comment = |item: &str| CommentBatchItem {
        item: item.to_owned(),
        body: "Counted.".to_owned(),
        if_version: None,
    };
    let added = engine
        .add_comments(
            &name("plan"),
            &CommentBatch {
                schema_version: BATCH_SCHEMA_VERSION,
                comments: vec![comment("plan:a"), comment("plan:c"), comment("plan:e")],
            },
        )
        .await
        .expect("answered");
    let outcomes: Vec<BatchOutcome> = added.results.iter().map(|result| result.outcome).collect();
    assert_eq!(
        outcomes,
        [
            BatchOutcome::Written,
            BatchOutcome::Written,
            BatchOutcome::Error
        ]
    );
    let reason = added.results[2].reason.as_deref().unwrap_or_default();
    assert!(
        reason.contains("answered 2 answers to the 3 items") && reason.contains("unanswered"),
        "{reason}"
    );

    let updated = engine
        .update_tasks(
            &name("plan"),
            &UpdateBatch {
                schema_version: BATCH_SCHEMA_VERSION,
                updates: vec![
                    UpdateBatchItem {
                        item: "plan:a".to_owned(),
                        title: Some("Alpha, counted".to_owned()),
                        ..UpdateBatchItem::default()
                    },
                    UpdateBatchItem {
                        item: "plan:c".to_owned(),
                        title: Some("Charlie, counted".to_owned()),
                        ..UpdateBatchItem::default()
                    },
                ],
            },
        )
        .await
        .expect("answered");
    let outcomes: Vec<BatchOutcome> = updated
        .results
        .iter()
        .map(|result| result.outcome)
        .collect();
    assert_eq!(outcomes, [BatchOutcome::Written, BatchOutcome::Error]);
    assert_eq!(task(&engine, "plan:a").await.title, "Alpha, counted");
}

#[tokio::test]
async fn a_source_answering_too_many_batched_answers_leaves_every_item_an_error_to_read_again() {
    let root = tempfile::tempdir().expect("a folder");
    let engine = miscounted(root.path(), Miscount::Long);
    let updated = engine
        .update_tasks(
            &name("plan"),
            &UpdateBatch {
                schema_version: BATCH_SCHEMA_VERSION,
                updates: vec![
                    UpdateBatchItem {
                        item: "plan:a".to_owned(),
                        title: Some("Alpha, overcounted".to_owned()),
                        ..UpdateBatchItem::default()
                    },
                    UpdateBatchItem {
                        item: "plan:c".to_owned(),
                        title: Some("Charlie, overcounted".to_owned()),
                        ..UpdateBatchItem::default()
                    },
                ],
            },
        )
        .await
        .expect("answered");
    for result in &updated.results {
        assert_eq!(result.outcome, BatchOutcome::Error, "{result:?}");
        let reason = result.reason.as_deref().unwrap_or_default();
        assert!(
            reason.contains("answered 3 answers to the 2 items")
                && reason.contains("read it before sending it again"),
            "{reason}"
        );
    }
    // Each update was sent, and the folder made it: the error says so rather than claiming
    // nothing landed.
    assert_eq!(task(&engine, "plan:a").await.title, "Alpha, overcounted");
}

/// Two searches of `plan`, each matching titles alone: `batch` (four tasks) and `Delta` (one).
fn two_searches() -> FindRequest {
    let titled = |key: &str, text: &str| FindQuery {
        text: Some(text.to_owned()),
        fields: FindIn::Title,
        ..query(key)
    };
    FindRequest {
        schema_version: BATCH_SCHEMA_VERSION,
        queries: vec![titled("batch", "batch"), titled("delta", "Delta")],
    }
}

#[tokio::test]
async fn a_source_answering_too_few_searches_leaves_the_last_one_incomplete_and_the_first_whole() {
    let root = tempfile::tempdir().expect("a folder");
    let engine = miscounted(root.path(), Miscount::Short);
    let found = engine
        .find_tasks(
            &name("plan"),
            &two_searches(),
            NonZeroU32::new(10).expect("a page"),
        )
        .await
        .expect("answered");
    assert!(found.answers[0].complete, "{:?}", found.answers[0]);
    assert_eq!(found.answers[0].items.len(), 4);
    assert!(!found.answers[1].complete, "{:?}", found.answers[1]);
    let reason = found.answers[1].reason.as_deref().unwrap_or_default();
    assert!(
        reason.contains("answered 1 answers to the 2 items"),
        "{reason}"
    );
}

#[tokio::test]
async fn a_source_answering_more_rows_than_asked_is_cut_to_the_limit_and_limited_only_when_a_page_follows()
 {
    let root = tempfile::tempdir().expect("a folder");
    let engine = miscounted(root.path(), Miscount::Wide);
    let limited = |key: &str, limit: u32| FindQuery {
        key: key.to_owned(),
        limit: NonZeroU32::new(limit),
        ..two_searches().queries[0].clone()
    };
    let request = FindRequest {
        schema_version: BATCH_SCHEMA_VERSION,
        queries: vec![
            two_searches().queries[0].clone(),
            limited("two", 2),
            limited("four", 4),
        ],
    };
    let found = engine
        .find_tasks(&name("plan"), &request, NonZeroU32::new(1).expect("a page"))
        .await
        .expect("answered");
    let every: Vec<String> = found.answers[0]
        .items
        .iter()
        .map(|item| item.id.to_string())
        .collect();
    assert_eq!(every.len(), 4, "one wide page holds every match: {found:?}");
    let answered: Vec<(Vec<String>, bool, bool)> = found
        .answers
        .iter()
        .map(|answer| {
            (
                answer
                    .items
                    .iter()
                    .map(|item| item.id.to_string())
                    .collect(),
                answer.complete,
                answer.limited,
            )
        })
        .collect();
    assert_eq!(
        answered,
        [
            (every.clone(), true, false),
            // Cut to the first two, but `limited` says only that the source offered a next
            // page, and this one offered none.
            (every[..2].to_vec(), true, false),
            (every.clone(), true, false),
        ]
    );

    // The same folder answering pages as asked: the limit is reached with a next page offered.
    let paged = engine_over(json!({"sources": {"plan": {
        "plugin": "local-md", "config": {"root": root.path().join("plan")}}}}));
    let found = paged
        .find_tasks(&name("plan"), &request, NonZeroU32::new(1).expect("a page"))
        .await
        .expect("answered");
    let two = &found.answers[1];
    let ids: Vec<String> = two.items.iter().map(|item| item.id.to_string()).collect();
    assert_eq!(
        (ids, two.complete, two.limited),
        (every[..2].to_vec(), true, true),
        "{found:?}"
    );
}

#[tokio::test]
async fn a_source_answering_too_many_searches_leaves_every_one_incomplete() {
    let root = tempfile::tempdir().expect("a folder");
    let engine = miscounted(root.path(), Miscount::Long);
    let found = engine
        .find_tasks(
            &name("plan"),
            &two_searches(),
            NonZeroU32::new(10).expect("a page"),
        )
        .await
        .expect("answered");
    for answer in &found.answers {
        assert!(!answer.complete, "{answer:?}");
        assert!(answer.items.is_empty(), "{answer:?}");
        let reason = answer.reason.as_deref().unwrap_or_default();
        assert!(
            reason.contains("answered 3 answers to the 2 items"),
            "{reason}"
        );
    }
}

#[tokio::test]
async fn comments_since_over_a_source_miscounting_its_details_reads_each_task_on_its_own() {
    for miscount in [Miscount::Short, Miscount::Long] {
        let root = tempfile::tempdir().expect("a folder");
        let engine = miscounted(root.path(), miscount);
        // Another engine over the same folder writes the comments, so only the read miscounts.
        let writer = engine_over(json!({"sources": {"plan": {
            "plugin": "local-md", "config": {"root": root.path().join("plan")}}}}));
        for (task, body) in [
            ("plan:a", "On a."),
            ("plan:c", "On c."),
            ("plan:e", "On e."),
        ] {
            writer
                .add_comment(
                    &id(task),
                    &onetaskgraph_plugin_api::NewComment {
                        body: onetaskgraph_plugin_api::CommentBody::new(body.to_owned())
                            .expect("a body"),
                        author: None,
                    },
                )
                .await
                .expect("a comment");
        }
        let since = engine
            .comments_since(&onetaskgraph_core::CommentsSinceRequest {
                source: name("plan"),
                since: "2000-01-01T00:00:00Z".parse().expect("an instant"),
                metadata: Vec::new(),
                statuses: Vec::new(),
                items: Vec::new(),
                projected: Vec::new(),
                page_size: NonZeroU32::new(10).expect("a page"),
            })
            .await
            .expect("answered");
        let mut found: Vec<(String, String)> = since
            .comments
            .iter()
            .map(|comment| {
                (
                    comment.item.to_string(),
                    comment.body.as_str().trim_end().to_owned(),
                )
            })
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                ("plan:a".to_owned(), "On a.".to_owned()),
                ("plan:c".to_owned(), "On c.".to_owned()),
                ("plan:e".to_owned(), "On e.".to_owned()),
            ],
            "{miscount:?}"
        );
    }
}

/// A real folder of Markdown whose reads carry no version, and where another writer raises a
/// task's priority to `high` straight after the first read of it.
struct Versionless {
    inner: Box<dyn onetaskgraph_plugin_api::TaskSource>,
    reads: std::sync::atomic::AtomicUsize,
}

#[async_trait::async_trait]
impl onetaskgraph_plugin_api::TaskSource for Versionless {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    fn capabilities(&self) -> onetaskgraph_plugin_api::Capabilities {
        self.inner.capabilities()
    }
    fn writes(&self) -> onetaskgraph_plugin_api::WriteSupport {
        self.inner.writes()
    }
    async fn health(
        &self,
    ) -> Result<onetaskgraph_plugin_api::Health, onetaskgraph_plugin_api::SourceError> {
        self.inner.health().await
    }
    async fn get_task(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
    ) -> Result<Option<Task>, onetaskgraph_plugin_api::SourceError> {
        let read = self.inner.get_task(id).await?;
        if self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            let raised = TaskUpdate {
                priority: Some(Priority::High),
                ..TaskUpdate::default()
            };
            self.inner.update_task(id, &raised).await?;
        }
        Ok(read.map(|task| Task {
            version: None,
            ..task
        }))
    }
    async fn get_project(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
    ) -> Result<Option<onetaskgraph_plugin_api::Project>, onetaskgraph_plugin_api::SourceError>
    {
        self.inner.get_project(id).await
    }
    async fn query_tasks(
        &self,
        query: &onetaskgraph_plugin_api::TaskQuery,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<onetaskgraph_plugin_api::Page<Task>, onetaskgraph_plugin_api::SourceError> {
        self.inner.query_tasks(query, page).await
    }
    async fn query_projects(
        &self,
        query: &onetaskgraph_plugin_api::ProjectQuery,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::Project>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.inner.query_projects(query, page).await
    }
    async fn labels(
        &self,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::Label>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.inner.labels(page).await
    }
    async fn task_dependencies(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
        direction: onetaskgraph_plugin_api::Direction,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::DependencyEdge>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.inner.task_dependencies(id, direction, page).await
    }
    async fn project_dependencies(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
        direction: onetaskgraph_plugin_api::Direction,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::DependencyEdge>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.inner.project_dependencies(id, direction, page).await
    }
    async fn update_task(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
        update: &TaskUpdate,
    ) -> Result<
        Option<onetaskgraph_plugin_api::TaskUpdateOutcome>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.inner.update_task(id, update).await
    }
    async fn metering(
        &self,
    ) -> Result<Option<onetaskgraph_plugin_api::Metering>, onetaskgraph_plugin_api::SourceError>
    {
        self.inner.metering().await
    }
}

#[tokio::test]
async fn a_guard_a_versionless_source_cannot_hold_is_decided_again_by_the_source_before_it_writes()
{
    use onetaskgraph_plugin_api::SourcePlugin as _;
    let root = tempfile::tempdir().expect("a folder");
    drop(folders(root.path()));
    let plan = name("plan");
    let inner = onetaskgraph_local_md::Plugin
        .build(
            &plan,
            &json!({"root": root.path().join("plan")}),
            &NoSecrets,
        )
        .expect("the local-md plugin builds");
    let source = onetaskgraph_core::ResolvedSource::adopt(
        plan.clone(),
        Box::new(Versionless {
            inner,
            reads: std::sync::atomic::AtomicUsize::new(0),
        }),
    );
    let engine = Engine::new(
        vec![onetaskgraph_core::ConfiguredSource::Ready(source)],
        vec![plan],
    );
    // `c` is at `low` when the engine's guard reads it, and `high` by the time the write would
    // be sent.
    let updated = engine
        .update_task_when(
            &id("plan:c"),
            &retitle("Charlie, guarded"),
            &[Priority::Low],
            None,
        )
        .await
        .expect("answered");
    let guard = updated.guard.expect("the guard says what it found");
    assert_eq!(guard.outcome(), GuardOutcome::Held, "{guard:?}");
    assert!(updated.written.is_empty(), "{updated:?}");
    assert_eq!(task(&engine, "plan:c").await.title, "Charlie batch");
}

#[test]
fn a_find_document_written_before_limits_reads_as_unlimited_and_a_limit_of_zero_names_its_key() {
    let request: FindRequest = serde_json::from_value(json!({"schema_version": 1, "queries": [
        {"key": "old", "text": "batch"},
        {"key": "new", "text": "batch", "limit": 3},
        {"key": "null", "text": "batch", "limit": null},
    ]}))
    .expect("a request written before limits, and one naming them");
    let limits: Vec<Option<u32>> = request
        .queries
        .iter()
        .map(|query| query.limit.map(NonZeroU32::get))
        .collect();
    assert_eq!(limits, [None, Some(3), None]);
    // A search naming no limit is written as it was before limits existed.
    assert_eq!(
        serde_json::to_value(&request.queries[0]).expect("JSON"),
        json!({"key": "old", "text": "batch", "in": "both", "metadata": {}, "origin": null,
               "status": []})
    );
    assert_eq!(
        serde_json::to_value(&request.queries[1]).expect("JSON")["limit"],
        3
    );

    // `FindQuery` is read through a shadow of its members, so every member it writes, each set,
    // reads back as itself: a member renamed, dropped or defaulted on one side alone fails here.
    let whole = FindQuery {
        key: "whole".to_owned(),
        text: Some("batch".to_owned()),
        fields: FindIn::Content,
        metadata: BTreeMap::from([("myapp.colour".to_owned(), "red".to_owned())]),
        origin: Some(id("elsewhere:B-1")),
        status: vec![StatusCategory::Todo],
        limit: NonZeroU32::new(7),
    };
    let written = serde_json::to_value(&whole).expect("JSON");
    assert_eq!(
        written.as_object().map(serde_json::Map::len),
        Some(7),
        "every member is written: {written}"
    );
    assert_eq!(
        serde_json::from_value::<FindQuery>(written).expect("read back"),
        whole
    );
    assert_eq!(
        serde_json::from_value::<FindQuery>(json!({"key": "bare"})).expect("only a key"),
        query("bare"),
        "every member but the key defaults on both sides alike"
    );

    let refused = serde_json::from_value::<FindRequest>(json!({"schema_version": 1, "queries": [
        {"key": "zero", "text": "batch", "limit": 0},
    ]}))
    .expect_err("a limit of 0 is refused");
    assert!(
        refused
            .to_string()
            .contains("query \"zero\" asks for a limit of 0"),
        "{refused}"
    );
    let unknown = serde_json::from_value::<FindRequest>(json!({"schema_version": 1, "queries": [
        {"key": "k", "text": "batch", "colour": "red"},
    ]}))
    .expect_err("an unknown member is still refused");
    assert!(
        unknown.to_string().contains("unknown field `colour`"),
        "{unknown}"
    );

    let answered: FoundTasks = serde_json::from_value(json!({"schema_version": 1, "answers": [
        {"key": "old", "items": [], "complete": true, "reason": null},
    ]}))
    .expect("an answer written before `limited`");
    assert!(!answered.answers[0].limited);
}

/// A real folder of Markdown that also projects `myapp.colour` onto a field a person can edit,
/// as a GitHub board projects one onto a text field, and records every call the engine makes of
/// it.
///
/// The field's text is the board's, not the stored metadata's: a person may have edited it. It
/// is read with each task a listing or a detail read returns, and edited again straight after
/// every listing, so an answer carrying the later text was read after the listing.
struct Projecting {
    inner: Box<dyn onetaskgraph_plugin_api::TaskSource>,
    /// What the field holds now, by task.
    board: std::sync::Mutex<BTreeMap<String, String>>,
    /// What the field held when this source last read each task.
    seen: std::sync::Mutex<BTreeMap<String, String>>,
    calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl Projecting {
    fn record(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }

    /// Note what the field holds for each of `ids` as this read found it.
    fn read(&self, ids: impl IntoIterator<Item = String>) {
        let board = self.board.lock().unwrap();
        let mut seen = self.seen.lock().unwrap();
        for id in ids {
            if let Some(text) = board.get(&id) {
                seen.insert(id, text.clone());
            }
        }
    }
}

#[async_trait::async_trait]
impl onetaskgraph_plugin_api::TaskSource for Projecting {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    fn capabilities(&self) -> onetaskgraph_plugin_api::Capabilities {
        self.inner.capabilities()
    }
    fn writes(&self) -> onetaskgraph_plugin_api::WriteSupport {
        self.inner.writes()
    }
    fn projected_locations(&self) -> Vec<(String, Vec<String>)> {
        vec![("myapp.colour".to_owned(), Vec::new())]
    }
    fn projected_fields(
        &self,
        task: &onetaskgraph_plugin_api::NativeId,
    ) -> Vec<onetaskgraph_plugin_api::ProjectedField> {
        vec![onetaskgraph_plugin_api::ProjectedField {
            key: "myapp.colour".to_owned(),
            path: Vec::new(),
            text: self.seen.lock().unwrap().get(task.as_str()).cloned(),
            shortened: false,
        }]
    }
    async fn health(
        &self,
    ) -> Result<onetaskgraph_plugin_api::Health, onetaskgraph_plugin_api::SourceError> {
        self.inner.health().await
    }
    async fn get_task(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
    ) -> Result<Option<Task>, onetaskgraph_plugin_api::SourceError> {
        self.record(format!("get_task {id}"));
        self.read([id.to_string()]);
        self.inner.get_task(id).await
    }
    async fn get_project(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
    ) -> Result<Option<onetaskgraph_plugin_api::Project>, onetaskgraph_plugin_api::SourceError>
    {
        self.record(format!("get_project {id}"));
        self.inner.get_project(id).await
    }
    async fn query_tasks(
        &self,
        query: &onetaskgraph_plugin_api::TaskQuery,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<onetaskgraph_plugin_api::Page<Task>, onetaskgraph_plugin_api::SourceError> {
        let projected: Vec<String> = query
            .projected
            .iter()
            .map(|wanted| format!("{}={}", wanted.key(), wanted.value()))
            .collect();
        self.record(format!("query_tasks projected={projected:?}"));
        let wider = onetaskgraph_plugin_api::TaskQuery {
            projected: Vec::new(),
            ..query.clone()
        };
        let mut page = self.inner.query_tasks(&wider, page).await?;
        self.read(page.items.iter().map(|task| task.id.to_string()));
        page.items
            .retain(|task| query.projected_matches(&self.projected_fields(&task.id)));
        // A person edits every field straight after the listing read it.
        for text in self.board.lock().unwrap().values_mut() {
            text.push_str(" (edited later)");
        }
        Ok(page)
    }
    async fn query_projects(
        &self,
        query: &onetaskgraph_plugin_api::ProjectQuery,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::Project>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.record("query_projects".to_owned());
        self.inner.query_projects(query, page).await
    }
    async fn labels(
        &self,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::Label>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.inner.labels(page).await
    }
    async fn task_dependencies(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
        direction: onetaskgraph_plugin_api::Direction,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::DependencyEdge>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.record(format!("task_dependencies {id}"));
        self.inner.task_dependencies(id, direction, page).await
    }
    async fn project_dependencies(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
        direction: onetaskgraph_plugin_api::Direction,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::DependencyEdge>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.inner.project_dependencies(id, direction, page).await
    }
    async fn task_comments(
        &self,
        task: &onetaskgraph_plugin_api::NativeId,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        Option<onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::Comment>>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.record(format!("task_comments {task}"));
        self.inner.task_comments(task, page).await
    }
    async fn get_task_details(
        &self,
        ids: &[onetaskgraph_plugin_api::NativeId],
        comments: Option<&onetaskgraph_plugin_api::PageRequest>,
    ) -> Vec<
        Result<
            Option<onetaskgraph_plugin_api::TaskDetailRead>,
            onetaskgraph_plugin_api::SourceError,
        >,
    > {
        let named: Vec<String> = ids.iter().map(ToString::to_string).collect();
        self.record(format!("get_task_details {}", named.join(",")));
        self.read(named);
        self.inner.get_task_details(ids, comments).await
    }
    async fn task_assets(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
    ) -> Result<Vec<onetaskgraph_plugin_api::Asset>, onetaskgraph_plugin_api::SourceError> {
        self.inner.task_assets(id).await
    }
}

/// What the projected field holds, by task, before anything reads it: `c`'s field was edited to
/// `red` though its stored `myapp.colour` is `blue`, and `a`'s away from `red` though its
/// stored value is `red`.
const BOARD: [(&str, &str); 6] = [
    ("a", "purple"),
    ("b", "red"),
    ("c", "red"),
    ("d", "red"),
    ("e", "green"),
    ("f", "red"),
];

/// The `plan` folder of [`folders`] behind a [`Projecting`] source, with comments on `a` (two),
/// `c` and `e` — and its cache under `cache` when given — and the calls the engine makes of it.
async fn projecting(
    root: &Path,
    cache: Option<&Path>,
) -> (Engine, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use onetaskgraph_plugin_api::SourcePlugin as _;
    drop(folders(root));
    let writer = engine_over(json!({"sources": {"plan": {
        "plugin": "local-md", "config": {"root": root.join("plan")}}}}));
    for (task, body) in [
        ("plan:c", "On c."),
        ("plan:a", "On a."),
        ("plan:e", "On e."),
        ("plan:a", "Again on a."),
    ] {
        writer
            .add_comment(
                &id(task),
                &onetaskgraph_plugin_api::NewComment {
                    body: onetaskgraph_plugin_api::CommentBody::new(body.to_owned())
                        .expect("a body"),
                    author: None,
                },
            )
            .await
            .expect("a comment");
    }
    let plan = name("plan");
    let inner = onetaskgraph_local_md::Plugin
        .build(&plan, &json!({"root": root.join("plan")}), &NoSecrets)
        .expect("the local-md plugin builds");
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let source = onetaskgraph_core::ResolvedSource::adopt(
        plan.clone(),
        Box::new(Projecting {
            inner,
            board: std::sync::Mutex::new(
                BOARD
                    .iter()
                    .map(|(task, text)| ((*task).to_owned(), (*text).to_owned()))
                    .collect(),
            ),
            seen: std::sync::Mutex::new(BTreeMap::new()),
            calls: calls.clone(),
        }),
    );
    let sources = vec![onetaskgraph_core::ConfiguredSource::Ready(source)];
    let engine = match cache {
        None => Engine::new(sources, vec![plan]),
        Some(dir) => Engine::new_cached(
            sources,
            vec![plan.clone()],
            vec![(
                plan,
                onetaskgraph_core::cache::CacheLocation {
                    dir: dir.to_path_buf(),
                    remote: "projecting".to_owned(),
                },
            )],
        ),
    };
    (engine, calls)
}

fn since_request(
    at: &str,
    metadata: Vec<onetaskgraph_plugin_api::MetadataMatch>,
    projected: Vec<onetaskgraph_plugin_api::MetadataMatch>,
) -> onetaskgraph_core::CommentsSinceRequest {
    onetaskgraph_core::CommentsSinceRequest {
        source: name("plan"),
        since: at.parse().expect("an instant"),
        metadata,
        statuses: Vec::new(),
        items: Vec::new(),
        projected,
        page_size: NonZeroU32::new(10).expect("a page"),
    }
}

fn colour(value: &str) -> onetaskgraph_plugin_api::MetadataMatch {
    onetaskgraph_plugin_api::MetadataMatch::new("myapp.colour", Vec::new(), value).expect("a match")
}

/// Every distinct `comments[].item` of `since`, in first-comment order.
fn commented(since: &onetaskgraph_core::CommentsSince) -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    for comment in &since.comments {
        let item = comment.item.to_string();
        if !items.contains(&item) {
            items.push(item);
        }
    }
    items
}

/// `since.tasks` is exactly one entry per distinct commented item, in first-comment order, each
/// carrying the title, content, metadata and version `reader` reads it holding.
async fn assert_tasks_are_the_commented_ones(
    since: &onetaskgraph_core::CommentsSince,
    reader: &Engine,
) {
    let answered: Vec<String> = since
        .tasks
        .iter()
        .map(|task| task.item.to_string())
        .collect();
    assert_eq!(answered, commented(since), "{since:#?}");
    for answered in &since.tasks {
        let held = task(reader, &answered.item.to_string()).await;
        assert_eq!(answered.task.id, held.id);
        assert_eq!(answered.task.title, held.title);
        assert_eq!(answered.task.content, held.content);
        assert_eq!(answered.task.metadata, held.metadata);
        assert_eq!(answered.task.version, held.version);
        assert!(answered.task.version.is_some(), "{answered:?}");
    }
}

#[tokio::test]
async fn comments_since_answers_every_commented_task_once_as_its_listing_read_it() {
    for cached in [false, true] {
        let root = tempfile::tempdir().expect("a folder");
        let cache = cached.then(|| root.path().join("cache"));
        let (engine, calls) = projecting(root.path(), cache.as_deref()).await;
        let since = engine
            .comments_since(&since_request(
                "2000-01-01T00:00:00Z",
                Vec::new(),
                Vec::new(),
            ))
            .await
            .expect("answered");
        assert_eq!(since.schema_version, 2);
        let mut items = commented(&since);
        items.sort();
        assert_eq!(items, ["plan:a", "plan:c", "plan:e"], "cached {cached}");
        assert_eq!(since.comments.len(), 4, "{since:#?}");
        let reader = engine_over(json!({"sources": {"plan": {
            "plugin": "local-md", "config": {"root": root.path().join("plan")}}}}));
        assert_tasks_are_the_commented_ones(&since, &reader).await;
        // Each task's field as the listing read it: never a later read's text.
        for answered in &since.tasks {
            let native = answered.item.native.to_string();
            let held = BOARD
                .iter()
                .find(|(task, _)| *task == native)
                .map(|(_, text)| (*text).to_owned());
            assert_eq!(
                answered.projected,
                [onetaskgraph_plugin_api::ProjectedField {
                    key: "myapp.colour".to_owned(),
                    path: Vec::new(),
                    text: held,
                    shortened: false,
                }],
                "cached {cached}"
            );
        }
        // The calls this listing has always made: one listing page and the comment reads.
        let calls = calls.lock().unwrap().clone();
        let expected: Vec<String> = if cached {
            let mut expected = vec!["query_tasks projected=[]".to_owned()];
            expected.extend(
                ["a", "b", "c", "d", "e", "f"]
                    .iter()
                    .filter(|task| ["a", "c", "e"].contains(task))
                    .map(|task| format!("get_task_details {task}")),
            );
            expected
        } else {
            vec![
                "query_tasks projected=[]".to_owned(),
                "get_task_details a,c,e".to_owned(),
            ]
        };
        assert_eq!(calls, expected, "cached {cached}");
    }
}

#[tokio::test]
async fn comments_since_narrowed_by_a_projected_field_reads_the_narrowed_listing_and_nothing_more()
{
    for cached in [false, true] {
        let root = tempfile::tempdir().expect("a folder");
        let cache = cached.then(|| root.path().join("cache"));
        let (engine, calls) = projecting(root.path(), cache.as_deref()).await;
        let since = engine
            .comments_since(&since_request(
                "2000-01-01T00:00:00Z",
                Vec::new(),
                vec![colour("red")],
            ))
            .await
            .expect("answered");
        // `c`'s field reads `red` though it stores `blue`; `a`'s reads `purple` though it stores
        // `red`; `b`, `d` and `f` read `red` and hold no comment.
        assert_eq!(commented(&since), ["plan:c"], "cached {cached}: {since:#?}");
        let reader = engine_over(json!({"sources": {"plan": {
            "plugin": "local-md", "config": {"root": root.path().join("plan")}}}}));
        assert_tasks_are_the_commented_ones(&since, &reader).await;
        assert_eq!(
            since.tasks[0].projected[0].text.as_deref(),
            Some("red"),
            "the listing's own read, not the edit after it"
        );
        assert_eq!(
            since.tasks[0].task.metadata.get("myapp.colour"),
            Some(&json!("blue"))
        );
        let calls = calls.lock().unwrap().clone();
        assert_eq!(
            calls,
            [
                "query_tasks projected=[\"myapp.colour=red\"]".to_owned(),
                "get_task_details c".to_owned(),
            ],
            "cached {cached}: the narrowed listing and the comment read, and no read of a task"
        );
    }
}

#[tokio::test]
async fn a_comment_changed_exactly_at_the_instant_is_answered_with_its_task() {
    for projected in [Vec::new(), vec![colour("red")]] {
        let root = tempfile::tempdir().expect("a folder");
        let (engine, _) = projecting(root.path(), None).await;
        // Read plainly, so the projecting source's fields are as the setup left them.
        let reader = engine_over(json!({"sources": {"plan": {
            "plugin": "local-md", "config": {"root": root.path().join("plan")}}}}));
        let all = reader
            .comments_since(&since_request(
                "2000-01-01T00:00:00Z",
                Vec::new(),
                Vec::new(),
            ))
            .await
            .expect("answered");
        let on_c = all
            .comments
            .iter()
            .find(|comment| comment.item.to_string() == "plan:c")
            .expect("the comment on c");
        let at = on_c
            .updated_at
            .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
        let since = engine
            .comments_since(&since_request(&at, Vec::new(), projected.clone()))
            .await
            .expect("answered");
        assert!(
            since
                .comments
                .iter()
                .any(|comment| comment.id == on_c.id && comment.updated_at == on_c.updated_at),
            "{projected:?}: {since:#?}"
        );
        assert!(
            since
                .tasks
                .iter()
                .any(|task| task.item.to_string() == "plan:c"),
            "{since:#?}"
        );
    }
}

#[tokio::test]
async fn a_projected_match_on_a_source_projecting_nothing_narrows_by_stored_metadata() {
    let root = tempfile::tempdir().expect("a folder");
    // The `Projecting` setup writes the comments; this engine reads the same folder plainly.
    drop(projecting(root.path(), None).await);
    let engine = engine_over(json!({"sources": {"plan": {
        "plugin": "local-md", "config": {"root": root.path().join("plan")}}}}));
    let by_projected = engine
        .comments_since(&since_request(
            "2000-01-01T00:00:00Z",
            Vec::new(),
            vec![colour("red")],
        ))
        .await
        .expect("answered");
    let by_metadata = engine
        .comments_since(&since_request(
            "2000-01-01T00:00:00Z",
            vec![colour("red")],
            Vec::new(),
        ))
        .await
        .expect("answered");
    // `a` stores `red`; `c` stores `blue` and `e` `green`.
    assert_eq!(commented(&by_projected), ["plan:a"]);
    assert_eq!(by_projected.comments, by_metadata.comments);
    assert_eq!(by_projected.tasks, by_metadata.tasks);
    assert!(by_projected.tasks[0].projected.is_empty());

    let listing = |metadata, projected| onetaskgraph_core::TaskRequest {
        sources: vec![name("plan")],
        filters: onetaskgraph_core::Filters::default(),
        project: onetaskgraph_core::ProjectSelector::Any,
        priorities: Vec::new(),
        commented_since: None,
        metadata,
        origin: None,
        projected,
        include_members: false,
        paging: onetaskgraph_core::Paging {
            limit: NonZeroU32::new(10).expect("a page"),
            token: None,
        },
    };
    // A listing narrowed by a projected location carries `projected` — empty, from a source
    // projecting nothing — and one that named none answers as it did before projections.
    let ids = |response: onetaskgraph_core::QueryResponse<onetaskgraph_core::Qualified<Task>>,
               carried: Option<Vec<onetaskgraph_core::ProjectedField>>| {
        response
            .items
            .into_iter()
            .map(|task| {
                assert_eq!(task.projected, carried, "{task:?}");
                task.id.to_string()
            })
            .collect::<Vec<_>>()
    };
    let projected = ids(
        engine
            .tasks_all(&listing(Vec::new(), vec![colour("red")]))
            .await
            .expect("listed"),
        Some(Vec::new()),
    );
    let stored = ids(
        engine
            .tasks_all(&listing(vec![colour("red")], Vec::new()))
            .await
            .expect("listed"),
        None,
    );
    assert_eq!(projected, ["plan:a", "plan:b", "plan:d", "plan:f"]);
    assert_eq!(projected, stored);
}
