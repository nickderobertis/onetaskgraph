//! Reports ordinary-test telemetry, validating the workload before handing it to onebudgetspec.
use serde_json::{Value, json};
use std::path::PathBuf;

pub(super) fn directory() -> PathBuf {
    if let Some(directory) = std::env::var_os("GITHUB_ASSET_TELEMETRY_DIR") {
        return directory.into();
    }
    onetaskgraph_e2e_support::telemetry::running_build_directory()
        .unwrap()
        .join("telemetry/onetaskgraph-github-projects-e2e")
}
#[derive(Clone, Copy)]
pub(super) enum Workload {
    New,
    Unchanged,
    Single,
    Concurrent,
    ConcurrentRefusals,
}
impl Workload {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Unchanged => "unchanged",
            Self::Single => "single",
            Self::Concurrent | Self::ConcurrentRefusals => "concurrent",
        }
    }
    fn facts(self) -> (Vec<usize>, u64, u64, u64) {
        match self {
            Self::New => (vec![6, 2], 50_000, 500_000, 1),
            Self::Unchanged => (vec![6, 2], 50_000, 500_000, 3),
            Self::Single => (vec![24], 450_000, 500_000, 1),
            Self::Concurrent | Self::ConcurrentRefusals => (vec![24, 24, 24], 450_000, 500_000, 1),
        }
    }
}
/// The recording the ordinary test target wrote for `budget`, refused unless `budget` is a
/// budget id and the recording is that budget's own — the one reader every report shares.
fn recorded(budget: &str) -> Result<Value, String> {
    if !regex::Regex::new(onebudgetspec_core::model::ID_PATTERN)
        .unwrap()
        .is_match(budget)
    {
        return Err("invalid budget id".into());
    }
    let path = onetaskgraph_e2e_support::telemetry::file_in(&directory(), budget);
    let text = std::fs::read_to_string(&path).map_err(|error| {
        format!(
            "no telemetry at {}: {error}; run the domain test target",
            path.display()
        )
    })?;
    let value: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    if value["budget"].as_str() != Some(budget) {
        return Err("telemetry belongs to a different budget".into());
    }
    Ok(value)
}

fn read(budget: &str, expected: Workload) -> Result<(f64, String), String> {
    let value = recorded(budget)?;
    validate(&value, expected)?;
    let figure = value["value"]
        .as_f64()
        .filter(|value| value.is_finite() && *value >= 0.0)
        .ok_or("missing nonnegative figure")?;
    if matches!(expected, Workload::ConcurrentRefusals)
        && (figure.fract() != 0.0 || figure > expected.facts().0.len() as f64)
    {
        return Err("refusal count must be a whole number within the recorded copy count".into());
    }
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    Ok((figure, detail))
}
fn validate(value: &Value, expected: Workload) -> Result<(), String> {
    let (counts, minimum, maximum, repetitions) = expected.facts();
    let workload = value["workload"].as_str().ok_or("missing workload")?;
    if workload != expected.label() {
        return Err("workload does not match expected shape".into());
    }
    if value["repetitions"].as_u64() != Some(repetitions) {
        return Err("workload repetition count differs".into());
    }
    let copies = value["images"]
        .as_array()
        .ok_or("missing image telemetry")?;
    if copies.len() != counts.len() {
        return Err("workload record count differs".into());
    }
    for (copy, count) in copies.iter().zip(counts) {
        let sizes = copy.as_array().ok_or("image sizes are not an array")?;
        if sizes.len() != count {
            return Err("workload image count differs".into());
        }
        if sizes.iter().any(|size| {
            !size
                .as_u64()
                .is_some_and(|size| (minimum..=maximum).contains(&size))
        }) {
            return Err("workload image size differs".into());
        }
        if !sizes.iter().any(|size| {
            size.as_u64()
                .is_some_and(|size| (450_000..=500_000).contains(&size))
        }) {
            return Err("workload lacks a screenshot of about 500 KB".into());
        }
    }
    Ok(())
}
// Each registered command selects its workload by exact filter; telemetry cannot select it.
// llmlint: ignore-block[tests_assert_real_behavior] Every `report_*` function in this block is a report-only command entry point selected by budgets.yaml, using the landed test-harness runner convention. Ordinary tests must not report without ONEBUDGETSPEC_BUDGET_ID. The journeys in this file that run this executable through those entries assert success, refusal, and whether a figure was written, including mismatched workloads; these entry points themselves are not behavioral tests.
#[test]
fn report_new() {
    report_expected(Workload::New);
}
#[test]
fn report_unchanged() {
    report_expected(Workload::Unchanged);
}
#[test]
fn report_single() {
    report_expected(Workload::Single);
}
#[test]
fn report_concurrent() {
    report_expected(Workload::Concurrent);
}
#[test]
fn report_concurrent_refusals() {
    report_expected(Workload::ConcurrentRefusals);
}
#[test]
fn report_visibility_reads() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = read_visibility(&budget).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_visibility_reads, report_metadata_fields), and the task registering this one names that pattern. It reads only the telemetry the `status_complete` journey recorded, refuses a recording of another workload, and hands the figure to onebudgetspec, which alone judges it.
#[test]
fn report_landing_closure() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = read_landing_closure(&budget).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-end[budget_commands_measure_directly]
// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_visibility_reads, report_metadata_fields), and the task registering this one names that pattern, following `report_landing_closure`. It reads only the telemetry the `batched_find_cost` journey recorded, refuses a recording of another workload, and hands the figure to onebudgetspec, which alone judges it.
#[test]
fn report_batched_find() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) =
        batched_find_of(&recorded(&budget).unwrap_or_else(|error| refuse(&error)))
            .unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-end[budget_commands_measure_directly]
// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_visibility_reads, report_metadata_fields), and the task registering this one names that pattern. It reads only the telemetry the journeys recorded, refuses a recording of another workload, and hands the figure to onebudgetspec, which alone judges it.
#[test]
fn report_cache_points() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = read_cache_points(&budget).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-end[budget_commands_measure_directly]
#[test]
fn report_metadata_fields() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = metadata_field_share(&budget).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_visibility_reads, report_metadata_fields), and the task registering the plan-copy budgets names this one entry for all seven of them. It reads only the telemetry `plan_copy.rs` recorded during the crate's ordinary test run, refuses a recording of another plan, board size or scenario, and hands the figure to onebudgetspec, which alone judges it.
#[test]
fn report_plan_copy() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = plan_copy_figure(&budget).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-end[budget_commands_measure_directly]
// llmlint: ignore-end[tests_assert_real_behavior]

// llmlint: ignore-block[tests_assert_real_behavior] A report-only command entry point budgets.yaml selects, which reports nothing without ONEBUDGETSPEC_BUDGET_ID; `the_plan_approval_report_hands_over_the_recorded_figure_and_refuses_another_workload` below asserts what it hands over and refuses.
// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_visibility_reads, report_metadata_fields), and the task registering this one names that pattern. It reads only the telemetry `approval_seconds.rs` recorded during the crate's ordinary test run, refuses a recording of another workload, and hands the figure to onebudgetspec, which alone judges it.
#[test]
fn report_plan_approval() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = plan_approval_figure(&budget).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-end[budget_commands_measure_directly]
// llmlint: ignore-end[tests_assert_real_behavior]

// llmlint: ignore-block[tests_assert_real_behavior] As the block of `report_*` entries above: each is a report-only command entry point budgets.yaml selects, which reports nothing without ONEBUDGETSPEC_BUDGET_ID; `a_store_cost_report_hands_over_the_larger_scale_and_refuses_another_workload` below asserts what they hand over and refuse.
// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_visibility_reads, report_metadata_fields), and the task registering these three names each entry. Each reads only the telemetry `store_cost.rs` recorded during the crate's ordinary test run, refuses a recording of another workload, scale or figure, and hands the figure to onebudgetspec, which alone judges it.
#[test]
fn report_dependency_read() {
    report_store_cost(super::store_cost::DEPENDENCY_WORKLOAD);
}
#[test]
fn report_status_write() {
    report_store_cost(super::store_cost::STATUS_WORKLOAD);
}
#[test]
fn report_settlement_update() {
    report_store_cost(super::store_cost::SETTLEMENT_WORKLOAD);
}
// llmlint: ignore-end[budget_commands_measure_directly]
// llmlint: ignore-end[tests_assert_real_behavior]

// llmlint: ignore-block[tests_assert_real_behavior] Report-only entries budgets.yaml selects, which report nothing without ONEBUDGETSPEC_BUDGET_ID; the sweep journeys in `sanitize_sweep.rs` assert what a sweep does on the same board.
// llmlint: ignore-block[budgets_reuse_gate_telemetry] The task registering these two budgets rules that each figure is "measured fresh by that command, the standalone-measurement exception": the 2,000-item workload is loopback-only and seconds long, while the behaviour journeys in `sanitize_sweep.rs` run a four-item board, so threading the large scenario through them would cost more gate time than measuring it here.
/// `sanitize-sweep-requests`: every request a default sweep and one rerun send to the
/// 2,000-item board, measured fresh — the standalone-measurement exception, loopback-only.
#[test]
fn report_sanitize_sweep() {
    let Some(_budget) = selected() else {
        return;
    };
    let workload = super::sanitize_sweep::Workload::new(2_000, false);
    let (first, first_detail) = workload.measure(&[]);
    let (rerun, rerun_detail) = workload.measure(&[]);
    let mut detail = format!(
        "{} items; first sweep {first_detail}; rerun {rerun_detail}; native comment search unavailable (six searches and two comment-only hits deferred)",
        workload.size
    );
    // Scaling is an explicitly invoked measurement, never part of routine CI budgets.
    if std::env::var_os("ONETASKGRAPH_SANITIZE_SCALING").is_some() {
        let larger = super::sanitize_sweep::Workload::new(20_000, false);
        let (_large_first, large_first_detail) = larger.measure(&[]);
        let (_large_rerun, large_rerun_detail) = larger.measure(&[]);
        detail.push_str(&format!(
            "; {} items: first {large_first_detail}; rerun {large_rerun_detail}",
            larger.size
        ));
    }
    hand_over((first + rerun) as f64, &detail);
}

/// `sanitize-complete-sweep-requests`: every request one `--complete` sweep sends, per 1,000
/// items of the 2,000-item board, measured fresh.
#[test]
fn report_sanitize_complete_sweep() {
    let Some(_budget) = selected() else {
        return;
    };
    let workload = super::sanitize_sweep::Workload::new(2_000, true);
    let (total, detail) = workload.measure(&["--complete"]);
    let per_thousand = total as f64 * 1_000.0 / workload.size as f64;
    let mut detail = format!(
        "{} items, {per_thousand:.1} per 1,000; {detail}",
        workload.size
    );
    // Opt in locally to the adoption-scale measurement; CI measures 2,000 items only.
    if std::env::var_os("ONETASKGRAPH_SANITIZE_SCALING").is_some() {
        let larger = super::sanitize_sweep::Workload::new(20_000, true);
        let (large_total, large_detail) = larger.measure(&["--complete"]);
        let large_per_thousand = large_total as f64 * 1_000.0 / larger.size as f64;
        detail.push_str(&format!(
            "; {} items, {large_per_thousand:.1} per 1,000; {large_detail}",
            larger.size
        ));
    }
    hand_over(per_thousand, &detail);
}
// llmlint: ignore-end[budgets_reuse_gate_telemetry]
// llmlint: ignore-end[tests_assert_real_behavior]

fn report_store_cost(workload: &str) {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = recorded(&budget)
        .and_then(|value| store_cost_of(&value, workload))
        .unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}

/// What `store_cost` recorded, refused unless it is `workload`'s recording measured at both
/// scales the budget states, the figure the larger of the two.
fn store_cost_of(value: &Value, workload: &str) -> Result<(f64, String), String> {
    if value["workload"].as_str() != Some(workload) {
        return Err("the recording is not of the workload the budget states".into());
    }
    let figure = value["value"]
        .as_u64()
        .ok_or("missing whole-number figure")?;
    let mut largest = None;
    for (scale, _) in super::store_cost::SCALES {
        let at = value["scales"][scale]["value"]
            .as_u64()
            .ok_or_else(|| format!("the {scale} scale is not measured"))?;
        largest = Some(largest.map_or(at, |held: u64| held.max(at)));
    }
    if largest != Some(figure) {
        return Err(format!(
            "the figure {figure} is not the larger scale's, {largest:?}"
        ));
    }
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    let figure = u32::try_from(figure).map_err(|_| "figure out of range")?;
    Ok((f64::from(figure), detail))
}

