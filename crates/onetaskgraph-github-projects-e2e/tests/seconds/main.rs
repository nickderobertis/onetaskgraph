//! The journeys whose telemetry is seconds of the built binary's own.
//!
//! They prove what the journeys of `tests/e2e` prove and sit beside them, and are an executable
//! of their own for one reason: cargo runs one test executable at a time, so what these time is
//! the command and not the hundreds of journeys it would otherwise share the machine with.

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

/// Held by each journey while it times anything, so they do not time each other either.
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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
