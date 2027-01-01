//! A document titled through a template, in a Linear workspace whose plans are issues: the shared
//! journeys of `onetaskgraph_e2e_support::titled_documents` over the loopback Linear, and what
//! only this source owes.

use onetaskgraph_e2e_support::titled_documents::{self as journeys, TitledPlan};
use serde_json::{Value, json};

use crate::common::Sandbox;
use crate::fixtures::{LinearWorkspace, linear_workspace_with};
use crate::issue_plans::{empty, mapping};
use crate::linear_vocabulary::{PROJECT_STATUSES, TEAM_STATES};

/// A plan beside a workspace holding `held`, its documents kept as `plans` says.
fn plan_over(held: Value, plans: &str) -> TitledPlan<LinearWorkspace> {
    let sandbox = Sandbox::new();
    let (mut config, workspace) =
        linear_workspace_with(&sandbox, held, TEAM_STATES, PROJECT_STATUSES);
    config["plans"] = json!(plans);
    config["status_mapping"] = mapping();
    TitledPlan::new(sandbox, "linear", &config, workspace)
}

fn plan() -> TitledPlan<LinearWorkspace> {
    plan_over(empty(), "issue")
}

/// The issues the workspace holds beside the plan whose documents are read.
pub(crate) const OTHER_ISSUES: usize = 600;

#[test]
fn a_plan_copied_with_four_titled_documents_reads_them_back() {
    let mut held = empty();
    held["tasks"] = (0..OTHER_ISSUES)
        .map(|n| {
            json!({
                "id": format!("OTHER-{n}"), "title": format!("Other work {n}"),
                "content": "Work of another plan.", "labels": [],
                "status": {"category": "todo", "name": "Todo"},
            })
        })
        .collect();
    let reads = journeys::four_documents_are_titled_and_read_back(&plan_over(held, "issue"));
    crate::budget_runner::record_plan_document_reads(&reads);
}

#[test]
fn a_task_titled_as_a_document_stays_a_task() {
    journeys::a_task_titled_as_a_document_stays_a_task(&plan());
}

#[test]
fn a_changed_title_template_retitles_the_same_issue() {
    journeys::a_changed_title_template_retitles_the_same_issue(&plan());
}

#[test]
fn a_label_moved_out_of_the_title_retitles_the_same_issue() {
    journeys::a_label_moved_out_of_the_title_retitles_the_same_issue(&plan());
}

#[test]
fn an_edited_title_leaves_a_document_one() {
    journeys::an_edited_title_leaves_a_document_one(&plan());
}

#[test]
fn a_migration_records_each_document_and_nothing_else() {
    journeys::a_migration_records_each_document_and_nothing_else(&plan());
}

#[test]
fn a_migration_repeats_and_reports_what_it_could_not_record() {
    journeys::a_migration_repeats_and_reports_what_it_could_not_record(&plan());
}

/// A migration of more issues than one page of Linear's holds reaches every page's.
#[test]
fn a_migration_reaches_every_page_of_the_workspace() {
    let more_than_a_page = onetaskgraph_linear::MAX_PAGE_SIZE + 1;
    let mut held = empty();
    held["tasks"] = (0..more_than_a_page)
        .map(|n| {
            json!({
                "id": format!("OLD-{n}"), "title": format!("DESIGN: Old {n}"),
                "content": "What was decided.", "labels": [],
                "status": {"category": "todo", "name": "Todo"},
            })
        })
        .collect();
    let plan = plan_over(held, "issue");
    let mark = plan.tracker.served_count();
    let named = plan.ok(&[
        "sources",
        "migrate",
        "linear",
        "--document-title",
        "DESIGN: {{ title }}",
        "--dry-run",
    ]);
    let named: std::collections::BTreeSet<&str> = named["rewritten"]
        .as_array()
        .expect("the items named")
        .iter()
        .map(|item| item["id"].as_str().expect("an id"))
        .collect();
    assert_eq!(named.len(), more_than_a_page as usize);
    assert_eq!(plan.tracker.served_since(mark).len(), 2, "two pages");
}

#[test]
fn a_migration_of_a_workspace_holding_linear_documents_sends_nothing() {
    let plan = plan_over(empty(), "project");
    plan.document("Rollout", Some("DESIGN: {{ title }}"));
    plan.copy();
    let mark = plan.tracker.served_count();
    let migrated = plan.ok(&[
        "sources",
        "migrate",
        "linear",
        "--document-title",
        "DESIGN: {{ title }}",
    ]);
    assert_eq!(migrated["rewritten"], json!([]), "{migrated:#}");
    assert_eq!(plan.tracker.served_since(mark), Vec::new());
    // There the entry is metadata like any other, and titles nothing.
    assert!(plan.tracker.document_titled("Rollout").is_some());
}

/// A Linear document regenerated from a template that states a title template keeps it as the one
/// more entry of its metadata, beside its new content, and keeps its own title.
#[test]
fn a_linear_document_rendered_again_keeps_the_title_template_as_metadata() {
    let plan = plan_over(empty(), "project");
    let document = plan.document("Rollout", None);
    let at = plan.copy().at(&document);
    let held = |id: &str| plan.ok(&["document", "show", id])["items"][0]["item"].clone();
    assert_eq!(held(&at)["metadata"].get(journeys::TITLE_TEMPLATE), None);

    let rendered = plan.render(&at, Some("SPIKE: {{ title }}"));
    assert_eq!(rendered["changed"], true, "{rendered:#}");
    let read = held(&at);
    assert_eq!(
        read["metadata"][journeys::TITLE_TEMPLATE],
        "SPIKE: {{ title }}"
    );
    assert_eq!(read["title"], "Rollout");
    assert_eq!(
        plan.tracker.document_titled("Rollout").as_deref(),
        Some(journeys::native(&at))
    );
    // Rendered again unchanged, it is written nothing.
    let mark = plan.tracker.served_count();
    plan.render(&at, Some("SPIKE: {{ title }}"));
    assert_eq!(plan.writes_since(mark), Vec::new());
}

#[test]
fn a_copy_over_an_unrecorded_document_is_refused() {
    journeys::a_copy_over_an_unrecorded_document_is_refused(&plan());
}

#[test]
fn records_stand_when_a_title_template_is_given() {
    journeys::records_stand_when_a_title_template_is_given(&plan());
}

#[test]
fn a_document_made_in_the_tracker_follows_its_template() {
    journeys::a_document_made_in_the_tracker_follows_its_template(&plan());
}

#[test]
fn a_malformed_title_template_is_refused_wherever_one_is_taken() {
    journeys::a_malformed_title_template_is_refused_wherever_one_is_taken(&plan());
}