#[test]
fn a_store_cost_report_hands_over_the_larger_scale_and_refuses_another_workload() {
    use super::store_cost::STATUS_WORKLOAD;
    let valid = serde_json::json!({"budget": "github-requests-per-status-write", "value": 2,
        "workload": STATUS_WORKLOAD, "detail": "measured",
        "scales": {"1x": {"value": 1}, "10x": {"value": 2}}});
    assert_eq!(
        store_cost_of(&valid, STATUS_WORKLOAD),
        Ok((2.0, "measured".to_owned()))
    );
    let with = |pointer: &str, replaced: Value| {
        let mut changed = valid.clone();
        *changed.pointer_mut(pointer).expect("the member") = replaced;
        changed
    };
    for (name, recording, reason) in [
        (
            "another workload",
            with("/workload", serde_json::json!("one write")),
            "workload",
        ),
        ("no figure", with("/value", Value::Null), "whole-number"),
        (
            "a smaller figure",
            with("/value", serde_json::json!(1)),
            "larger scale",
        ),
        (
            "one scale",
            with("/scales/10x", serde_json::json!({})),
            "10x",
        ),
        ("no detail", with("/detail", Value::Null), "detail"),
    ] {
        let refused = store_cost_of(&recording, STATUS_WORKLOAD).expect_err(name);
        assert!(refused.contains(reason), "{name}: {refused}");
    }
}

/// The scenario a plan-copy budget measures, read off its own id: the scenario its id ends
/// with, or the first copy for one naming none — the writes a first copy makes.
fn plan_copy_scenario(budget: &str) -> &'static str {
    super::plan_copy::SCENARIOS
        .iter()
        .find(|scenario| budget.ends_with(&format!("-{scenario}")))
        .copied()
        .unwrap_or(super::plan_copy::SCENARIOS[0])
}

/// What `approval_seconds` recorded for `budget`, refused unless it is that journey's recording
/// of one design approval on the board copy of the generated plan, drafted private and copied
/// screened onto a board of 2,000 items.
fn plan_approval_figure(budget: &str) -> Result<(f64, String), String> {
    let value = recorded(budget)?;
    let expected = [
        ("plan", json!(super::plan_copy::WORKLOAD)),
        ("board", json!(super::plan_copy::SMALL)),
        ("private", json!(true)),
        ("screened", json!(true)),
        ("items", json!(10)),
        ("images", json!(1)),
        ("kind", json!(super::approval_seconds::KIND)),
    ];
    if let Some((field, _)) = expected
        .iter()
        .find(|(field, expected)| value[*field] != *expected)
    {
        return Err(format!(
            "the recording's {field} is not the workload's: one design approval on a private \
             10-item plan with one image copied screened onto a board of 2000 items"
        ));
    }
    if !value["requests"].is_object() {
        return Err("missing the request kinds".into());
    }
    let figure = value["value"]
        .as_f64()
        .filter(|value| value.is_finite() && *value >= 0.0)
        .ok_or("missing nonnegative figure")?;
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    Ok((figure, detail))
}

#[test]
fn the_plan_approval_report_hands_over_the_recorded_figure_and_refuses_another_workload() {
    use onetaskgraph_e2e_support::common::Sandbox;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("plan-approval");
    let budget = super::approval_seconds::BUDGET;
    let run = |recorded: Option<Value>| {
        let path = onetaskgraph_e2e_support::telemetry::file_in(&directory, budget);
        let _ = std::fs::remove_file(&path);
        if let Some(recorded) = recorded {
            std::fs::write(&path, recorded.to_string()).unwrap();
        }
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "budget_runner::report_plan_approval",
                "--exact",
                "--nocapture",
            ])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", budget)
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        (output, std::fs::read_to_string(&result).ok())
    };
    let mut kinds = std::collections::BTreeMap::new();
    kinds.insert(
        "ItemRead".to_owned(),
        json!({"count": 1, "modelled_millis": 554, "total_millis": 554}),
    );
    let valid = super::approval_seconds::recording(1.636, &kinds);
    let with = |field: &str, value: Value| {
        let mut changed = valid.clone();
        changed[field] = value;
        Some(changed)
    };
    for (recorded, message) in [
        (None, "no telemetry"),
        (
            with("plan", json!("a 24-image bundle")),
            "plan is not the workload's",
        ),
        (
            with("private", json!(false)),
            "private is not the workload's",
        ),
        (
            with("kind", json!("plan-review")),
            "kind is not the workload's",
        ),
        (with("requests", Value::Null), "missing the request kinds"),
        (with("budget", json!("another-budget")), "different budget"),
        (with("value", json!(-1.0)), "missing nonnegative figure"),
    ] {
        let (output, written) = run(recorded);
        assert!(!output.status.success(), "accepted {message}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{message}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(written, None, "reported a figure over {message}");
    }
    let (output, written) = run(Some(valid));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let written: Value = serde_json::from_str(&written.expect("a result")).unwrap();
    assert_eq!(written["value"], 1.636, "{written}");
}

// llmlint: ignore-block[tests_assert_real_behavior] A report-only command entry point budgets.yaml selects, which reports nothing without ONEBUDGETSPEC_BUDGET_ID; `the_follow_up_cycle_report_hands_over_the_recorded_figure_and_refuses_another_workload` below asserts what it hands over and refuses.
// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_visibility_reads, report_metadata_fields), and the task registering this one names that pattern. It reads only the telemetry `follow_up_cycle.rs` recorded during the crate's ordinary test run, refuses a recording of another workload, and hands the figure to onebudgetspec, which alone judges it.
#[test]
fn report_follow_up_cycle_points() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = follow_up_cycle_figure(&budget).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-end[budget_commands_measure_directly]
// llmlint: ignore-end[tests_assert_real_behavior]

// llmlint: ignore-block[tests_assert_real_behavior] A report-only command entry point budgets.yaml selects, which reports nothing without ONEBUDGETSPEC_BUDGET_ID; `the_relation_batch_report_hands_over_the_recorded_figure_and_refuses_another_workload` below asserts what it hands over and refuses.
// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_visibility_reads, report_metadata_fields), and the task registering this one names that entry. It reads only the telemetry `relation_batch.rs` recorded during the crate's ordinary test run, refuses a recording of another workload, and hands the figure to onebudgetspec, which alone judges it.
#[test]
fn report_relation_batch_points() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = relation_batch_figure(&budget).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-end[budget_commands_measure_directly]
// llmlint: ignore-end[tests_assert_real_behavior]

// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_visibility_reads, report_metadata_fields), and the task registering this one names that entry. It reads only the telemetry `open_list.rs` recorded during the crate's ordinary test run, refuses a recording of another workload, and hands the figure to onebudgetspec, which alone judges it.
// llmlint: ignore-block[tests_assert_real_behavior] A report-only command entry point selected by budgets.yaml, as every `report_*` above is; the journey after it runs this executable through the entry and asserts success, refusal and whether a figure was written.
#[test]
fn report_open_list() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = open_list_figure(&budget).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-end[tests_assert_real_behavior]
// llmlint: ignore-end[budget_commands_measure_directly]

/// What `open_list.rs` recorded for `budget`, refused unless it is that journey's recording of
/// the listing — its phases in order, each a whole number of requests and of points — and its
/// figure the requests of every phase added up.
fn open_list_figure(budget: &str) -> Result<(f64, String), String> {
    let value = recorded(budget)?;
    if value["workload"].as_str() != Some(super::open_list::WORKLOAD) {
        return Err("the recording is not of the open-item listing's workload".into());
    }
    let phases = value["phases"].as_array().ok_or("missing the phases")?;
    let named: Vec<&str> = phases
        .iter()
        .map(|phase| phase["phase"].as_str().unwrap_or_default())
        .collect();
    if named != super::open_list::PHASES {
        return Err(format!(
            "the recording's phases are {named:?}, not the listing's {:?}",
            super::open_list::PHASES
        ));
    }
    let mut total = 0_u64;
    for phase in phases {
        if phase["points"].as_u64().is_none() {
            return Err("a phase without a whole number of points".into());
        }
        total += phase["requests"]
            .as_u64()
            .ok_or("a phase without a whole number of requests")?;
    }
    let figure = value["value"]
        .as_u64()
        .ok_or("missing whole-number figure")?;
    if figure != total {
        return Err(format!(
            "the figure {figure} is not the requests of every phase, {total}"
        ));
    }
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    let figure = u32::try_from(figure).map_err(|_| "figure out of range")?;
    Ok((f64::from(figure), detail))
}

#[test]
fn the_open_list_report_hands_over_the_recorded_figure_and_refuses_another_workload() {
    use onetaskgraph_e2e_support::common::Sandbox;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("open-list");
    let budget = super::open_list::BUDGET;
    let run = |recorded: Option<Value>| {
        let path = onetaskgraph_e2e_support::telemetry::file_in(&directory, budget);
        let _ = std::fs::remove_file(&path);
        if let Some(recorded) = recorded {
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(&path, recorded.to_string()).unwrap();
        }
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["budget_runner::report_open_list", "--exact", "--nocapture"])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", budget)
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        (output, std::fs::read_to_string(&result).ok())
    };
    let phase = |name: &str, requests: u64| json!({"phase": name, "requests": requests, "points": 2 * requests});
    let valid = json!({"budget": budget, "value": 6,
        "workload": super::open_list::WORKLOAD, "detail": "item pages 6 requests",
        "phases": super::open_list::PHASES.iter().enumerate()
            .map(|(at, name)| phase(name, if at == 0 { 6 } else { 0 })).collect::<Vec<_>>()});
    let (output, result) = run(Some(valid.clone()));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let handed: Value = serde_json::from_str(&result.expect("a figure")).unwrap();
    assert_eq!(handed["value"], 6.0, "{handed}");
    let mut other = valid.clone();
    other["workload"] = json!("another workload");
    let mut misadded = valid.clone();
    misadded["value"] = json!(5);
    let mut reordered = valid;
    reordered["phases"].as_array_mut().unwrap().swap(0, 1);
    for (recorded, message) in [
        (None, "no telemetry"),
        (Some(other), "not of the open-item listing's workload"),
        (Some(misadded), "is not the requests of every phase"),
        (Some(reordered), "not the listing's"),
    ] {
        let (output, result) = run(recorded);
        assert!(!output.status.success());
        assert!(result.is_none(), "{message}: a figure was written");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{message}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// The budget `titled_documents.rs` records, and the workload the budget states.
const PLAN_DOCUMENT_READS: (&str, &str) = (
    "github-plan-document-read-requests",
    "one plan of 8 tasks and 4 documents on a board holding 2,000 other items; one listing and \
     one look-up by origin, each a fresh process",
);

/// Save what `reads` sent as that budget's telemetry, and no judgement of it.
pub(super) fn record_plan_document_reads(
    reads: &onetaskgraph_e2e_support::titled_documents::DocumentReads,
) {
    let (budget, workload) = PLAN_DOCUMENT_READS;
    let directory = directory();
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        onetaskgraph_e2e_support::telemetry::file_in(&directory, budget),
        reads
            .recording(budget, workload, |query| {
                super::plan_copy::operation_name(query).to_owned()
            })
            .to_string(),
    )
    .unwrap();
}

// llmlint: ignore-block[tests_assert_real_behavior] A report-only command entry point budgets.yaml selects, which reports nothing without ONEBUDGETSPEC_BUDGET_ID; `the_plan_document_reads_report_hands_over_the_recorded_figure_and_refuses_another_workload` below asserts what it hands over and refuses.
// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_open_list, report_project_copy_back_requests), and the task registering this one names this entry. It reads only the telemetry `titled_documents.rs` recorded during the crate's ordinary test run, refuses a recording of another workload, and hands the figure to onebudgetspec, which alone judges it.
#[test]
fn report_plan_document_reads() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = recorded(&budget)
        .and_then(|recording| {
            onetaskgraph_e2e_support::titled_documents::recorded_reads(
                &recording,
                PLAN_DOCUMENT_READS.1,
            )
        })
        .unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-end[budget_commands_measure_directly]
// llmlint: ignore-end[tests_assert_real_behavior]

#[test]
fn the_plan_document_reads_report_hands_over_the_recorded_figure_and_refuses_another_workload() {
    use onetaskgraph_e2e_support::common::Sandbox;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("plan-document-reads");
    let (budget, workload) = PLAN_DOCUMENT_READS;
    let run = |recorded: &Value| {
        std::fs::write(
            onetaskgraph_e2e_support::telemetry::file_in(&directory, budget),
            recorded.to_string(),
        )
        .unwrap();
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "budget_runner::report_plan_document_reads",
                "--exact",
                "--nocapture",
            ])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", budget)
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        (output, std::fs::read_to_string(&result).ok())
    };
    let (valid, refused) =
        onetaskgraph_e2e_support::titled_documents::malformed_reads(budget, workload);
    let (output, result) = run(&valid);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let handed: Value = serde_json::from_str(&result.expect("a figure")).unwrap();
    assert_eq!(handed["value"], 3.0, "{handed}");
    for (recording, message) in refused {
        let (output, result) = run(&recording);
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(!output.status.success(), "{message}");
        assert!(result.is_none(), "{message}: a figure was written");
        assert!(said.contains(message), "{message}: {said}");
    }
}

