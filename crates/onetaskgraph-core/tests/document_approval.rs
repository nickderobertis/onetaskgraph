//! The document approval protocol as a **Rust caller** reaches it — `Engine::
//! document_approval_snapshot`, `record_document_approval` and `undo_document_approval` — and
//! the one window the subprocess journeys cannot open: the time the write itself takes.
//!
//! The journeys in `onetaskgraph-e2e` drive the binary against a folder of Markdown and the
//! loopback hosts, where a change made up to the read immediately before the write refuses it.
//! What is left is a change landing between that read and the write, on a backend that writes
//! metadata narrowly and so keeps the change. [`Racing`] is an `in-memory` source — which
//! writes one metadata key and nothing else — that makes exactly that change inside its own
//! write, or misanswers the write, so the engine's confirmation of what the write left is
//! driven for real: the engine and the source under it are the product's own.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use onetaskgraph_core::attestation::approval::{
    ApprovalError, ApprovalNote, ApprovalRecorded, ApprovalWrite, DocumentApproval,
    DocumentApprovalRequest,
};
use onetaskgraph_core::attestation::{AttestationKind, AttestationLabel, AttestationState};
use onetaskgraph_core::{ConfiguredSource, Engine, EngineError, GlobalId, ResolvedSource};
use onetaskgraph_plugin_api::{
    Capabilities, Comment, CommentBody, DependencyEdge, Direction, Document, DocumentComment,
    DocumentQuery, Health, ItemWrite, Label, MetadataKey, MetadataRecord, NativeId, Page,
    PageRequest, Project, ProjectQuery, SecretResolver, SourceError, SourceName, SourcePlugin,
    Task, TaskQuery, TaskSource, WriteSupport, WrittenBy,
};
use secrecy::SecretString;
use serde_json::{Value, json};

struct NoSecrets;
impl SecretResolver for NoSecrets {
    fn get(&self, _var: &str) -> Option<SecretString> {
        None
    }
}

/// What another writer does around a [`Racing`] source's next read or write of a document.
#[derive(Clone, Copy, PartialEq)]
enum Race {
    /// Nothing: the source reads and writes as it does.
    None,
    /// A person's edit of the body lands once the next read of the document is answered.
    EditAfterTheNextRead,
    /// A person's edit of the body lands after the last read made before the write, as the
    /// write is about to be made.
    EditBeforeTheWrite,
    /// Another writer's approval of the same kind lands at that same moment.
    ApprovalBeforeTheWrite,
    /// The write is made and answered with the document as it was before it.
    AnsweredAsItWas,
    /// The write is made, and the store answers it holding content other than what it was
    /// given: a store that rewrites what it stores.
    AnsweredWithOtherContent,
    /// A comment write is made, and answered with a record naming another bar.
    CommentAnsweredWithAnotherRecord,
    /// A comment write is made, and answered as written by somebody other than this source.
    CommentAnsweredAsSomebodyElse,
    /// A comment edit is made, and answered with another comment.
    CommentAnsweredAsAnotherComment,
}

/// What a [`Racing`] source offers a write that must be conditional.
#[derive(Clone, Copy, PartialEq)]
enum Backend {
    /// The in-memory source's own hold: it checks and writes as one step.
    Holding,
    /// No hold, under a hosted tracker's plugin name.
    Hosted,
    /// No hold, and not a backend whose race is accepted.
    Bare,
    /// No hold, under a hosted tracker's plugin name, keeping comments on its documents.
    Commenting,
}

/// An `in-memory` source another writer races, offering what [`Backend`] says.
struct Racing {
    inner: Arc<dyn TaskSource>,
    race: Arc<Mutex<Race>>,
    backend: Backend,
    /// The comments on the design document, oldest first, when the backend keeps them.
    comments: Mutex<Vec<Comment>>,
}

