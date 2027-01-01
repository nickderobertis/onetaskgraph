//! Whole-project checks through the real engine and board, with request-by-request prices.
use super::asset_board::Call;
use super::plan_copy::{Plan, success};
use onetaskgraph_core::attestation::{
    AttestationKind, AttestationLabel, AttestationRequirement, AttestationState,
    ProjectAttestationBatch, TaskCheckFilter,
};
use onetaskgraph_core::{AttestRequest, Engine, GlobalId};
use onetaskgraph_e2e_support::fixtures::{labelled, recorded_as_document};
use onetaskgraph_github_projects::{graphql, request_point_cost};
use onetaskgraph_plugin_api::MetadataRecord;
use serde_json::{Value, json};
fn id(native: &str) -> GlobalId {
    format!("board:{native}").parse().unwrap()
}
fn requirements(count: usize) -> Vec<AttestationRequirement> {
    (0..count)
        .map(|n| AttestationRequirement {
            kind: AttestationKind::new(format!("review-{n}")).unwrap(),
            bar: Some(AttestationLabel::new("bar", format!("bar-{n}")).unwrap()),
        })
        .collect()
}
fn item(native: &str, record: MetadataRecord, parent: Option<&str>) -> Value {
    let title = if record == MetadataRecord::Document {
        labelled(native)
    } else {
        native.into()
    };
    let mut metadata = json!({"output":"yes"});
    if record == MetadataRecord::Project {
        metadata["onetaskgraph.item_kind"] = json!("project");
    }
    if record == MetadataRecord::Document {
        metadata = recorded_as_document(metadata);
    }
    json!({"item":format!("ITEM-{native}"),"id":native,"type":"Issue","title":title,
        "body":format!("Content of {native}.\n\n<!-- onetaskgraph.metadata\n{metadata}\n-->"),
        "state":"OPEN","reason":null,"parent":parent,
        "repo":"nickderobertis/onetaskgraph","status":"Todo","origin":"","labels":[]})
}
fn workload(tasks: usize, documents: usize, dependencies: bool) -> Plan {
    let mut items = vec![item("BP-100", MetadataRecord::Project, None)];
    items
        .extend((0..tasks).map(|n| item(&format!("BT-{n}"), MetadataRecord::Task, Some("BP-100"))));
    items.extend(
        (0..documents).map(|n| item(&format!("BD-{n}"), MetadataRecord::Document, Some("BP-100"))),
    );
    if dependencies {
        items.push(item("OUTSIDE-200", MetadataRecord::Task, None));
        let mut copied = item("COPIED-201", MetadataRecord::Task, None);
        copied["body"] = json!(
            "Copied.\n\n<!-- onetaskgraph.metadata\n{\"onetaskgraph.origin\":\"other:original\"}\n-->"
        );
        items.push(copied);
    }
    let plan = Plan::new(0, items);
    if dependencies {
        plan.github.block(
            "BT-0",
            &["BT-1".into(), "OUTSIDE-200".into(), "COPIED-201".into()],
        );
    }
    plan
}
async fn batch(engine: &Engine, kinds: usize) -> ProjectAttestationBatch {
    engine
        .check_project_attestations_batch(
            &id("BP-100"),
            &requirements(kinds),
            &TaskCheckFilter::default(),
            &[],
        )
        .await
        .unwrap()
}
fn measured(plan: &Plan, kinds: usize) -> (ProjectAttestationBatch, Vec<Call>) {
    let before = plan.board.calls_count();
    let answer = plan.linked(|engine| async move { batch(&engine, kinds).await });
    (answer, plan.board.calls_since(before))
}
fn breakdown(calls: &[Call]) -> Vec<(String, u64)> {
    calls
        .iter()
        .map(|call| {
            let request: Value = serde_json::from_slice(&call.bytes).unwrap();
            let wire = request["query"].as_str().unwrap();
            let query = graphql::without_reported_cost(wire).unwrap_or_else(|| wire.into());
            let name = graphql::DOCUMENTS
                .iter()
                .find(|(doc, _)| *doc == query)
                .unwrap()
                .1;
            (
                name.into(),
                request_point_cost(&query, &request["variables"]).unwrap(),
            )
        })
        .collect()
}
fn expected(pages: usize, comment_pages: usize) -> Vec<(String, u64)> {
    let name = |query| {
        graphql::DOCUMENTS
            .iter()
            .find(|(doc, _)| *doc == query)
            .unwrap()
            .1
            .to_owned()
    };
    let mut reads = vec![(name(graphql::ISSUE), 1)];
    reads.extend((0..pages).map(|_| (name(graphql::SUB_ISSUES), 1)));
    reads.extend((0..comment_pages).map(|_| (name(graphql::DOCUMENT_COMMENTS), 1)));
    reads
}
fn record(plan: &Plan) {
    plan.linked(|engine| async move {
        for (record, native) in [
            (MetadataRecord::Project, "BP-100"),
            (MetadataRecord::Task, "BT-0"),
            (MetadataRecord::Task, "BT-1"),
            (MetadataRecord::Document, "BD-0"),
            (MetadataRecord::Document, "BD-1"),
        ] {
            for requirement in requirements(2) {
                engine
                    .attest(
                        record,
                        &AttestRequest {
                            id: id(native),
                            kind: requirement.kind,
                            by: AttestationLabel::new("by", "reviewer").unwrap(),
                            bar: requirement.bar.unwrap(),
                            excludes: vec![],
                            note: None,
                            if_version: None,
                        },
                    )
                    .await
                    .unwrap();
            }
        }
    });
    let checked = plan.linked(|engine| async move {
        engine
            .check_attestation(
                MetadataRecord::Document,
                &id("BD-0"),
                &requirements(2)[0].kind,
                None,
            )
            .await
            .unwrap()
    });
    let held = checked.record.unwrap();
    let comment = onetaskgraph_core::attestation::approval_comment::ApprovalComment {
        schema: Default::default(),
        kind: held.kind.clone(),
        label: held.by.clone(),
        content_digest: held.content_digest,
        digest_version: held.digest_version,
        bar: held.bar,
        board_copy: id("BD-0"),
        actor: held.by,
        on_behalf_of: None,
        at: held.at,
    };
    plan.github
        .add_comment("BD-0", &comment.body("github-projects"));
    // Leave this approval only in its comment, so checking body metadata alone cannot pass.
    plan.linked(|engine| async move {
        engine
            .set_document_metadata(
                &id("BD-0"),
                &onetaskgraph_plugin_api::MetadataKey::attestations(),
                &json!({}),
            )
            .await
            .unwrap();
    });
}
#[test]
fn attestation_batch_bounds_reads_by_pages_and_shares_listings_across_kinds() {
    let plan = workload(2, 3, false);
    record(&plan);
    let (answer, calls) = measured(&plan, 2);
    assert_eq!(answer.entries.len(), 12);
    // SUB_ISSUES serves both listings, so only three requests are needed.
    assert_eq!(breakdown(&calls), expected(1, 1));
    println!("one-page request/point breakdown: {:?}", breakdown(&calls));
    plan.github
        .add_items(vec![item("BT-2", MetadataRecord::Task, Some("BP-100"))]);
    let (_, added_task) = measured(&plan, 2);
    assert_eq!(breakdown(&added_task), expected(1, 1));
    plan.github
        .add_items(vec![item("BD-3", MetadataRecord::Document, Some("BP-100"))]);
    let (_, added_document) = measured(&plan, 2);
    assert_eq!(breakdown(&added_document), expected(1, 1));
    let (_, added) = measured(&plan, 3);
    assert_eq!(breakdown(&added), expected(1, 1));
    plan.github.add_items(
        (4..22)
            .map(|n| item(&format!("BD-{n}"), MetadataRecord::Document, Some("BP-100")))
            .collect(),
    );
    let (_, paged) = measured(&plan, 3);
    assert_eq!(breakdown(&paged), expected(2, 1));
    plan.github
        .seed_comments("BD-1", (0..101).map(|n| format!("Discussion {n}")));
    let (_, comments) = measured(&plan, 3);
    assert_eq!(breakdown(&comments), expected(2, 2));
    println!(
        "added records/kind: {:?}; second listing page: {:?}; second comment page: {:?}",
        breakdown(&added),
        breakdown(&paged),
        breakdown(&comments)
    );
    plan.github.add_items(
        (22..45)
            .map(|n| item(&format!("BD-{n}"), MetadataRecord::Document, Some("BP-100")))
            .collect(),
    );
    let (_, third_listing) = measured(&plan, 3);
    assert_eq!(breakdown(&third_listing), expected(3, 2));
    plan.github
        .seed_comments("BD-1", (101..201).map(|n| format!("Discussion {n}")));
    let (_, third_comments) = measured(&plan, 3);
    assert_eq!(breakdown(&third_comments), expected(3, 3));
    println!(
        "third listing page: {:?}; third comment page: {:?}",
        breakdown(&third_listing),
        breakdown(&third_comments)
    );
}
async fn compare(engine: &Engine, kinds: &[AttestationRequirement]) -> ProjectAttestationBatch {
    let answer = engine
        .check_project_attestations_batch(&id("BP-100"), kinds, &TaskCheckFilter::default(), &[])
        .await
        .unwrap();
    for entry in &answer.entries {
        let record = match entry.record {
            onetaskgraph_core::attestation::AttestationRecord::Project => MetadataRecord::Project,
            onetaskgraph_core::attestation::AttestationRecord::Task => MetadataRecord::Task,
            onetaskgraph_core::attestation::AttestationRecord::Document => MetadataRecord::Document,
        };
        let requirement = kinds.iter().find(|r| r.kind == entry.kind).unwrap();
        let single = engine
            .check_attestation(record, &entry.id, &entry.kind, requirement.bar.as_ref())
            .await
            .unwrap();
        assert_eq!(
            (entry.state, entry.reason, &entry.attestation),
            (single.state, single.reason, &single.record),
            "{} {}",
            entry.id,
            entry.kind
        );
    }
    let value = serde_json::to_value(&answer).unwrap();
    assert_eq!(
        answer,
        serde_json::from_value::<ProjectAttestationBatch>(value.clone()).unwrap()
    );
    for entry in value["entries"].as_array().unwrap() {
        if entry["state"] == "absent" {
            assert!(entry.get("attestation").is_none());
        }
    }
    answer
}
fn parity(plan: &Plan) {
    plan.linked(|engine| async move {
        compare(&engine, &requirements(2)).await;
        let mut kinds = requirements(2);
        kinds[1].bar = Some(AttestationLabel::new("bar", "new-bar").unwrap());
        compare(&engine, &kinds).await;
        kinds[0].bar = None;
        compare(&engine, &kinds).await;
    });
}