// llmlint: ignore-block[tests_assert_real_behavior] A report-only command entry point budgets.yaml selects, which reports nothing without ONEBUDGETSPEC_BUDGET_ID; `the_listing_and_copy_reports_hand_over_their_figures_and_refuse_another_recording` below asserts what it hands over and refuses.
// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_visibility_reads, report_metadata_fields), and the task registering this one names this entry. It reads only the telemetry `unscoped_list.rs` recorded during the crate's ordinary test run, refuses a recording of another workload, and hands the figure to onebudgetspec, which alone judges it.
#[test]
fn report_unscoped_list() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = unscoped_list_figure(&budget).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-end[budget_commands_measure_directly]
// llmlint: ignore-end[tests_assert_real_behavior]

/// What `unscoped_list.rs` recorded for `budget`, refused unless it is that journey's recording of
/// the two listings — each its own seconds and its phases' recorded milliseconds added up — and
/// its figure the slower of the two.
fn unscoped_list_figure(budget: &str) -> Result<(f64, String), String> {
    let value = recorded(budget)?;
    if value["workload"].as_str() != Some(super::unscoped_list::WORKLOAD) {
        return Err("the recording is not of the unscoped listings' workload".into());
    }
    let commands = value["commands"].as_array().ok_or("missing the commands")?;
    let named: Vec<&str> = commands
        .iter()
        .map(|command| command["command"].as_str().unwrap_or_default())
        .collect();
    if named != ["document list", "project list"] {
        return Err(format!("the recording's commands are {named:?}"));
    }
    let mut slowest: f64 = 0.0;
    for command in commands {
        let own = command["own_seconds"]
            .as_f64()
            .filter(|own| own.is_finite() && *own > 0.0)
            .ok_or("a command without seconds of its own")?;
        let mut waited = 0;
        for phase in command["phases"].as_array().ok_or("missing the phases")? {
            if phase["requests"].as_u64().is_none_or(|sent| sent == 0) {
                return Err("a phase without a request".into());
            }
            waited += phase["millis"]
                .as_u64()
                .ok_or("a phase without a whole number of milliseconds")?;
        }
        let seconds = own + waited as f64 / 1_000.0;
        if command["seconds"]
            .as_f64()
            .is_none_or(|recorded| (recorded - seconds).abs() > 1e-6)
        {
            return Err("a command's seconds are not its own and its phases' added up".into());
        }
        slowest = slowest.max(seconds);
    }
    let figure = value["value"].as_f64().ok_or("missing figure")?;
    if (figure - slowest).abs() > 1e-6 {
        return Err(format!(
            "the figure {figure} is not the slower command's, {slowest}"
        ));
    }
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    Ok((figure, detail))
}

// llmlint: ignore-block[tests_assert_real_behavior] A report-only command entry point budgets.yaml selects, which reports nothing without ONEBUDGETSPEC_BUDGET_ID; `the_listing_and_copy_reports_hand_over_their_figures_and_refuse_another_recording` below asserts what it hands over and refuses.
// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_visibility_reads, report_metadata_fields), and the task registering this one names this entry. It reads only the telemetry `copy_repositories.rs` recorded during the crate's ordinary test run, refuses a recording of another workload, and hands the figure to onebudgetspec, which alone judges it.
#[test]
fn report_copy_many_repositories() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) =
        copy_many_repositories_figure(&budget).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-end[budget_commands_measure_directly]
// llmlint: ignore-end[tests_assert_real_behavior]

/// What `copy_repositories.rs` recorded for `budget`, refused unless it is that journey's
/// recording of the copy, naming each request its figure counts.
fn copy_many_repositories_figure(budget: &str) -> Result<(f64, String), String> {
    let value = recorded(budget)?;
    if value["workload"].as_str() != Some(super::copy_repositories::WORKLOAD)
        || value["tasks"].as_u64() != Some(super::copy_repositories::TASKS as u64)
    {
        return Err("the recording is not of the many-repository copy's workload".into());
    }
    let requests = value["requests"]
        .as_array()
        .filter(|requests| requests.iter().all(Value::is_string))
        .ok_or("missing the name of each request")?;
    let figure = value["value"]
        .as_u64()
        .ok_or("missing whole-number figure")?;
    if figure != requests.len() as u64 {
        return Err(format!(
            "the figure {figure} is not the {} requests named",
            requests.len()
        ));
    }
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    let figure = u32::try_from(figure).map_err(|_| "figure out of range")?;
    Ok((f64::from(figure), detail))
}

#[test]
fn the_listing_and_copy_reports_hand_over_their_figures_and_refuse_another_recording() {
    use onetaskgraph_e2e_support::common::Sandbox;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("unscoped-and-repositories");
    let run = |entry: &str, budget: &str, recorded: Option<&Value>| {
        let path = onetaskgraph_e2e_support::telemetry::file_in(&directory, budget);
        let _ = std::fs::remove_file(&path);
        if let Some(recorded) = recorded {
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(&path, recorded.to_string()).unwrap();
        }
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([entry, "--exact", "--nocapture"])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", budget)
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        (output, std::fs::read_to_string(&result).ok())
    };
    let command = |name: &str, millis: u64| {
        json!({"command": name, "own_seconds": 0.5, "seconds": 0.5 + millis as f64 / 1_000.0,
               "phases": [{"phase": "first page", "requests": 1, "points": 1, "millis": millis}]})
    };
    let listing = json!({"budget": super::unscoped_list::BUDGET, "value": 9.5,
        "workload": super::unscoped_list::WORKLOAD, "detail": "two listings",
        "commands": [command("document list", 4_000), command("project list", 9_000)]});
    let copy = json!({"budget": super::copy_repositories::BUDGET, "value": 2,
        "workload": super::copy_repositories::WORKLOAD, "detail": "two requests",
        "tasks": super::copy_repositories::TASKS, "requests": ["reading", "creating"]});
    let bent = |whole: &Value, at: &str, value: Value| {
        let mut bent = whole.clone();
        *bent.pointer_mut(at).expect("a member") = value;
        bent
    };
    for (entry, budget, valid, figure, refused) in [
        (
            "budget_runner::report_unscoped_list",
            super::unscoped_list::BUDGET,
            &listing,
            9.5,
            vec![
                (
                    bent(&listing, "/workload", json!("another")),
                    "listings' workload",
                ),
                (
                    bent(&listing, "/value", json!(4.5)),
                    "is not the slower command's",
                ),
                (
                    bent(&listing, "/commands/0/phases/0/millis", json!(1)),
                    "added up",
                ),
                (
                    bent(&listing, "/commands/0/command", json!("task list")),
                    "the recording's commands",
                ),
            ],
        ),
        (
            "budget_runner::report_copy_many_repositories",
            super::copy_repositories::BUDGET,
            &copy,
            2.0,
            vec![
                (
                    bent(&copy, "/workload", json!("another")),
                    "copy's workload",
                ),
                (bent(&copy, "/tasks", json!(1)), "copy's workload"),
                (bent(&copy, "/value", json!(1)), "requests named"),
            ],
        ),
    ] {
        let (output, result) = run(entry, budget, Some(valid));
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let handed: Value = serde_json::from_str(&result.expect("a figure")).unwrap();
        assert_eq!(handed["value"], figure, "{handed}");
        let absent = (None, "no telemetry");
        for (recorded, message) in
            std::iter::once(absent).chain(refused.iter().map(|(bent, why)| (Some(bent), *why)))
        {
            let (output, result) = run(entry, budget, recorded);
            let said = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success() && result.is_none(), "{message}");
            assert!(said.contains(message), "{message}: {said}");
        }
    }
}

// llmlint: ignore-block[tests_assert_real_behavior] A report-only command entry point budgets.yaml selects, which reports nothing without ONEBUDGETSPEC_BUDGET_ID; `the_project_copy_back_report_hands_over_the_recorded_figure_and_refuses_another_workload` below asserts what it hands over and refuses.
// llmlint: ignore-block[budget_commands_measure_directly] Every budget of this crate selects its own report-only entry here, the harness-runner convention it landed with (report_visibility_reads, report_metadata_fields), and the task registering this one names that pattern. It reads only the telemetry `copy_back_cost.rs` recorded during the crate's ordinary test run, refuses a recording of another workload, and hands the figure to onebudgetspec, which alone judges it.
#[test]
fn report_project_copy_back_requests() {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = project_copy_back_figure(&budget).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}
// llmlint: ignore-end[budget_commands_measure_directly]
// llmlint: ignore-end[tests_assert_real_behavior]

/// What `copy_back_cost.rs` recorded for `budget`, refused unless it is that journey's recording
/// of the copy back — its two scenarios in order, each of the measured plan's tasks and a whole
/// number of requests — and its figure the larger of their request counts.
fn project_copy_back_figure(budget: &str) -> Result<(f64, String), String> {
    let value = recorded(budget)?;
    if value["workload"].as_str() != Some(super::copy_back_cost::WORKLOAD) {
        return Err("the recording is not of the copy back's workload".into());
    }
    let scenarios = value["scenarios"]
        .as_array()
        .ok_or("missing the scenarios")?;
    let named: Vec<&str> = scenarios
        .iter()
        .map(|scenario| scenario["scenario"].as_str().unwrap_or_default())
        .collect();
    if named != super::copy_back_cost::SCENARIOS {
        return Err(format!(
            "the recording's scenarios are {named:?}, not the copy back's {:?}",
            super::copy_back_cost::SCENARIOS
        ));
    }
    let mut largest = 0_u64;
    for scenario in scenarios {
        if scenario["tasks"].as_u64() != Some(super::copy_back_cost::TASKS as u64) {
            return Err("a scenario of another plan".into());
        }
        largest = largest.max(
            scenario["requests"]
                .as_u64()
                .ok_or("a scenario without a whole number of requests")?,
        );
    }
    let figure = value["value"]
        .as_u64()
        .ok_or("missing whole-number figure")?;
    if figure != largest {
        return Err(format!(
            "the figure {figure} is not the scenarios' larger request count, {largest}"
        ));
    }
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    let figure = u32::try_from(figure).map_err(|_| "figure out of range")?;
    Ok((f64::from(figure), detail))
}

