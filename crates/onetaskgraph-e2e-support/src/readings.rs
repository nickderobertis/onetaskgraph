//! What one reading of a whole project owes: exactly what the separate reads and the single
//! checks say, asked through the binary of the same store.
//!
//! The reading itself is the engine's, which this crate does not depend on, so a suite hands it
//! over as JSON — [`reading_told!`](crate::reading_told) spells that once for every suite.

use serde_json::{Value, json};

/// What a `ProjectReading` says, in the shape [`separately`] answers.
#[macro_export]
macro_rules! reading_told {
    ($reading:expr) => {{
        let reading = &$reading;
        let edges = |id| {
            reading
                .edges_of(id)
                .iter()
                .map(|edge| ::serde_json::json!([edge.from.id, edge.to.id]))
                .collect::<Vec<_>>()
        };
        ::serde_json::json!({
            "project": &reading.project.item,
            "tasks": reading.tasks.iter().map(|task| &task.item).collect::<Vec<_>>(),
            "documents": reading.documents.iter().map(|document| &document.item)
                .collect::<Vec<_>>(),
            "edges": std::iter::once(&reading.project.id)
                .chain(reading.tasks.iter().map(|task| &task.id))
                .map(edges)
                .collect::<Vec<_>>(),
        })
    }};
}

/// A batch's entries in the shape [`checked_separately`] answers.
#[macro_export]
macro_rules! entries_told {
    ($batch:expr) => {
        $batch
            .entries
            .iter()
            .map(|entry| {
                ::serde_json::json!([
                    entry.id,
                    entry.kind,
                    entry.state,
                    entry.reason,
                    entry.attestation
                ])
            })
            .collect::<Vec<::serde_json::Value>>()
    };
}

/// What `project show`, both listings of the project and each record's `deps` say of `project`,
/// each asked with `run`, which answers what a command printed.
pub fn separately(run: &dyn Fn(&[&str]) -> Value, project: &str) -> Value {
    let list = |what: &str| -> Vec<Value> {
        run(&[what, "list", "--project", project, "--limit", "100"])["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|row| unversioned(&row["item"]))
            .collect()
    };
    let edges = |what: &str, id: &str| -> Vec<Value> {
        run(&[what, "deps", id, "--limit", "100"])["items"]
            .as_array()
            .expect("edges")
            .iter()
            .map(|edge| json!([edge["from"]["id"], edge["to"]["id"]]))
            .collect()
    };
    let (tasks, documents) = (list("task"), list("document"));
    let mut edged = vec![edges("project", project)];
    edged.extend(
        tasks
            .iter()
            .map(|task| edges("task", &beside(project, &task["id"]))),
    );
    let shown = run(&["project", "show", project]);
    json!({"project": unversioned(&shown["items"][0]["item"]), "tasks": tasks,
           "documents": documents, "edges": edged})
}

/// What the single checks say of every record of `told` under each of `kinds`, a kind and the
/// bar it is held to: the project's, each task's and each document's, in that order.
pub fn checked_separately(
    run: &dyn Fn(&[&str]) -> Value,
    project: &str,
    told: &Value,
    kinds: &[(&str, &str)],
) -> Vec<Value> {
    let listed = |records: &Value, what: &'static str| -> Vec<(&'static str, String)> {
        records
            .as_array()
            .expect("records")
            .iter()
            .map(|record| (what, beside(project, &record["id"])))
            .collect()
    };
    let mut records = vec![("project", project.to_owned())];
    records.extend(listed(&told["tasks"], "task"));
    records.extend(listed(&told["documents"], "document"));
    let mut entries = Vec::new();
    for (what, id) in records {
        for (kind, bar) in kinds {
            let checked = run(&[
                what,
                "attestation",
                "check",
                &id,
                "--kind",
                kind,
                "--bar",
                bar,
            ]);
            entries.push(json!([
                id,
                kind,
                checked["state"],
                checked["reason"],
                checked["record"]
            ]));
        }
    }
    entries
}

/// The record `native` of the source `project` is in, by its qualified id.
fn beside(project: &str, native: &Value) -> String {
    let (source, _) = project.split_once(':').expect("a qualified id");
    format!("{source}:{}", native.as_str().expect("a record's id"))
}

/// `item` without its change token, which a reading leaves out.
fn unversioned(item: &Value) -> Value {
    let mut item = item.clone();
    item.as_object_mut().expect("a record").remove("version");
    item
}

/// Fail naming each place `read` and `separate` differ, with what both hold there.
#[track_caller]
pub fn assert_told_alike(what: &str, read: &Value, separate: &Value) {
    let mut apart = Vec::new();
    differing("", read, separate, &mut apart);
    assert!(
        apart.is_empty(),
        "{what}: in one reading, and then separately: {apart:#?}"
    );
}

fn differing(at: &str, left: &Value, right: &Value, apart: &mut Vec<String>) {
    match (left, right) {
        (Value::Object(one), Value::Object(two)) => {
            for key in one
                .keys()
                .chain(two.keys().filter(|key| !one.contains_key(*key)))
            {
                differing(&format!("{at}/{key}"), &left[key], &right[key], apart);
            }
        }
        (Value::Array(one), Value::Array(two)) if one.len() == two.len() => {
            for (index, (one, two)) in one.iter().zip(two).enumerate() {
                differing(&format!("{at}/{index}"), one, two, apart);
            }
        }
        _ if left != right => apart.push(format!("{at}: {left} and {right}")),
        _ => {}
    }
}