impl Racing {
    /// `comment` as this source answers a write of it, as the armed race has it answered.
    fn answered(&self, comment: Comment) -> DocumentComment {
        let race = std::mem::replace(&mut *self.race.lock().expect("the race"), Race::None);
        let mut answered = DocumentComment {
            comment,
            written_by: WrittenBy::ThisSource,
        };
        match race {
            Race::CommentAnsweredWithAnotherRecord => {
                answered.comment.body = answered
                    .comment
                    .body
                    .replace("\"bar\":\"bar-1\"", "\"bar\":\"bar-9\"");
            }
            Race::CommentAnsweredAsSomebodyElse => answered.written_by = WrittenBy::Another,
            Race::CommentAnsweredAsAnotherComment => {
                answered.comment.id = NativeId("C-other".to_owned());
            }
            Race::None
            | Race::EditAfterTheNextRead
            | Race::EditBeforeTheWrite
            | Race::ApprovalBeforeTheWrite
            | Race::AnsweredAsItWas
            | Race::AnsweredWithOtherContent => {}
        }
        answered
    }
}

/// Rewrite the body of the document `id`, as a person editing it would: another writer, in a
/// task of its own, so no hold the engine's write is made under is theirs.
async fn edit(inner: Arc<dyn TaskSource>, id: NativeId) -> Result<(), SourceError> {
    tokio::spawn(async move {
        let Some(mut held) = inner.get_document(&id).await? else {
            return Ok(());
        };
        let body = held.content.take().unwrap_or_default();
        held.content = Some(format!("{body} And a line nobody approved."));
        let write = ItemWrite {
            target: Some(held.id.clone()),
            item: held,
            depends_on: Vec::new(),
        };
        inner.write_document(&write).await.map(|_| ())
    })
    .await
    .expect("the other writer finishes")
}

/// Record grace's approval of the kind on the document `id`, beside every other kind it
/// holds: another writer, in a task of its own.
async fn approve(inner: Arc<dyn TaskSource>, id: NativeId) -> Result<(), SourceError> {
    tokio::spawn(async move {
        let Some(held) = inner.get_document(&id).await? else {
            return Ok(());
        };
        let mut records = held
            .metadata
            .get(ATTESTATIONS)
            .cloned()
            .unwrap_or_else(|| json!({}));
        records[KIND] = json!({"kind": KIND, "by": "grace", "at": "2026-01-01T00:00:00Z",
            "bar": "bar-9", "content_digest": format!("sha256:{}", "0".repeat(64))});
        let key = MetadataKey::attestations();
        inner
            .set_document_metadata(&id, &key, &records)
            .await
            .map(|_| ())
    })
    .await
    .expect("the other writer finishes")
}