#[test]
fn the_project_copy_back_report_hands_over_the_recorded_figure_and_refuses_another_workload() {
    use onetaskgraph_e2e_support::common::Sandbox;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("project-copy-back");
    let budget = super::copy_back_cost::BUDGET;
    let run = |recorded: Option<Value>| {
        let path = onetaskgraph_e2e_support::telemetry::file_in(&directory, budget);
        let _ = std::fs::remove_file(&path);
        if let Some(recorded) = recorded {
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(&path, recorded.to_string()).unwrap();
        }
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "budget_runner::report_project_copy_back_requests",
                "--exact",
                "--nocapture",
            ])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", budget)
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        (output, std::fs::read_to_string(&result).ok())
    };
    let scenario = |name: &str, requests: u64| json!({"scenario": name, "tasks": super::copy_back_cost::TASKS, "requests": requests});
    let valid = json!({"budget": budget, "value": 6,
        "workload": super::copy_back_cost::WORKLOAD, "detail": "6 requests",
        "scenarios": [scenario("warm", 5), scenario("cold", 6)]});
    let (output, result) = run(Some(valid.clone()));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let handed: Value = serde_json::from_str(&result.expect("a figure")).unwrap();
    assert_eq!(handed["value"], 6.0, "{handed}");
    let mut other = valid.clone();
    other["workload"] = json!("another workload");
    let mut smaller = valid.clone();
    smaller["value"] = json!(5);
    let mut reordered = valid.clone();
    reordered["scenarios"].as_array_mut().unwrap().swap(0, 1);
    let mut fewer = valid;
    fewer["scenarios"][0]["tasks"] = json!(3);
    for (recorded, message) in [
        (None, "no telemetry"),
        (Some(other), "not of the copy back's workload"),
        (Some(smaller), "is not the scenarios' larger request count"),
        (Some(reordered), "not the copy back's"),
        (Some(fewer), "a scenario of another plan"),
    ] {
        let (output, result) = run(recorded);
        assert!(!output.status.success());
        assert!(result.is_none(), "{message}: a figure was written");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{message}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// What `relation_batch.rs` recorded for `budget`, refused unless it is that journey's recording
/// of the whole batch — its six calls in order, each a whole number of requests and of points —
/// and its figure the points of every call added up.
fn relation_batch_figure(budget: &str) -> Result<(f64, String), String> {
    let value = recorded(budget)?;
    if value["workload"].as_str() != Some(super::relation_batch::WORKLOAD) {
        return Err("the recording is not of the relation batch's workload".into());
    }
    let calls = value["calls"].as_array().ok_or("missing the calls")?;
    let named: Vec<&str> = calls
        .iter()
        .map(|call| call["call"].as_str().unwrap_or_default())
        .collect();
    if named != super::relation_batch::CALLS {
        return Err(format!(
            "the recording's calls are {named:?}, not the batch's {:?}",
            super::relation_batch::CALLS
        ));
    }
    let mut total = 0_u64;
    for call in calls {
        if call["requests"].as_u64().is_none() {
            return Err("a call without a whole number of requests".into());
        }
        total += call["points"]
            .as_u64()
            .ok_or("a call without a whole number of points")?;
    }
    let figure = value["value"]
        .as_u64()
        .ok_or("missing whole-number figure")?;
    if figure != total {
        return Err(format!(
            "the figure {figure} is not the points of every call, {total}"
        ));
    }
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    let figure = u32::try_from(figure).map_err(|_| "figure out of range")?;
    Ok((f64::from(figure), detail))
}

#[test]
fn the_relation_batch_report_hands_over_the_recorded_figure_and_refuses_another_workload() {
    use onetaskgraph_e2e_support::common::Sandbox;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("relation-batch");
    let budget = super::relation_batch::BUDGET;
    let run = |recorded: Option<Value>| {
        let path = onetaskgraph_e2e_support::telemetry::file_in(&directory, budget);
        let _ = std::fs::remove_file(&path);
        if let Some(recorded) = recorded {
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(&path, recorded.to_string()).unwrap();
        }
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "budget_runner::report_relation_batch_points",
                "--exact",
                "--nocapture",
            ])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", budget)
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        (output, std::fs::read_to_string(&result).ok())
    };
    let call =
        |name: &str, points: u64| json!({"call": name, "requests": points, "points": points});
    let valid = json!({"budget": budget, "value": 6,
        "workload": super::relation_batch::WORKLOAD, "detail": "6 points",
        "calls": super::relation_batch::CALLS.iter().map(|name| call(name, 1)).collect::<Vec<_>>()});
    let (output, result) = run(Some(valid.clone()));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let handed: Value = serde_json::from_str(&result.expect("a figure")).unwrap();
    assert_eq!(handed["value"], 6.0, "{handed}");
    let mut other = valid.clone();
    other["workload"] = json!("another workload");
    let mut misadded = valid.clone();
    misadded["value"] = json!(7);
    let mut reordered = valid;
    reordered["calls"].as_array_mut().unwrap().swap(0, 1);
    for (recorded, message) in [
        (None, "no telemetry"),
        (Some(other), "not of the relation batch's workload"),
        (Some(misadded), "is not the points of every call"),
        (Some(reordered), "not the batch's"),
    ] {
        let (output, result) = run(recorded);
        assert!(!output.status.success());
        assert!(result.is_none(), "{message}: a figure was written");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{message}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// What `follow_up_cycle.rs` recorded for `budget`, refused unless it is that journey's recording
/// of the whole cycle — its four phases in order, each call a whole number of requests and of
/// points — and its figure the points of every call added up.
fn follow_up_cycle_figure(budget: &str) -> Result<(f64, String), String> {
    let value = recorded(budget)?;
    if value["workload"].as_str() != Some(super::follow_up_cycle::WORKLOAD) {
        return Err("the recording is not of the follow-up cycle's workload".into());
    }
    let phases = value["phases"].as_array().ok_or("missing the phases")?;
    let named: Vec<&str> = phases
        .iter()
        .map(|phase| phase["phase"].as_str().unwrap_or_default())
        .collect();
    if named != super::follow_up_cycle::PHASES {
        return Err(format!(
            "the recording's phases are {named:?}, not the cycle's {:?}",
            super::follow_up_cycle::PHASES
        ));
    }
    let mut total = 0_u64;
    for phase in phases {
        for call in phase["calls"]
            .as_array()
            .ok_or("a phase without its calls")?
        {
            if call["requests"].as_u64().is_none() {
                return Err("a call without a whole number of requests".into());
            }
            total += call["points"]
                .as_u64()
                .ok_or("a call without a whole number of points")?;
        }
    }
    let figure = value["value"]
        .as_u64()
        .ok_or("missing whole-number figure")?;
    if figure != total {
        return Err(format!(
            "the figure {figure} is not the points of every call, {total}"
        ));
    }
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    let figure = u32::try_from(figure).map_err(|_| "figure out of range")?;
    Ok((f64::from(figure), detail))
}

#[test]
fn the_follow_up_cycle_report_hands_over_the_recorded_figure_and_refuses_another_workload() {
    use onetaskgraph_e2e_support::common::Sandbox;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("follow-up-cycle");
    let budget = super::follow_up_cycle::BUDGET;
    let run = |recorded: Option<Value>| {
        let path = onetaskgraph_e2e_support::telemetry::file_in(&directory, budget);
        let _ = std::fs::remove_file(&path);
        if let Some(recorded) = recorded {
            std::fs::write(&path, recorded.to_string()).unwrap();
        }
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "budget_runner::report_follow_up_cycle_points",
                "--exact",
                "--nocapture",
            ])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", budget)
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        (output, std::fs::read_to_string(&result).ok())
    };
    let call = |points: u64| json!({"call": "find", "requests": 1, "points": points});
    let valid = json!({"budget": budget, "value": 7,
        "workload": super::follow_up_cycle::WORKLOAD, "detail": "7 points",
        "phases": super::follow_up_cycle::PHASES.iter().enumerate()
            .map(|(at, phase)| json!({"phase": phase, "calls": [call(if at == 0 { 4 } else { 1 })]}))
            .collect::<Vec<_>>()});
    let with = |field: &str, value: Value| {
        let mut changed = valid.clone();
        changed[field] = value;
        Some(changed)
    };
    let mut reordered = valid.clone();
    reordered["phases"].as_array_mut().unwrap().swap(0, 1);
    let mut fractional = valid.clone();
    fractional["phases"][1]["calls"][0]["points"] = json!(1.5);
    for (recorded, message) in [
        (None, "no telemetry"),
        (
            with("workload", json!("another cycle")),
            "not of the follow-up cycle's workload",
        ),
        (Some(reordered), "not the cycle's"),
        (Some(fractional), "whole number of points"),
        (with("value", json!(6)), "not the points of every call"),
        (with("budget", json!("another-budget")), "different budget"),
    ] {
        let (output, written) = run(recorded);
        assert!(!output.status.success(), "accepted {message}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{message}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(written, None, "reported a figure over {message}");
    }
    let (output, written) = run(Some(valid));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let written: Value = serde_json::from_str(&written.expect("a result")).unwrap();
    assert_eq!(written["value"], 7.0, "{written}");
}

/// What `plan_copy.rs` recorded for `budget`, refused unless the recording states the plan, the
/// board size and the scenario the budget's workload names: its figure, and its detail.
fn plan_copy_figure(budget: &str) -> Result<(f64, String), String> {
    let value = recorded(budget)?;
    if value["plan"].as_str() != Some(super::plan_copy::WORKLOAD) {
        return Err("the recording is not of the generated 10-item plan".into());
    }
    if value["board"].as_u64() != Some(super::plan_copy::SMALL as u64) {
        return Err("the recording is not of a board of 2000 items".into());
    }
    if value["scenario"].as_str() != Some(plan_copy_scenario(budget)) {
        return Err(format!(
            "the recording is not of the {} scenario",
            plan_copy_scenario(budget)
        ));
    }
    // The seconds of the plan copied with its documents in one command are their own budgets,
    // beside the two commands the `github-plan-copy-*` budgets measure.
    let together = budget.starts_with("plan-copy-seconds-");
    if together && value["copy"].as_str() != Some(super::plan_copy::TOGETHER) {
        return Err(format!(
            "the recording is not of one `{}`",
            super::plan_copy::TOGETHER
        ));
    }
    let figure = value["value"]
        .as_f64()
        .filter(|value| value.is_finite() && *value >= 0.0)
        .ok_or("missing nonnegative figure")?;
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    Ok((figure, detail))
}

#[test]
fn the_plan_copy_report_hands_over_the_recorded_figure_and_refuses_another_workload() {
    use onetaskgraph_e2e_support::common::Sandbox;
    use serde_json::json;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("plan-copy");
    let run = |budget: &str, recorded: Option<Value>| {
        let path = onetaskgraph_e2e_support::telemetry::file_in(&directory, budget);
        let _ = std::fs::remove_file(&path);
        if let Some(recorded) = recorded {
            std::fs::write(&path, recorded.to_string()).unwrap();
        }
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["budget_runner::report_plan_copy", "--exact", "--nocapture"])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", budget)
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        (output, std::fs::read_to_string(&result).ok())
    };
    for (budget, scenario) in [
        ("github-plan-copy-seconds-unchanged", "unchanged"),
        ("github-plan-copy-points-changed", "changed"),
        ("github-plan-copy-content-creations", "first"),
        ("plan-copy-seconds-changed", "changed"),
    ] {
        let mut valid = json!({"budget": budget, "value": 5.25, "detail": "recorded",
            "plan": super::plan_copy::WORKLOAD, "board": super::plan_copy::SMALL,
            "scenario": scenario});
        if budget.starts_with("plan-copy-seconds-") {
            valid["copy"] = json!(super::plan_copy::TOGETHER);
        }
        let with = |field: &str, value: Value| {
            let mut changed = valid.clone();
            changed[field] = value;
            Some(changed)
        };
        let other = if scenario == "first" {
            "unchanged"
        } else {
            "first"
        };
        for (recorded, message) in [
            (None, "no telemetry"),
            (
                with("plan", json!("a 24-image bundle")),
                "not of the generated 10-item plan",
            ),
            (
                with("board", json!(super::plan_copy::LARGE)),
                "not of a board of 2000 items",
            ),
            (with("scenario", json!(other)), "scenario"),
            (with("budget", json!("another-budget")), "different budget"),
            (with("value", json!(-1.0)), "missing nonnegative figure"),
            (with("detail", json!(null)), "missing detail"),
            (
                if budget.starts_with("plan-copy-seconds-") {
                    with("copy", json!("project copy"))
                } else {
                    with("scenario", json!(other))
                },
                if budget.starts_with("plan-copy-seconds-") {
                    "is not of one"
                } else {
                    "scenario"
                },
            ),
        ] {
            let (output, written) = run(budget, recorded);
            assert!(!output.status.success(), "{budget}: accepted {message}");
            assert!(
                String::from_utf8_lossy(&output.stderr).contains(message),
                "{budget}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(written, None, "{budget}: reported a figure over {message}");
        }
        let (output, written) = run(budget, Some(valid));
        assert!(
            output.status.success(),
            "{budget}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let written: Value = serde_json::from_str(&written.expect("a figure")).unwrap();
        assert_eq!(written["value"], json!(5.25), "{budget}: {written}");
    }
}

/// The workload `metadata_fields.rs` records: one follow-up copied once and re-copied twice
/// unchanged, with a projected host and without one.
pub(super) const METADATA_FIELD_WORKLOAD: &str = "metadata-field-follow-up";

/// The 10x hour of follow-up filing the budget states: first copies and unchanged re-copies
/// over the hour, and in its peak minute, when two runs' copies land together.
const BURST_HOUR: (u64, u64) = (50, 100);
const BURST_MINUTE: (u64, u64) = (10, 20);

/// A well-formed recording broken one way at a time, each with the refusal it must meet:
/// another workload, a count that is missing or not a whole number, and re-copies that are
/// absent, not a list, or not the two the workload makes.
fn malformed_metadata_recordings(valid: Value) -> Vec<(Value, Result<f64, &'static str>)> {
    use serde_json::json;
    let with = |pointer: &str, value: Value| {
        let mut changed = valid.clone();
        *changed
            .pointer_mut(pointer)
            .expect("the recording has that member") = value;
        changed
    };
    vec![
        (
            with("/workload", json!("another-workload")),
            Err("workload does not match"),
        ),
        (
            with("/first/with/operations", Value::Null),
            Err("a first copy with the projection is missing a whole operations count"),
        ),
        (
            with("/first/without/requests", json!(5.5)),
            Err("a first copy without the projection is missing a whole requests count"),
        ),
        (
            with("/unchanged/with/0/points", json!("one")),
            Err("an unchanged re-copy with the projection is missing a whole points count"),
        ),
        (
            with("/unchanged/without", Value::Null),
            Err("two unchanged re-copies without the projection"),
        ),
        (
            with("/unchanged/with", json!({"operations": 0})),
            Err("two unchanged re-copies with the projection"),
        ),
        (
            with(
                "/unchanged/with",
                json!([{"operations": 0, "requests": 1, "points": 1}]),
            ),
            Err("two unchanged re-copies with the projection"),
        ),
    ]
}

/// One copy kind's spend as the telemetry records it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spent {
    operations: f64,
    requests: f64,
    points: f64,
}

fn spent(value: &Value, what: &str) -> Result<Spent, String> {
    let figure = |name: &str| {
        value[name]
            .as_u64()
            .map(|figure| figure as f64)
            .ok_or(format!("{what} is missing a whole {name} count"))
    };
    Ok(Spent {
        operations: figure("operations")?,
        requests: figure("requests")?,
        points: figure("points")?,
    })
}

