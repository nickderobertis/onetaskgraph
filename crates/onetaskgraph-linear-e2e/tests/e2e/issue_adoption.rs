//! An existing Linear issue adopted as a plan's counterpart — `project copy --into` — driven
//! through the binary against the loopback Linear.
//!
//! A person's issue, with its own title, text and a sub-issue they made by hand, is adopted by
//! a plan of a folder of Markdown. The issue keeps all of that through two copies of a changed
//! plan: the plan's content is held once, in one collapsed block after the person's text, the
//! hand-made sub-issue is never written or reported, and the second copy finds the issue by
//! the link the first recorded. `--into` is refused before any write for an issue already
//! holding another plan, and before anything is read for a source that cannot adopt.

use serde_json::{Value, json};

use crate::issue_plans::{Plan, answered, empty, landed, mutations_since, native, run};

/// The person's issue, and the sub-issue they made under it by hand.
fn persons_issue() -> Value {
    let mut held = empty();
    held["tasks"] = json!([
        {"id": "I-OWN", "title": "Quarterly import", "content": "Someone's own notes.\n",
         "status": {"category": "todo", "name": "Todo"}, "labels": []},
        {"id": "I-HAND", "title": "A step made by hand", "content": "By hand.\n",
         "status": {"category": "todo", "name": "Todo"}, "labels": [], "_parent": "I-OWN"},
    ]);
    held
}

/// The rows the loopback holds for the person's issue and their sub-issue, as they are.
fn persons_rows(plan: &Plan) -> (Value, Value) {
    (plan.row("I-OWN"), plan.row("I-HAND"))
}

/// What the person's issue's description holds of `text`, counted.
fn occurrences(row: &Value, text: &str) -> usize {
    row["_linear_description"]
        .as_str()
        .or_else(|| row["content"].as_str())
        .unwrap_or_default()
        .matches(text)
        .count()
}

fn description(row: &Value) -> String {
    row["_linear_description"]
        .as_str()
        .or_else(|| row["content"].as_str())
        .unwrap_or_default()
        .to_owned()
}

fn edit(plan: &Plan, from: &str, to: &str) {
    let (file, held) = plan.file_holding(from);
    std::fs::write(&file, held.replace(from, to)).expect("an edit");
}

#[test]
fn an_adopted_issue_keeps_its_own_title_text_and_sub_issue_through_two_copies_of_a_changed_plan() {
    let plan = Plan::new(persons_issue());
    let task = plan.task("Draft the schema", "Write the schema down.\n", &[]);
    let (_, hand) = persons_rows(&plan);

    let report = plan.copy(&["--into", "linear:I-OWN"]);
    let landed_at = landed(&report);
    assert_eq!(landed_at["notes:launch"], "linear:I-OWN", "{report:#}");
    assert!(
        report.to_string().contains("\"via\":\"into\""),
        "the report says the issue was adopted: {report:#}"
    );
    let task_at = landed_at.get(&task).expect("the task landed").clone();
    assert_eq!(plan.row(native(&task_at))["_parent"], "I-OWN");

    let mut content = "Ship the launch.";
    for round in 0..2 {
        let (own, after) = persons_rows(&plan);
        assert_eq!(own["title"], "Quarterly import", "round {round}: {own:#}");
        let text = description(&own);
        assert!(
            text.starts_with("Someone's own notes.\n"),
            "round {round}: the person's text leads: {text}"
        );
        assert_eq!(occurrences(&own, content), 1, "round {round}: {text}");
        assert_eq!(
            occurrences(&own, "+++ onetaskgraph plan"),
            1,
            "round {round}: one collapsed block: {text}"
        );
        assert_eq!(
            after, hand,
            "round {round}: the hand-made sub-issue is untouched"
        );
        // The project reads back as the plan's content alone.
        let shown = answered(&plan.sandbox, &["project", "show", "linear:I-OWN"]);
        assert_eq!(shown["items"][0]["item"]["content"], content, "{shown:#}");
        assert_eq!(shown["items"][0]["item"]["title"], "Quarterly import");
        if round == 1 {
            break;
        }
        // The plan changes, and is copied again with no --into: found by its link.
        edit(&plan, "Ship the launch.", "Ship the launch, carefully.");
        edit(
            &plan,
            "Write the schema down.",
            "Write the schema down, twice.",
        );
        content = "Ship the launch, carefully.";
        let report = plan.copy(&[]);
        assert_eq!(
            landed(&report)["notes:launch"],
            "linear:I-OWN",
            "{report:#}"
        );
        assert!(
            !report.to_string().contains("orphaned"),
            "a hand-made sub-issue is never an orphan: {report:#}"
        );
        assert!(
            !report.to_string().contains("I-HAND"),
            "the hand-made sub-issue is not reported: {report:#}"
        );
    }
    let shown = answered(&plan.sandbox, &["task", "show", &task_at]);
    assert_eq!(
        shown["items"][0]["item"]["content"],
        "Write the schema down, twice.\n"
    );
}