#[async_trait::async_trait]
impl TaskSource for Racing {
    fn kind(&self) -> &'static str {
        match self.backend {
            Backend::Holding => self.inner.kind(),
            Backend::Hosted => "linear",
            Backend::Bare => "elsewhere",
            Backend::Commenting => "github-projects",
        }
    }
    fn hold_item(&self, record: MetadataRecord, id: &NativeId) -> Result<bool, SourceError> {
        match self.backend {
            Backend::Holding => self.inner.hold_item(record, id),
            Backend::Hosted | Backend::Bare | Backend::Commenting => Ok(false),
        }
    }
    fn release_item(&self, record: MetadataRecord, id: &NativeId) {
        if self.backend == Backend::Holding {
            self.inner.release_item(record, id);
        }
    }
    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }
    fn writes(&self) -> WriteSupport {
        self.inner.writes()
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
        let read = self.inner.get_document(id).await?;
        let armed = {
            let mut race = self.race.lock().expect("the race");
            let armed = *race == Race::EditAfterTheNextRead;
            if armed {
                *race = Race::None;
            }
            armed
        };
        if armed {
            edit(Arc::clone(&self.inner), id.clone()).await?;
        }
        Ok(read)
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
    async fn write_document(&self, write: &ItemWrite<Document>) -> Result<NativeId, SourceError> {
        self.inner.write_document(write).await
    }
    fn keeps_document_comments(&self) -> bool {
        self.backend == Backend::Commenting
    }
    async fn document_comments(
        &self,
        _document: &NativeId,
        _page: &PageRequest,
    ) -> Result<Option<Page<DocumentComment>>, SourceError> {
        let items = self
            .comments
            .lock()
            .expect("the comments")
            .iter()
            .map(|comment| DocumentComment {
                comment: comment.clone(),
                written_by: WrittenBy::ThisSource,
            })
            .collect();
        Ok(Some(Page { items, next: None }))
    }
    async fn add_document_comment(
        &self,
        _document: &NativeId,
        body: &CommentBody,
    ) -> Result<Option<DocumentComment>, SourceError> {
        let comment = {
            let mut comments = self.comments.lock().expect("the comments");
            let comment = Comment {
                origin: None,
                id: NativeId(format!("C-{}", comments.len() + 1)),
                author: Some("this-source".to_owned()),
                created_at: None,
                updated_at: None,
                body: body.as_str().to_owned(),
                url: None,
            };
            comments.push(comment.clone());
            comment
        };
        Ok(Some(self.answered(comment)))
    }
    async fn edit_document_comment(
        &self,
        _document: &NativeId,
        comment: &NativeId,
        body: &CommentBody,
    ) -> Result<Option<DocumentComment>, SourceError> {
        let edited = {
            let mut comments = self.comments.lock().expect("the comments");
            let Some(held) = comments.iter_mut().find(|held| held.id == *comment) else {
                return Ok(None);
            };
            held.body = body.as_str().to_owned();
            held.clone()
        };
        Ok(Some(self.answered(edited)))
    }
    async fn delete_document_comment(
        &self,
        _document: &NativeId,
        comment: &NativeId,
    ) -> Result<Option<NativeId>, SourceError> {
        let mut comments = self.comments.lock().expect("the comments");
        let before = comments.len();
        comments.retain(|held| held.id != *comment);
        Ok((comments.len() < before).then(|| comment.clone()))
    }
    async fn set_document_metadata(
        &self,
        id: &NativeId,
        key: &MetadataKey,
        value: &Value,
    ) -> Result<Option<Document>, SourceError> {
        let race = std::mem::replace(&mut *self.race.lock().expect("the race"), Race::None);
        match race {
            Race::EditBeforeTheWrite => edit(Arc::clone(&self.inner), id.clone()).await?,
            Race::ApprovalBeforeTheWrite => approve(Arc::clone(&self.inner), id.clone()).await?,
            Race::AnsweredAsItWas => {
                let before = self.inner.get_document(id).await?;
                self.inner.set_document_metadata(id, key, value).await?;
                return Ok(before);
            }
            Race::AnsweredWithOtherContent => {
                self.inner.set_document_metadata(id, key, value).await?;
                edit(Arc::clone(&self.inner), id.clone()).await?;
                return self.inner.get_document(id).await;
            }
            Race::None
            | Race::EditAfterTheNextRead
            | Race::CommentAnsweredWithAnotherRecord
            | Race::CommentAnsweredAsSomebodyElse
            | Race::CommentAnsweredAsAnotherComment => {}
        }
        self.inner.set_document_metadata(id, key, value).await
    }
}

const KIND: &str = "design-approval";
const ATTESTATIONS: &str = "onetaskgraph.attestations";

fn kind() -> AttestationKind {
    AttestationKind::new(KIND).expect("a kind")
}

fn bar(text: &str) -> AttestationLabel {
    AttestationLabel::new("--bar", text).expect("a bar")
}

fn design() -> GlobalId {
    "store:D-1".parse().expect("a qualified id")
}

/// An engine over one in-memory source holding the design document, at `version` when it
/// reports one, and the race its next document metadata write runs, for a test to arm.
fn engine_on(backend: Backend, version: Option<&str>) -> (Engine, Arc<Mutex<Race>>) {
    let name = SourceName::new("store").expect("a source name");
    let mut document = json!({"id": "D-1", "title": "Design", "content": "The design.",
        "project": null, "labels": [],
        "metadata": {"myapp.size": 1, "onetaskgraph.attestations": {"plan-review":
            {"kind": "plan-review", "by": "ada", "at": "2026-01-01T00:00:00Z", "bar": "bar-1",
             "content_digest": format!("sha256:{}", "1".repeat(64))}}}});
    if let Some(version) = version {
        document["version"] = json!(version);
    }
    let config = json!({"capabilities": {"documents": "native"}, "documents": [document]});
    let inner = onetaskgraph_in_memory::Plugin
        .build(&name, &config, &NoSecrets)
        .expect("the in-memory plugin builds");
    let race = Arc::new(Mutex::new(Race::None));
    let source = Racing {
        inner: Arc::from(inner),
        race: Arc::clone(&race),
        backend,
        comments: Mutex::new(Vec::new()),
    };
    let source = ConfiguredSource::Ready(ResolvedSource::adopt(name.clone(), Box::new(source)));
    (Engine::new(vec![source], vec![name]), race)
}