/// The mean of the unchanged re-copies the telemetry records for one side.
fn unchanged(value: &Value, side: &str) -> Result<Spent, String> {
    let recopies = value["unchanged"][side]
        .as_array()
        .filter(|recopies| recopies.len() == 2)
        .ok_or(format!(
            "the workload records two unchanged re-copies {side} the projection"
        ))?;
    let each = recopies
        .iter()
        .map(|recopy| {
            spent(
                recopy,
                &format!("an unchanged re-copy {side} the projection"),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mean = |pick: fn(&Spent) -> f64| each.iter().map(pick).sum::<f64>() / each.len() as f64;
    Ok(Spent {
        operations: mean(|spent| spent.operations),
        requests: mean(|spent| spent.requests),
        points: mean(|spent| spent.points),
    })
}

/// The larger of the two shares of GitHub's content-creation allowance projecting one field
/// adds to the stated burst, in percent, and the breakdown it is reported with.
pub(super) fn metadata_field_share(budget: &str) -> Result<(f64, String), String> {
    let value = recorded(budget)?;
    if value["workload"].as_str() != Some(METADATA_FIELD_WORKLOAD) {
        return Err("workload does not match expected shape".into());
    }
    let first_with = spent(&value["first"]["with"], "a first copy with the projection")?;
    let first_without = spent(
        &value["first"]["without"],
        "a first copy without the projection",
    )?;
    let unchanged_with = unchanged(&value, "with")?;
    let unchanged_without = unchanged(&value, "without")?;
    for (kind, with, without) in [
        ("first copy", first_with, first_without),
        ("unchanged re-copy", unchanged_with, unchanged_without),
    ] {
        if with.requests != without.requests {
            return Err(format!(
                "a {kind} sends {} HTTP requests with the projection and {} without it; the \
                 projection must ride a request the copy already sends",
                with.requests, without.requests
            ));
        }
        if with.operations < without.operations {
            return Err(format!(
                "a {kind} records fewer operations with the projection"
            ));
        }
    }
    let added_first = first_with.operations - first_without.operations;
    let added_unchanged = unchanged_with.operations - unchanged_without.operations;
    let added = |(first, recopies): (u64, u64)| {
        first as f64 * added_first + recopies as f64 * added_unchanged
    };
    let minute_writes = added(BURST_MINUTE);
    let hour_writes = added(BURST_HOUR);
    let per_minute = onetaskgraph_github_projects::CONTENT_CREATION_PER_MINUTE as f64;
    let per_hour = onetaskgraph_github_projects::CONTENT_CREATION_PER_HOUR as f64;
    let minute_share = 100.0 * minute_writes / per_minute;
    let hour_share = 100.0 * hour_writes / per_hour;
    let row = |kind: &str, with: Spent, without: Spent| {
        format!(
            "{kind}: {} operations, {} requests, {} points with metadata_fields; {} \
             operations, {} requests, {} points without",
            with.operations,
            with.requests,
            with.points,
            without.operations,
            without.requests,
            without.points
        )
    };
    // Points are the primary GraphQL allowance's unit, which `GET /rate_limit` reports per
    // token; what projecting adds to it over the burst hour is reported beside the shares.
    let hour_points = BURST_HOUR.0 as f64 * (first_with.points - first_without.points)
        + BURST_HOUR.1 as f64 * (unchanged_with.points - unchanged_without.points);
    let detail = format!(
        "peak minute: {minute_writes} added writes of {per_minute} a minute = {minute_share}%; \
         hour: {hour_writes} added writes of {per_hour} an hour = {hour_share}%; hour: \
         {hour_points} added modelled primary points against the token's hourly GraphQL points \
         allowance; burst {} first copies and {} unchanged re-copies an hour, {} and {} in its \
         peak minute; {}; {}",
        BURST_HOUR.0,
        BURST_HOUR.1,
        BURST_MINUTE.0,
        BURST_MINUTE.1,
        row("first copy", first_with, first_without),
        row("unchanged re-copy", unchanged_with, unchanged_without),
    );
    Ok((minute_share.max(hour_share), detail))
}

#[test]
fn the_metadata_field_share_is_the_larger_of_the_minute_and_the_hour() {
    use onetaskgraph_e2e_support::common::Sandbox;
    use serde_json::json;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("metadata-telemetry");
    std::fs::create_dir_all(&directory).unwrap();
    let spent = |operations: u64, requests: u64| json!({"operations": operations, "requests": requests, "points": requests});
    let recorded = |first: (u64, u64), unchanged: (u64, u64), requests: (u64, u64)| {
        json!({"budget": "recorded-share", "detail": "observed",
               "workload": METADATA_FIELD_WORKLOAD,
               "first": {"with": spent(first.0, requests.0), "without": spent(first.1, 5)},
               "unchanged": {"with": [spent(unchanged.0, requests.1), spent(unchanged.0, requests.1)],
                             "without": [spent(unchanged.1, 1), spent(unchanged.1, 1)]}})
    };
    for (telemetry, expected) in [
        // One added write per first copy and none per re-copy: 10 / 80 against 50 / 500.
        (recorded((3, 2), (0, 0), (5, 1)), Ok(12.5)),
        // One per re-copy too: 30 / 80 against 150 / 500.
        (recorded((3, 2), (1, 0), (5, 1)), Ok(37.5)),
        (recorded((3, 2), (0, 0), (6, 1)), Err("must ride a request")),
        (recorded((3, 2), (0, 0), (5, 2)), Err("must ride a request")),
        (recorded((1, 2), (0, 0), (5, 1)), Err("fewer operations")),
    ]
    .into_iter()
    .chain(malformed_metadata_recordings(recorded(
        (3, 2),
        (0, 0),
        (5, 1),
    ))) {
        std::fs::write(
            onetaskgraph_e2e_support::telemetry::file_in(&directory, "recorded-share"),
            telemetry.to_string(),
        )
        .unwrap();
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "budget_runner::report_metadata_fields",
                "--exact",
                "--nocapture",
            ])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", "recorded-share")
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stderr);
        match expected {
            Ok(share) => {
                assert!(output.status.success(), "{said}");
                let reported: Value =
                    serde_json::from_str(&std::fs::read_to_string(&result).unwrap()).unwrap();
                assert_eq!(reported["value"].as_f64(), Some(share), "{reported}");
                let detail = reported["detail"].as_str().unwrap_or_default();
                for named in [
                    "peak minute",
                    "of 80 a minute",
                    "of 500 an hour",
                    "first copy",
                ] {
                    assert!(detail.contains(named), "{named}: {detail}");
                }
            }
            Err(message) => {
                assert!(!output.status.success(), "accepted: {message}");
                assert!(said.contains(message), "{message}: {said}");
                assert!(!result.exists());
            }
        }
    }
}

/// The budget the report command was selected for, or `None` for an ordinary test run.
fn selected() -> Option<String> {
    match std::env::var("ONEBUDGETSPEC_BUDGET_ID") {
        Ok(budget) => Some(budget),
        Err(std::env::VarError::NotPresent) => None,
        Err(error) => refuse(&error.to_string()),
    }
}

/// What `visibility_cost` recorded for `budget`, refused unless it is that journey's recording
/// of the mixed project copy (101 writes) followed by document copy (1 write), their reads adding up — by destination, and REST and
/// GraphQL apart — to the totals it states, and the figure the most reads any one destination
/// received in one copy.
fn read_visibility(budget: &str) -> Result<(f64, String), String> {
    visibility_of(&recorded(budget)?)
}

fn visibility_of(value: &Value) -> Result<(f64, String), String> {
    use super::visibility_cost::{WORKLOAD, WRITES};
    if value["workload"].as_str() != Some(WORKLOAD) || value["writes"].as_u64() != Some(WRITES) {
        return Err("workload does not match the mixed project copy (101 writes) then document copy (1 write)".into());
    }
    let figure = value["value"]
        .as_u64()
        .ok_or("missing whole-number figure")?;
    let copies = value["copies"]
        .as_array()
        .filter(|copies| !copies.is_empty())
        .ok_or("missing the copies' reads")?;
    if copies.len() != 2
        || copies[0]["copy"].as_str() != Some("project copy")
        || copies[1]["copy"].as_str() != Some("document copy")
    {
        return Err("expected project copy then document copy".into());
    }
    let count = |of: &Value, key: &str| of[key].as_u64().ok_or(format!("missing {key}"));
    let (mut total, mut rest, mut graphql, mut most) = (0_u64, 0_u64, 0_u64, 0_u64);
    let mut destinations = std::collections::BTreeSet::new();
    for (index, copy) in copies.iter().enumerate() {
        // Every entry is a whole count: one that is not is no breakdown at all, rather than an
        // entry left out of the sum.
        let by_destination = copy["by_destination"]
            .as_object()
            .ok_or("missing reads by destination")?;
        let reads = by_destination
            .values()
            .try_fold(0_u64, |total, value| total.checked_add(value.as_u64()?))
            .ok_or("the breakdown does not add up to the reads")?;
        if reads != count(copy, "reads")?
            || count(copy, "rest")?.checked_add(count(copy, "graphql")?) != Some(reads)
        {
            return Err("the breakdown does not add up to the reads".into());
        }
        if by_destination.keys().cloned().collect::<Vec<_>>()
            != super::visibility_cost::destinations(index == 0)
        {
            return Err("the copy does not name the workload's destinations".into());
        }
        if by_destination
            .values()
            .any(|value| value.as_u64() == Some(0))
        {
            return Err("a recorded destination was never read".into());
        }
        most = most.max(
            by_destination
                .values()
                .filter_map(Value::as_u64)
                .max()
                .unwrap_or(0),
        );
        destinations.extend(by_destination.keys().cloned());
        total = total
            .checked_add(reads)
            .ok_or("visibility read total overflow")?;
        rest = rest
            .checked_add(count(copy, "rest")?)
            .ok_or("REST read total overflow")?;
        graphql = graphql
            .checked_add(count(copy, "graphql")?)
            .ok_or("GraphQL read total overflow")?;
    }
    if figure != most {
        return Err("the figure is not the most reads of one destination in one copy".into());
    }
    if count(value, "total")? != total
        || count(value, "rest")? != rest
        || count(value, "graphql")? != graphql
        || count(value, "distinct")? != destinations.len() as u64
    {
        return Err("the totals do not add up to the copies' reads".into());
    }
    count(value, "other_rest")?;
    if !value["simulated_seconds"]
        .as_f64()
        .is_some_and(|seconds| seconds.is_finite() && seconds >= 0.0)
    {
        return Err("missing simulated seconds".into());
    }
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    let figure = u32::try_from(figure).map_err(|_| "figure out of range")?;
    Ok((f64::from(figure), detail))
}

/// What `status_complete` recorded for `budget`, refused unless it is that journey's recording
/// at its workload with both scales measured, each source's reads and writes adding up to that
/// scale's points, and the figure the 10x scale's.
fn read_landing_closure(budget: &str) -> Result<(f64, String), String> {
    landing_closure_of(&recorded(budget)?)
}

/// [`read_landing_closure`]'s judgement of one recording, `value`.
fn landing_closure_of(value: &Value) -> Result<(f64, String), String> {
    use super::status_complete::{SCALES, WORKLOAD};
    if value["workload"].as_str() != Some(WORKLOAD) {
        return Err("workload does not match one landing's closures over two boards".into());
    }
    let figure = value["value"]
        .as_u64()
        .ok_or("missing whole-number figure")?;
    for (scale, issues, board, second) in SCALES {
        let recorded = &value["scales"][scale];
        if recorded["issues"].as_u64() != Some(issues as u64)
            || recorded["board"].as_u64() != Some(board as u64)
            || recorded["second_board"].as_u64() != Some(second as u64)
        {
            return Err(format!(
                "the {scale} scale is not the workload the budget states"
            ));
        }
        let points = recorded["points"]
            .as_u64()
            .ok_or_else(|| format!("the {scale} scale carries no points"))?;
        let sources = recorded["sources"]
            .as_object()
            .filter(|sources| sources.len() == 2)
            .ok_or_else(|| format!("the {scale} scale does not break down two sources"))?;
        let mut sum = 0;
        for spent in sources.values() {
            for key in ["reads", "read_points", "writes", "write_points"] {
                spent[key]
                    .as_u64()
                    .ok_or_else(|| format!("the {scale} scale's {key} is not a count"))?;
            }
            sum += spent["read_points"].as_u64().unwrap_or(0)
                + spent["write_points"].as_u64().unwrap_or(0);
        }
        if sum != points {
            return Err(format!(
                "the {scale} breakdown does not add up to its points"
            ));
        }
        if scale == "10x" && points != figure {
            return Err("the figure is not the 10x scale's".into());
        }
    }
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    let figure = u32::try_from(figure).map_err(|_| "figure out of range")?;
    Ok((f64::from(figure), detail))
}

