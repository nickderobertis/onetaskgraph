//! The contract, exercised the way a plugin author meets it.
//!
//! These drive the public surface — the traits through `dyn`, the newtypes through
//! their real constructors, the work types through serde — rather than asserting on
//! internals, because that surface is what six other crates are written against.

use chrono::{TimeZone as _, Utc};
use onetaskgraph_plugin_api::{
    Capabilities, Cursor, DependencyEdge, DependencyKind, DependencySupport, Direction, Document,
    DocumentQuery, Health, ItemKind, ItemWrite, Label, LabelFilter, Location, MetadataMatch,
    NativeId, Page, PageRequest, Priority, Project, ProjectFilter, ProjectQuery,
    SOURCE_NAME_PATTERN, SecretResolver, SourceError, SourceName, SourcePlugin, Status,
    StatusCategory, Support, Task, TaskQuery, TaskSource, TextFields, TextQuery, WriteSupport,
};
use onetaskgraph_plugin_api::{
    Comment, CommentBody, MetadataKey, MetadataRecord, NewComment, TaskRef, commentless,
    unwritable, unwritable_field, unwritable_metadata,
};
use schemars::{Schema, schema_for};
use secrecy::{ExposeSecret as _, SecretString};

/// A source that answers everything emptily. Enough to prove the trait is usable
/// through `dyn`, which is the property the engine's `Vec<Box<dyn TaskSource>>`
/// depends on.
struct Silent(&'static str);

#[async_trait::async_trait]
impl TaskSource for Silent {
    fn kind(&self) -> &'static str {
        self.0
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            projects: Support::Native,
            documents: Support::Unsupported,
            comments: Support::Unsupported,
            assets: Support::Unsupported,
            priority: Support::Unsupported,
            filter_by_priority: Support::Unsupported,
            filter_by_comment_activity: Support::Unsupported,
            filter_by_metadata: Support::Unsupported,
            filter_by_origin: Support::Unsupported,
            reconcile_status: Support::Unsupported,
            complete_by_issue: Support::Unsupported,
            orphan_tasks: Support::Native,
            filter_by_label: Support::Unsupported,
            filter_by_status: Support::Native,
            search_title: Support::Native,
            search_content: Support::Unsupported,
            task_dependencies: DependencySupport::ForwardOnly,
            project_dependencies: DependencySupport::BothDirections,
            max_page_size: 25,
            assignees: Support::Unsupported,
        }
    }
    async fn health(&self) -> Result<Health, SourceError> {
        Ok(Health {
            reachable: true,
            detail: None,
        })
    }
    async fn get_task(&self, _id: &NativeId) -> Result<Option<Task>, SourceError> {
        Ok(None)
    }
    async fn get_project(&self, _id: &NativeId) -> Result<Option<Project>, SourceError> {
        Ok(None)
    }
    async fn query_tasks(
        &self,
        _query: &TaskQuery,
        _page: &PageRequest,
    ) -> Result<Page<Task>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
    async fn query_projects(
        &self,
        _query: &ProjectQuery,
        _page: &PageRequest,
    ) -> Result<Page<Project>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
    async fn labels(&self, _page: &PageRequest) -> Result<Page<Label>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
    async fn task_dependencies(
        &self,
        _id: &NativeId,
        _direction: Direction,
        _page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
    async fn project_dependencies(
        &self,
        _id: &NativeId,
        _direction: Direction,
        _page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
}

/// A second, unrelated implementation, so the collection below is genuinely
/// heterogeneous rather than one type twice.
struct Refusing;

#[async_trait::async_trait]
impl TaskSource for Refusing {
    fn kind(&self) -> &'static str {
        "refusing"
    }
    fn capabilities(&self) -> Capabilities {
        Silent("x").capabilities()
    }
    async fn health(&self) -> Result<Health, SourceError> {
        Err(SourceError::Unavailable {
            message: "no route to host".to_owned(),
        })
    }
    async fn get_task(&self, _id: &NativeId) -> Result<Option<Task>, SourceError> {
        Err(SourceError::RateLimited {
            retry_after_seconds: Some(30),
            message: None,
        })
    }
    async fn get_project(&self, _id: &NativeId) -> Result<Option<Project>, SourceError> {
        Ok(None)
    }
    async fn query_tasks(
        &self,
        _query: &TaskQuery,
        _page: &PageRequest,
    ) -> Result<Page<Task>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
    async fn query_projects(
        &self,
        _query: &ProjectQuery,
        _page: &PageRequest,
    ) -> Result<Page<Project>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
    async fn labels(&self, _page: &PageRequest) -> Result<Page<Label>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
    async fn task_dependencies(
        &self,
        _id: &NativeId,
        _direction: Direction,
        _page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
    async fn project_dependencies(
        &self,
        _id: &NativeId,
        _direction: Direction,
        _page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
}

#[tokio::test]
async fn the_engine_can_hold_a_heterogeneous_collection_of_boxed_sources() {
    // This is what dyn-compatibility buys, and the only reason it is a
    // requirement: the engine fans one query out over sources of different types.
    let sources: Vec<Box<dyn TaskSource>> = vec![Box::new(Silent("silent")), Box::new(Refusing)];

    let kinds: Vec<&str> = sources.iter().map(|source| source.kind()).collect();
    assert_eq!(kinds, ["silent", "refusing"]);

    let health: Vec<bool> = {
        let mut out = Vec::new();
        for source in &sources {
            out.push(source.health().await.is_ok());
        }
        out
    };
    assert_eq!(health, [true, false]);

    let page = PageRequest {
        cursor: None,
        limit: 10,
    };
    let first = sources[0]
        .query_tasks(&TaskQuery::default(), &page)
        .await
        .expect("the silent source answers");
    assert!(first.items.is_empty());
    assert!(first.next.is_none());
}

#[tokio::test]
async fn a_source_reports_its_own_capability_declaration() {
    let source: Box<dyn TaskSource> = Box::new(Silent("silent"));
    let declared = source.capabilities();

    assert!(declared.filter_by_status.is_native());
    assert!(!declared.filter_by_label.is_native());
    assert!(declared.project_dependencies.answers_reverse());
    assert!(!declared.task_dependencies.answers_reverse());
    assert_eq!(declared.max_page_size, 25);
}

#[tokio::test]
async fn every_remaining_trait_method_is_reachable_through_dyn() {
    let source: Box<dyn TaskSource> = Box::new(Silent("silent"));
    let id = NativeId::from("t-1");
    let page = PageRequest {
        cursor: Some(Cursor("0".to_owned())),
        limit: 5,
    };

    assert!(source.get_task(&id).await.expect("answers").is_none());
    assert!(source.get_project(&id).await.expect("answers").is_none());
    assert!(
        source
            .query_projects(&ProjectQuery::default(), &page)
            .await
            .expect("answers")
            .items
            .is_empty()
    );
    assert!(
        source
            .labels(&page)
            .await
            .expect("answers")
            .items
            .is_empty()
    );
    assert!(
        source
            .task_dependencies(&id, Direction::DependsOn, &page)
            .await
            .expect("answers")
            .items
            .is_empty()
    );
    assert!(
        source
            .project_dependencies(&id, Direction::DependedOnBy, &page)
            .await
            .expect("answers")
            .items
            .is_empty()
    );

    let refusing: Box<dyn TaskSource> = Box::new(Refusing);
    let error = refusing.get_task(&id).await.expect_err("rate-limited");
    assert_eq!(
        error,
        SourceError::RateLimited {
            retry_after_seconds: Some(30),
            message: None,
        }
    );
    assert!(
        refusing
            .query_tasks(&TaskQuery::default(), &page)
            .await
            .expect("answers")
            .items
            .is_empty()
    );
    assert!(refusing.get_project(&id).await.expect("answers").is_none());
    assert!(
        refusing
            .query_projects(&ProjectQuery::default(), &page)
            .await
            .expect("answers")
            .items
            .is_empty()
    );
    assert!(
        refusing
            .labels(&page)
            .await
            .expect("answers")
            .items
            .is_empty()
    );
    assert!(
        refusing
            .task_dependencies(&id, Direction::DependsOn, &page)
            .await
            .expect("answers")
            .items
            .is_empty()
    );
    assert!(
        refusing
            .project_dependencies(&id, Direction::DependsOn, &page)
            .await
            .expect("answers")
            .items
            .is_empty()
    );
    assert_eq!(refusing.capabilities().max_page_size, 25);
}

/// A resolver over a fixed table, standing in for the process environment.
struct Table(Vec<(&'static str, &'static str)>);

impl SecretResolver for Table {
    fn get(&self, var: &str) -> Option<SecretString> {
        self.0
            .iter()
            .find(|(name, _)| *name == var)
            .map(|(_, value)| SecretString::from((*value).to_owned()))
    }
}

/// A plugin that builds a source only once its named credential resolves — the
/// shape every real plugin's `build` takes.
struct Gated;

impl SourcePlugin for Gated {
    fn kind(&self) -> &'static str {
        "gated"
    }
    fn config_schema(&self) -> Schema {
        schema_for!(TaskQuery)
    }
    fn build(
        &self,
        name: &SourceName,
        config: &serde_json::Value,
        secrets: &dyn SecretResolver,
    ) -> Result<Box<dyn TaskSource>, SourceError> {
        let var = config["api_key_env"]
            .as_str()
            .ok_or_else(|| SourceError::Config {
                message: format!("source {name}: config.api_key_env must be a string"),
            })?;
        let key = secrets.get(var).ok_or_else(|| SourceError::Auth {
            message: format!("source {name}: nothing defines {var}"),
        })?;
        assert!(!key.expose_secret().is_empty());
        Ok(Box::new(Silent("gated")))
    }
}

#[test]
fn a_plugin_builds_a_source_from_a_config_block_and_a_named_credential() {
    let name = SourceName::new("work").expect("a valid name");
    let secrets = Table(vec![("LINEAR_API_KEY", "lin_api_live")]);

    let built = Gated
        .build(
            &name,
            &serde_json::json!({ "api_key_env": "LINEAR_API_KEY" }),
            &secrets,
        )
        .expect("the credential resolves");
    assert_eq!(built.kind(), "gated");
    assert_eq!(Gated.kind(), "gated");
    assert!(Gated.config_schema().as_value().is_object());
}

#[test]
fn a_plugin_refuses_when_the_named_credential_is_absent() {
    let name = SourceName::new("work").expect("a valid name");
    let secrets = Table(Vec::new());

    let Err(error) = Gated.build(
        &name,
        &serde_json::json!({ "api_key_env": "LINEAR_API_KEY" }),
        &secrets,
    ) else {
        panic!("nothing defines the variable, so build must refuse");
    };
    assert_eq!(
        error,
        SourceError::Auth {
            message: "source work: nothing defines LINEAR_API_KEY".to_owned()
        }
    );
    assert!(secrets.get("ABSENT").is_none());
}

#[test]
fn a_plugin_refuses_a_config_block_of_the_wrong_shape() {
    let name = SourceName::new("work").expect("a valid name");
    let Err(error) = Gated.build(&name, &serde_json::json!({}), &Table(Vec::new())) else {
        panic!("the config block is the wrong shape, so build must refuse");
    };
    assert!(
        matches!(&error, SourceError::Config { message } if message.contains("api_key_env")),
        "{error:?}"
    );
}

#[test]
fn a_source_name_accepts_the_documented_pattern_and_rejects_everything_else() {
    for good in ["work", "notes", "gh-main", "s3", "0"] {
        let name = SourceName::new(good).expect("a valid name");
        assert_eq!(name.as_str(), good);
        assert_eq!(name.to_string(), good);
        assert_eq!(String::from(name.clone()), good);
        assert_eq!(SourceName::try_from(good.to_owned()).expect("valid"), name);
    }

    // Underscores are the load-bearing exclusion: `ONETASKGRAPH_SOURCES__<NAME>__…`
    // joins segments with a double underscore, so a name holding one is ambiguous.
    for bad in ["gh_main", "Work", "-lead", "", "notes!", "a b"] {
        let Err(error) = SourceName::new(bad) else {
            panic!("{bad:?} is not a usable source name");
        };
        let SourceError::Config { message } = error else {
            panic!("a bad name is a configuration error");
        };
        assert!(message.contains(SOURCE_NAME_PATTERN), "{message}");
    }
}

#[test]
fn a_source_name_round_trips_through_json_and_rejects_a_bad_one_at_the_boundary() {
    let name = SourceName::new("gh-main").expect("valid");
    let encoded = serde_json::to_string(&name).expect("encodes");
    assert_eq!(encoded, "\"gh-main\"");
    assert_eq!(
        serde_json::from_str::<SourceName>(&encoded).expect("decodes"),
        name
    );
    assert!(serde_json::from_str::<SourceName>("\"gh_main\"").is_err());

    let schema = serde_json::to_value(schema_for!(SourceName)).expect("renders");
    assert_eq!(schema["pattern"], SOURCE_NAME_PATTERN);
}

#[test]
fn a_native_id_carries_whatever_the_source_says_including_colons() {
    let id = NativeId::from("urn:task:7");
    assert_eq!(id.as_str(), "urn:task:7");
    assert_eq!(id.to_string(), "urn:task:7");
    assert_eq!(NativeId::from("urn:task:7".to_owned()), id);
    assert_eq!(
        serde_json::to_string(&id).expect("encodes"),
        "\"urn:task:7\""
    );
}

#[test]
fn repository_origins_accept_only_the_normalized_public_identity() {
    let repository =
        onetaskgraph_plugin_api::Repository::try_from("github.com/example/work".to_owned())
            .expect("normalized origin");
    assert_eq!(repository.as_str(), "github.com/example/work");
    assert_eq!(String::from(repository), "github.com/example/work");

    for invalid in [
        "",
        "github.com/example",
        "https://github.com/example/work",
        "github.com/example/work.git",
        "github.com/example/work tree",
        "github.com//work",
        "github.com/../work",
    ] {
        let error = onetaskgraph_plugin_api::Repository::try_from(invalid.to_owned())
            .expect_err("non-normalized origin is rejected");
        assert!(error.contains("normalized repository origin"), "{error}");
    }
}

#[test]
fn repository_origins_are_read_from_the_one_reserved_key_they_are_recorded_under() {
    let metadata = [(
        onetaskgraph_plugin_api::Repository::METADATA_KEY.to_owned(),
        serde_json::json!(["github.com/example/work", "github.com/example/docs"]),
    )]
    .into();
    let origins = onetaskgraph_plugin_api::Repository::from_metadata(&metadata)
        .expect("a list of normalized origins");
    assert_eq!(
        origins
            .iter()
            .map(onetaskgraph_plugin_api::Repository::as_str)
            .collect::<Vec<_>>(),
        ["github.com/example/work", "github.com/example/docs"]
    );

    assert!(
        onetaskgraph_plugin_api::Repository::from_metadata(&Default::default())
            .expect("an item recording none")
            .is_empty()
    );

    for (value, expected) in [
        (serde_json::json!("github.com/example/work"), "not a list"),
        (
            serde_json::json!(["github.com/example/work", "github.com/example/work"]),
            "listed twice",
        ),
        (serde_json::json!(["work"]), "normalized repository origin"),
    ] {
        let metadata = [(
            onetaskgraph_plugin_api::Repository::METADATA_KEY.to_owned(),
            value,
        )]
        .into();
        let error = onetaskgraph_plugin_api::Repository::from_metadata(&metadata)
            .expect_err("a repository list this interface cannot represent");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn a_repeated_repository_origin_is_refused_wherever_a_work_item_is_decoded() {
    let repeated = serde_json::json!({
        "id": "ENG-1", "title": "Ship", "content": null,
        "status": {"category": "todo", "name": "Todo"}, "labels": [], "project": null,
        "url": null, "created_at": null, "updated_at": null,
        "repositories": ["github.com/example/work", "github.com/example/work"]
    });
    let error = serde_json::from_value::<Task>(repeated.clone()).expect_err("a repeat is refused");
    assert!(error.to_string().contains("listed twice"), "{error}");

    let mut project = repeated;
    project
        .as_object_mut()
        .expect("an object")
        .remove("project");
    assert!(serde_json::from_value::<Project>(project).is_err());
}

/// The name the source reading these near items is configured under.
///
/// A qualified far end is judged against it, so it has to be a real `SourceName` rather
/// than a literal spelled into each assertion.
fn near_source() -> SourceName {
    SourceName::new("work").expect("a usable source name")
}

#[test]
fn a_near_item_records_the_far_ends_its_backend_cannot_name() {
    let metadata = [(
        DependencyEdge::RECORDED_KEY.to_owned(),
        serde_json::json!(["T-2", {"id": "elsewhere:P-9", "kind": "project"}]),
    )]
    .into();
    // A source with no relationship of its own may record anything, including a far end
    // in this source.
    let edges = DependencyEdge::recorded(
        &metadata,
        &NativeId::from("T-1"),
        ItemKind::Task,
        &near_source(),
        None,
    )
    .expect("a list of endpoints");

    assert_eq!(edges.len(), 2);
    assert_eq!(edges[0].from.id(), "T-1");
    assert_eq!(edges[0].to.id(), "T-2");
    assert!(!edges[0].to.is_qualified());
    assert_eq!(edges[0].kind, DependencyKind::Blocks);
    assert_eq!(edges[1].to.id(), "elsewhere:P-9");
    assert!(edges[1].to.is_qualified());
    assert_eq!(edges[1].to.kind, ItemKind::Project);

    assert!(
        DependencyEdge::recorded(
            &Default::default(),
            &NativeId::from("T-1"),
            ItemKind::Task,
            &near_source(),
            Some(ItemKind::Task)
        )
        .expect("an item recording nothing")
        .is_empty()
    );

    let malformed = [(
        DependencyEdge::RECORDED_KEY.to_owned(),
        serde_json::json!({"id": "elsewhere:P-9"}),
    )]
    .into();
    let error = DependencyEdge::recorded(
        &malformed,
        &NativeId::from("T-1"),
        ItemKind::Task,
        &near_source(),
        None,
    )
    .expect_err("a mapping is not a list of endpoints");
    assert!(error.contains(DependencyEdge::RECORDED_KEY), "{error}");
}

#[test]
fn a_far_end_the_near_backend_could_have_named_is_refused_rather_than_read() {
    use onetaskgraph_plugin_api::ItemKind;

    // The rule this key exists to serve is the backend's own relationship first, so an
    // unqualified far end of the kind that backend relates is misplaced, not a shortcut.
    let same_kind = [(
        DependencyEdge::RECORDED_KEY.to_owned(),
        serde_json::json!(["T-2"]),
    )]
    .into();
    let error = DependencyEdge::recorded(
        &same_kind,
        &NativeId::from("T-1"),
        ItemKind::Task,
        &near_source(),
        Some(ItemKind::Task),
    )
    .expect_err("a task naming a task of this source is the backend's own edge");
    assert!(error.contains("T-2"), "{error}");
    assert!(error.contains("relate natively"), "{error}");
    assert!(error.contains(DependencyEdge::RECORDED_KEY), "{error}");

    // A far end in another source is never refused: no backend relates an id in a system
    // it knows nothing about, which is the whole case this key is for.
    let qualified = [(
        DependencyEdge::RECORDED_KEY.to_owned(),
        serde_json::json!([{"id": "elsewhere:T-9", "kind": "task"}]),
    )]
    .into();
    assert_eq!(
        DependencyEdge::recorded(
            &qualified,
            &NativeId::from("T-1"),
            ItemKind::Task,
            &near_source(),
            Some(ItemKind::Task)
        )
        .expect("a far end in another source")
        .len(),
        1
    );

    // Nor is a far end of the other kind, which the same backend cannot relate either.
    let other_kind = [(
        DependencyEdge::RECORDED_KEY.to_owned(),
        serde_json::json!([{"id": "P-9", "kind": "project"}]),
    )]
    .into();
    assert_eq!(
        DependencyEdge::recorded(
            &other_kind,
            &NativeId::from("T-1"),
            ItemKind::Task,
            &near_source(),
            Some(ItemKind::Task)
        )
        .expect("a level this backend cannot relate across")
        .len(),
        1
    );
}

#[test]
fn a_far_end_qualified_to_the_near_source_is_refused_like_a_bare_one() {
    use onetaskgraph_plugin_api::ItemKind;

    // Writing the near source out changes the spelling of the entry, not where the edge
    // belongs: `work:T-2` on a `work` task is still an edge that backend relates itself.
    let own_source = [(
        DependencyEdge::RECORDED_KEY.to_owned(),
        serde_json::json!([{"id": "work:T-2", "kind": "task"}]),
    )]
    .into();
    let error = DependencyEdge::recorded(
        &own_source,
        &NativeId::from("T-1"),
        ItemKind::Task,
        &near_source(),
        Some(ItemKind::Task),
    )
    .expect_err("a task naming a task of its own source is the backend's own edge");
    assert!(error.contains("work:T-2"), "{error}");
    assert!(error.contains("relate natively"), "{error}");

    // Another source named in full stays the case this key exists for, and a source whose
    // name merely starts the same is another source like any other.
    for far in ["elsewhere:T-9", "work-two:T-9"] {
        let elsewhere = [(
            DependencyEdge::RECORDED_KEY.to_owned(),
            serde_json::json!([{"id": far, "kind": "task"}]),
        )]
        .into();
        let edges = DependencyEdge::recorded(
            &elsewhere,
            &NativeId::from("T-1"),
            ItemKind::Task,
            &near_source(),
            Some(ItemKind::Task),
        )
        .expect("a far end in another source");
        assert_eq!(edges.len(), 1, "{far}");
        assert_eq!(edges[0].to.id(), far);
        assert_eq!(edges[0].to.source(), Some(far.split(':').next().unwrap()));
    }

    // The near source qualifies a level its own relationship cannot cross, so this one is
    // the key's case even though it names this very source.
    let other_level = [(
        DependencyEdge::RECORDED_KEY.to_owned(),
        serde_json::json!([{"id": "work:P-9", "kind": "project"}]),
    )]
    .into();
    let edges = DependencyEdge::recorded(
        &other_level,
        &NativeId::from("T-1"),
        ItemKind::Task,
        &near_source(),
        Some(ItemKind::Task),
    )
    .expect("a level this backend cannot relate across");
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].to.source(), Some("work"));

    // A backend with no relationship at all still records anything, its own source
    // included: there is no native place for that edge to belong to.
    assert_eq!(
        DependencyEdge::recorded(
            &own_source,
            &NativeId::from("T-1"),
            ItemKind::Task,
            &near_source(),
            None,
        )
        .expect("a backend with nothing to relate through")
        .len(),
        1
    );
}

/// The third key is one plugin's, and the difference is the point.
///
/// `onetaskgraph.repositories` and `onetaskgraph.depends_on` are obligations on every
/// source. `onetaskgraph.item_kind` is spelled here for the same reason — a key under
/// this product's prefix is the product's to name, so no plugin can invent a colliding
/// one — but it obliges nobody: a source with a native notion of its own kinds never
/// reads or writes it and passes it through as ordinary caller metadata.
#[test]
fn the_three_reserved_keys_are_spelled_once_and_under_this_products_prefix() {
    for key in [
        onetaskgraph_plugin_api::Repository::METADATA_KEY,
        DependencyEdge::RECORDED_KEY,
        ItemKind::METADATA_KEY,
    ] {
        assert!(key.starts_with("onetaskgraph."), "{key}");
    }
}

#[test]
fn the_item_kind_marker_accepts_exactly_its_two_spellings() {
    let marked = |value: serde_json::Value| {
        std::collections::BTreeMap::from([(ItemKind::METADATA_KEY.to_owned(), value)])
    };
    assert_eq!(ItemKind::Project.marker(), "project");
    assert_eq!(ItemKind::Task.marker(), "task");
    assert_eq!(
        ItemKind::from_metadata(&marked(serde_json::json!("project"))),
        Ok(Some(ItemKind::Project))
    );
    assert_eq!(
        ItemKind::from_metadata(&marked(serde_json::json!("task"))),
        Ok(Some(ItemKind::Task))
    );
    assert_eq!(
        ItemKind::from_metadata(&std::collections::BTreeMap::new()),
        Ok(None),
        "an unmarked item carries no kind rather than a wrong one"
    );
    for malformed in [
        serde_json::json!("Project"),
        serde_json::json!("issue"),
        serde_json::json!(""),
        serde_json::json!(1),
        serde_json::json!(["project"]),
        serde_json::Value::Null,
    ] {
        let refusal = ItemKind::from_metadata(&marked(malformed.clone()))
            .expect_err(&format!("{malformed} is not a marker"));
        assert!(refusal.contains(ItemKind::METADATA_KEY), "{refusal}");
        assert!(
            refusal.contains("project") && refusal.contains("task"),
            "{refusal}"
        );
    }
}

#[test]
fn dependency_endpoints_validate_and_preserve_qualified_ids() {
    let endpoint: onetaskgraph_plugin_api::DependencyEndpoint =
        serde_json::from_value(serde_json::json!({"id":"other:P-9", "kind":"project"}))
            .expect("qualified endpoint");
    assert_eq!(endpoint.to_string(), "other:P-9");
    assert_ne!(endpoint, NativeId::from("P-9"));

    let native = onetaskgraph_plugin_api::DependencyEndpoint::from_native(
        NativeId::from("urn:task:7"),
        onetaskgraph_plugin_api::ItemKind::Task,
    );
    assert_eq!(native.id(), "urn:task:7");
    assert_eq!(native.into_id(), "urn:task:7");

    // An id built through the validating constructor without a colon stays this source's
    // own, which is what keeps a bare far id a native one.
    let unqualified = onetaskgraph_plugin_api::DependencyEndpoint::new(
        "T-2".to_owned(),
        onetaskgraph_plugin_api::ItemKind::Task,
    )
    .expect("an unqualified endpoint");
    assert!(!unqualified.is_qualified());
    assert_eq!(unqualified, NativeId::from("T-2"));

    for invalid in [
        serde_json::json!({"id":"", "kind":"task"}),
        serde_json::json!({"id":"bad source:T-1", "kind":"task"}),
        serde_json::json!({"id":"other:", "kind":"project"}),
        serde_json::json!(""),
    ] {
        assert!(
            serde_json::from_value::<onetaskgraph_plugin_api::DependencyEndpoint>(invalid).is_err()
        );
    }
}

#[test]
fn a_task_round_trips_through_json_with_every_field_populated() {
    let task = Task {
        version: None,
        id: NativeId::from("ENG-1"),
        key: Some("ENG-1".to_owned()),
        title: "Ship the contract".to_owned(),
        content: Some("Two crates, one direction.".to_owned()),
        status: Status {
            category: StatusCategory::InProgress,
            name: "In Review".to_owned(),
        },
        priority: Priority::None,
        labels: vec![Label {
            id: NativeId::from("l-1"),
            name: "infra".to_owned(),
            color: Some("#336699".to_owned()),
        }],
        project: Some(NativeId::from("P-1")),
        url: Some("https://example.invalid/ENG-1".to_owned()),
        location: Some(Location::Url("https://example.invalid/ENG-1".to_owned())),
        created_at: Some(Utc.with_ymd_and_hms(2026, 8, 22, 9, 0, 0).unwrap()),
        updated_at: None,
        metadata: [("onepipeline.turn_budget".to_owned(), serde_json::json!(12))].into(),
        repositories: vec![
            onetaskgraph_plugin_api::Repository::try_from("github.com/example/work".to_owned())
                .expect("normalized origin"),
        ],
        delivers: Vec::new(),
        delivered_by: Vec::new(),
        classification: Default::default(),
        assignees: None,
    };

    let encoded = serde_json::to_string(&task).expect("encodes");
    assert_eq!(
        serde_json::from_str::<Task>(&encoded).expect("decodes"),
        task
    );
    // The source's own wording survives normalisation.
    assert_eq!(task.status.name, "In Review");
    assert_eq!(task.status.category, StatusCategory::InProgress);
}

#[test]
fn a_project_and_an_orphan_task_round_trip_through_json() {
    let project = Project {
        version: None,
        id: NativeId::from("P-1"),
        title: "Foundation".to_owned(),
        content: None,
        status: Status {
            category: StatusCategory::Backlog,
            name: "Planned".to_owned(),
        },
        labels: Vec::new(),
        url: None,
        location: None,
        created_at: None,
        updated_at: Some(Utc.with_ymd_and_hms(2026, 8, 22, 9, 0, 0).unwrap()),
        metadata: Default::default(),
        repositories: Vec::new(),
        classification: Default::default(),
    };
    let encoded = serde_json::to_string(&project).expect("encodes");
    assert_eq!(
        serde_json::from_str::<Project>(&encoded).expect("decodes"),
        project
    );

    // A task belonging to no project is a first-class case, not an edge case.
    let orphan: Task = serde_json::from_value(serde_json::json!({
        "id": "T-9",
        "title": "Loose end",
        "content": null,
        "status": { "category": "todo", "name": "Todo" },
        "labels": [],
        "project": null,
        "url": null,
        "created_at": null,
        "updated_at": null,
    }))
    .expect("decodes");
    assert!(orphan.project.is_none());
    assert_eq!(orphan.status.category, StatusCategory::Todo);
}

#[test]
fn a_task_from_a_plugin_that_predates_the_key_reads_as_one_with_no_handle() {
    // The whole of why `key` needed no protocol version bump (docs/plugin-protocol.md §6):
    // a plugin written before the member existed sends a task without it, and the engine
    // reads that as *this backend has no short handle for this task* rather than failing
    // the response or inventing one from the id. Driven on the wire shape such a plugin
    // really sends, which is this object with no `key` member at all — not `"key": null`.
    let before: Task = serde_json::from_value(serde_json::json!({
        "id": "tasks/migrate.md",
        "title": "Migrate the store",
        "content": null,
        "status": { "category": "todo", "name": "Todo" },
        "labels": [],
        "project": null,
        "url": null,
        "location": null,
        "created_at": null,
        "updated_at": null,
    }))
    .expect("a task from a plugin that predates the field still decodes");
    assert_eq!(before.key, None);
    assert_eq!(
        before.id,
        NativeId::from("tasks/migrate.md"),
        "and the id it does carry is untouched"
    );

    // An explicit null says the same thing, because a plugin that knows the member and has
    // no handle sends one — the two spellings cannot mean different things.
    let explicit: Task = serde_json::from_value(serde_json::json!({
        "id": "tasks/migrate.md",
        "key": null,
        "title": "Migrate the store",
        "content": null,
        "status": { "category": "todo", "name": "Todo" },
        "labels": [],
        "project": null,
        "url": null,
        "location": null,
        "created_at": null,
        "updated_at": null,
    }))
    .expect("decodes");
    assert_eq!(explicit, before);

    // And a handle that is there survives the round trip under its own name, so the
    // tolerance above is not tolerance of losing one.
    let carried: Task = serde_json::from_value(serde_json::json!({
        "id": "I_kwDOAbc123",
        "key": "1043",
        "title": "Rate-limit the sync loop",
        "content": null,
        "status": { "category": "todo", "name": "Todo" },
        "labels": [],
        "project": null,
        "url": null,
        "location": null,
        "created_at": null,
        "updated_at": null,
    }))
    .expect("decodes");
    assert_eq!(carried.key.as_deref(), Some("1043"));
    let encoded = serde_json::to_value(&carried).expect("encodes");
    assert_eq!(encoded["key"], serde_json::json!("1043"));
    assert_eq!(
        serde_json::from_value::<Task>(encoded).expect("decodes"),
        carried
    );
}

#[test]
fn the_normalised_vocabularies_serialise_as_kebab_case() {
    let categories = [
        (StatusCategory::Draft, "draft"),
        (StatusCategory::Backlog, "backlog"),
        (StatusCategory::Todo, "todo"),
        (StatusCategory::InProgress, "in-progress"),
        (StatusCategory::Done, "done"),
        (StatusCategory::Cancelled, "cancelled"),
        (StatusCategory::Unknown, "unknown"),
    ];
    for (value, wire) in categories {
        assert_eq!(
            serde_json::to_value(value).expect("encodes"),
            serde_json::json!(wire)
        );
        assert_eq!(
            serde_json::from_value::<StatusCategory>(serde_json::json!(wire)).expect("decodes"),
            value
        );
    }

    assert_eq!(
        serde_json::to_value(DependencyKind::Blocks).expect("encodes"),
        serde_json::json!("blocks")
    );
    assert_eq!(
        serde_json::to_value(DependencyKind::Related).expect("encodes"),
        serde_json::json!("related")
    );
    assert_eq!(
        serde_json::to_value(Direction::DependedOnBy).expect("encodes"),
        serde_json::json!("depended-on-by")
    );
    assert_eq!(
        serde_json::to_value(Direction::DependsOn).expect("encodes"),
        serde_json::json!("depends-on")
    );
    assert_eq!(
        serde_json::to_value(TextFields::TitleOrContent).expect("encodes"),
        serde_json::json!("title-or-content")
    );
    assert_eq!(
        serde_json::to_value(TextFields::Title).expect("encodes"),
        serde_json::json!("title")
    );
    assert_eq!(
        serde_json::to_value(TextFields::Content).expect("encodes"),
        serde_json::json!("content")
    );
    assert_eq!(
        serde_json::to_value(Support::Unsupported).expect("encodes"),
        serde_json::json!("unsupported")
    );
    assert_eq!(
        serde_json::to_value(DependencySupport::ForwardOnly).expect("encodes"),
        serde_json::json!("forward-only")
    );
}

#[test]
fn a_dependency_edge_round_trips_through_json() {
    let edge = DependencyEdge {
        from: onetaskgraph_plugin_api::DependencyEndpoint::new(
            "source:A".into(),
            onetaskgraph_plugin_api::ItemKind::Task,
        )
        .expect("valid endpoint"),
        to: onetaskgraph_plugin_api::DependencyEndpoint::new(
            "other:B".into(),
            onetaskgraph_plugin_api::ItemKind::Project,
        )
        .expect("valid endpoint"),
        kind: DependencyKind::Blocks,
    };
    let encoded = serde_json::to_string(&edge).expect("encodes");
    assert_eq!(
        serde_json::from_str::<DependencyEdge>(&encoded).expect("decodes"),
        edge
    );
    let legacy: DependencyEdge = serde_json::from_value(serde_json::json!({
        "from":"A", "to":"B", "kind":"related"
    }))
    .expect("legacy native endpoints still decode");
    assert_eq!(legacy.from.to_string(), "A");
    assert_eq!(legacy.from.kind, onetaskgraph_plugin_api::ItemKind::Task);
}

#[test]
fn an_empty_label_filter_constrains_nothing_and_a_populated_one_does() {
    assert!(LabelFilter::default().is_empty());
    assert!(
        !LabelFilter {
            none_of: vec!["wontfix".to_owned()],
            ..LabelFilter::default()
        }
        .is_empty()
    );
    assert!(
        !LabelFilter {
            any_of: vec!["infra".to_owned()],
            ..LabelFilter::default()
        }
        .is_empty()
    );
    assert!(
        !LabelFilter {
            all_of: vec!["infra".to_owned()],
            ..LabelFilter::default()
        }
        .is_empty()
    );
}

#[test]
fn a_query_round_trips_with_every_filter_populated() {
    let query = TaskQuery {
        text: Some(TextQuery {
            terms: "contract".to_owned(),
            fields: TextFields::TitleOrContent,
        }),
        labels: LabelFilter {
            any_of: vec!["infra".to_owned()],
            all_of: vec!["p1".to_owned()],
            none_of: vec!["wontfix".to_owned()],
        },
        statuses: vec![StatusCategory::Todo, StatusCategory::InProgress],
        project: ProjectFilter::Is(NativeId::from("P-1")),
        priorities: Vec::new(),
        commented_since: Some("2026-09-28T12:00:00Z".parse().expect("an RFC 3339 instant")),
        metadata: vec![
            MetadataMatch::new(
                "orchestrator.follow-up".to_owned(),
                vec!["root_cause".to_owned()],
                "stale-cache".to_owned(),
            )
            .expect("a metadata location"),
        ],
        origin: Some("work:ENG-1".to_owned()),
        projected: vec![
            MetadataMatch::new(
                "orchestrator.follow-up".to_owned(),
                vec!["host".to_owned()],
                "lima-hp".to_owned(),
            )
            .expect("a metadata location"),
        ],
    };
    let encoded = serde_json::to_string(&query).expect("encodes");
    assert_eq!(
        serde_json::from_str::<TaskQuery>(&encoded).expect("decodes"),
        query
    );

    let projects = ProjectQuery {
        text: None,
        labels: LabelFilter::default(),
        statuses: vec![StatusCategory::Done],
    };
    let encoded = serde_json::to_string(&projects).expect("encodes");
    assert_eq!(
        serde_json::from_str::<ProjectQuery>(&encoded).expect("decodes"),
        projects
    );

    assert_eq!(ProjectFilter::default(), ProjectFilter::Any);
    for filter in [
        ProjectFilter::Any,
        ProjectFilter::Orphans,
        ProjectFilter::Is(NativeId::from("P-2")),
    ] {
        let encoded = serde_json::to_string(&filter).expect("encodes");
        assert_eq!(
            serde_json::from_str::<ProjectFilter>(&encoded).expect("decodes"),
            filter
        );
    }
}

#[test]
fn a_page_carries_a_cursor_only_while_the_walk_continues() {
    let exhausted = Page::last(vec![1_u8, 2, 3]);
    assert!(exhausted.next.is_none());

    let more = Page {
        items: vec![1_u8],
        next: Some(Cursor("3".to_owned())),
    };
    let encoded = serde_json::to_string(&more).expect("encodes");
    assert_eq!(
        serde_json::from_str::<Page<u8>>(&encoded).expect("decodes"),
        more
    );

    let request = PageRequest {
        cursor: Some(Cursor("3".to_owned())),
        limit: 50,
    };
    let encoded = serde_json::to_string(&request).expect("encodes");
    assert_eq!(
        serde_json::from_str::<PageRequest>(&encoded).expect("decodes"),
        request
    );
}

#[test]
fn a_page_request_for_no_rows_is_refused_where_the_request_is_read() {
    // A page of no rows is not a page. Coercing zero to one would turn a caller's bug
    // into a walk that never advances, so it is refused at the boundary instead.
    let error = serde_json::from_str::<PageRequest>(r#"{"cursor":null,"limit":0}"#)
        .expect_err("a zero limit is not a page size");
    assert!(
        error.to_string().contains("limit must be at least 1"),
        "{error}"
    );

    let smallest: PageRequest =
        serde_json::from_str(r#"{"cursor":null,"limit":1}"#).expect("one row is a page");
    assert_eq!(smallest.limit, 1);
}

#[test]
fn health_round_trips_in_both_shapes() {
    for health in [
        Health {
            reachable: true,
            detail: Some("200 OK".to_owned()),
        },
        Health {
            reachable: false,
            detail: None,
        },
    ] {
        let encoded = serde_json::to_string(&health).expect("encodes");
        assert_eq!(
            serde_json::from_str::<Health>(&encoded).expect("decodes"),
            health
        );
    }
}

#[test]
fn every_error_variant_renders_a_message_and_survives_the_stdio_boundary() {
    // Owned data only, so an error crosses JSON-over-stdio to a subprocess-hosted
    // plugin and back without losing anything.
    let cases = [
        (
            SourceError::Config {
                message: "team is required".to_owned(),
            },
            "configuration for this source is invalid: team is required",
            "config",
        ),
        (
            SourceError::Auth {
                message: "token rejected".to_owned(),
            },
            "authentication for this source failed: token rejected",
            "auth",
        ),
        (
            SourceError::Refused {
                message: "forbidden".to_owned(),
            },
            "the source refused the request: forbidden",
            "refused",
        ),
        (
            SourceError::RateLimited {
                retry_after_seconds: Some(30),
                message: None,
            },
            "the source rate-limited the request",
            "rate-limited",
        ),
        (
            SourceError::RateLimited {
                retry_after_seconds: None,
                message: Some("the burst limiter refused this, and nothing reports it".to_owned()),
            },
            "the source rate-limited the request: the burst limiter refused this, and nothing \
             reports it",
            "rate-limited",
        ),
        (
            SourceError::Unavailable {
                message: "no route".to_owned(),
            },
            "the source could not be reached: no route",
            "unavailable",
        ),
        (
            SourceError::Malformed {
                message: "not a date".to_owned(),
            },
            "the source returned data this interface cannot represent: not a date",
            "malformed",
        ),
    ];

    for (error, rendered, tag) in cases {
        assert_eq!(error.to_string(), rendered);
        let encoded = serde_json::to_value(&error).expect("encodes");
        assert_eq!(encoded["kind"], tag);
        assert_eq!(
            serde_json::from_value::<SourceError>(encoded).expect("decodes"),
            error
        );
    }
}

#[test]
fn a_rate_limits_optional_message_is_omitted_when_absent_and_read_back_when_it_is_not() {
    // `rate-limited` gained `message` after the protocol had shipped, and §2.1 of
    // docs/plugin-protocol.md is what makes that safe without a version bump: an added
    // member is optional, has a documented default when absent, and an old reader ignores
    // it. Both halves of that are asserted here rather than assumed.
    let silent = SourceError::RateLimited {
        retry_after_seconds: Some(30),
        message: None,
    };
    let encoded = serde_json::to_value(&silent).expect("encodes");
    assert_eq!(
        encoded,
        serde_json::json!({"kind":"rate-limited","retry_after_seconds":30}),
        "a rate limit with nothing to add is not the shape it was before the member existed"
    );

    // What a peer written before the member sends: it is read back as the documented
    // default rather than refused.
    assert_eq!(
        serde_json::from_value::<SourceError>(
            serde_json::json!({"kind":"rate-limited","retry_after_seconds":null})
        )
        .expect("an old peer's rate limit still decodes"),
        SourceError::RateLimited {
            retry_after_seconds: None,
            message: None,
        }
    );

    let said = SourceError::RateLimited {
        retry_after_seconds: None,
        message: Some("the secondary limiter refused this while creating an issue".to_owned()),
    };
    let encoded = serde_json::to_value(&said).expect("encodes");
    assert_eq!(
        encoded["message"],
        "the secondary limiter refused this while creating an issue"
    );
    assert_eq!(
        serde_json::from_value::<SourceError>(encoded).expect("decodes"),
        said,
        "the diagnostic did not survive the stdio boundary"
    );

    // And the schema says it is optional, which is what the SDKs are generated from.
    let schema = serde_json::to_value(schema_for!(SourceError)).expect("a schema");
    let text = schema.to_string();
    assert!(text.contains("rate-limited"), "{text}");
    assert!(
        !text.contains(r#""required":["kind","message","retry_after_seconds"]"#),
        "the added member is required, which refuses every peer written before it: {text}"
    );
}

#[test]
fn every_contract_root_generates_a_json_schema() {
    // Both SDKs are generated from these, so a type that cannot describe itself
    // is a broken contract even when it compiles.
    for schema in [
        schema_for!(Task),
        schema_for!(Project),
        schema_for!(Label),
        schema_for!(Capabilities),
        schema_for!(TaskQuery),
        schema_for!(ProjectQuery),
        schema_for!(Page<Task>),
        schema_for!(PageRequest),
        schema_for!(Health),
        schema_for!(SourceError),
        schema_for!(DependencyEdge),
        schema_for!(Document),
        schema_for!(Location),
        schema_for!(DocumentQuery),
        schema_for!(Page<Document>),
    ] {
        assert!(schema.as_value().is_object());
    }
}

/// Expand a regex character-class body such as `a-z0-9-` into the characters it
/// denotes. A trailing `-` is a literal, which is exactly why the pattern spells
/// the hyphen last.
fn expand_class(body: &str) -> Vec<char> {
    let chars: Vec<char> = body.chars().collect();
    let mut out = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        // `x-y` is a range only when a `y` follows it.
        if index + 2 < chars.len() && chars[index + 1] == '-' {
            out.extend(chars[index]..=chars[index + 2]);
            index += 3;
        } else {
            out.push(chars[index]);
            index += 1;
        }
    }
    out
}

/// Match `value` against the two character classes of `^[first][rest]*$`.
///
/// Derived from the published constant rather than restating it, which is the
/// whole point: this cannot agree with a pattern it did not read.
fn matches_published_pattern(value: &str) -> bool {
    let body = SOURCE_NAME_PATTERN
        .strip_prefix('^')
        .and_then(|rest| rest.strip_suffix('$'))
        .and_then(|rest| rest.strip_suffix('*'))
        .expect("the pattern is anchored and its tail repeats");
    let (first, rest) = body.split_once("][").expect("the pattern has two classes");
    let first = expand_class(first.strip_prefix('[').expect("a class opens the pattern"));
    let rest = expand_class(rest.strip_suffix(']').expect("a class closes the pattern"));

    let mut chars = value.chars();
    let Some(head) = chars.next() else {
        return false;
    };
    first.contains(&head) && chars.all(|c| rest.contains(&c))
}

#[test]
fn source_name_validation_agrees_with_the_pattern_it_publishes() {
    // `SourceName::new` hand-rolls its check for speed while `SOURCE_NAME_PATTERN`
    // is what the JSON Schema publishes to both SDKs, so nothing but this stops the
    // two describing different languages — a name the schema accepts and the
    // constructor rejects, or the reverse. The matcher above is built FROM the
    // constant, so changing either side alone fails here.
    let mut corpus: Vec<String> = vec![
        String::new(),
        "work".to_owned(),
        "gh-main".to_owned(),
        "a1-b2-c3".to_owned(),
        "0".to_owned(),
        "-leading".to_owned(),
        "trailing-".to_owned(),
        "Work".to_owned(),
        "work_name".to_owned(),
        "wörk".to_owned(),
        "a".repeat(200),
    ];
    for byte in 0u8..=127 {
        let c = char::from(byte);
        corpus.push(c.to_string());
        corpus.push(format!("a{c}"));
    }

    for name in corpus {
        assert_eq!(
            SourceName::new(name.clone()).is_ok(),
            matches_published_pattern(&name),
            "SourceName::new and SOURCE_NAME_PATTERN ({SOURCE_NAME_PATTERN}) disagree \
             about {name:?}. They are one rule in two places — change both together, or \
             a configuration the published schema accepts is refused at load."
        );
    }
}

/// The task a write test hands a source. Its own `id` is the id it was read under at the
/// source it came from, which is what a destination creating one may derive a name from.
fn outgoing() -> Task {
    Task {
        version: None,
        id: NativeId::from("T-1"),
        // No handle: this item is authored for a write rather than read from a source,
        // and a source derives a handle only on a read.
        key: None,
        title: "Alpha engine".to_owned(),
        content: None,
        status: Status {
            category: StatusCategory::Todo,
            name: "Todo".to_owned(),
        },
        priority: Priority::None,
        labels: Vec::new(),
        project: None,
        url: None,
        location: None,
        created_at: None,
        updated_at: None,
        metadata: std::collections::BTreeMap::new(),
        repositories: Vec::new(),
        delivers: Vec::new(),
        delivered_by: Vec::new(),
        classification: Default::default(),
        assignees: None,
    }
}

#[tokio::test]
async fn a_source_that_implements_only_the_read_methods_declares_no_write_side() {
    // The whole point of defaulting the write seam: a source written before it existed —
    // and one whose backend has nothing to write into — needs no edit and keeps working.
    let source: Box<dyn TaskSource> = Box::new(Silent("read-only"));
    assert_eq!(source.writes(), WriteSupport::Unsupported);
    assert!(!source.writes().is_supported());
    assert!(WriteSupport::Supported.is_supported());

    for refusal in [
        source
            .write_task(&ItemWrite {
                target: None,
                item: outgoing(),
                depends_on: Vec::new(),
            })
            .await,
        source
            .write_project(&ItemWrite {
                target: Some(NativeId::from("P-1")),
                item: Project {
                    version: None,
                    id: NativeId::from("P-1"),
                    title: "Engine".to_owned(),
                    content: None,
                    status: Status {
                        category: StatusCategory::Todo,
                        name: "Todo".to_owned(),
                    },
                    labels: Vec::new(),
                    url: None,
                    location: None,
                    created_at: None,
                    updated_at: None,
                    metadata: std::collections::BTreeMap::new(),
                    repositories: Vec::new(),
                    classification: Default::default(),
                },
                depends_on: Vec::new(),
            })
            .await
            .map(|_| NativeId::from("unreachable")),
    ] {
        let Err(SourceError::Refused { message }) = refusal else {
            panic!("a source with no write side must refuse a write: {refusal:?}");
        };
        assert_eq!(message, "the read-only plugin cannot be written");
    }

    // The two narrow writes are defaulted the same way, each refusal naming the one field it
    // could not write — so a source written before they existed needs no edit either.
    let status = source
        .set_task_status(&NativeId::from("T-1"), StatusCategory::Queued)
        .await
        .expect_err("no status write by default");
    assert_eq!(status, unwritable_field("read-only", "status"));
    let SourceError::Refused { message } = status else {
        panic!("a narrow write is refused by name");
    };
    assert_eq!(
        message,
        "the read-only plugin cannot write a task's status on its own"
    );
    let delivered_by = source
        .set_delivered_by(
            &NativeId::from("T-1"),
            &[TaskRef::new("plan:P-1").expect("a task id")],
        )
        .await
        .expect_err("no delivered_by write by default");
    let SourceError::Refused { message } = delivered_by else {
        panic!("a narrow write is refused by name");
    };
    assert_eq!(
        message,
        "the read-only plugin cannot write a task's delivered_by on its own"
    );

    // The three narrow metadata writes are defaulted too, each refusal naming the record.
    let key = MetadataKey::new("myapp.review").expect("a caller key");
    let value = serde_json::json!({"approved": true});
    let id = NativeId::from("T-1");
    let refusals = [
        (
            MetadataRecord::Task,
            source
                .set_task_metadata(&id, &key, &value)
                .await
                .map(|_| ()),
        ),
        (
            MetadataRecord::Project,
            source
                .set_project_metadata(&id, &key, &value)
                .await
                .map(|_| ()),
        ),
        (
            MetadataRecord::Document,
            source
                .set_document_metadata(&id, &key, &value)
                .await
                .map(|_| ()),
        ),
    ];
    for (record, refusal) in refusals {
        let refusal = refusal.expect_err("no metadata write by default");
        assert_eq!(refusal, unwritable_metadata("read-only", record));
        let SourceError::Refused { message } = refusal else {
            panic!("a narrow metadata write is refused by name");
        };
        assert_eq!(
            message,
            format!("the read-only plugin cannot write a {record}'s metadata on its own")
        );
    }
}

#[test]
fn a_metadata_key_is_a_dotted_caller_key_outside_the_reserved_namespace() {
    for accepted in [
        "myapp.review",
        "onepipeline.review.approved",
        "a.b",
        "Onetaskgraph.x",
    ] {
        let key = MetadataKey::new(accepted).expect("a caller key");
        assert_eq!(key.as_str(), accepted);
        assert_eq!(key.to_string(), accepted);
    }
    for (refused, why) in [
        ("review", "has no namespace"),
        ("", "has no namespace"),
        (".review", "has an empty segment"),
        ("myapp.", "has an empty segment"),
        ("myapp..review", "has an empty segment"),
        ("onetaskgraph.origin", "namespace, which this product owns"),
        (
            "onetaskgraph.anything.else",
            "namespace, which this product owns",
        ),
    ] {
        let message = MetadataKey::new(refused).expect_err("not a caller key");
        assert!(message.contains(why), "{refused:?}: {message}");
        assert!(message.contains("next:"), "{refused:?}: {message}");
    }
}

#[test]
fn a_metadata_key_is_validated_at_the_serde_boundary_too() {
    let key: MetadataKey = serde_json::from_str("\"myapp.review\"").expect("a caller key");
    assert_eq!(
        serde_json::to_string(&key).expect("serializes"),
        "\"myapp.review\""
    );
    let refused = serde_json::from_str::<MetadataKey>("\"onetaskgraph.delivers\"")
        .expect_err("a reserved key is refused where it is decoded");
    assert!(refused.to_string().contains("which this product owns"));
}

#[test]
fn an_item_write_round_trips_through_json_with_its_edges_and_an_absent_target() {
    let write = ItemWrite {
        target: None,
        item: outgoing(),
        depends_on: vec![DependencyEdge {
            from: onetaskgraph_plugin_api::DependencyEndpoint::from_native(
                NativeId::from("T-1"),
                onetaskgraph_plugin_api::ItemKind::Task,
            ),
            to: onetaskgraph_plugin_api::DependencyEndpoint::new(
                "other:P-9".to_owned(),
                onetaskgraph_plugin_api::ItemKind::Project,
            )
            .expect("a qualified endpoint"),
            kind: DependencyKind::Blocks,
        }],
    };
    let encoded = serde_json::to_value(&write).expect("encodes");
    assert_eq!(encoded["target"], serde_json::Value::Null);
    assert_eq!(encoded["depends_on"][0]["to"]["id"], "other:P-9");
    assert_eq!(
        serde_json::from_value::<ItemWrite<Task>>(encoded).expect("decodes"),
        write
    );

    // `depends_on` defaults, so a peer that records no edges may omit it entirely — which
    // is what lets §2.1 add a member without a version bump on either side.
    let bare: ItemWrite<Task> = serde_json::from_value(
        serde_json::json!({"target": "ENG-1", "item": serde_json::to_value(outgoing()).unwrap()}),
    )
    .expect("decodes without depends_on");
    assert_eq!(bare.target, Some(NativeId::from("ENG-1")));
    assert!(bare.depends_on.is_empty());
}

/// The document a read test hands back, with every field the contract gives it populated.
fn filed() -> Document {
    Document {
        version: None,
        id: NativeId::from("D-1"),
        title: "Why the store holds a document".to_owned(),
        content: Some("A person cannot review a plan node by node.".to_owned()),
        project: Some(NativeId::from("P-1")),
        labels: vec![Label {
            id: NativeId::from("l-1"),
            name: "design".to_owned(),
            color: None,
        }],
        url: Some("https://example.invalid/D-1".to_owned()),
        location: Some(Location::Path("/home/someone/notes/design.md".to_owned())),
        created_at: Some(Utc.with_ymd_and_hms(2026, 8, 31, 9, 0, 0).unwrap()),
        updated_at: None,
        metadata: [("onepipeline.review".to_owned(), serde_json::json!(true))].into(),
        repositories: vec![
            onetaskgraph_plugin_api::Repository::try_from("github.com/example/work".to_owned())
                .expect("normalized origin"),
        ],
        classification: Default::default(),
    }
}

#[test]
fn a_document_round_trips_through_json_with_every_field_populated() {
    let document = filed();
    let encoded = serde_json::to_value(&document).expect("encodes");

    // A document is not work: it carries no status and no dependency key, and both
    // absences are the contract rather than an oversight.
    assert!(encoded.get("status").is_none(), "{encoded:#}");
    assert!(encoded.get("depends_on").is_none(), "{encoded:#}");

    assert_eq!(
        serde_json::from_value::<Document>(encoded).expect("decodes"),
        document
    );
}

#[test]
fn a_location_is_told_apart_by_which_key_is_present_on_all_three_entities() {
    // A consumer reads a location without knowing the backend, so the whole of what it has
    // to do is look at which key is there: a link it can open, or a path it can read out.
    assert_eq!(
        serde_json::to_value(Location::Url("https://example.invalid/D-1".to_owned()))
            .expect("encodes"),
        serde_json::json!({"url": "https://example.invalid/D-1"})
    );
    assert_eq!(
        serde_json::to_value(Location::Path("/home/someone/notes/design.md".to_owned()))
            .expect("encodes"),
        serde_json::json!({"path": "/home/someone/notes/design.md"})
    );

    let task = Task {
        location: Some(Location::Url("https://example.invalid/ENG-1".to_owned())),
        ..outgoing()
    };
    let project = Project {
        version: None,
        id: NativeId::from("P-1"),
        title: "Foundation".to_owned(),
        content: None,
        status: Status {
            category: StatusCategory::Backlog,
            name: "Planned".to_owned(),
        },
        labels: Vec::new(),
        url: None,
        location: Some(Location::Path("/home/someone/notes/P-1".to_owned())),
        created_at: None,
        updated_at: None,
        metadata: Default::default(),
        repositories: Vec::new(),
        classification: Default::default(),
    };
    for (encoded, expected) in [
        (
            serde_json::to_value(&task).expect("encodes"),
            serde_json::json!({"url": "https://example.invalid/ENG-1"}),
        ),
        (
            serde_json::to_value(&project).expect("encodes"),
            serde_json::json!({"path": "/home/someone/notes/P-1"}),
        ),
        (
            serde_json::to_value(filed()).expect("encodes"),
            serde_json::json!({"path": "/home/someone/notes/design.md"}),
        ),
    ] {
        assert_eq!(encoded["location"], expected, "{encoded:#}");
    }

    // Neither entity's `url` is touched, replaced or derived from: a source that reported
    // one before this field existed reports exactly the same string now.
    assert_eq!(
        serde_json::to_value(&task).expect("encodes")["url"],
        serde_json::Value::Null
    );
    assert_eq!(
        serde_json::to_value(filed()).expect("encodes")["url"],
        serde_json::json!("https://example.invalid/D-1")
    );
}

#[test]
fn an_entity_that_does_not_say_where_it_is_decodes_as_absent_rather_than_failing() {
    // The default is what makes this addition non-breaking: a peer written before there
    // were locations omits the member, and `None` reads as *the source did not say* rather
    // than as *it is nowhere*.
    let mut without = serde_json::to_value(outgoing()).expect("encodes");
    without
        .as_object_mut()
        .expect("a task is an object")
        .remove("location")
        .expect("the field was there to remove");
    assert_eq!(
        serde_json::from_value::<Task>(without)
            .expect("decodes without a location")
            .location,
        None
    );

    let mut document = serde_json::to_value(filed()).expect("encodes");
    document
        .as_object_mut()
        .expect("a document is an object")
        .remove("location");
    assert_eq!(
        serde_json::from_value::<Document>(document)
            .expect("decodes without a location")
            .location,
        None
    );
}

#[test]
fn a_plugin_that_predates_documents_is_read_as_the_document_free_source_it_is() {
    // §2.1 of the protocol: an optional member with a documented default is not a version
    // bump, so a handshake written before there were documents still deserialises — and
    // says the honest thing rather than nothing.
    let mut declared = serde_json::to_value(Silent("older").capabilities()).expect("encodes");
    declared
        .as_object_mut()
        .expect("a capability value is an object")
        .remove("documents")
        .expect("the field was there to remove");

    let read: Capabilities = serde_json::from_value(declared).expect("decodes without documents");
    assert_eq!(read.documents, Support::Unsupported);
    assert!(!read.documents.is_native());
    // Every other field is what it was, so the default reaches this one and nothing else.
    assert_eq!(read, Silent("older").capabilities());
}

#[tokio::test]
async fn a_source_with_no_documents_refuses_a_document_read_rather_than_answering_an_empty_page() {
    // The whole point of defaulting the document seam: a source with none needs no edit,
    // keeps working, and refuses in the same words every other document-free source does.
    // An empty page here would be indistinguishable from a source that has documents and
    // holds none matching, which is the one wrong answer these methods can give.
    let source: Box<dyn TaskSource> = Box::new(Silent("read-only"));
    assert_eq!(source.capabilities().documents, Support::Unsupported);

    let reads = [
        source
            .get_document(&NativeId::from("D-1"))
            .await
            .map(|found| format!("{found:?}")),
        source
            .query_documents(
                &DocumentQuery {
                    text: Some(TextQuery {
                        terms: "design".to_owned(),
                        fields: TextFields::TitleOrContent,
                    }),
                    labels: LabelFilter::default(),
                    project: ProjectFilter::Is(NativeId::from("P-1")),
                },
                &PageRequest {
                    cursor: None,
                    limit: 10,
                },
            )
            .await
            .map(|page| format!("{page:?}")),
    ];
    for refusal in reads {
        let Err(SourceError::Refused { message }) = refusal else {
            panic!("a source with no documents must refuse a document read: {refusal:?}");
        };
        assert_eq!(message, "the read-only plugin has no documents");
    }

    // The two writes reuse the refusal every other write answers with, because a source
    // with no write side refuses a document write for that reason rather than this one.
    let writes = [
        source
            .write_document(&ItemWrite {
                target: None,
                item: filed(),
                depends_on: Vec::new(),
            })
            .await
            .map(|id| format!("{id:?}")),
        source
            .delete_document(&NativeId::from("D-1"))
            .await
            .map(|()| String::new()),
    ];
    for refusal in writes {
        let Err(SourceError::Refused { message }) = refusal else {
            panic!("a source with no write side must refuse a document write: {refusal:?}");
        };
        assert_eq!(message, "the read-only plugin cannot be written");
    }
}

#[tokio::test]
async fn a_source_that_says_nothing_of_comments_or_deletes_refuses_them_in_the_contracts_words() {
    // `Silent` implements none of the comment methods and no delete, so each answers with the
    // default: one refusal, spelled once, naming the plugin kind rather than guessing an answer.
    let source: Box<dyn TaskSource> = Box::new(Silent("silent"));
    let task = NativeId::from("t-1");
    let comment = NativeId::from("c-1");
    let page = PageRequest {
        cursor: None,
        limit: 5,
    };
    let body = CommentBody::new("x").expect("a body");
    let new = NewComment {
        body: body.clone(),
        author: None,
    };

    assert_eq!(
        source.task_comments(&task, &page).await,
        Err(commentless("silent"))
    );
    assert_eq!(
        source.add_comment(&task, &new).await,
        Err(commentless("silent"))
    );
    assert_eq!(
        source.edit_comment(&task, &comment, &body).await,
        Err(commentless("silent"))
    );
    assert_eq!(
        source.delete_comment(&task, &comment).await,
        Err(commentless("silent"))
    );
    assert_eq!(
        commentless("silent").to_string(),
        "the source refused the request: the silent plugin has no comments"
    );

    assert_eq!(source.delete_task(&task).await, Err(unwritable("silent")));
    assert_eq!(
        source.delete_project(&task).await,
        Err(unwritable("silent"))
    );
}

#[test]
fn a_comment_body_is_kept_byte_for_byte_and_refused_only_when_empty() {
    let Err(SourceError::Refused { message }) = CommentBody::new("") else {
        panic!("an empty body is refused where it is made");
    };
    assert!(message.contains("cannot be empty"), "{message}");

    let text = "Seen again on main:\n\n## Evidence\n";
    let body = CommentBody::new(text).expect("a body with something in it");
    assert_eq!(body.as_str(), text);
    assert_eq!(String::from(body.clone()), text);

    // The same rule at the serde boundary a comment crosses the plugin protocol at.
    assert_eq!(
        serde_json::to_string(&body).expect("encodes"),
        serde_json::to_string(text).unwrap()
    );
    assert_eq!(
        serde_json::from_str::<CommentBody>(&serde_json::to_string(text).unwrap())
            .expect("decodes"),
        body
    );
    let refused = serde_json::from_str::<CommentBody>("\"\"").expect_err("an empty body");
    assert!(refused.to_string().contains("cannot be empty"), "{refused}");

    // An author is optional on the wire, and absent reads as none.
    let bare: NewComment = serde_json::from_str(r#"{"body":"x"}"#).expect("no author");
    assert_eq!(bare.author, None);
    let signed: NewComment =
        serde_json::from_str(r#"{"body":"x","author":"ada"}"#).expect("an author");
    assert_eq!(signed.author.as_deref(), Some("ada"));
    assert!(serde_json::from_str::<NewComment>(r#"{"body":""}"#).is_err());
}

#[test]
fn a_comment_carries_exactly_its_six_members_and_absent_ones_read_as_null() {
    let written = Comment {
        origin: None,
        id: NativeId::from("c-1"),
        author: Some("ada".to_owned()),
        created_at: Some(Utc.with_ymd_and_hms(2026, 9, 13, 15, 11, 7).unwrap()),
        updated_at: None,
        body: "evidence\n".to_owned(),
        url: None,
    };
    let encoded = serde_json::to_value(&written).expect("encodes");
    assert_eq!(
        encoded,
        serde_json::json!({"id": "c-1", "author": "ada", "created_at": "2026-09-13T15:11:07Z",
                           "updated_at": null, "body": "evidence\n", "url": null})
    );
    assert_eq!(
        serde_json::from_value::<Comment>(encoded).expect("decodes"),
        written
    );

    // A plugin written before there were comments says nothing of them at the handshake,
    // and that silence reads as a source without them.
    let mut declared = serde_json::to_value(Silent("silent").capabilities()).unwrap();
    declared.as_object_mut().unwrap().remove("comments");
    let read: Capabilities = serde_json::from_value(declared).expect("decodes");
    assert_eq!(read.comments, Support::Unsupported);
}

#[test]
fn a_task_ref_names_a_task_bare_or_qualified_and_a_list_refuses_itself_and_repeats() {
    let work = SourceName::new("work").expect("a name");
    let bare = TaskRef::new("T-1").expect("a bare id");
    let qualified = TaskRef::new("plan:P-1").expect("a qualified id");
    assert!(!bare.is_qualified() && qualified.is_qualified());
    assert_eq!(bare.parts("work"), ("work", "T-1"));
    assert_eq!(qualified.parts("work"), ("plan", "P-1"));
    assert_eq!(bare.in_source(&work).as_str(), "work:T-1");
    assert_eq!(qualified.in_source(&work), qualified);
    assert_eq!(
        TaskRef::qualified(&work, &NativeId::from("T-2")).to_string(),
        "work:T-2"
    );
    for (id, why) in [
        ("", "an empty string names no task"),
        ("plan:", "names a source and no task in it"),
        ("Not A Source:T-1", "Not A Source"),
    ] {
        let refused = TaskRef::new(id).expect_err("not a task id");
        assert!(refused.contains(why), "{id:?}: {refused}");
    }

    // The wire form is the string, and a string that is not a task id does not decode.
    assert_eq!(
        serde_json::to_value(&qualified).expect("encodes"),
        serde_json::json!("plan:P-1")
    );
    assert!(serde_json::from_value::<TaskRef>(serde_json::json!("")).is_err());
    let task: Task = serde_json::from_value(serde_json::json!({
        "id": "T-1", "title": "One", "content": null,
        "status": {"category": "queued", "name": "Queued"}, "labels": [],
        "delivers": ["T-2", "plan:P-1"]
    }))
    .expect("decodes");
    assert_eq!(
        task.delivers,
        [TaskRef::new("T-2").unwrap(), qualified.clone()]
    );
    assert!(task.delivered_by.is_empty());
    let encoded = serde_json::to_value(&task).expect("encodes");
    assert!(
        encoded.get("delivered_by").is_none(),
        "an empty list is left out: {encoded}"
    );

    let near = NativeId::from("T-1");
    assert_eq!(
        TaskRef::listed(
            "delivers",
            &near,
            Some(&work),
            vec![TaskRef::new("T-2").unwrap()]
        )
        .expect("a coherent list")
        .len(),
        1
    );
    for (entries, source, says) in [
        (
            vec!["T-1"],
            Some(&work),
            "delivers on task T-1 names T-1, which is that task itself",
        ),
        (
            vec!["work:T-1"],
            Some(&work),
            "names work:T-1, which is that task itself",
        ),
        (vec!["T-1"], None, "names T-1, which is that task itself"),
        (
            vec!["T-2", "work:T-2"],
            Some(&work),
            "names work:T-2 more than once (as T-2 and work:T-2)",
        ),
        (
            vec!["plan:X", "plan:X"],
            None,
            "names plan:X more than once",
        ),
    ] {
        let entries = entries
            .into_iter()
            .map(|entry| TaskRef::new(entry).unwrap())
            .collect();
        let refused = TaskRef::listed("delivers", &near, source, entries).expect_err("refused");
        assert!(refused.contains(says), "{refused}");
    }
    // Without its own name a source cannot tell a qualified entry naming itself from another's.
    assert!(
        TaskRef::listed(
            "delivers",
            &near,
            None,
            vec![TaskRef::new("work:T-1").unwrap()]
        )
        .is_ok()
    );

    assert!(
        TaskRef::from_value("delivers", &near, Some(&work), None)
            .expect("absent")
            .is_empty()
    );
    for (value, says) in [
        (
            serde_json::json!("T-2"),
            "delivers on task T-1 is \"T-2\", which is not a list of task ids",
        ),
        (
            serde_json::json!([7]),
            "delivers on task T-1 holds 7, which is not a task id: it is not a string",
        ),
        (
            serde_json::json!(["plan:"]),
            "holds \"plan:\", which is not a task id",
        ),
        (serde_json::json!(["T-1"]), "which is that task itself"),
    ] {
        let refused =
            TaskRef::from_value("delivers", &near, Some(&work), Some(&value)).expect_err("refused");
        assert!(refused.contains(says), "{value}: {refused}");
    }
    assert_eq!(
        TaskRef::from_value(
            TaskRef::DELIVERED_BY_KEY,
            &near,
            Some(&work),
            Some(&serde_json::json!(["plan:P-1"]))
        )
        .expect("a list"),
        [qualified]
    );
    assert_eq!(TaskRef::DELIVERS_KEY, "onetaskgraph.delivers");
}

#[test]
fn a_priority_is_one_of_five_kebab_case_values_and_defaults_to_none() {
    let spelled: Vec<serde_json::Value> = Priority::ALL
        .iter()
        .map(|priority| serde_json::to_value(priority).expect("encodes"))
        .collect();
    assert_eq!(
        spelled,
        vec![
            serde_json::json!("none"),
            serde_json::json!("urgent"),
            serde_json::json!("high"),
            serde_json::json!("medium"),
            serde_json::json!("low"),
        ]
    );
    // `ALL` restates the variants, so it is reconciled against the enum's own derived schema,
    // which is generated from them: a priority added without joining `ALL` fails here.
    let schema = serde_json::to_value(schemars::schema_for!(Priority)).expect("serializes");
    let declared: Vec<serde_json::Value> = schema["oneOf"]
        .as_array()
        .expect("a unit-variant enum schema lists its variants")
        .iter()
        .map(|variant| variant["const"].clone())
        .collect();
    assert_eq!(declared, spelled);
    assert_eq!(Priority::default(), Priority::None);
    for priority in Priority::ALL {
        assert_eq!(priority.as_str().parse::<Priority>(), Ok(priority));
        assert_eq!(priority.to_string(), priority.as_str());
    }
    let refused = "critical".parse::<Priority>().expect_err("not a priority");
    assert!(
        refused.contains("\"critical\" is not a priority"),
        "{refused}"
    );
    assert!(serde_json::from_value::<Priority>(serde_json::json!("Urgent")).is_err());
}

#[test]
fn a_task_written_before_there_were_priorities_reads_as_none_and_round_trips() {
    // The literal shape a pre-priority engine or plugin wrote — every member a task had the
    // day before `priority` existed, and no `priority` at all. It reads as `none`, which is
    // what a source that cannot hold one reports, and it is written back out with the member
    // present: always serialised, so a reader never has to tell absent from `none`.
    let before = r#"{
        "id": "tasks/migrate.md",
        "key": null,
        "title": "Migrate the store",
        "content": "Move the rows.",
        "status": { "category": "todo", "name": "Todo" },
        "labels": [],
        "project": null,
        "url": null,
        "location": null,
        "created_at": null,
        "updated_at": null,
        "metadata": { "team.estimate": 3 },
        "repositories": []
    }"#;
    let read: Task = serde_json::from_str(before).expect("a pre-priority task still decodes");
    assert_eq!(read.priority, Priority::None);
    let written = serde_json::to_value(&read).expect("encodes");
    assert_eq!(written["priority"], serde_json::json!("none"));
    let mut expected: serde_json::Value = serde_json::from_str(before).expect("json");
    expected["priority"] = serde_json::json!("none");
    assert_eq!(
        written, expected,
        "every member it arrived with, plus the one it lacked"
    );
    assert_eq!(
        serde_json::from_value::<Task>(written).expect("decodes"),
        read
    );

    // And a priority that is there survives the round trip, so the tolerance above is not
    // tolerance of losing one.
    let mut held: serde_json::Value = serde_json::from_str(before).expect("json");
    held["priority"] = serde_json::json!("high");
    let carried: Task = serde_json::from_value(held.clone()).expect("decodes");
    assert_eq!(carried.priority, Priority::High);
    assert_eq!(serde_json::to_value(&carried).expect("encodes"), held);

    held["priority"] = serde_json::json!("p1");
    let refused = serde_json::from_value::<Task>(held).expect_err("not a priority");
    assert!(refused.to_string().contains("p1"), "{refused}");
}

#[test]
fn a_handshake_written_before_there_were_priorities_declares_neither_priority_capability() {
    // The literal capability object a pre-priority plugin sends at the handshake: every
    // member but the two this change adds. It is read as a source that holds no priority and
    // cannot filter by one, which is what keeps such a plugin from ever being handed a
    // priority it would drop (docs/plugin-protocol.md §6).
    let before = r#"{
        "projects": "native",
        "documents": "unsupported",
        "comments": "unsupported",
        "orphan_tasks": "native",
        "filter_by_label": "unsupported",
        "filter_by_status": "native",
        "search_title": "native",
        "search_content": "unsupported",
        "task_dependencies": "forward-only",
        "project_dependencies": "both-directions",
        "max_page_size": 25
    }"#;
    let read: Capabilities = serde_json::from_str(before).expect("a pre-priority handshake");
    assert_eq!(read.priority, Support::Unsupported);
    assert_eq!(read.filter_by_priority, Support::Unsupported);
    assert_eq!(read, Silent("older").capabilities());
    let written = serde_json::to_value(&read).expect("encodes");
    assert_eq!(
        serde_json::from_value::<Capabilities>(written).expect("decodes"),
        read
    );

    // A query with no priority filter is the query such a plugin read before: the member is
    // left off the wire rather than sent empty.
    let query = serde_json::to_value(TaskQuery::default()).expect("encodes");
    assert!(query.get("priorities").is_none(), "{query}");
    let narrowed = TaskQuery {
        priorities: vec![Priority::Urgent, Priority::None],
        ..TaskQuery::default()
    };
    let encoded = serde_json::to_value(&narrowed).expect("encodes");
    assert_eq!(encoded["priorities"], serde_json::json!(["urgent", "none"]));
    assert_eq!(
        serde_json::from_value::<TaskQuery>(encoded).expect("decodes"),
        narrowed
    );
}

/// A task query carrying every predicate but comment activity, exactly as a plugin written
/// before `commented_since` existed was sent it, byte for byte.
const A_QUERY_BEFORE_COMMENT_ACTIVITY: &str = r#"{"text":{"terms":"contract","fields":"title-or-content"},"labels":{"any_of":["infra"],"all_of":[],"none_of":["wontfix"]},"statuses":["todo"],"project":{"is":"P-1"},"priorities":["urgent"]}"#;

#[test]
fn a_query_without_comment_activity_is_the_byte_for_byte_query_an_older_plugin_read() {
    let query = TaskQuery {
        text: Some(TextQuery {
            terms: "contract".to_owned(),
            fields: TextFields::TitleOrContent,
        }),
        labels: LabelFilter {
            any_of: vec!["infra".to_owned()],
            all_of: Vec::new(),
            none_of: vec!["wontfix".to_owned()],
        },
        statuses: vec![StatusCategory::Todo],
        project: ProjectFilter::Is(NativeId::from("P-1")),
        priorities: vec![Priority::Urgent],
        commented_since: None,
        metadata: Vec::new(),
        origin: None,
        projected: Vec::new(),
    };
    assert_eq!(
        serde_json::to_string(&query).expect("encodes"),
        A_QUERY_BEFORE_COMMENT_ACTIVITY
    );
    assert_eq!(
        serde_json::from_str::<TaskQuery>(A_QUERY_BEFORE_COMMENT_ACTIVITY).expect("decodes"),
        query,
        "a query written before the member existed reads as unfiltered by it"
    );
    let unfiltered = serde_json::to_value(TaskQuery::default()).expect("encodes");
    assert!(unfiltered.get("commented_since").is_none(), "{unfiltered}");
}

#[test]
fn comment_activity_crosses_the_wire_as_an_rfc_3339_instant_and_round_trips() {
    let since = Utc
        .with_ymd_and_hms(2026, 9, 28, 12, 0, 0)
        .single()
        .expect("a real instant");
    let query = TaskQuery {
        commented_since: Some(since),
        ..TaskQuery::default()
    };
    let encoded = serde_json::to_value(&query).expect("encodes");
    assert_eq!(
        encoded["commented_since"],
        serde_json::json!("2026-09-28T12:00:00Z")
    );
    assert_eq!(
        serde_json::from_value::<TaskQuery>(encoded).expect("decodes"),
        query
    );
    // The same instant written with another offset is the same instant.
    let offset: TaskQuery =
        serde_json::from_str(r#"{"text":null,"labels":{"any_of":[],"all_of":[],"none_of":[]},"statuses":[],"project":"any","commented_since":"2026-09-28T08:00:00-04:00"}"#)
            .expect("decodes an offset instant");
    assert_eq!(offset.commented_since, Some(since));
}

#[test]
fn comment_activity_matches_a_comment_created_or_edited_at_or_after_the_instant() {
    let at = |day: u32| {
        Utc.with_ymd_and_hms(2026, 9, day, 12, 0, 0)
            .single()
            .expect("a real instant")
    };
    let comment = |created: Option<u32>, updated: Option<u32>| Comment {
        origin: None,
        id: NativeId::from("c"),
        author: None,
        created_at: created.map(at),
        updated_at: updated.map(at),
        body: "a word".to_owned(),
        url: None,
    };
    let query = TaskQuery {
        commented_since: Some(at(20)),
        ..TaskQuery::default()
    };
    assert!(
        query.comments_match(&[comment(Some(21), Some(21))]),
        "created after"
    );
    assert!(
        query.comments_match(&[comment(Some(20), Some(20))]),
        "created at"
    );
    assert!(
        query.comments_match(&[comment(Some(1), Some(25))]),
        "edited after"
    );
    assert!(
        query.comments_match(&[comment(Some(1), Some(2)), comment(Some(22), None)]),
        "any one of several"
    );
    assert!(
        !query.comments_match(&[comment(Some(1), Some(19))]),
        "all before"
    );
    assert!(
        !query.comments_match(&[comment(None, None)]),
        "no time at all"
    );
    assert!(!query.comments_match(&[]), "no comments");
    assert!(
        TaskQuery::default().comments_match(&[]),
        "no instant is no filter"
    );
}

#[test]
fn a_handshake_written_before_comment_activity_declares_it_unsupported() {
    let mut before = serde_json::to_value(Silent("older").capabilities()).expect("encodes");
    before
        .as_object_mut()
        .expect("an object")
        .remove("filter_by_comment_activity");
    let read: Capabilities = serde_json::from_value(before).expect("an older handshake");
    assert_eq!(read.filter_by_comment_activity, Support::Unsupported);
}

#[tokio::test]
async fn a_source_that_writes_no_priority_or_content_refuses_both_by_name() {
    let source: Box<dyn TaskSource> = Box::new(Silent("read-only"));
    let Err(SourceError::Refused { message }) = source
        .set_task_priority(&NativeId::from("T-1"), Priority::High)
        .await
    else {
        panic!("a priority write is refused");
    };
    assert_eq!(
        message,
        "the read-only plugin cannot write a task's priority on its own"
    );
    let Err(SourceError::Refused { message }) = source
        .set_task_content(&NativeId::from("T-1"), "body")
        .await
    else {
        panic!("a content write is refused");
    };
    assert_eq!(
        message,
        "the read-only plugin cannot write a task's content on its own"
    );
}

/// A handshake written before there were metadata or origin filters: every other field, and
/// neither of those two.
#[test]
fn a_handshake_written_before_metadata_and_origin_filters_declares_neither() {
    let before = r#"{
        "projects": "native",
        "orphan_tasks": "native",
        "filter_by_label": "native",
        "filter_by_status": "native",
        "filter_by_priority": "native",
        "filter_by_comment_activity": "native",
        "search_title": "native",
        "search_content": "native",
        "task_dependencies": "both-directions",
        "project_dependencies": "both-directions",
        "max_page_size": 25
    }"#;
    let read: Capabilities = serde_json::from_str(before).expect("an older handshake decodes");
    assert_eq!(read.filter_by_metadata, Support::Unsupported);
    assert_eq!(read.filter_by_origin, Support::Unsupported);
}

#[test]
fn a_query_without_metadata_or_origin_carries_neither_member_on_the_wire() {
    let unfiltered = serde_json::to_value(TaskQuery::default()).expect("encodes");
    assert!(unfiltered.get("metadata").is_none(), "{unfiltered}");
    assert!(unfiltered.get("origin").is_none(), "{unfiltered}");
    let query = TaskQuery {
        metadata: vec![
            MetadataMatch::new("team.owner".to_owned(), Vec::new(), "ada".to_owned())
                .expect("a metadata location"),
        ],
        origin: Some("work:ENG-1".to_owned()),
        ..TaskQuery::default()
    };
    let encoded = serde_json::to_value(&query).expect("encodes");
    assert_eq!(
        encoded["metadata"],
        serde_json::json!([{"key":"team.owner","value":"ada"}]),
        "an empty path is left off the wire"
    );
    assert_eq!(encoded["origin"], serde_json::json!("work:ENG-1"));
    assert_eq!(
        serde_json::from_value::<TaskQuery>(encoded).expect("decodes"),
        query
    );
}

#[test]
fn a_metadata_match_holds_only_a_string_equal_to_its_value_at_its_location() {
    let metadata: std::collections::BTreeMap<String, serde_json::Value> = serde_json::from_value(serde_json::json!({
        "orchestrator.follow-up": {"root_cause": "stale-cache", "count": 3, "nested": {"deep": "x"}},
        "team.owner": "ada",
        "team.flag": true
    }))
    .expect("a metadata map");
    let at = |key: &str, path: &[&str], value: &str| {
        MetadataMatch::new(
            key.to_owned(),
            path.iter().map(|segment| (*segment).to_owned()).collect(),
            value.to_owned(),
        )
        .expect("a metadata location")
    };
    assert!(at("orchestrator.follow-up", &["root_cause"], "stale-cache").holds(&metadata));
    assert!(at("orchestrator.follow-up", &["nested", "deep"], "x").holds(&metadata));
    assert!(at("team.owner", &[], "ada").holds(&metadata));
    // Case-sensitive, and never a prefix or a substring.
    assert!(!at("team.owner", &[], "Ada").holds(&metadata));
    assert!(!at("team.owner", &[], "ad").holds(&metadata));
    // Only a string matches: a number, a boolean and an object all fail it.
    assert!(!at("orchestrator.follow-up", &["count"], "3").holds(&metadata));
    assert!(!at("team.flag", &[], "true").holds(&metadata));
    assert!(!at("orchestrator.follow-up", &[], "stale-cache").holds(&metadata));
    // A path through a non-object, and a key nobody wrote.
    assert!(!at("team.owner", &["x"], "ada").holds(&metadata));
    assert!(!at("team.missing", &[], "ada").holds(&metadata));

    let both = TaskQuery {
        metadata: vec![
            at("team.owner", &[], "ada"),
            at("orchestrator.follow-up", &["root_cause"], "stale-cache"),
        ],
        ..TaskQuery::default()
    };
    assert!(both.metadata_matches(&metadata), "every match holds");
    let one_fails = TaskQuery {
        metadata: vec![at("team.owner", &[], "ada"), at("team.owner", &[], "bob")],
        ..TaskQuery::default()
    };
    assert!(
        !one_fails.metadata_matches(&metadata),
        "the matches are ANDed"
    );
    assert!(TaskQuery::default().metadata_matches(&metadata));
}

#[test]
fn an_origin_matches_only_the_exact_qualified_id_recorded() {
    let recorded = |origin: serde_json::Value| {
        std::collections::BTreeMap::from([(TaskQuery::ORIGIN_KEY.to_owned(), origin)])
    };
    let query = TaskQuery {
        origin: Some("work:ENG-1".to_owned()),
        ..TaskQuery::default()
    };
    assert!(query.origin_matches(&recorded(serde_json::json!("work:ENG-1"))));
    assert!(!query.origin_matches(&recorded(serde_json::json!("work:ENG-10"))));
    assert!(!query.origin_matches(&recorded(serde_json::json!("xwork:ENG-1"))));
    assert!(!query.origin_matches(&std::collections::BTreeMap::new()));
    assert!(TaskQuery::default().origin_matches(&std::collections::BTreeMap::new()));
}

#[test]
fn a_metadata_match_naming_no_location_is_refused_wherever_it_is_built() {
    for (key, path) in [("", vec![]), ("team.owner", vec![String::new()])] {
        let refused = MetadataMatch::new(key, path.clone(), "ada")
            .expect_err("an empty key or segment names no location");
        assert!(refused.contains("empty key or segment"), "{refused}");
        let wire = serde_json::json!({"key": key, "path": path, "value": "ada"});
        let decoded = serde_json::from_value::<MetadataMatch>(wire);
        assert!(decoded.is_err(), "{key:?} {path:?} decoded as {decoded:?}");
    }
    let read: MetadataMatch =
        serde_json::from_str(r#"{"key":"team.owner","value":"ada"}"#).expect("an absent path");
    assert_eq!(read.key(), "team.owner");
    assert!(read.path().is_empty());
    assert_eq!(read.value(), "ada");
}

#[tokio::test]
async fn a_source_that_says_nothing_about_assets_holds_none_and_refuses_every_asset_write() {
    use onetaskgraph_plugin_api::{AssetName, AssetPayload, AssetWrite, assetless};
    let source: Box<dyn TaskSource> = Box::new(Silent("silent"));
    let id = NativeId::from("t-1");
    let name = AssetName::new("a.png").expect("an asset name");
    assert!(source.task_assets(&id).await.expect("answers").is_empty());
    assert!(
        source
            .document_assets(&id)
            .await
            .expect("answers")
            .is_empty()
    );
    assert!(
        source
            .task_asset(&id, &name)
            .await
            .expect("answers")
            .is_none()
    );
    assert!(
        source
            .document_asset(&id, &name)
            .await
            .expect("answers")
            .is_none()
    );

    let assets = AssetWrite {
        assets: vec![AssetPayload::of(name, vec![1, 2, 3])],
        recorded_assets: None,
    };
    let task: Task = serde_json::from_value(serde_json::json!({
        "id": "t-1", "title": "T", "content": "![a](./a.png)",
        "status": {"category": "todo", "name": "Todo"}, "labels": [],
    }))
    .expect("a task");
    let document: Document = serde_json::from_value(serde_json::json!({
        "id": "d-1", "title": "D", "content": "![a](./a.png)", "labels": [],
    }))
    .expect("a document");
    let refused = assetless("silent");
    assert_eq!(
        source
            .write_task_with_assets(
                &ItemWrite {
                    target: None,
                    item: task,
                    depends_on: Vec::new(),
                },
                None,
                &assets,
            )
            .await,
        Err(refused.clone())
    );
    assert_eq!(
        source
            .write_document_with_assets(
                &ItemWrite {
                    target: None,
                    item: document,
                    depends_on: Vec::new(),
                },
                None,
                &assets,
            )
            .await,
        Err(refused.clone())
    );
    let answers = std::collections::BTreeMap::new();
    let provenance = serde_json::json!({});
    assert_eq!(
        source
            .set_task_rendering_with_assets(&id, "x", &provenance, &answers, &assets)
            .await,
        Err(refused.clone())
    );
    assert_eq!(
        source
            .set_document_rendering_with_assets(&id, "x", &provenance, &answers, &assets)
            .await,
        Err(refused)
    );
}

/// A source whose forward-edge reads spell a token, and that says nothing else to a cache.
struct Spelling;

#[async_trait::async_trait]
impl TaskSource for Spelling {
    fn kind(&self) -> &'static str {
        "spelling"
    }
    fn capabilities(&self) -> Capabilities {
        Silent("spelling").capabilities()
    }
    fn forward_edges_version(&self, id: &NativeId) -> Option<String> {
        Some(format!("v|{id}"))
    }
    async fn health(&self) -> Result<Health, SourceError> {
        Silent("spelling").health().await
    }
    async fn get_task(&self, _id: &NativeId) -> Result<Option<Task>, SourceError> {
        Ok(None)
    }
    async fn get_project(&self, _id: &NativeId) -> Result<Option<Project>, SourceError> {
        Ok(None)
    }
    async fn query_tasks(
        &self,
        _query: &TaskQuery,
        _page: &PageRequest,
    ) -> Result<Page<Task>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
    async fn query_projects(
        &self,
        _query: &ProjectQuery,
        _page: &PageRequest,
    ) -> Result<Page<Project>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
    async fn labels(&self, _page: &PageRequest) -> Result<Page<Label>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
    async fn task_dependencies(
        &self,
        _id: &NativeId,
        _direction: Direction,
        _page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
    async fn project_dependencies(
        &self,
        _id: &NativeId,
        _direction: Direction,
        _page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        Ok(Page::last(Vec::new()))
    }
}

#[test]
fn a_source_that_declares_nothing_more_keeps_reverse_and_project_edges_remote() {
    let id = NativeId::from("t-1");
    for source in [
        Box::new(Silent("silent")) as Box<dyn TaskSource>,
        Box::new(Spelling),
    ] {
        assert_eq!(
            source.edges_version(ItemKind::Project, &id, Direction::DependsOn),
            None,
            "{}",
            source.kind()
        );
        assert_eq!(
            source.edges_version(ItemKind::Task, &id, Direction::DependedOnBy),
            None
        );
        for (kind, named) in [(ItemKind::Task, "task"), (ItemKind::Project, "project")] {
            let reason = source
                .reverse_edges_coverage(kind)
                .reason()
                .map(str::to_owned)
                .expect("reverse edges are not covered");
            assert!(
                reason.contains(source.kind()) && reason.contains(named),
                "{reason}"
            );
        }
    }
    // A task's forward edges answer what the older hook answers.
    assert_eq!(
        Silent("silent").edges_version(ItemKind::Task, &id, Direction::DependsOn),
        None
    );
    assert_eq!(
        Spelling.edges_version(ItemKind::Task, &id, Direction::DependsOn),
        Some("v|t-1".to_owned())
    );
}

#[tokio::test]
async fn a_source_without_comment_listings_refuses_the_request_and_still_lists_without_it() {
    let source: &dyn TaskSource = &Silent("silent");
    let page = PageRequest {
        limit: 20,
        cursor: None,
    };
    let failure = source
        .query_task_details(&TaskQuery::default(), &page, Some(&page))
        .await
        .expect_err("comments must not be silently omitted");
    assert!(matches!(failure, SourceError::Refused { .. }));
    let listed = source
        .query_task_details(&TaskQuery::default(), &page, None)
        .await
        .expect("ordinary listing remains available");
    assert!(listed.items.is_empty());
    assert!(listed.next.is_none());
}