/// [`engine_on`] the store that holds its documents.
fn engine(version: Option<&str>) -> (Engine, Arc<Mutex<Race>>) {
    engine_on(Backend::Holding, version)
}

fn arm(race: &Mutex<Race>, next: Race) {
    *race.lock().expect("the race") = next;
}

async fn request(engine: &Engine, on_behalf_of: Option<&str>) -> DocumentApprovalRequest {
    let snapshot = engine
        .document_approval_snapshot(&design(), &kind(), &bar("bar-1"))
        .await
        .expect("a snapshot");
    DocumentApprovalRequest::parse(
        &json!({"board_copy": snapshot.board_copy, "key": snapshot.key, "actor": "ada",
            "on_behalf_of": on_behalf_of})
        .to_string(),
    )
    .expect("a request")
}

async fn state(engine: &Engine) -> AttestationState {
    engine
        .check_attestation(MetadataRecord::Document, &design(), &kind(), None)
        .await
        .expect("a check")
        .state
}

async fn metadata(engine: &Engine) -> std::collections::BTreeMap<String, Value> {
    let read = engine.document(&design()).await.expect("the document");
    read.items
        .into_iter()
        .next()
        .expect("one document")
        .item
        .metadata
}

#[tokio::test]
async fn a_linking_caller_records_checks_and_undoes_one_approval_and_nothing_else() {
    let (engine, _) = engine(Some("v1"));
    let request = request(&engine, Some("grace")).await;
    let before = metadata(&engine).await;

    // Against another bar the key is another key: nothing is written, and it is answered.
    let stale = engine
        .record_document_approval(&request, &kind(), &bar("bar-2"))
        .await
        .expect("an answer");
    let ApprovalRecorded::Stale(current) = stale else {
        panic!("a moved bar records nothing: {stale:?}");
    };
    assert_ne!(current.key, request.key);
    assert_eq!(metadata(&engine).await, before);

    let recorded = engine
        .record_document_approval(&request, &kind(), &bar("bar-1"))
        .await
        .expect("a record");
    assert_eq!(recorded, ApprovalRecorded::Recorded(request.approval()));
    let checked = engine
        .check_attestation(
            MetadataRecord::Document,
            &design(),
            &kind(),
            Some(&bar("bar-1")),
        )
        .await
        .expect("a check");
    assert_eq!(checked.state, AttestationState::Valid);
    let record = checked.record.expect("the record");
    assert_eq!(record.by.as_str(), "ada");
    let note = ApprovalNote::of(&record).expect("both identities, as JSON");
    assert_eq!(
        (
            note.actor.as_str(),
            note.on_behalf_of.as_ref().map(AttestationLabel::as_str)
        ),
        ("ada", Some("grace"))
    );

    let undone = engine
        .undo_document_approval(&request, &kind())
        .await
        .expect("an undo");
    assert_eq!(undone, request.approval());
    assert_eq!(
        metadata(&engine).await,
        before,
        "the other kind's record and the caller's key are as they were"
    );
    assert_eq!(
        engine.undo_document_approval(&request, &kind()).await,
        Ok(request.approval()),
        "undone twice is undone"
    );
}

/// The design document's body.
async fn body(engine: &Engine) -> String {
    let read = engine.document(&design()).await.expect("the document");
    read.items
        .into_iter()
        .next()
        .and_then(|held| held.item.content)
        .unwrap_or_default()
}

const EDITED: &str = "And a line nobody approved.";