/// What `batched_find_cost` recorded, refused unless it is that journey's recording of the one
/// batched find the budget states — its board, its searches, their limits and pages — with its
/// phases adding up to the figure.
fn batched_find_of(value: &Value) -> Result<(f64, String), String> {
    use super::batched_find_cost::{ASKED_TWICE, HITS, ISSUES, OPEN, ORIGINS, WORKLOAD};
    if value["workload"].as_str() != Some(WORKLOAD) {
        return Err("workload does not match the batched find the budget states".into());
    }
    let recorded = &value["recorded"];
    let facts = [
        ("board_issues", ISSUES as u64),
        ("open_issues", OPEN as u64),
        ("searches", (HITS.len() + ASKED_TWICE.len()) as u64),
        ("distinct_texts", HITS.len() as u64),
        ("texts_sent", HITS.len() as u64),
        ("asked_twice", ASKED_TWICE.len() as u64),
        ("origin_lookups", ORIGINS as u64),
        ("kept_at_21", 643),
        ("page_size", 100),
        ("pages_of_the_250_search", 3),
        ("pages_of_every_other_search", 1),
    ];
    for (fact, expected) in facts {
        if recorded[fact].as_u64() != Some(expected) {
            return Err(format!(
                "the recording's {fact} is not the workload the budget states"
            ));
        }
    }
    if recorded["limits"] != serde_json::json!({"250": 1, "100": 1, "1": 1, "21": 74}) {
        return Err("the recording's limits are not the workload the budget states".into());
    }
    let figure = value["value"]
        .as_u64()
        .ok_or("missing whole-number figure")?;
    let phases = recorded["phases"]
        .as_object()
        .ok_or("the recording carries no phases")?;
    let mut sum = 0;
    for (phase, spent) in phases {
        sum += spent["points"]
            .as_u64()
            .ok_or_else(|| format!("the {phase} phase carries no points"))?;
        spent["requests"]
            .as_u64()
            .ok_or_else(|| format!("the {phase} phase carries no requests"))?;
    }
    if sum != figure {
        return Err("the phases do not add up to the figure".into());
    }
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    let figure = u32::try_from(figure).map_err(|_| "figure out of range")?;
    Ok((f64::from(figure), detail))
}

/// A recording `batched_find_of` accepts: the budget's workload, its phases adding up.
fn batched_find_recording() -> Value {
    use super::batched_find_cost::WORKLOAD;
    serde_json::json!({"workload": WORKLOAD, "value": 3, "detail": "3 points", "recorded": {
        "board_issues": 2138, "open_issues": 465, "searches": 77, "distinct_texts": 74,
        "texts_sent": 74, "asked_twice": 3, "origin_lookups": 10, "kept_at_21": 643,
        "page_size": 100, "pages_of_the_250_search": 3, "pages_of_every_other_search": 1,
        "limits": {"250": 1, "100": 1, "1": 1, "21": 74},
        "phases": {"search rounds": {"requests": 1, "points": 1},
                   "detail batches": {"requests": 2, "points": 2}}}})
}

#[test]
fn a_batched_find_recording_is_refused_unless_it_is_that_journeys_whole_measurement() {
    assert_eq!(
        batched_find_of(&batched_find_recording()),
        Ok((3.0, "3 points".to_owned()))
    );
    let bent = |bend: &dyn Fn(&mut Value)| {
        let mut recording = batched_find_recording();
        bend(&mut recording);
        batched_find_of(&recording).expect_err("a bent recording is refused")
    };
    for (bend, says) in [
        (
            Box::new(|value: &mut Value| value["workload"] = "another".into())
                as Box<dyn Fn(&mut Value)>,
            "workload does not match",
        ),
        (
            Box::new(|value: &mut Value| value["recorded"]["texts_sent"] = 77.into()),
            "the recording's texts_sent is not the workload",
        ),
        (
            Box::new(|value: &mut Value| value["recorded"]["pages_of_the_250_search"] = 13.into()),
            "the recording's pages_of_the_250_search is not the workload",
        ),
        (
            Box::new(|value: &mut Value| value["recorded"]["limits"]["21"] = 77.into()),
            "the recording's limits are not",
        ),
        (
            Box::new(|value: &mut Value| value["value"] = 2.into()),
            "the phases do not add up",
        ),
    ] {
        let refused = bent(&*bend);
        assert!(refused.contains(says), "{refused}");
    }
}

/// A recording `landing_closure_of` accepts: both scales at the workload the budget states, each
/// source spending one read point, the 10x scale's figure the recording's.
fn landing_closure_recording() -> Value {
    use super::status_complete::{SCALES, WORKLOAD};
    let mut scales = serde_json::Map::new();
    for (scale, issues, board, second) in SCALES {
        let spent = serde_json::json!({"reads":1,"read_points":1,"writes":0,"write_points":0});
        scales.insert(
            scale.to_owned(),
            serde_json::json!({"issues":issues,"board":board,"second_board":second,"points":2,
                               "sources":{"plans":spent,"followups":spent}}),
        );
    }
    serde_json::json!({"workload":WORKLOAD,"value":2,"scales":scales,"detail":"2 points"})
}

#[test]
fn a_landing_closure_recording_is_refused_unless_it_is_that_journeys_whole_measurement() {
    assert_eq!(
        landing_closure_of(&landing_closure_recording()),
        Ok((2.0, "2 points".to_owned()))
    );
    let bent = |bend: &dyn Fn(&mut Value)| {
        let mut recording = landing_closure_recording();
        bend(&mut recording);
        landing_closure_of(&recording).expect_err("a bent recording is refused")
    };
    for (bend, says) in [
        (
            Box::new(|value: &mut Value| value["workload"] = "another".into())
                as Box<dyn Fn(&mut Value)>,
            "workload does not match",
        ),
        (
            Box::new(|value: &mut Value| value["scales"]["1x"]["issues"] = 2.into()),
            "the 1x scale is not the workload the budget states",
        ),
        (
            Box::new(|value: &mut Value| {
                value["scales"]["10x"]["sources"]
                    .as_object_mut()
                    .unwrap()
                    .remove("plans");
            }),
            "the 10x scale does not break down two sources",
        ),
        (
            Box::new(|value: &mut Value| {
                value["scales"]["1x"]["sources"]["plans"]["write_points"] = "1".into();
            }),
            "the 1x scale's write_points is not a count",
        ),
        (
            Box::new(|value: &mut Value| value["scales"]["10x"]["points"] = 3.into()),
            "the 10x breakdown does not add up to its points",
        ),
        (
            Box::new(|value: &mut Value| value["value"] = 1.into()),
            "the figure is not the 10x scale's",
        ),
        (
            Box::new(|value: &mut Value| value["value"] = "2".into()),
            "missing whole-number figure",
        ),
        (
            Box::new(|value: &mut Value| {
                value.as_object_mut().unwrap().remove("detail");
            }),
            "missing detail",
        ),
    ] {
        let refused = bent(&*bend);
        assert!(refused.contains(says), "{refused} does not say {says}");
    }
}

#[test]
fn the_landing_closure_report_hands_over_the_recorded_figure_and_refuses_what_it_cannot_vouch_for()
{
    use onetaskgraph_e2e_support::common::Sandbox;
    use serde_json::json;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("landing-closure");
    let budget = super::status_complete::BUDGET;
    let mut valid = landing_closure_recording();
    valid["budget"] = json!(budget);
    let run = |recorded: Option<Value>| {
        let path = onetaskgraph_e2e_support::telemetry::file_in(&directory, budget);
        let _ = std::fs::remove_file(&path);
        if let Some(recorded) = recorded {
            std::fs::write(&path, recorded.to_string()).unwrap();
        }
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "budget_runner::report_landing_closure",
                "--exact",
                "--nocapture",
            ])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", budget)
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        let reported = std::fs::read_to_string(&result)
            .ok()
            .map(|text| serde_json::from_str::<Value>(&text).unwrap());
        (output, reported)
    };
    let mut foreign = valid.clone();
    foreign["budget"] = json!("visibility-reads-per-destination");
    let mut unbalanced = valid.clone();
    unbalanced["scales"]["10x"]["points"] = json!(3);
    for (recorded, message) in [
        (None, "no telemetry"),
        (Some(foreign), "telemetry belongs to a different budget"),
        (
            Some(unbalanced),
            "the 10x breakdown does not add up to its points",
        ),
    ] {
        let (output, reported) = run(recorded);
        assert!(!output.status.success(), "accepted: {message}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{message}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(reported.is_none(), "reported a figure over {message}");
    }
    let (output, reported) = run(Some(valid));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reported = reported.expect("a valid recording is reported");
    assert_eq!(reported["value"].as_f64(), Some(2.0), "{reported}");
    assert_eq!(reported["detail"], "2 points", "{reported}");
}

/// What `cache_budget` recorded for `budget`, refused unless it is that journey's recording at
/// its workload with every sequence measured in both modes, and its figure the largest
/// difference among them.
fn read_cache_points(budget: &str) -> Result<(f64, String), String> {
    use super::cache_budget::{KINDS, SCALES, WORKLOAD, sequences_of};
    let value = recorded(budget)?;
    if value["workload"].as_str() != Some(WORKLOAD) {
        return Err("workload does not match the board workload at 1x and 10x".into());
    }
    let figure = value["value"]
        .as_i64()
        .ok_or("missing whole-number figure")?;
    // A point count is a whole number of points spent, never negative, and small enough that
    // the difference of two cannot overflow.
    let difference = |measured: &Value, what: &str| -> Result<i64, String> {
        let points = |mode: &str| {
            measured[mode]["points"]
                .as_u64()
                .and_then(|points| i64::try_from(points).ok())
        };
        let (Some(on), Some(off)) = (points("on"), points("off")) else {
            return Err(format!(
                "{what} is not measured in both modes as whole point counts"
            ));
        };
        on.checked_sub(off)
            .ok_or_else(|| format!("{what}'s point counts are out of range"))
    };
    let mut largest = i64::MIN;
    for (scale, _) in SCALES {
        let at = &value["scales"][scale];
        for kind in KINDS {
            for sequence in sequences_of(kind) {
                largest = largest.max(difference(
                    &at["kinds"][kind][sequence],
                    &format!("{scale} {kind} {sequence}"),
                )?);
            }
        }
        largest = largest.max(difference(&at["total"], &format!("the {scale} total"))?);
    }
    if largest != figure {
        return Err("the figure is not the largest difference the recording holds".into());
    }
    let detail = value["detail"].as_str().ok_or("missing detail")?.to_owned();
    let figure = i32::try_from(figure).map_err(|_| "the figure is out of range")?;
    Ok((f64::from(figure), detail))
}

fn report_expected(expected: Workload) {
    let Some(budget) = selected() else {
        return;
    };
    let (value, detail) = read(&budget, expected).unwrap_or_else(|error| refuse(&error));
    hand_over(value, &detail);
}

/// Hand one figure and its detail to onebudgetspec, failing the command when no figure was
/// written.
fn hand_over(value: f64, detail: &str) {
    // llmlint: ignore[budget_commands_measure_directly] An explicitly selected standalone report command must fail when report returns false (no destination), rather than claim success without a figure. This checks its exit-status contract only; onebudgetspec alone validates the result file and judges the figure against its threshold.
    match onebudgetspec_core::report(value, Some(detail)) {
        Ok(true) => (),
        Ok(false) => {
            refuse("no budget figure written: ONEBUDGETSPEC_RESULT must name a destination")
        }
        Err(error) => refuse(&error.to_string()),
    }
}
fn refuse(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1)
}

