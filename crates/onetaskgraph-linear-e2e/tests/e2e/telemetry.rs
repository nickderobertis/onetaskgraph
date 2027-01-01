//! Where the Linear request budgets' telemetry lives: one JSON file per budget,
//! `{"value": <requests>, "detail": "<how they were counted>"}`, named after the budget's id.
//! Document creation budgets instead aggregate the two lanes' versioned transport journals;
//! they require completed recordings of ordinary, fresh, initialization and failure journeys.
//!
//! The `measure_*` journeys write it with [`record`] while the `e2e` target runs, and
//! `budget_runner::report` reads it back with [`recorded`] for `onebudgetspec check`. The
//! directory is `<target>/<profile>/telemetry/onetaskgraph-linear-e2e`, found from the running
//! test executable the way `onetaskgraph_e2e_support::binary` finds the binary, so the writer and
//! the reader agree on it whatever the target directory is — an instrumented writer standing in
//! for `test` included (`onetaskgraph_e2e_support::telemetry::build_directory`). It is never committed, and it is the
//! `test` target's declared output, so a cache hit of that target restores what its last run
//! recorded. [`DIRECTORY`] names another, so a test can drive the runner over telemetry of its
//! own without touching what the journeys recorded.

use crate::linear_assets::document_lifecycle::journal::COLD_REBUILD;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub use onetaskgraph_e2e_support::telemetry::{file_in, record_in};

/// The variable that, when set, names the telemetry directory in place of the build's.
pub const DIRECTORY: &str = "LINEAR_BUDGET_TELEMETRY_DIR";

/// The directory's path below the build directory: what the `test` target declares as its
/// output and the `budgets` target hashes.
pub const BELOW_BUILD: &str = "telemetry/onetaskgraph-linear-e2e";

/// The directory the telemetry is in: the one [`DIRECTORY`] names, or the build's own.
pub fn directory() -> PathBuf {
    if let Some(directory) = std::env::var_os(DIRECTORY) {
        return PathBuf::from(directory);
    }
    onetaskgraph_e2e_support::telemetry::running_build_directory()
        .expect("a test executable sits inside a build directory")
        .join(Path::new(BELOW_BUILD))
}

/// Record `value` as `budget`'s telemetry: the figure and how it was reached, and no judgement
/// of it.
pub fn record(budget: &str, value: usize, detail: &str) {
    record_in(&directory(), budget, value, detail);
}

/// Record an asset workload beside its observed figure and how it was reached; the analyser
/// validates its weight.
pub fn record_assets(budget: &str, value: f64, detail: &str, sizes: &[usize], copies: usize) {
    record_assets_in(&directory(), budget, value, detail, sizes, copies);
}

/// [`record_assets`], into `directory` rather than the build's.
pub fn record_assets_in(
    directory: &Path,
    budget: &str,
    value: f64,
    detail: &str,
    sizes: &[usize],
    copies: usize,
) {
    std::fs::create_dir_all(directory).expect("the telemetry directory is writable");
    std::fs::write(
        file_in(directory, budget),
        json!({
            "value": value, "detail": detail,
            "workload": {"sizes": sizes, "copies": copies}
        })
        .to_string(),
    )
    .expect("the telemetry file is writable");
}