#[tokio::test]
async fn an_edit_after_the_final_read_is_refused_by_a_holding_store_and_kept() {
    // Record: the edit lands after the last read made before the write. The store checks and
    // writes as one step, so nothing is written, nothing is approved and the edit stands.
    let (engine, race) = engine(None);
    let request = request(&engine, None).await;
    let before = metadata(&engine).await;
    arm(&race, Race::EditBeforeTheWrite);
    let recorded = engine
        .record_document_approval(&request, &kind(), &bar("bar-1"))
        .await;
    assert!(
        matches!(recorded, Err(ApprovalError::Moved { .. })),
        "{recorded:?}"
    );
    assert_eq!(kind_of(&recorded), "approval-moved");
    assert_eq!(metadata(&engine).await, before);
    assert!(body(&engine).await.ends_with(EDITED));
    assert_eq!(state(&engine).await, AttestationState::Absent);

    // Undo: approved as it now reads, then edited at that same moment of the undo. The record
    // is left, with the other kind's and the caller's key, and the edit stands.
    let request = self::request(&engine, None).await;
    engine
        .record_document_approval(&request, &kind(), &bar("bar-1"))
        .await
        .expect("a record");
    let approved = metadata(&engine).await;
    arm(&race, Race::EditBeforeTheWrite);
    let undone = engine.undo_document_approval(&request, &kind()).await;
    assert!(
        matches!(undone, Err(ApprovalError::Moved { .. })),
        "{undone:?}"
    );
    assert_eq!(metadata(&engine).await, approved);
    assert!(body(&engine).await.ends_with(&format!("{EDITED} {EDITED}")));
}

#[tokio::test]
async fn a_newer_approval_after_the_final_read_is_never_written_over_by_a_holding_store() {
    // Record: grace's approval lands as ada's is about to be written. Ada's is refused and
    // grace's stands, beside the other kind's record and the caller's key.
    let (engine, race) = engine(None);
    let request = request(&engine, None).await;
    let before = metadata(&engine).await;
    arm(&race, Race::ApprovalBeforeTheWrite);
    let recorded = engine
        .record_document_approval(&request, &kind(), &bar("bar-1"))
        .await;
    assert!(
        matches!(recorded, Err(ApprovalError::Moved { .. })),
        "{recorded:?}"
    );
    let held = metadata(&engine).await;
    assert_eq!(held[ATTESTATIONS][KIND]["by"], "grace");
    assert_eq!(
        held[ATTESTATIONS]["plan-review"],
        before[ATTESTATIONS]["plan-review"]
    );
    assert_eq!(held["myapp.size"], before["myapp.size"]);

    // Undo: ada's approval is recorded, and grace's replaces it as ada's undo is about to
    // remove it. The undo is refused and grace's stands.
    let (engine, race) = self::engine(None);
    let request = self::request(&engine, None).await;
    engine
        .record_document_approval(&request, &kind(), &bar("bar-1"))
        .await
        .expect("a record");
    arm(&race, Race::ApprovalBeforeTheWrite);
    let undone = engine.undo_document_approval(&request, &kind()).await;
    assert!(
        matches!(undone, Err(ApprovalError::Moved { .. })),
        "{undone:?}"
    );
    let held = metadata(&engine).await;
    assert_eq!(held[ATTESTATIONS][KIND]["by"], "grace");
    assert_eq!(
        held[ATTESTATIONS]["plan-review"],
        before[ATTESTATIONS]["plan-review"]
    );
    assert_eq!(held["myapp.size"], before["myapp.size"]);
    // Under its own key it is a different approval, which ada's request cannot undo.
    let superseded = engine.undo_document_approval(&request, &kind()).await;
    assert!(
        matches!(superseded, Err(ApprovalError::Superseded { .. })),
        "{superseded:?}"
    );
    assert_eq!(kind_of(&superseded), "approval-superseded");
    assert_eq!(metadata(&engine).await, held);
}

#[tokio::test]
async fn a_write_that_leaves_content_nobody_approved_is_overtaken_and_reads_void() {
    // The store answers the write holding other content than it was given, so the record
    // names content the document does not hold: overtaken, and void — never valid.
    let (engine, race) = engine(Some("v1"));
    let request = request(&engine, None).await;
    arm(&race, Race::AnsweredWithOtherContent);
    let refused = engine
        .record_document_approval(&request, &kind(), &bar("bar-1"))
        .await;
    assert!(
        matches!(refused, Err(ApprovalError::Overtaken { .. })),
        "{refused:?}"
    );
    assert_eq!(kind_of(&refused), "approval-overtaken");
    assert!(body(&engine).await.ends_with(EDITED));
    assert_eq!(state(&engine).await, AttestationState::Void);
}

