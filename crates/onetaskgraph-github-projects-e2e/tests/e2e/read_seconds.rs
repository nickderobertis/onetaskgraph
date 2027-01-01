//! An unchanged plan read and checked whole, as everybody launching one does: the unchanged case
//! of the plan-reading journeys, which `plan-read-seconds` is taken from.

use super::plan_board::{MEASURED, PlanBoard, READ_BUDGET, SETTLED, Timed};
use super::{record, timing, workload};
use serde_json::Value;

/// The one request an unchanged plan is read with.
const LIGHT: &str = "reading what moved in a project";

#[test]
fn an_unchanged_plan_is_read_and_checked_in_one_light_request() {
    let _alone = super::alone();
    let board = timing(PlanBoard::new(&MEASURED).reviewed(MEASURED.tasks));
    board.github.pass_time(SETTLED);
    let arguments = [
        "project",
        "attestation",
        "check-all",
        "board:PLAN-1",
        "--require",
        "plan-review=bar-1",
        "--require",
        "design-approval=bar-1",
        "--json",
    ];
    let check = || board.timed(&arguments, "");
    // What the board says with nothing held, and the read that holds it.
    let expected: Value =
        serde_json::from_slice(&board.timed_on(&board.plain, &arguments, "").output.stdout)
            .expect("the whole read answers");
    let held: Value = serde_json::from_slice(&check().output.stdout).expect("JSON");
    assert_eq!(held, expected);
    let valid = |kind: &str| {
        let entries = expected["entries"].as_array().expect("entries");
        assert_eq!(entries.len(), 44);
        entries
            .iter()
            .filter(|entry| entry["kind"] == kind && entry["state"] == "valid")
            .count()
    };
    assert_eq!((valid("plan-review"), valid("design-approval")), (22, 1));

    let runs: Vec<Timed> = (0..10).map(|_| check()).collect();
    for run in &runs {
        let sent: Vec<&str> = run.sent.iter().map(|sent| sent.what).collect();
        assert_eq!(sent, [LIGHT], "one light read, and nothing else");
        let answer: Value = serde_json::from_slice(&run.output.stdout).unwrap();
        assert_eq!(
            answer, held,
            "an unchanged plan answers as its first read did"
        );
    }
    record(
        READ_BUDGET,
        "checks of an unchanged plan",
        &workload(&board),
        &runs,
    );
}