#[test]
fn attestation_batch_preserves_answers_and_dependency_read_semantics() {
    for dependencies in [false, true] {
        let plan = workload(3, 3, dependencies);
        record(&plan);
        parity(&plan);
        let (initial, calls) = measured(&plan, 2);
        assert!(
            initial
                .entries
                .iter()
                .any(|entry| entry.id == id("BT-0") && entry.state == AttestationState::Valid)
        );
        assert!(initial.entries.iter().any(|entry| entry.id == id("BD-0")
            && entry.kind == requirements(2)[0].kind
            && entry.state == AttestationState::Valid));
        let before = plan.board.calls_count();
        plan.linked(|engine| async move {
            for requirement in requirements(1) {
                engine
                    .check_attestation(
                        MetadataRecord::Project,
                        &id("BP-100"),
                        &requirement.kind,
                        requirement.bar.as_ref(),
                    )
                    .await
                    .unwrap();
                engine
                    .check_project_attestations_filtered(
                        &id("BP-100"),
                        &requirement.kind,
                        requirement.bar.as_ref(),
                        &TaskCheckFilter::default(),
                    )
                    .await
                    .unwrap();
            }
        });
        let old = plan.board.calls_since(before);
        let project_and_tasks: Vec<_> = calls
            .iter()
            .filter(|c| {
                let r: Value = serde_json::from_slice(&c.bytes).unwrap();
                !r["query"].as_str().unwrap().contains("d0:node")
            })
            .collect();
        assert!(project_and_tasks.len() <= old.len());
        assert_eq!(
            calls.len() - project_and_tasks.len(),
            1,
            "documents add only batched comments; listing is shared"
        );
        println!(
            "dependencies={dependencies}: batch {:?}; previous {:?}",
            breakdown(&calls),
            breakdown(&old)
        );
        plan.github.edit_title("BT-0", "Changed task content");
        parity(&plan);
        let answer = plan.linked(|engine| async move {
            let mut kinds = requirements(2);
            kinds[1].bar = Some(AttestationLabel::new("bar", "new-bar").unwrap());
            engine
                .check_project_attestations_batch(
                    &id("BP-100"),
                    &kinds,
                    &TaskCheckFilter::default(),
                    &[],
                )
                .await
                .unwrap()
        });
        assert!(
            answer
                .entries
                .iter()
                .any(|e| e.state == AttestationState::Void
                    && e.reason == Some(onetaskgraph_core::attestation::VoidReason::ContentMoved))
        );
        assert!(
            answer
                .entries
                .iter()
                .any(|e| e.reason == Some(onetaskgraph_core::attestation::VoidReason::BarMoved))
        );
        assert!(
            answer
                .entries
                .iter()
                .any(|e| e.state == AttestationState::Absent)
        );
    }
}