#[tokio::test]
async fn a_store_that_can_make_no_write_conditional_answers_a_snapshot_and_refuses_both_writes() {
    // A hosted tracker, which takes no precondition on a write, and any other store that
    // offers no hold: neither is read for a write nor written, whatever is racing it.
    for backend in [Backend::Hosted, Backend::Bare] {
        let (engine, race) = engine_on(backend, Some("v1"));
        let request = request(&engine, None).await;
        let before = metadata(&engine).await;
        let content = body(&engine).await;
        arm(&race, Race::EditBeforeTheWrite);
        let recorded = engine
            .record_document_approval(&request, &kind(), &bar("bar-1"))
            .await;
        assert!(
            matches!(recorded, Err(ApprovalError::Unconditional { .. })),
            "{recorded:?}"
        );
        assert_eq!(kind_of(&recorded), "approval-unconditional");
        let undone = engine.undo_document_approval(&request, &kind()).await;
        assert!(
            matches!(undone, Err(ApprovalError::Unconditional { .. })),
            "{undone:?}"
        );
        assert_eq!(metadata(&engine).await, before);
        // The race armed above was never reached: no write was sent for it to meet.
        assert_eq!(body(&engine).await, content);
        assert!(*race.lock().expect("the race") == Race::EditBeforeTheWrite);
    }
}

#[tokio::test]
async fn a_write_whose_answer_does_not_hold_what_was_written_is_never_confirmed() {
    let (engine, race) = engine(Some("v1"));
    let request = request(&engine, None).await;
    arm(&race, Race::AnsweredAsItWas);
    let recorded = engine
        .record_document_approval(&request, &kind(), &bar("bar-1"))
        .await;
    assert!(
        matches!(
            recorded,
            Err(ApprovalError::Unconfirmed {
                what: ApprovalWrite::Recorded,
                ..
            })
        ),
        "{recorded:?}"
    );
    // The record did land, and an undo answered the same way is not confirmed either.
    assert_eq!(state(&engine).await, AttestationState::Valid);
    arm(&race, Race::AnsweredAsItWas);
    let undone = engine.undo_document_approval(&request, &kind()).await;
    assert!(
        matches!(
            undone,
            Err(ApprovalError::Unconfirmed {
                what: ApprovalWrite::Undone,
                ..
            })
        ),
        "{undone:?}"
    );
    assert_eq!(kind_of(&undone), "approval-unconfirmed");
}

#[tokio::test]
async fn a_comment_write_answered_otherwise_than_it_was_written_is_never_confirmed() {
    // A source keeping its documents' comments answers a write of the approval's comment with
    // what it holds; an answer that is not the record sent, as this source's own, on the
    // comment edited, confirms nothing — whatever landed.
    let (engine, race) = engine_on(Backend::Commenting, Some("v1"));
    let request = request(&engine, None).await;
    for answer in [
        Race::CommentAnsweredWithAnotherRecord,
        Race::CommentAnsweredAsSomebodyElse,
        Race::CommentAnsweredAsAnotherComment,
    ] {
        arm(&race, answer);
        let recorded = engine
            .record_document_approval(&request, &kind(), &bar("bar-1"))
            .await;
        assert!(
            matches!(
                recorded,
                Err(ApprovalError::Unconfirmed {
                    what: ApprovalWrite::Recorded,
                    ..
                })
            ),
            "{recorded:?}"
        );
        // The comment did land, and is the one approval the document holds.
        assert_eq!(state(&engine).await, AttestationState::Valid);
    }
    // Answered as written, the same record is confirmed, and an undo takes it away again.
    let recorded = engine
        .record_document_approval(&request, &kind(), &bar("bar-1"))
        .await;
    assert!(
        matches!(recorded, Ok(ApprovalRecorded::Recorded(_))),
        "{recorded:?}"
    );
    engine
        .undo_document_approval(&request, &kind())
        .await
        .expect("the undo");
    assert_eq!(state(&engine).await, AttestationState::Absent);
}

