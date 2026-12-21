//! A private source that does not override `TaskSource::addressed_records` answers a public
//! copy's screen through the trait's own default, which lists the source — as a **Rust caller**
//! drives `Engine::copy`.
//!
//! The private source is real `in-memory` work behind a wrapper that forwards every method it
//! declares and nothing else, so `addressed_records` is the trait's default; the wrapper counts
//! the task listings it is asked for, and can answer one whose cursor never moves, or a page of
//! one kind holding more rows than it was asked for — faults at the plugin boundary no real
//! source produces on cue. Beside it, the same source given an
//! `addressed_records` of its own and put behind a local cache shows the cache forwards the
//! screen's lookup to that override on every copy rather than answering it by the default.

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
use onetaskgraph_plugin_api::{Address, AddressedRecord, MetadataRecord};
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

/// The fault a listing of [`Unaddressed`] answers with, if any.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// Every task listing names a next page at the same cursor.
    Cycling,
    /// Every listing of this kind holds one row more than it was asked for.
    Overfull(MetadataRecord),
}

/// A source without an `addressed_records` of its own, counting its task listings and answering
/// them with `fault`.
struct Unaddressed {
    inner: Box<dyn TaskSource>,
    fault: Fault,
    listed: Arc<AtomicU32>,
}

/// `page` holding one row more than `asked` asked for — its first row again — when `overfull`.
fn overfilled<T: Clone>(mut page: Page<T>, asked: &PageRequest, overfull: bool) -> Page<T> {
    if overfull && let Some(first) = page.items.first().cloned() {
        page.items = vec![first; asked.limit as usize + 1];
    }
    page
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
        if self.fault != Fault::Cycling {
            let read = self.inner.query_tasks(query, page).await?;
            return Ok(overfilled(
                read,
                page,
                self.fault == Fault::Overfull(MetadataRecord::Task),
            ));
        }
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
        let read = self.inner.query_projects(query, page).await?;
        Ok(overfilled(
            read,
            page,
            self.fault == Fault::Overfull(MetadataRecord::Project),
        ))
    }

    async fn query_documents(
        &self,
        query: &DocumentQuery,
        page: &PageRequest,
    ) -> Result<Page<Document>, SourceError> {
        let read = self.inner.query_documents(query, page).await?;
        Ok(overfilled(
            read,
            page,
            self.fault == Fault::Overfull(MetadataRecord::Document),
        ))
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
fn engine(fault: Fault) -> (Engine, Arc<AtomicU32>) {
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
                               json!({"location": {"url": "https://vault.example/V-1"}}))],
                "projects": [{"id": "VP-1", "title": "Vault project", "content": "Private.",
                              "status": {"category": "todo", "name": "Todo"}, "labels": []}],
                "documents": [{"id": "VD-1", "title": "Vault document", "content": "Private.",
                               "labels": []}],
                "capabilities": {"documents": "native"}}),
    );
    let listed = Arc::new(AtomicU32::new(0));
    let vault = Unaddressed {
        inner: vault,
        fault,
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
    let (engine, listed) = engine(Fault::None);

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
    let (engine, _) = engine(Fault::Cycling);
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

#[tokio::test]
async fn a_listing_page_holding_more_than_it_was_asked_for_refuses_the_copy() {
    for kind in [
        MetadataRecord::Task,
        MetadataRecord::Project,
        MetadataRecord::Document,
    ] {
        let (engine, _) = engine(Fault::Overfull(kind));
        let error = engine
            .copy(&copy("drafts:D-1"))
            .await
            .expect_err("a page past its limit refuses the copy");
        assert!(
            error.to_string().contains("rows for a page of at most"),
            "{kind:?}: the refusal says why: {error}"
        );
    }
}

/// [`Unaddressed`] with an `addressed_records` of its own, counting each time it is asked and
/// answering a vault URL by reading that one task: what a plugin overriding the method does.
struct Addressing {
    inner: Unaddressed,
    asked: Arc<AtomicU32>,
}

#[async_trait::async_trait]
impl TaskSource for Addressing {
    fn kind(&self) -> &'static str {
        "addressing"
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
        self.inner.query_tasks(query, page).await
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

    async fn addressed_records(
        &self,
        candidates: &[Address],
    ) -> Result<Vec<AddressedRecord>, SourceError> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        let mut found = Vec::new();
        for candidate in candidates {
            let Address::Location(url) = candidate else {
                continue;
            };
            let Some(native) = url.strip_prefix("https://vault.example/") else {
                continue;
            };
            if let Some(task) = self.inner.get_task(&NativeId::from(native)).await? {
                found.push(AddressedRecord::reported(
                    MetadataRecord::Task,
                    task.id.clone(),
                    task.location.as_ref(),
                    task.url.as_deref(),
                    &task.metadata,
                ));
            }
        }
        Ok(found)
    }
}

#[tokio::test]
async fn a_cached_private_source_is_asked_through_its_own_override_on_every_copy() {
    let drafts = built(
        "drafts",
        &json!({"tasks": [
            task("D-1", "Follows [the record](https://vault.example/V-1) closely.", json!({})),
        ]}),
    );
    let vault = built(
        "vault",
        &json!({"tasks": [task("V-1", "Private.",
                               json!({"location": {"url": "https://vault.example/V-1"}}))]}),
    );
    let listed = Arc::new(AtomicU32::new(0));
    let asked = Arc::new(AtomicU32::new(0));
    let vault = Addressing {
        inner: Unaddressed {
            inner: vault,
            fault: Fault::None,
            listed: Arc::clone(&listed),
        },
        asked: Arc::clone(&asked),
    };
    let cache = tempfile::tempdir().expect("a cache directory");
    let engine = Engine::new_cached(
        vec![
            ConfiguredSource::Ready(ResolvedSource::adopt(name("drafts"), drafts)),
            ConfiguredSource::Ready(ResolvedSource::adopt(name("vault"), Box::new(vault))),
            ConfiguredSource::Ready(ResolvedSource::adopt(
                name("into"),
                built("into", &json!({})),
            )),
        ],
        vec![name("drafts"), name("vault"), name("into")],
        vec![(
            name("vault"),
            onetaskgraph_core::cache::CacheLocation {
                dir: cache.path().to_path_buf(),
                remote: "vault".to_owned(),
            },
        )],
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

    for copy in 1..=2 {
        let content = landed(&engine, "drafts:D-1").await;
        assert_eq!(
            content.trim_end(),
            "Follows the record closely.",
            "copy {copy}: the link to the cached source's record is removed, its label kept"
        );
        assert_eq!(
            asked.load(Ordering::Relaxed),
            copy,
            "copy {copy}: the cache forwards the lookup to the source's own override, afresh"
        );
    }
    assert_eq!(
        listed.load(Ordering::Relaxed),
        0,
        "the cached source is never listed for the screen"
    );
}
