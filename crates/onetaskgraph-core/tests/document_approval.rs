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
    Capabilities, DependencyEdge, Direction, Document, DocumentQuery, Health, ItemWrite, Label,
    MetadataKey, MetadataRecord, NativeId, Page, PageRequest, Project, ProjectQuery,
    SecretResolver, SourceError, SourceName, SourcePlugin, Task, TaskQuery, TaskSource,
    WriteSupport,
};
use secrecy::SecretString;
use serde_json::{Value, json};

struct NoSecrets;
impl SecretResolver for NoSecrets {
    fn get(&self, _var: &str) -> Option<SecretString> {
        None
    }
}

/// What a [`Racing`] source does with the next metadata write of a document.
#[derive(Clone, Copy, PartialEq)]
enum Race {
    /// Writes it as the source does.
    None,
    /// A person's edit of the body lands once the next read of the document is answered.
    EditLandsAfterTheNextRead,
    /// A person's edit of the body lands first, and the narrow write keeps it.
    EditLandsInsideTheWrite,
    /// Another writer's approval of the same kind lands first; the write is not made.
    AnotherApprovalLandsInstead,
    /// The write is made and answered with the document as it was before it.
    AnsweredAsItWas,
}

/// An `in-memory` source whose next document metadata write goes as [`Race`] says.
struct Racing {
    inner: Box<dyn TaskSource>,
    race: Arc<Mutex<Race>>,
}

impl Racing {
    /// Rewrite the body of `held`, as a person editing the document would.
    async fn edit(&self, mut held: Document) -> Result<(), SourceError> {
        let body = held.content.take().unwrap_or_default();
        held.content = Some(format!("{body} And a line nobody approved."));
        let write = ItemWrite {
            target: Some(held.id.clone()),
            item: held,
            depends_on: Vec::new(),
        };
        self.inner.write_document(&write).await.map(|_| ())
    }
}

#[async_trait::async_trait]
impl TaskSource for Racing {
    fn kind(&self) -> &'static str {
        self.inner.kind()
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
            let armed = *race == Race::EditLandsAfterTheNextRead;
            if armed {
                *race = Race::None;
            }
            armed
        };
        if let (true, Some(read)) = (armed, &read) {
            self.edit(read.clone()).await?;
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
    async fn set_document_metadata(
        &self,
        id: &NativeId,
        key: &MetadataKey,
        value: &Value,
    ) -> Result<Option<Document>, SourceError> {
        let race = std::mem::replace(&mut *self.race.lock().expect("the race"), Race::None);
        let before = self.inner.get_document(id).await?;
        match (race, before) {
            (Race::EditLandsInsideTheWrite, Some(held)) => {
                self.edit(held).await?;
                self.inner.set_document_metadata(id, key, value).await
            }
            (Race::AnotherApprovalLandsInstead, Some(_)) => {
                let other = json!({"design-approval": {"kind": "design-approval",
                    "by": "grace", "at": "2026-01-01T00:00:00Z", "bar": "bar-9",
                    "content_digest": format!("sha256:{}", "0".repeat(64))}});
                self.inner.set_document_metadata(id, key, &other).await
            }
            (Race::AnsweredAsItWas, before) => {
                self.inner.set_document_metadata(id, key, value).await?;
                Ok(before)
            }
            _ => self.inner.set_document_metadata(id, key, value).await,
        }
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
fn engine(version: Option<&str>) -> (Engine, Arc<Mutex<Race>>) {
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
        inner,
        race: Arc::clone(&race),
    };
    let source = ConfiguredSource::Ready(ResolvedSource::adopt(name.clone(), Box::new(source)));
    (Engine::new(vec![source], vec![name]), race)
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

#[tokio::test]
async fn an_edit_landing_inside_the_write_is_answered_overtaken_and_never_reads_valid() {
    let (engine, race) = engine(Some("v1"));
    let request = request(&engine, None).await;
    arm(&race, Race::EditLandsInsideTheWrite);
    let refused = engine
        .record_document_approval(&request, &kind(), &bar("bar-1"))
        .await;
    assert!(
        matches!(refused, Err(ApprovalError::Overtaken { .. })),
        "{refused:?}"
    );
    assert_eq!(kind_of(&refused), "approval-overtaken");
    assert_eq!(
        state(&engine).await,
        AttestationState::Void,
        "the record names the content that was read, not the content that landed"
    );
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

    // The record did land. An undo whose write another approval of the kind landed in place
    // of is not confirmed either, and that approval stands.
    assert_eq!(state(&engine).await, AttestationState::Valid);
    arm(&race, Race::AnotherApprovalLandsInstead);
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
    let held = metadata(&engine).await;
    assert_eq!(held[ATTESTATIONS][KIND]["by"], "grace");
    // Under its own key it is a different approval, which this request cannot undo.
    let superseded = engine.undo_document_approval(&request, &kind()).await;
    assert!(
        matches!(superseded, Err(ApprovalError::Superseded { .. })),
        "{superseded:?}"
    );
    assert_eq!(kind_of(&superseded), "approval-superseded");
    assert_eq!(metadata(&engine).await, held);
}

#[tokio::test]
async fn a_document_whose_source_reports_no_version_is_held_to_the_record_as_read() {
    let (engine, race) = engine(None);
    let request = request(&engine, None).await;
    let before = metadata(&engine).await;

    // Changed after the read the approval is decided on: nothing is written.
    arm(&race, Race::EditLandsAfterTheNextRead);
    let recorded = engine
        .record_document_approval(&request, &kind(), &bar("bar-1"))
        .await;
    assert!(
        matches!(recorded, Err(ApprovalError::Moved { .. })),
        "{recorded:?}"
    );
    assert_eq!(kind_of(&recorded), "approval-moved");
    assert_eq!(metadata(&engine).await, before);

    // Approved as it now reads, then an undo raced the same way removes nothing.
    let request = self::request(&engine, None).await;
    engine
        .record_document_approval(&request, &kind(), &bar("bar-1"))
        .await
        .expect("a record");
    arm(&race, Race::EditLandsAfterTheNextRead);
    let undone = engine.undo_document_approval(&request, &kind()).await;
    assert!(
        matches!(undone, Err(ApprovalError::Moved { .. })),
        "{undone:?}"
    );
    assert_eq!(metadata(&engine).await[ATTESTATIONS][KIND]["by"], "ada");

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
    let mut declared: BTreeSet<&str> = ApprovalError::KINDS.into_iter().collect();
    declared.extend(["invalid-approval", "invalid-attestation"]);
    assert_eq!(rows, declared);
}