#[tokio::test]
async fn a_document_whose_source_reports_no_version_is_held_to_the_record_as_read() {
    let (engine, race) = engine(None);
    let request = request(&engine, None).await;
    let before = metadata(&engine).await;

    // Changed after the read the approval is decided on: nothing is written.
    arm(&race, Race::EditAfterTheNextRead);
    let recorded = engine
        .record_document_approval(&request, &kind(), &bar("bar-1"))
        .await;
    assert!(
        matches!(recorded, Err(ApprovalError::Moved { .. })),
        "{recorded:?}"
    );
    assert_eq!(kind_of(&recorded), "approval-moved");
    assert_eq!(metadata(&engine).await, before);

    // An unknown source is the engine's own refusal, carried through.
    let elsewhere = DocumentApprovalRequest::parse(
        &json!({"board_copy": "nowhere:D-1", "key": request.key, "actor": "ada"}).to_string(),
    )
    .expect("a request");
    let unknown = engine.undo_document_approval(&elsewhere, &kind()).await;
    // It keeps the kind it has for every other verb, so the protocol gives it none.
    assert!(
        matches!(
            unknown.as_ref().map_err(ApprovalError::kind),
            Err(Err(EngineError::UnknownSource { .. }))
        ),
        "{unknown:?}"
    );
}

/// The kind a caller branches on for the refusal `answer` is.
fn kind_of<T: std::fmt::Debug>(answer: &Result<T, ApprovalError>) -> &'static str {
    match answer {
        Err(refused) => refused.kind().expect("a refusal of the protocol's own"),
        Ok(answered) => panic!("not a refusal: {answered:?}"),
    }
}

/// The README's section on approvals, from its heading to the next section's.
fn readme_section() -> String {
    let readme = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md"),
    )
    .expect("the README is readable");
    let start = readme
        .find("### Approving the document a person read")
        .expect("the README's section on approvals");
    let end = readme[start..].find("\n## ").expect("a section after it");
    readme[start..start + end].to_owned()
}

#[test]
fn the_readme_states_the_request_the_key_and_every_refusal_as_they_are_declared() {
    let section = readme_section();
    let examples: Vec<&str> = section
        .split("```json\n")
        .skip(1)
        .map(|block| block.split("\n```").next().expect("a closed block"))
        .collect();
    let [answered, asked, noted] = examples[..] else {
        panic!("the section shows an answer, a request and a note: {examples:?}");
    };

    // The request is one the protocol reads, and what it carries is the answer shown.
    let request = DocumentApprovalRequest::parse(asked).expect("the README's request is read");
    let answer: DocumentApproval = serde_json::from_str(answered).expect("the README's answer");
    assert_eq!(request.approval(), answer);
    // The note is the note such a request's record keeps, member for member.
    let note: ApprovalNote = serde_json::from_str(noted).expect("the README's note");
    assert_eq!(note.actor, request.actor);
    assert_eq!(note.on_behalf_of, request.on_behalf_of);
    assert_eq!(
        serde_json::to_value(&note).expect("a note"),
        serde_json::from_str::<serde_json::Value>(noted).expect("JSON")
    );

    // The table's rows are the kinds the protocol declares, beside the two a malformed
    // invocation answers before the protocol is reached.
    let rows: BTreeSet<&str> = section
        .lines()
        .filter_map(|line| line.strip_prefix("| `"))
        .filter_map(|line| line.split('`').next())
        .filter(|kind| *kind != "kind")
        .collect();
    // Beside them, the one engine failure a hosted approval and a check share: the kind the
    // engine's own failure mapping gives it.
    let ambiguous = onetaskgraph_core::Failure::from(&EngineError::ApprovalAmbiguous {
        id: "board:D-1".parse().expect("an id"),
        kind: AttestationKind::new("design-approval").expect("a kind"),
        comments: vec![NativeId("C-1".to_owned()), NativeId("C-2".to_owned())],
    });
    let mut declared: BTreeSet<&str> = ApprovalError::KINDS.into_iter().collect();
    declared.extend(["invalid-approval", "invalid-attestation", ambiguous.kind()]);
    assert_eq!(rows, declared);
}