/// The figure and the detail `budget`'s journey recorded, or why there is none to read.
///
/// `budget` comes from the environment, so it is held to onebudgetspec's own grammar for an id
/// before it names a file: nothing else can reach outside the telemetry directory.
pub fn recorded(budget: &str) -> Result<(f64, Option<String>), String> {
    let id = regex::Regex::new(onebudgetspec_core::model::ID_PATTERN)
        .expect("onebudgetspec's id pattern compiles");
    if !id.is_match(budget) {
        return Err(format!(
            "{budget:?} is not a budget id ({}); name one of budgets.yaml's",
            onebudgetspec_core::model::ID_PATTERN
        ));
    }
    if matches!(
        budget,
        "linear-live-documents-created-per-ordinary-pass"
            | "linear-live-documents-created-per-daily-pass"
    ) {
        return live_documents_recorded(budget);
    }
    let path = file_in(&directory(), budget);
    let text = std::fs::read_to_string(&path).map_err(|error| {
        format!(
            "{budget}: no telemetry at {} ({error}); the journey that measures it records it \
             while the onetaskgraph-linear-e2e `test` target runs, so run \
             `scripts/nx.sh run onetaskgraph-linear-e2e:test` and re-run, or restore that \
             journey's `record(\"{budget}\", …)` in tests/e2e/linear_budget.rs",
            path.display()
        )
    })?;
    let recorded: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("{budget}: {} is not JSON ({error})", path.display()))?;
    let (plan_document_reads, workload) = crate::budget_runner::PLAN_DOCUMENT_READS;
    if budget == plan_document_reads {
        return onetaskgraph_e2e_support::titled_documents::recorded_reads(&recorded, workload)
            .map(|(value, detail)| (value, Some(detail)))
            .map_err(|reason| format!("{budget}: {reason}"));
    }
    let absolute = crate::cache_budget::ABSOLUTE
        .iter()
        .find(|(id, _, _)| *id == budget);
    let value = if let Some((_, scale, member)) = absolute {
        // A whole number the cache-on hour spent, recorded only for the workload the budget
        // states, and the very figure the recording's own scale holds at that member.
        if recorded["workload"].as_str() != Some(crate::cache_budget::WORKLOAD) {
            return Err(format!(
                "{budget}: the recording is not of the workload the budget states, {}",
                crate::cache_budget::WORKLOAD
            ));
        }
        let figure = recorded["value"].as_u64().ok_or_else(|| {
            format!(
                "{budget}: {} records no `value` that is a whole, non-negative number: {text}",
                path.display()
            )
        })?;
        let measured = recorded["scales"][*scale]
            .pointer(member)
            .and_then(Value::as_u64);
        if measured != Some(figure) {
            return Err(format!(
                "{budget}: the figure {figure} is not the {scale} recording's {member}, {measured:?}"
            ));
        }
        figure as f64
    } else if budget == crate::cache_budget::BUDGET || budget == crate::cache_budget::GUARD {
        // The requests the cache saves, cache off minus cache on — or, for the guard, the
        // dearest single query the cache-on hours sent — a whole number, recorded only for the
        // workload the budget states.
        let guard = budget == crate::cache_budget::GUARD;
        let (unit, member) = if guard {
            ("complexity points", "largest_single_query")
        } else {
            ("requests", "hour")
        };
        if recorded["workload"].as_str() != Some(crate::cache_budget::WORKLOAD) {
            return Err(format!(
                "{budget}: the recording is not of the workload the budget states, {}",
                crate::cache_budget::WORKLOAD
            ));
        }
        let figure = recorded["value"].as_i64().ok_or_else(|| {
            format!(
                "{budget}: {} records no `value` that is a whole number of {unit}: {text}",
                path.display()
            )
        })?;
        // The figure is the smaller over the two scales of each hour's requests cache off minus
        // cache on, each measured in both modes as a whole number — or, for the guard, the larger
        // of each scale's dearest query with the cache on.
        let mut expected: Option<i64> = None;
        for scale in ["1x", "10x"] {
            let measured = &recorded["scales"][scale][member];
            let whole = |value: &Value| value.as_u64().and_then(|value| i64::try_from(value).ok());
            let at_scale = if guard {
                whole(&measured["on"])
            } else {
                whole(&measured["on"]["requests"])
                    .zip(whole(&measured["off"]["requests"]))
                    .map(|(on, off)| off - on)
            };
            let Some(at_scale) = at_scale else {
                return Err(format!(
                    "{budget}: the {scale} {member} is not measured in both modes as whole {unit}"
                ));
            };
            expected = Some(match expected {
                None => at_scale,
                Some(held) if guard => held.max(at_scale),
                Some(held) => held.min(at_scale),
            });
        }
        let which = if guard { "larger" } else { "smaller" };
        let expected = expected.unwrap_or_default();
        if expected != figure {
            return Err(format!(
                "{budget}: the figure {figure} is not the {which} scale's {member}, {expected}"
            ));
        }
        figure as f64
    } else if budget.starts_with("linear-asset-") || budget.starts_with("linear-concurrent-") {
        let concurrent = budget.ends_with("copies-refused");
        let large = concurrent || budget.ends_with("copy-seconds");
        let expected = if concurrent {
            72
        } else if large {
            24
        } else {
            8
        };
        let copies = if concurrent || budget.ends_with("unchanged-asset") {
            3
        } else {
            1
        };
        let sizes = recorded["workload"]["sizes"]
            .as_array()
            .ok_or_else(|| format!("{budget}: missing asset workload"))?;
        let minimum = if large { 450_000 } else { 50_000 };
        if sizes.len() != expected
            || recorded["workload"]["copies"] != copies
            || sizes.iter().any(|size| {
                size.as_u64()
                    .is_none_or(|size| !(minimum..=500_000).contains(&size))
            })
            || !sizes
                .iter()
                .any(|size| size.as_u64().is_some_and(|size| size >= 450_000))
        {
            return Err(format!(
                "{budget}: asset workload differs: expected {expected} images, {copies} copies, each {minimum}..=500000 bytes, including a 450000..=500000 byte image"
            ));
        }
        recorded["value"]
            .as_f64()
            .filter(|value| {
                value.is_finite()
                    && *value >= 0.0
                    && (!budget.ends_with("copies-refused")
                        || (value.fract() == 0.0 && *value <= f64::from(copies)))
            })
            .ok_or_else(|| format!("{budget}: missing non-negative observed value"))?
    } else {
        recorded["value"].as_u64().ok_or_else(|| {
            format!(
                "{budget}: {} records no `value` that is a whole number of requests: {text}",
                path.display()
            )
        })? as f64
    };
    let detail = match &recorded["detail"] {
        serde_json::Value::Null => None,
        serde_json::Value::String(detail) => Some(detail.clone()),
        other => {
            return Err(format!(
                "{budget}: {} records a `detail` that is not a string: {other}",
                path.display()
            ));
        }
    };
    Ok((value, detail))
}