#[test]
fn the_real_report_boundary_refuses_invalid_telemetry_without_a_figure() {
    use onetaskgraph_e2e_support::common::Sandbox;
    use serde_json::json;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("telemetry");
    std::fs::create_dir_all(&directory).unwrap();
    let path = onetaskgraph_e2e_support::telemetry::file_in(&directory, "recorded-assets");
    let valid = json!({"budget":"recorded-assets","value":1,"detail":"ordinary-test telemetry","workload":"single","repetitions":1,"images":[vec![480000;24]]});
    let mut cases = vec![
        (None, "recorded-assets", "no telemetry"),
        (Some("not json".into()), "recorded-assets", "expected"),
        (Some(valid.to_string()), "../escape", "invalid budget id"),
    ];
    for (field, value, message) in [
        ("budget", json!("other-budget"), "different budget"),
        ("value", json!(-1), "nonnegative figure"),
        ("value", json!("invalid"), "nonnegative figure"),
        ("detail", json!(null), "missing detail"),
        (
            "workload",
            json!("unknown"),
            "workload does not match expected shape",
        ),
        (
            "workload",
            json!("new"),
            "workload does not match expected shape",
        ),
        ("workload", json!(null), "missing workload"),
        ("repetitions", json!(3), "repetition count differs"),
        ("images", json!(null), "missing image telemetry"),
        ("images", json!([]), "record count differs"),
        ("images", json!([null]), "not an array"),
        ("images", json!([vec![480000; 23]]), "image count differs"),
        ("images", json!([vec![100000; 24]]), "image size differs"),
        ("images", json!([vec![500001; 24]]), "image size differs"),
    ] {
        let mut invalid = valid.clone();
        invalid[field] = value;
        cases.push((Some(invalid.to_string()), "recorded-assets", message));
    }
    let mut foreign_workload = valid.clone();
    foreign_workload["workload"] = json!("new");
    foreign_workload["images"] = json!([vec![480000; 6], vec![480000; 2]]);
    cases.push((
        Some(foreign_workload.to_string()),
        "recorded-assets",
        "workload does not match expected shape",
    ));
    let mut no_large = valid.clone();
    no_large["budget"] = json!("recorded-new-assets");
    no_large["workload"] = json!("new");
    no_large["images"] = json!([vec![100000; 6], vec![100000; 2]]);
    cases.push((
        Some(no_large.to_string()),
        "recorded-new-assets",
        "lacks a screenshot",
    ));
    for (recorded, budget, message) in cases {
        let _ = std::fs::remove_file(&path);
        if let Some(recorded) = recorded {
            std::fs::write(
                if budget == "../escape" {
                    path.clone()
                } else {
                    onetaskgraph_e2e_support::telemetry::file_in(&directory, budget)
                },
                recorded,
            )
            .unwrap();
        }
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                if budget == "recorded-new-assets" {
                    "budget_runner::report_new"
                } else {
                    "budget_runner::report_single"
                },
                "--exact",
                "--nocapture",
            ])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", budget)
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        assert!(
            !output.status.success(),
            "accepted invalid telemetry: {message}"
        );
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!result.exists(), "reported over an invalid workload");
    }
    std::fs::write(&path, valid.to_string()).unwrap();
    for destination in [None, Some("")] {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args(["budget_runner::report_single", "--exact", "--nocapture"])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", "recorded-assets")
            .env_remove("ONEBUDGETSPEC_RESULT");
        if let Some(destination) = destination {
            command.env("ONEBUDGETSPEC_RESULT", destination);
        }
        let output = command.output().unwrap();
        assert!(
            !output.status.success(),
            "accepted a missing result destination"
        );
        assert!(String::from_utf8_lossy(&output.stderr).contains("no budget figure written"));
    }
    let result = directory.join("result.json");
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["budget_runner::report_single", "--exact", "--nocapture"])
        .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
        .env("ONEBUDGETSPEC_BUDGET_ID", "recorded-assets")
        .env("ONEBUDGETSPEC_RESULT", &result)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(result.is_file());
}