#[test]
fn an_issue_already_holding_another_plan_is_refused_with_nothing_written() {
    let plan = Plan::new(empty());
    // `launch` lands as an issue of its own.
    let project = landed(&plan.copy(&[]))["notes:launch"].clone();
    // A second plan, asked to adopt that same issue.
    std::fs::write(
        plan.notes.join("projects/spare.md"),
        "---\ntitle: Spare\nstatus: todo\n---\nA spare plan.\n",
    )
    .expect("a second project");
    let from = plan.workspace.served().len();
    let output = run(
        &plan.sandbox,
        &[
            "--json",
            "project",
            "copy",
            "notes:spare",
            "--to",
            "linear",
            "--into",
            &project,
        ],
    );
    assert!(!output.status.success());
    let failure: Value = serde_json::from_slice(&output.stdout).expect("a failure document");
    assert_eq!(failure["failure"]["kind"], "into-held", "{failure:#}");
    let message = failure["failure"]["message"].as_str().expect("a message");
    assert!(
        message.contains("notes:launch") && message.contains(&project),
        "{message}"
    );
    assert_eq!(mutations_since(&plan.workspace, from), Vec::<String>::new());
}

#[test]
fn into_on_a_source_that_cannot_adopt_is_refused_before_anything_is_read() {
    let plan = Plan::new(persons_issue());
    plan.configure(json!({"plans": "project"}));
    let from = plan.workspace.served().len();
    let output = run(
        &plan.sandbox,
        &[
            "--json",
            "project",
            "copy",
            "notes:launch",
            "--to",
            "linear",
            "--into",
            "linear:I-OWN",
        ],
    );
    assert!(!output.status.success());
    let failure: Value = serde_json::from_slice(&output.stdout).expect("a failure document");
    assert_eq!(
        failure["failure"]["kind"], "into-unsupported",
        "{failure:#}"
    );
    assert_eq!(plan.workspace.served().len(), from, "nothing was sent");
}

#[test]
fn into_an_issue_the_credential_cannot_read_is_refused_with_nothing_written() {
    let plan = Plan::new(persons_issue());
    let from = plan.workspace.served().len();
    let output = run(
        &plan.sandbox,
        &[
            "--json",
            "project",
            "copy",
            "notes:launch",
            "--to",
            "linear",
            "--into",
            "linear:I-NOWHERE",
        ],
    );
    assert!(!output.status.success());
    let failure: Value = serde_json::from_slice(&output.stdout).expect("a failure document");
    assert_eq!(failure["failure"]["kind"], "into-missing", "{failure:#}");
    let message = failure["failure"]["message"].as_str().expect("a message");
    assert!(
        message.contains("may not exist") && message.contains("may not see it"),
        "{message}"
    );
    assert_eq!(mutations_since(&plan.workspace, from), Vec::<String>::new());
}
