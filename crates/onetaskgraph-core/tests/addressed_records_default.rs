//! A private source that does not override `TaskSource::addressed_records` answers a public
//! copy's screen through the trait's own default, which lists the source — as a **Rust caller**
//! drives `Engine::copy`.
//!
//! The private source is real `in-memory` work behind a wrapper that forwards every method it
//! declares and nothing else, so `addressed_records` is the trait's default; the wrapper counts
//! the task listings it is asked for, and can answer one whose cursor never moves — a fault at
//! the plugin boundary no real source produces on cue.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use onetaskgraph_core::boundary::{
    DeclaredTerm, PolicyError, PublicWriteInput, RepositoryVisibility, TermsRequest, WritePolicy,
    WriteVerdict,
};
use onetaskgraph_core::config::{Routes, SourceVisibility};
use onetaskgraph_core::{
    ConfiguredSource, CopyItems, CopyRequest, CopyScope, Engine, GlobalId, ResolvedSource,
};
use onetaskgraph_plugin_api::{
    Capabilities, Cursor, DependencyEdge, Direction, Document, DocumentQuery, Health, Label,
    NativeId, Page, PageRequest, Project, ProjectQuery, Repository, SecretResolver, SourceError,
    SourceName, SourcePlugin, Task, TaskQuery, TaskSource,
};
use secrecy::SecretString;
use serde_json::{Value, json};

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

/// A caller's policy passing every public write.
struct Passing;

#[async_trait::async_trait]
impl WritePolicy for Passing {
    async fn repository_visibility(
        &self,
        _: &Repository,
    ) -> Result<RepositoryVisibility, PolicyError> {
        Ok(RepositoryVisibility::Private)
    }
    async fn check_public_write(&self, _: &PublicWriteInput) -> Result<WriteVerdict, PolicyError> {
        Ok(WriteVerdict::Pass)
    }
    async fn declared_terms(
        &self,
        _: &TermsRequest,
    ) -> Result<Option<Vec<DeclaredTerm>>, PolicyError> {
        Ok(Some(Vec::new()))
    }
}

/// A source without an `addressed_records` of its own, counting its task listings, and — when
/// `cycling` — answering every one with a next page at the same cursor.
struct Unaddressed {
    inner: Box<dyn TaskSource>,
    cycling: bool,
    listed: Arc<AtomicU32>,
}

#[async_trait::async_trait]
impl TaskSource for Unaddressed {
    fn kind(&self) -> &'static str {
        "unaddressed"
    }

    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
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

    async fn get_document(&self, id: &NativeId) -> Result<Option<Document>, SourceError> {
        self.inner.get_document(id).await
    }

    async fn query_tasks(
        &self,
        query: &TaskQuery,
        page: &PageRequest,
    ) -> Result<Page<Task>, SourceError> {
        self.listed.fetch_add(1, Ordering::Relaxed);
        if !self.cycling {
            return self.inner.query_tasks(query, page).await;
        }
        // Every page is the first again, its next cursor the one cursor this source issues.
        let first = PageRequest {
            cursor: None,
            ..page.clone()
        };
        let mut answered = self.inner.query_tasks(query, &first).await?;
        answered.next = Some(Cursor("again".to_owned()));
        Ok(answered)
    }

    async fn query_projects(
        &self,
        query: &ProjectQuery,
        page: &PageRequest,
    ) -> Result<Page<Project>, SourceError> {
        self.inner.query_projects(query, page).await
    }

    async fn query_documents(
        &self,
        query: &DocumentQuery,
        page: &PageRequest,
    ) -> Result<Page<Document>, SourceError> {
        self.inner.query_documents(query, page).await
    }

    async fn labels(&self, page: &PageRequest) -> Result<Page<Label>, SourceError> {
        self.inner.labels(page).await
    }

    async fn task_dependencies(
        &self,
        id: &NativeId,
        direction: Direction,
        page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        self.inner.task_dependencies(id, direction, page).await
    }

    async fn project_dependencies(
        &self,
        id: &NativeId,
        direction: Direction,
        page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        self.inner.project_dependencies(id, direction, page).await
    }
}

fn task(id: &str, content: &str, extra: Value) -> Value {
    let mut task = json!({"id": id, "title": id, "content": content,
                          "status": {"category": "todo", "name": "Todo"}, "labels": []});
    task.as_object_mut()
        .expect("a task")
        .extend(extra.as_object().expect("extra keys").clone());
    task
}