#[test]
fn attestation_batch_cli_filters_tasks_and_documents_and_keeps_each_bar() {
    let plan = workload(3, 3, false);
    record(&plan);
    plan.github.edit_title("BT-0", "Changed");
    success(&plan.run(&["task", "status", "set", "board:BT-1", "done", "--json"]));
    let mut outside = item("BD-999", MetadataRecord::Document, Some("BP-100"));
    outside["body"] =
        json!("Not an output.\n\n<!-- onetaskgraph.metadata\n{\"output\":\"no\"}\n-->");
    plan.github.add_items(vec![outside]);
    let (output, _) = plan.measured_output(&[
        "project",
        "attestation",
        "check-all",
        "board:BP-100",
        "--require",
        "review-0=bar-0",
        "--require",
        "review-1=wrong-bar",
        "--status",
        "todo",
        "--not-status",
        "done",
        "--state",
        "void",
        "--metadata",
        "output=yes",
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
    let entries = answer["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 10, "{answer}");
    for entry in entries {
        for field in ["id", "record", "kind", "state", "reason"] {
            assert!(entry.get(field).is_some(), "{entry}");
        }
        assert!(entry["id"].as_str().unwrap().starts_with("board:"));
        assert!(
            !["board:BT-1", "board:BT-2", "board:BD-999"].contains(&entry["id"].as_str().unwrap())
        );
        assert!(["project", "task", "document"].contains(&entry["record"].as_str().unwrap()));
    }
    for record in ["project", "document"] {
        assert!(
            entries
                .iter()
                .any(|e| e["record"] == record && e["kind"] == "review-0" && e["state"] == "valid")
        );
        assert!(entries.iter().any(|e| e["record"] == record
            && e["kind"] == "review-1"
            && e["reason"] == "bar-moved"));
    }
    let (bad, reads) = plan.measured_output(&[
        "project",
        "attestation",
        "check-all",
        "board:BP-100",
        "--require",
        "bad kind=bar",
        "--json",
    ]);
    assert!(!bad.status.success());
    assert!(
        reads.is_empty(),
        "invalid requirements are refused before reading"
    );
}
#[test]
fn attestation_batch_and_single_checks_refuse_the_same_ambiguous_comments() {
    for dependencies in [false, true] {
        let plan = workload(3, 3, dependencies);
        record(&plan);
        let first = plan.github.comments_on("BD-0");
        plan.github
            .add_comment("BD-0", first[0]["body"].as_str().unwrap());
        plan.linked(|engine| async move {
            let batch = engine
                .check_project_attestations_batch(
                    &id("BP-100"),
                    &requirements(2),
                    &TaskCheckFilter::default(),
                    &[],
                )
                .await
                .unwrap_err();
            let single = engine
                .check_attestation(
                    MetadataRecord::Document,
                    &id("BD-0"),
                    &requirements(2)[0].kind,
                    None,
                )
                .await
                .unwrap_err();
            assert!(matches!(
                batch,
                onetaskgraph_core::EngineError::ApprovalAmbiguous { .. }
            ));
            assert_eq!(batch.to_string(), single.to_string());
        });
    }
}

/// A compatibility adapter exposing the real GitHub plugin's older per-document contract.
/// Reads still reach the real plugin and GraphQL double; only the new optional batch is absent.
struct PerDocument(Box<dyn onetaskgraph_plugin_api::TaskSource>);
#[async_trait::async_trait]
impl onetaskgraph_plugin_api::TaskSource for PerDocument {
    fn kind(&self) -> &'static str {
        self.0.kind()
    }
    fn capabilities(&self) -> onetaskgraph_plugin_api::Capabilities {
        self.0.capabilities()
    }
    fn keeps_document_comments(&self) -> bool {
        self.0.keeps_document_comments()
    }
    async fn health(
        &self,
    ) -> Result<onetaskgraph_plugin_api::Health, onetaskgraph_plugin_api::SourceError> {
        self.0.health().await
    }
    async fn get_task(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
    ) -> Result<Option<onetaskgraph_plugin_api::Task>, onetaskgraph_plugin_api::SourceError> {
        self.0.get_task(id).await
    }
    async fn get_project(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
    ) -> Result<Option<onetaskgraph_plugin_api::Project>, onetaskgraph_plugin_api::SourceError>
    {
        self.0.get_project(id).await
    }
    async fn get_document(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
    ) -> Result<Option<onetaskgraph_plugin_api::Document>, onetaskgraph_plugin_api::SourceError>
    {
        self.0.get_document(id).await
    }
    async fn query_tasks(
        &self,
        query: &onetaskgraph_plugin_api::TaskQuery,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::Task>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.0.query_tasks(query, page).await
    }
    async fn query_projects(
        &self,
        query: &onetaskgraph_plugin_api::ProjectQuery,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::Project>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.0.query_projects(query, page).await
    }
    async fn query_documents(
        &self,
        query: &onetaskgraph_plugin_api::DocumentQuery,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::Document>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.0.query_documents(query, page).await
    }
    async fn labels(
        &self,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::Label>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.0.labels(page).await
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
        self.0.task_dependencies(id, direction, page).await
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
        self.0.project_dependencies(id, direction, page).await
    }

    async fn document_comments(
        &self,
        id: &onetaskgraph_plugin_api::NativeId,
        page: &onetaskgraph_plugin_api::PageRequest,
    ) -> Result<
        Option<onetaskgraph_plugin_api::Page<onetaskgraph_plugin_api::DocumentComment>>,
        onetaskgraph_plugin_api::SourceError,
    > {
        self.0.document_comments(id, page).await
    }
}
fn old_source(
    loaded: &onetaskgraph_core::Loaded,
    clock: &onetaskgraph_plugin_api::SharedClock,
) -> Engine {
    use onetaskgraph_plugin_api::SourcePlugin;
    let name = onetaskgraph_plugin_api::SourceName::new("board").unwrap();
    let source = onetaskgraph_github_projects::Plugin
        .build_with_clock(
            &name,
            loaded.config.sources()[&name].config(),
            &loaded.secrets,
            clock.clone(),
        )
        .unwrap();
    assert!(source.batches_document_comments());
    let source = PerDocument(source);
    assert!(!onetaskgraph_plugin_api::TaskSource::batches_document_comments(&source));
    Engine::new(
        vec![onetaskgraph_core::ConfiguredSource::Ready(
            onetaskgraph_core::ResolvedSource::adopt(name.clone(), Box::new(source)),
        )],
        vec![name],
    )
}
#[test]
fn attestation_batch_falls_back_to_per_document_reads_with_identical_answers() {
    for dependencies in [false, true] {
        let plan = workload(3, 3, dependencies);
        record(&plan);
        let native = plan.linked(|engine| async move { batch(&engine, 2).await });
        let fallback = plan.linked_using(
            |engine| async move {
                let answer = compare(&engine, &requirements(2)).await;
                let mut kinds = requirements(2);
                kinds[1].bar = Some(AttestationLabel::new("bar", "new-bar").unwrap());
                compare(&engine, &kinds).await;
                kinds[0].bar = None;
                compare(&engine, &kinds).await;
                answer
            },
            old_source,
        );
        assert_eq!(native, fallback);
        plan.github.edit_title("BT-0", "Changed");
        plan.github
            .edit_title("BD-0", &labelled("Changed document"));
        parity(&plan);
        let native = plan.linked(|engine| async move { batch(&engine, 2).await });
        assert_eq!(
            native,
            plan.linked_using(|engine| async move { batch(&engine, 2).await }, old_source)
        );
        let comments = plan.github.comments_on("BD-0");
        plan.github
            .add_comment("BD-0", comments[0]["body"].as_str().unwrap());
        plan.linked_using(
            |engine| async move {
                let batch = engine
                    .check_project_attestations_batch(
                        &id("BP-100"),
                        &requirements(2),
                        &TaskCheckFilter::default(),
                        &[],
                    )
                    .await
                    .unwrap_err();
                let single = engine
                    .check_attestation(
                        MetadataRecord::Document,
                        &id("BD-0"),
                        &requirements(2)[0].kind,
                        None,
                    )
                    .await
                    .unwrap_err();
                assert!(matches!(
                    batch,
                    onetaskgraph_core::EngineError::ApprovalAmbiguous { .. }
                ));
                assert_eq!(batch.to_string(), single.to_string());
            },
            old_source,
        );
    }
}

#[test]
fn visible_endpoints_use_the_whole_listing_even_when_output_is_filtered() {
    let plan = workload(3, 3, false);
    plan.github.block("BT-0", &["BT-1".into()]);
    let identity = json!("67f87e92-e814-4502-b8c7-f0b5fc81acf9");
    plan.github
        .set_metadata("BT-1", "onetaskgraph.graph_identity", identity.clone());
    record(&plan);
    let arguments = [
        "project",
        "attestation",
        "check-all",
        "board:BP-100",
        "--require",
        "review-0=bar-0",
        "--require",
        "review-1=bar-1",
        "--status",
        "todo",
        "--json",
    ];
    let (output, calls) = plan.measured_output(&arguments);
    assert_eq!(output.status.code(), Some(3));
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        answer["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["id"] == "board:BT-0")
            .all(|entry| entry["state"] == "valid"),
        "{answer}"
    );
    for call in calls {
        let request: Value = serde_json::from_slice(&call.bytes).unwrap();
        let query = request["query"].as_str().unwrap();
        if query == graphql::ISSUE
            || graphql::without_reported_cost(query).as_deref() == Some(graphql::ISSUE)
        {
            assert_eq!(
                request["variables"]["id"], "BP-100",
                "no separate endpoint read: {request}"
            );
        }
    }
    success(&plan.run(&["task", "status", "set", "board:BT-2", "done", "--json"]));
    plan.github
        .set_metadata("BT-2", "onetaskgraph.graph_identity", identity);
    let (output, calls) = plan.measured_output(&arguments);
    assert_eq!(output.status.code(), Some(3));
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
    let entries = answer["entries"].as_array().unwrap();
    assert!(!entries.iter().any(|entry| entry["id"] == "board:BT-2"));
    let named: Vec<_> = entries
        .iter()
        .filter(|entry| entry["id"] == "board:BT-0")
        .collect();
    assert_eq!(named.len(), 2);
    assert!(
        named.iter().all(|entry| entry["state"] == "void"),
        "{answer}"
    );
    for call in calls {
        let request: Value = serde_json::from_slice(&call.bytes).unwrap();
        let query = request["query"].as_str().unwrap();
        if query == graphql::ISSUE
            || graphql::without_reported_cost(query).as_deref() == Some(graphql::ISSUE)
        {
            assert_eq!(
                request["variables"]["id"], "BP-100",
                "no separate endpoint read: {request}"
            );
        }
    }
}
