//! The journeys whose telemetry is seconds of the built binary's own.
//!
//! They prove what the journeys of `tests/e2e` prove and sit beside them, and are an executable
//! of their own for one reason: `lane_runner.py budgets` runs them alone, once every suite has
//! ended, and judges what that run records. In the suite's own run they are tests like the rest,
//! and the seconds they record there are judged by nothing.

// llmlint: ignore[budgets_reuse_gate_telemetry] The suite's own recordings cannot be judged: taken beside the other suites under coverage, an approval of 0.84 s measured 1.57 s of waiting for a core and a profile, and GitHub's own latency leaves under a fifth of a second of the limit. So the manager of the plan these budgets come from ruled that test-linux times the two alone, with the ordinary binary, in the step that judges them. Both together take under ten seconds.
// What both suites share of a plan on a board, of which this one uses a part.
#[allow(dead_code)]
#[path = "../e2e/plan_board.rs"]
mod plan_board;

#[path = "../e2e/approval_seconds.rs"]
mod approval_seconds;
#[path = "../e2e/read_seconds.rs"]
mod read_seconds;

use plan_board::{
    DESIGN, MEASURED, PROJECT, PlanBoard, Timed, measured_workload, recording, telemetry_directory,
};
use std::collections::BTreeMap;
use std::time::Duration;

/// Held by each journey while it times anything, so they do not time each other either: a lock on
/// a file, because nextest runs each test in a process of its own. It goes with the handle.
fn alone() -> std::fs::File {
    let directory = telemetry_directory();
    std::fs::create_dir_all(&directory).unwrap();
    let held = std::fs::File::create(directory.join("seconds.lock")).unwrap();
    held.lock().expect("the lock is taken");
    held
}

/// `board`, its commands timed: run without the coverage profile, and with the binary that
/// `lane_runner.py` names, the ordinary build, where it does.
fn timing(mut board: PlanBoard) -> PlanBoard {
    board.profiled = false;
    if let Some(binary) = std::env::var_os("ONETASKGRAPH_TIMED_BINARY") {
        board.binary = binary.into();
    }
    board
}

impl Timed {
    /// The seconds a person waits: the command's own, and each request's latency once.
    fn seconds(&self) -> f64 {
        let waited: u64 = self.sent.iter().map(|sent| sent.millis).sum();
        self.process.as_secs_f64() + Duration::from_millis(waited).as_secs_f64()
    }
}

/// Record `timed` as `budget`'s telemetry: the slowest run's seconds, and in its detail what
/// they are made of.
fn record(budget: &str, what: &str, workload: &serde_json::Value, timed: &[Timed]) {
    let mut seconds: Vec<f64> = timed.iter().map(Timed::seconds).collect();
    seconds.sort_by(f64::total_cmp);
    let mut process: Vec<f64> = timed.iter().map(|run| run.process.as_secs_f64()).collect();
    process.sort_by(f64::total_cmp);
    let median = |sorted: &[f64]| sorted[sorted.len() / 2];
    let slowest = *seconds.last().expect("a run");
    let mut kinds: BTreeMap<(&str, usize, u64), usize> = BTreeMap::new();
    for sent in timed.iter().flat_map(|run| &run.sent) {
        *kinds
            .entry((sent.what, sent.bytes, sent.millis))
            .or_default() += 1;
    }
    let requests: Vec<String> = kinds
        .iter()
        .map(|((what, bytes, millis), count)| {
            let size = if *bytes > 0 {
                format!(", {bytes} bytes")
            } else {
                String::new()
            };
            format!("{count} x {what}{size}, {millis} ms each")
        })
        .collect();
    let detail = format!(
        "slowest of {} {what}: {slowest:.3} s; median {:.3} s; the process alone {:.3} s at the \
         median and {:.3} s at the slowest; {} requests in all: {}",
        timed.len(),
        median(&seconds),
        median(&process),
        process.last().expect("a run"),
        timed.iter().map(|run| run.sent.len()).sum::<usize>(),
        requests.join("; "),
    );
    let directory = telemetry_directory();
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        onetaskgraph_e2e_support::telemetry::file_in(&directory, budget),
        recording(budget, slowest, &detail, workload, timed.len()).to_string(),
    )
    .unwrap();
}

/// The workload `board` is, as a recording states it.
fn workload(board: &PlanBoard) -> serde_json::Value {
    let bytes = (1..=MEASURED.tasks)
        .map(|n| format!("STEP-{n}"))
        .chain([PROJECT.to_owned(), DESIGN.to_owned()])
        .map(|id| board.github.body(&id).as_str().map_or(0, str::len))
        .sum();
    measured_workload(bytes)
}