/// The private `drafts`, holding `D-1` linking the vault's `V-1` and `D-2` linking an address
/// the vault holds nothing at; the private `vault`, without an `addressed_records` of its own;
/// and the public `into`.
fn engine(cycling: bool) -> (Engine, Arc<AtomicU32>) {
    let drafts = built(
        "drafts",
        &json!({"tasks": [
            task("D-1", "Follows [the record](https://vault.example/V-1) closely.", json!({})),
            task("D-2", "Follows [elsewhere](https://vault.example/V-404) closely.", json!({})),
        ]}),
    );
    let vault = built(
        "vault",
        &json!({"tasks": [task("V-1", "Private.",
                               json!({"location": {"url": "https://vault.example/V-1"}}))]}),
    );
    let listed = Arc::new(AtomicU32::new(0));
    let vault = Unaddressed {
        inner: vault,
        cycling,
        listed: Arc::clone(&listed),
    };
    let into = built("into", &json!({}));
    let engine = Engine::new(
        vec![
            ConfiguredSource::Ready(ResolvedSource::adopt(name("drafts"), drafts)),
            ConfiguredSource::Ready(ResolvedSource::adopt(name("vault"), Box::new(vault))),
            ConfiguredSource::Ready(ResolvedSource::adopt(name("into"), into)),
        ],
        vec![name("drafts"), name("vault"), name("into")],
    )
    .with_routes(
        Routes::default().with_visibility(
            [
                (name("drafts"), SourceVisibility::Private),
                (name("vault"), SourceVisibility::Private),
                (name("into"), SourceVisibility::Public),
            ]
            .into(),
        ),
    )
    .with_write_policy(Arc::new(Passing));
    (engine, listed)
}

fn copy(item: &str) -> CopyRequest {
    CopyRequest {
        items: CopyItems::new(vec![id(item)]).expect("a copy names an item"),
        scope: CopyScope::Tasks,
        destination: name("into"),
        target_task: None,
        match_by: None,
        recreate: false,
        create: false,
        dry_run: false,
        comments: false,
        no_link: false,
        expect: None,
        status_policy: onetaskgraph_core::StatusPolicy::Source,
        statuses: Vec::new(),
        conditions: Default::default(),
    }
}

/// The content the public copy of `item` holds, read back through the engine.
async fn landed(engine: &Engine, item: &str) -> String {
    let report = engine.copy(&copy(item)).await.expect("the copy runs");
    let destination = report.items[0]
        .destination()
        .unwrap_or_else(|| panic!("{item} landed: {:?}", report.items[0]))
        .clone();
    let read = engine
        .task(&destination)
        .await
        .expect("the copy reads back");
    read.items[0].item.content.clone().unwrap_or_default()
}

#[tokio::test]
async fn a_source_without_an_override_is_screened_by_listing_it() {
    let (engine, listed) = engine(false);

    let content = landed(&engine, "drafts:D-1").await;
    assert_eq!(
        content.trim_end(),
        "Follows the record closely.",
        "a link to one of the source's records is removed, its label kept"
    );
    assert!(
        listed.load(Ordering::Relaxed) > 0,
        "the default answers by listing the source"
    );

    let content = landed(&engine, "drafts:D-2").await;
    assert_eq!(
        content.trim_end(),
        "Follows [elsewhere](https://vault.example/V-404) closely.",
        "a link naming none of the source's records is kept"
    );
}

#[tokio::test]
async fn a_listing_that_repeats_its_cursor_refuses_the_copy_and_writes_nothing() {
    let (engine, _) = engine(true);
    let error = engine
        .copy(&copy("drafts:D-1"))
        .await
        .expect_err("a listing that never ends refuses the copy");
    assert!(
        error.to_string().contains("repeated a cursor"),
        "the refusal says why: {error}"
    );
    let held = engine
        .tasks(&onetaskgraph_core::TaskRequest {
            sources: vec![name("into")],
            filters: onetaskgraph_core::Filters::default(),
            project: onetaskgraph_core::ProjectSelector::Any,
            priorities: Vec::new(),
            commented_since: None,
            metadata: Vec::new(),
            origin: None,
            include_members: false,
            paging: onetaskgraph_core::Paging {
                limit: std::num::NonZeroU32::new(50).expect("a non-zero limit"),
                token: None,
            },
            projected: Vec::new(),
        })
        .await
        .expect("the public source answers");
    assert!(
        held.items.is_empty(),
        "nothing was written to the public source"
    );
}