#[test]
fn nx_tracks_the_reporter_telemetry_directory() {
    let project: Value = serde_json::from_str(include_str!("../../project.json")).unwrap();
    let actual = directory();
    let suffix = "telemetry/onetaskgraph-github-projects-e2e";
    assert!(actual.ends_with(suffix));
    assert_eq!(
        project["targets"]["test"]["outputs"][0],
        format!("{{workspaceRoot}}/target/debug/{suffix}/*.json")
    );
    assert!(
        project["targets"]["budgets"]["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|input| input["dependentTasksOutputFiles"] == format!("**/{suffix}/*.json")),
        "the budget target must hash its reporter's telemetry files"
    );
}

#[test]
fn refusal_report_rejects_fractional_and_impossible_counts() {
    use onetaskgraph_e2e_support::common::Sandbox;
    use serde_json::json;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("counts");
    std::fs::create_dir_all(&directory).unwrap();
    for (figure, accepted) in [(0.5, false), (4.0, false), (3.0, true)] {
        let recorded = json!({"budget":"recorded-count","value":figure,"detail":"observed refusals","workload":"concurrent","repetitions":1,"images":[vec![480000;24],vec![480000;24],vec![480000;24]]});
        std::fs::write(
            onetaskgraph_e2e_support::telemetry::file_in(&directory, "recorded-count"),
            recorded.to_string(),
        )
        .unwrap();
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "budget_runner::report_concurrent_refusals",
                "--exact",
                "--nocapture",
            ])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", "recorded-count")
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        assert_eq!(
            output.status.success(),
            accepted,
            "figure {figure}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(result.exists(), accepted);
        if !accepted {
            assert!(String::from_utf8_lossy(&output.stderr).contains("refusal count"));
        }
    }
}

#[test]
fn the_visibility_report_refuses_a_missing_or_foreign_recording_without_a_figure() {
    use onetaskgraph_e2e_support::common::Sandbox;
    use serde_json::json;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("visibility");
    let budget = super::visibility_cost::BUDGET;
    let counts = |project| {
        super::visibility_cost::destinations(project)
            .into_iter()
            .map(|destination| (destination, json!(1)))
            .collect::<serde_json::Map<_, _>>()
    };
    let valid = json!({"budget":budget,"value":1,"detail":"recorded",
        "workload":super::visibility_cost::WORKLOAD,"writes":102,"total":14,"distinct":12,
        "rest":12,"graphql":2,"other_rest":0,"simulated_seconds":5.32,
        "copies":[{"copy":"project copy","reads":12,"rest":11,"graphql":1,"other_rest":0,
                   "by_destination":counts(true)},
                  {"copy":"document copy","reads":2,"rest":1,"graphql":1,"other_rest":0,
                   "by_destination":counts(false)}]});
    let run = |recorded: Option<Value>| {
        let path = onetaskgraph_e2e_support::telemetry::file_in(&directory, budget);
        let _ = std::fs::remove_file(&path);
        if let Some(recorded) = recorded {
            std::fs::write(&path, recorded.to_string()).unwrap();
        }
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "budget_runner::report_visibility_reads",
                "--exact",
                "--nocapture",
            ])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", budget)
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        (output, result.exists())
    };
    let mut single = valid.clone();
    single["copies"].as_array_mut().unwrap().truncate(1);
    single["total"] = json!(12);
    single["rest"] = json!(11);
    single["graphql"] = json!(1);
    let mut foreign = valid.clone();
    foreign["workload"] = json!("plan-copy-1-project-100-tasks-1-document");
    let mut fewer = valid.clone();
    fewer["writes"] = json!(12);
    let mut unbalanced = valid.clone();
    unbalanced["copies"][0]["rest"] = json!(1);
    // An entry that is no count, beside entries that still add up to the reads on their own.
    let mut uncounted = valid.clone();
    uncounted["copies"][0]["by_destination"]["note"] = json!("extra");
    let mut understated = valid.clone();
    understated["value"] = json!(0);
    let mut miscounted = valid.clone();
    miscounted["distinct"] = json!(13);
    let with = |field: &str, value: Value| {
        let mut changed = valid.clone();
        changed[field] = value;
        Some(changed)
    };
    // A figure past what one budget can report, its breakdown made to add up so the range is
    // what refuses it.
    let mut huge = valid.clone();
    let big = u64::from(u32::MAX) + 1;
    huge["value"] = json!(big);
    huge["total"] = json!(big + 13);
    huge["rest"] = json!(12);
    huge["graphql"] = json!(big + 1);
    huge["copies"][0]["reads"] = json!(big + 11);
    huge["copies"][0]["graphql"] = json!(big);
    huge["copies"][0]["by_destination"]["project"] = json!(big);
    let mut unread = valid.clone();
    unread["value"] = json!(0);
    unread["total"] = json!(0);
    unread["rest"] = json!(0);
    unread["graphql"] = json!(0);
    for copy in unread["copies"].as_array_mut().unwrap() {
        copy["reads"] = json!(0);
        copy["rest"] = json!(0);
        copy["graphql"] = json!(0);
        for count in copy["by_destination"].as_object_mut().unwrap().values_mut() {
            *count = json!(0);
        }
    }
    let mut overflow = valid.clone();
    overflow["copies"][0]["by_destination"]["project"] = json!(u64::MAX);
    let mut cross_copy_overflow = valid.clone();
    cross_copy_overflow["value"] = json!(u64::MAX - 11);
    cross_copy_overflow["copies"][0]["by_destination"]["project"] = json!(u64::MAX - 11);
    cross_copy_overflow["copies"][0]["reads"] = json!(u64::MAX);
    cross_copy_overflow["copies"][0]["graphql"] = json!(u64::MAX - 11);
    let mut protocol_overflow = valid.clone();
    protocol_overflow["copies"][0]["rest"] = json!(u64::MAX);
    protocol_overflow["copies"][0]["graphql"] = json!(1);
    let copy_with = |field: &str, value: Value| {
        let mut changed = valid.clone();
        changed["copies"][0][field] = value;
        Some(changed)
    };
    let mut wrong_destinations = valid.clone();
    let entries = wrong_destinations["copies"][0]["by_destination"]
        .as_object_mut()
        .unwrap();
    entries.remove("project");
    entries.insert("another-board".into(), json!(1));
    for (recorded, message) in [
        (None, "no telemetry"),
        (Some(foreign), "workload does not match"),
        (Some(fewer), "workload does not match"),
        (Some(unbalanced), "does not add up"),
        (Some(uncounted), "does not add up"),
        (Some(overflow), "does not add up"),
        (Some(cross_copy_overflow), "visibility read total overflow"),
        (Some(protocol_overflow), "does not add up"),
        (
            copy_with("by_destination", json!(null)),
            "missing reads by destination",
        ),
        (copy_with("reads", json!(null)), "missing reads"),
        (copy_with("rest", json!(null)), "missing rest"),
        (copy_with("graphql", json!(null)), "missing graphql"),
        (with("total", json!(null)), "missing total"),
        (with("rest", json!(null)), "missing rest"),
        (with("graphql", json!(null)), "missing graphql"),
        (with("total", json!(0)), "the totals do not add up"),
        (with("rest", json!(0)), "the totals do not add up"),
        (with("graphql", json!(0)), "the totals do not add up"),
        (with("other_rest", json!(null)), "missing other_rest"),
        (
            with("other_rest", json!("not a count")),
            "missing other_rest",
        ),
        (with("other_rest", json!(0.5)), "missing other_rest"),
        (Some(unread), "a recorded destination was never read"),
        (
            Some(wrong_destinations),
            "does not name the workload's destinations",
        ),
        (Some(understated), "the figure is not the most reads"),
        (Some(miscounted), "the totals do not add up"),
        (with("copies", json!([])), "missing the copies' reads"),
        (with("copies", json!(null)), "missing the copies' reads"),
        (Some(single), "expected project copy then document copy"),
        (
            with("copies", json!([valid["copies"][1], valid["copies"][0]])),
            "expected project copy then document copy",
        ),
        (with("value", json!(null)), "missing whole-number figure"),
        (with("value", json!(1.5)), "missing whole-number figure"),
        (
            with("simulated_seconds", json!(null)),
            "missing simulated seconds",
        ),
        (
            with("simulated_seconds", json!(-1.0)),
            "missing simulated seconds",
        ),
        (with("detail", json!(null)), "missing detail"),
        (Some(huge), "figure out of range"),
    ] {
        let (output, written) = run(recorded);
        assert!(!output.status.success(), "accepted: {message}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!written, "reported a figure over {message}");
    }
    let (output, written) = run(Some(valid));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(written, "a valid recording is reported");
    let reported: Value = serde_json::from_slice(
        &std::fs::read(directory.join("result.json")).expect("the subprocess's result"),
    )
    .expect("a JSON result");
    assert_eq!(reported["value"], 1.0);
    assert_eq!(reported["detail"], "recorded");
}

#[test]
fn the_cache_report_takes_the_whole_matrix_and_refuses_any_cell_or_figure_it_cannot_vouch_for() {
    use super::cache_budget::{BUDGET, KINDS, SCALES, WORKLOAD, sequences_of};
    use onetaskgraph_e2e_support::common::Sandbox;
    use serde_json::json;
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("cache-points");
    // Every cell spends 10 points off and 7 on, so the largest difference is a 3-point saving
    // — except each scale's total, which sums them and saves more.
    let cell = |on: u64, off: u64| json!({"on": {"points": on}, "off": {"points": off}});
    let mut scales = serde_json::Map::new();
    for (scale, _) in SCALES {
        let mut kinds = serde_json::Map::new();
        for kind in KINDS {
            let cells: serde_json::Map<String, Value> = sequences_of(kind)
                .iter()
                .map(|sequence| ((*sequence).to_owned(), cell(7, 10)))
                .collect();
            kinds.insert(kind.to_owned(), Value::Object(cells));
        }
        scales.insert(
            scale.to_owned(),
            json!({"kinds": kinds, "total": cell(140, 200)}),
        );
    }
    let valid = json!({"budget": BUDGET, "value": -3, "detail": "recorded", "workload": WORKLOAD,
                       "scales": scales});
    let run = |recorded: Option<Value>| {
        let path = onetaskgraph_e2e_support::telemetry::file_in(&directory, BUDGET);
        let _ = std::fs::remove_file(&path);
        if let Some(recorded) = recorded {
            std::fs::write(&path, recorded.to_string()).unwrap();
        }
        let result = directory.join("result.json");
        let _ = std::fs::remove_file(&result);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "budget_runner::report_cache_points",
                "--exact",
                "--nocapture",
            ])
            .env("GITHUB_ASSET_TELEMETRY_DIR", &directory)
            .env("ONEBUDGETSPEC_BUDGET_ID", BUDGET)
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        (output, std::fs::read_to_string(&result).ok())
    };
    let with = |pointer: &str, value: Value| {
        let mut changed = valid.clone();
        *changed.pointer_mut(pointer).expect("the member") = value;
        Some(changed)
    };
    let without = |pointer: &str, member: &str| {
        let mut changed = valid.clone();
        changed
            .pointer_mut(pointer)
            .and_then(Value::as_object_mut)
            .expect("the object")
            .remove(member);
        Some(changed)
    };
    // A cell spending past what one budget can report, its figure made the largest so the range
    // is what refuses it.
    let mut huge = valid.clone();
    huge["scales"]["10x"]["kinds"]["tasks"]["cold"] = cell(u64::from(u32::MAX) + 10, 10);
    huge["value"] = json!(u64::from(u32::MAX));
    for (recorded, message) in [
        (None, "no telemetry"),
        (
            with("/budget", json!("github-copy-recopy-unchanged")),
            "a different budget",
        ),
        (
            with("/workload", json!("board-1-task")),
            "workload does not match",
        ),
        (
            without("/scales/1x/kinds/asset-bytes", "render-after-render"),
            "1x asset-bytes render-after-render is not measured in both modes",
        ),
        (
            without("/scales/10x", "total"),
            "the 10x total is not measured in both modes",
        ),
        (
            with("/scales/1x/kinds/documents/cold/on/points", json!(-1)),
            "1x documents cold is not measured in both modes",
        ),
        (
            with("/scales/1x/kinds/documents/cold/off/points", json!(2.5)),
            "1x documents cold is not measured in both modes",
        ),
        (with("/value", json!(0)), "not the largest difference"),
        (with("/value", json!(null)), "missing whole-number figure"),
        (with("/value", json!(-3.5)), "missing whole-number figure"),
        (with("/detail", json!(null)), "missing detail"),
        (Some(huge), "the figure is out of range"),
    ] {
        let (output, written) = run(recorded);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "accepted: {message}");
        assert!(stderr.contains(message), "{message}: {stderr}");
        assert_eq!(
            written.as_deref().unwrap_or_default(),
            "",
            "reported a figure over {message}"
        );
    }
    let (output, written) = run(Some(valid));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_str(&written.expect("a result")).expect("JSON");
    assert_eq!(
        result["value"],
        json!(-3.0),
        "a saving is the negative figure it is"
    );
}

/// Report the current complete live pair without making any GitHub request.
// llmlint: ignore[tests_assert_real_behavior] This report-only command is selected by budgets.yaml; live_session_report_boundary invokes this executable and checks its result and refusal paths.
#[test]
fn report_live_session() {
    let Some(budget) = selected() else {
        return;
    };
    // llmlint: ignore-block[budget_commands_measure_directly] The task requires this named report-only entry point; checking its SDK selector prevents a foreign budget id from receiving a live-session figure. The function measures only saved telemetry, with no threshold comparison.
    if budget != "github-live-session-points" {
        refuse("live-session reporter selected for a different budget");
    }
    // llmlint: ignore-end[budget_commands_measure_directly]
    let (value, detail) = live_session_figure()
        .unwrap_or_else(|error| refuse(&format!("live-session measurement unavailable: {error}")));
    hand_over(value, &detail);
}

fn live_session_figure() -> Result<(f64, String), String> {
    use onetaskgraph_github_live::quota::{
        CurrentSession, PRICING_URL, WORKSPACE_VERSION, read_bill, reference_workload,
    };
    let directory =
        std::env::var_os("GITHUB_LIVE_SESSION_DIR").ok_or("no current session directory")?;
    let id = std::env::var("GITHUB_LIVE_SESSION_ID").map_err(|error| error.to_string())?;
    let revision =
        std::env::var("GITHUB_LIVE_SOURCE_REVISION").map_err(|error| error.to_string())?;
    let workload = reference_workload();
    let current = CurrentSession::new(&id, &revision, WORKSPACE_VERSION, &workload)?;
    let bill = read_bill(std::path::Path::new(&directory), &current)?;
    // The SDK accepts f64. Refuse rather than round an integer outside its exact range.
    let figure =
        u32::try_from(bill.points).map_err(|_| "session figure out of exact reporting range")?;
    let phases = bill
        .phases
        .iter()
        .map(|(phase, points)| format!("{phase:?}={points}"))
        .collect::<Vec<_>>()
        .join(", ");
    // A smaller shared board bills less; say so rather than let its figure read as the
    // registered workload's measurement.
    let board = if bill.initial_items == workload.initial_items {
        format!(
            "initial board items={} (the registered workload)",
            bill.initial_items
        )
    } else {
        format!(
            "initial board items={} (fewer than the registered workload's {}; not its measurement)",
            bill.initial_items, workload.initial_items
        )
    };
    let detail = format!(
        "session_id={id}; source_revision={revision}; workspace_version={WORKSPACE_VERSION}; {board}; reported query points={}; Modelled mutation points={} ({} requests); Documented mutation points={} ({} requests); mutation count={}; pricing URL={PRICING_URL}; GraphQL requests={}; REST requests={} (excluded from points); phases: {phases}; corroborating account movement={:?}; concurrent movement flagged={}; actual asset bytes={:?}; requested PNG bytes={:?}; Modelled deliberate page-size refusal points={} ({} requests)",
        bill.query_points,
        bill.modelled_mutation_points,
        bill.modelled_mutations,
        bill.documented_mutation_points,
        bill.documented_mutations,
        bill.mutations,
        bill.graphql_requests,
        bill.rest_requests,
        bill.account_movement,
        bill.movement_flagged,
        workload.asset_bytes,
        workload.asset_target_bytes,
        bill.modelled_page_refusal_points,
        bill.modelled_page_refusals
    );
    Ok((f64::from(figure), detail))
}

fn live_report_pair(points: u64) -> Vec<onetaskgraph_github_live::quota::SessionRecord> {
    use onetaskgraph_github_live::quota::{
        CallRecord, Charge, EntryPoint, MutationBasis, Outcome, PRICING_URL, Phase, RequestKind,
        SessionRecord, WORKSPACE_VERSION, operation_sha256, reference_workload,
    };
    let phases = [
        (
            EntryPoint::Main,
            vec![
                Phase::Admission,
                Phase::Schema,
                Phase::Reconciliation,
                Phase::Setup,
                Phase::Capabilities,
                Phase::CommentActivity,
                Phase::ChangeToken,
                Phase::Cleanup,
                Phase::OrphanRecovery,
            ],
        ),
        (
            EntryPoint::Assets,
            vec![
                Phase::Admission,
                Phase::AssetSetup,
                Phase::AssetTask,
                Phase::AssetDocument,
                Phase::Cleanup,
            ],
        ),
    ];
    let mut pair: Vec<_> = phases
        .into_iter()
        .map(|(invocation, phases)| SessionRecord {
            schema_version: onetaskgraph_github_live::quota::SCHEMA_VERSION,
            session_id: "current-test-session".into(),
            source_revision: "a".repeat(40),
            workspace_version: WORKSPACE_VERSION.into(),
            invocation,
            workload: reference_workload(),
            complete: true,
            calls: phases
                .into_iter()
                .enumerate()
                .map(|(index, phase)| CallRecord {
                    sequence: u64::try_from(index + 1).unwrap(),
                    phase,
                    operation_sha256: operation_sha256("query{rateLimit{cost}}"),
                    attempt: 1,
                    kind: RequestKind::Query,
                    outcome: Outcome::Success,
                    charge: Charge::ReportedQuery { points: 1 },
                    allowance: None,
                })
                .collect(),
        })
        .collect();
    pair[0].calls[0].charge = Charge::ReportedQuery {
        points: points - 13,
    };
    pair[0].calls[3].kind = RequestKind::Mutation;
    pair[0].calls[3].charge = Charge::Mutation {
        points: 1,
        basis: MutationBasis::Modelled {
            url: PRICING_URL.into(),
            points_per_request: 1,
        },
    };
    pair[1].calls[3].kind = RequestKind::Mutation;
    pair[1].calls[3].charge = Charge::Mutation {
        points: 1,
        basis: MutationBasis::Documented {
            url: PRICING_URL.into(),
        },
    };
    let mut rest = pair[1].calls[4].clone();
    rest.sequence = 6;
    rest.kind = RequestKind::Rest;
    rest.charge = Charge::Rest;
    pair[1].calls.push(rest);
    pair
}

#[test]
fn live_session_report_boundary() {
    use onetaskgraph_e2e_support::common::Sandbox;
    use onetaskgraph_github_live::quota::{Charge, Phase};
    let sandbox = Sandbox::new();
    let directory = sandbox.subdirectory("live-session");
    std::fs::create_dir_all(&directory).unwrap();
    let result = directory.join("sdk-result");
    let configuration = onebudgetspec_core::load(
        &[PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("budgets.yaml")],
        false,
    )
    .unwrap();
    let budget = configuration
        .files()
        .iter()
        .flat_map(|file| &file.contents.budgets)
        .find(|budget| budget.id == "github-live-session-points")
        .unwrap();
    assert!(budget.labels.iter().any(|label| label == "github"));
    let boundary = budget.threshold.to_string().parse::<u64>().unwrap();
    let good = live_report_pair(boundary);
    let mut cases = vec![(good.clone(), None), (live_report_pair(boundary + 1), None)];
    for change in [
        |pair: &mut Vec<onetaskgraph_github_live::quota::SessionRecord>| {
            pair.pop();
        },
        |pair: &mut Vec<onetaskgraph_github_live::quota::SessionRecord>| pair[1].complete = false,
        |pair: &mut Vec<onetaskgraph_github_live::quota::SessionRecord>| {
            pair[1].session_id.push('x')
        },
        |pair: &mut Vec<onetaskgraph_github_live::quota::SessionRecord>| {
            pair[1].source_revision = "b".repeat(40)
        },
        |pair: &mut Vec<onetaskgraph_github_live::quota::SessionRecord>| {
            pair[1].workspace_version.push('x')
        },
        |pair: &mut Vec<onetaskgraph_github_live::quota::SessionRecord>| {
            pair[1].workload.asset_bytes.pop().map(|_| ()).unwrap()
        },
        |pair: &mut Vec<onetaskgraph_github_live::quota::SessionRecord>| {
            pair[1].calls.retain(|call| call.phase != Phase::Cleanup)
        },
        |pair: &mut Vec<onetaskgraph_github_live::quota::SessionRecord>| {
            pair[0].calls[0].charge = Charge::Unavailable {
                reason: "missing actual price".into(),
            }
        },
        |pair: &mut Vec<onetaskgraph_github_live::quota::SessionRecord>| pair[1] = pair[0].clone(),
    ] {
        let mut pair = good.clone();
        change(&mut pair);
        cases.push((pair, Some("live-session measurement unavailable")));
    }
    for (pair, failure) in cases {
        for file in ["main.json", "assets.json", "sdk-result"] {
            let _ = std::fs::remove_file(directory.join(file));
        }
        for (index, record) in pair.iter().enumerate() {
            std::fs::write(
                directory.join(if index == 0 {
                    "main.json"
                } else {
                    "assets.json"
                }),
                serde_json::to_vec(record).unwrap(),
            )
            .unwrap();
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "budget_runner::report_live_session",
                "--exact",
                "--nocapture",
            ])
            .env("GITHUB_LIVE_SESSION_DIR", &directory)
            .env("GITHUB_LIVE_SESSION_ID", "current-test-session")
            .env("GITHUB_LIVE_SOURCE_REVISION", "a".repeat(40))
            .env("ONEBUDGETSPEC_BUDGET_ID", "github-live-session-points")
            .env("ONEBUDGETSPEC_RESULT", &result)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stderr);
        if let Some(message) = failure {
            assert!(!output.status.success(), "{said}");
            assert!(said.contains(message), "{said}");
            assert!(!result.exists());
        } else {
            assert!(output.status.success(), "{said}");
            let reported: Value = serde_json::from_slice(&std::fs::read(&result).unwrap()).unwrap();
            assert_eq!(
                reported["value"].as_f64(),
                Some(match pair[0].calls[0].charge {
                    Charge::ReportedQuery { points } =>
                        f64::from(u32::try_from(points + 13).unwrap()),
                    _ => unreachable!(),
                })
            );
            let verdict = onebudgetspec_core::judge(
                budget.direction,
                budget.threshold,
                reported["value"].as_f64().unwrap(),
            )
            .0;
            let expected = if matches!(pair[0].calls[0].charge, Charge::ReportedQuery { points } if points + 13 == boundary)
            {
                onebudgetspec_core::report::Verdict::Within
            } else {
                onebudgetspec_core::report::Verdict::Over
            };
            assert_eq!(verdict, expected);
            let detail = reported["detail"].as_str().unwrap();
            for fact in [
                "Modelled mutation points=1 (1 requests)",
                "Documented mutation points=1 (1 requests)",
                "mutation count=2",
                "REST requests=1",
                "AssetDocument=1",
                "Cleanup=2",
                "workspace_version=",
                "source_revision=",
                "session_id=current-test-session",
                "initial board items=90 (the registered workload)",
            ] {
                assert!(detail.contains(fact), "{fact}: {detail}");
            }
        }
    }
}