/// Read both transport journals, without executing either producer. Every mode must have
/// finished recording: a missing failed-pass journal is not evidence that it created nothing.
fn live_documents_recorded(budget: &str) -> Result<(f64, Option<String>), String> {
    let selected = if budget.ends_with("ordinary-pass") {
        "ordinary"
    } else {
        "fresh"
    };
    let assets = directory();
    let plugin = std::env::var_os("LINEAR_PLUGIN_TELEMETRY_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| assets.with_file_name("onetaskgraph-linear"));
    let mut total = 0_u64;
    let mut details = Vec::new();
    for (lane, directory) in [("plugin", plugin), ("assets", assets)] {
        for mode in ["ordinary", "fresh", "initialize", "failure"] {
            let path = directory.join(format!("linear-live-documents-{mode}.json"));
            let text = std::fs::read_to_string(&path).map_err(|error| {
                format!(
                    "{budget}: missing {lane}/{mode} journal at {}: {error}",
                    path.display()
                )
            })?;
            let journal: Value = serde_json::from_str(&text)
                .map_err(|error| format!("{budget}: invalid {lane}/{mode} journal: {error}"))?;
            if journal["schema_version"] != 1
                || journal["lane"] != lane
                || journal["mode"] != mode
                || journal["completed"] != true
            {
                return Err(format!(
                    "{budget}: incomplete or mismatched {lane}/{mode} journal"
                ));
            }
            let operations = journal["operations"]
                .as_array()
                .ok_or_else(|| format!("{budget}: {lane}/{mode} journal has no operations"))?;
            let mut journeys = std::collections::BTreeMap::<&str, u64>::new();
            let mut rebuilt = 0_u64;
            for operation in operations {
                let journey = operation["journey"]
                    .as_str()
                    .filter(|name| !name.is_empty())
                    .ok_or_else(|| format!("{budget}: {lane}/{mode} operation has no journey"))?;
                if operation["operation"] != "documentCreate" || operation["success"] != true {
                    return Err(format!(
                        "{budget}: {lane}/{mode} journal contains an unacknowledged create"
                    ));
                }
                if journey == COLD_REBUILD {
                    rebuilt += 1;
                } else {
                    *journeys.entry(journey).or_default() += 1;
                }
            }
            let count =
                u64::try_from(operations.len()).map_err(|error| error.to_string())? - rebuilt;
            if mode == selected {
                total = total.checked_add(count).ok_or("document count overflow")?;
            }
            details.push(format!(
                "{lane}/{mode}: {count} successful documentCreate operations ({journeys:?})"
            ));
            // A standing slot the pass had to create is a cold rebuild: reported, never
            // counted in the pass and never read as zero-cost reuse.
            if rebuilt > 0 {
                details.push(format!(
                    "{lane}/{mode} cold rebuild: {rebuilt} documents, outside the pass total"
                ));
            }
            if let Some(residue) = journal.get("residue") {
                let residue = residue.as_u64().ok_or_else(|| {
                    format!("{budget}: {lane}/{mode} residue is not a document count")
                })?;
                details.push(format!("{lane}/{mode} residue: {residue} documents"));
            }
        }
    }
    Ok((total as f64, Some(details.join("; "))))
}

/// The Linear journals restate the harness's build-directory rule, because the plugin's own tests
/// may not depend on it; the two answer every shape of path alike.
#[test]
fn journal_build_directory_agrees_with_the_harness() {
    use crate::linear_assets::document_lifecycle::journal;
    for executable in [
        "/w/target/debug/deps/e2e-1234",
        "/w/target/llvm-cov-target/debug/deps/e2e-1234",
        "/w/target/llvm-cov-target/release/deps/live-1",
        "/w/target/debug/e2e",
        "/w/elsewhere/deps/e2e",
    ] {
        for under_coverage in [false, true] {
            let path = Path::new(executable);
            assert_eq!(
                journal::build_directory(path, under_coverage),
                onetaskgraph_e2e_support::telemetry::build_directory(path, under_coverage),
                "{executable} under_coverage={under_coverage}"
            );
        }
    }
    assert_eq!(
        journal::build_directory(
            Path::new("/w/target/llvm-cov-target/debug/deps/e2e-1234"),
            true
        ),
        Some(PathBuf::from("/w/target/debug"))
    );
    // And both read the variable alike: `1` or nothing, every other value refused.
    for value in [
        None,
        Some(""),
        Some("1"),
        Some("0"),
        Some("yes"),
        Some("true"),
    ] {
        let value = value.map(std::ffi::OsStr::new);
        let theirs = onetaskgraph_e2e_support::telemetry::under_coverage(value);
        assert_eq!(journal::under_coverage(value), theirs, "{value:?}");
    }
    assert!(journal::under_coverage(Some(std::ffi::OsStr::new("yes"))).is_err());
}
