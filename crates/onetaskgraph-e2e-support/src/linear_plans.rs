//! The loopback Linear's half of `plans: issue`: every issue selection a source holding plans as
//! issues widens with `onetaskgraph_linear::graphql::PLAN_SELECTION_TAIL` is answered as the plain
//! document it was widened from, and then each issue in the answer is given what the widening
//! asks for — its parent under the alias `project`, its Linear project under `linearProject`,
//! and its team — read off the held row.
//!
//! An issue's parent is held as `row["_parent"]`, as `linear_relations` holds it, and its team as
//! `row["team"]`, a key, absent for the workspace's own team. A create or a whole update sending
//! `parentId` sets it; one sending none keeps it, because a whole write replaces the row.

use onetaskgraph_linear::graphql;
use serde_json::{Value, json};

use crate::linear_teams::{DEFAULT_TEAM_ID, DEFAULT_TEAM_KEY};

/// What [`before`] took out of a request, for [`after`] to answer with.
#[derive(Debug, Default)]
pub struct Planning {
    /// Whether the request was widened, so its answer is.
    widened: bool,
    /// The parent each written issue is given, by the id it is written under — `None` for a
    /// create, whose id the answer says.
    parents: Vec<(Option<String>, Value)>,
}

/// `request` as the plain document it widened, with every `parentId` an issue input carries
/// taken out and held for [`after`]; and what it held, the parent each existing issue had.
pub fn before(mut request: Value, data: &Value) -> (Value, Planning) {
    let mut planning = Planning::default();
    let query = request["query"].as_str().unwrap_or_default().to_owned();
    let Some(plain) = graphql::without_plans(&query) else {
        return (request, planning);
    };
    planning.widened = true;
    request["query"] = json!(plain);
    if !plain.trim_start().starts_with("mutation") {
        return (request, planning);
    }
    let Some(variables) = request.get_mut("variables").and_then(Value::as_object_mut) else {
        return (request, planning);
    };
    let names: Vec<String> = variables.keys().cloned().collect();
    for name in names {
        let Some(suffix) = name.strip_prefix("input") else {
            continue;
        };
        let id = variables
            .get(&format!("id{suffix}"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let Some(input) = variables.get_mut(&name).and_then(Value::as_object_mut) else {
            continue;
        };
        let parent = match input.remove("parentId") {
            Some(parent) => parent,
            // A whole write replaces the row, and keeps the parent it does not name.
            None => match &id {
                Some(id) => row(data, id)
                    .and_then(|row| row.get("_parent").cloned())
                    .unwrap_or(Value::Null),
                None => continue,
            },
        };
        let id = id.or_else(|| input.get("id").and_then(Value::as_str).map(str::to_owned));
        planning.parents.push((id, parent));
    }
    (request, planning)
}

/// `response` with every issue it holds given its parent, its Linear project and its team, and
/// every issue `before` saw written given its parent.
pub fn after(planning: Planning, mut response: Value, data: &mut Value) -> Value {
    if !planning.widened {
        return response;
    }
    for (id, parent) in planning.parents {
        let id = match id {
            Some(id) => Some(id),
            // A create with no chosen id: the one its answer names.
            None => created(&response),
        };
        if let Some(id) = id
            && let Some(row) = row_mut(data, &id)
        {
            if parent.is_null() {
                row.as_object_mut().map(|row| row.remove("_parent"));
            } else {
                row["_parent"] = parent;
            }
        }
    }
    if let Some(answer) = response.get_mut("data") {
        widen(answer, data);
    }
    response
}

/// The id the first `issueCreate` of `response` answers with.
fn created(response: &Value) -> Option<String> {
    fn find(value: &Value) -> Option<String> {
        match value {
            Value::Object(fields) => fields
                .get("issueCreate")
                .and_then(|payload| payload.pointer("/issue/id"))
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| fields.values().find_map(find)),
            _ => None,
        }
    }
    find(response)
}

/// Every issue node under `value` — an object with an `identifier` and a `project` — given
/// what the widening selected.
fn widen(value: &mut Value, data: &Value) {
    match value {
        Value::Object(fields) => {
            if fields.contains_key("identifier") && fields.contains_key("project") {
                let id = fields.get("id").and_then(Value::as_str).unwrap_or_default();
                let held = row(data, id);
                let linear_project = fields.remove("project").unwrap_or(Value::Null);
                fields.insert("linearProject".to_owned(), linear_project);
                fields.insert(
                    "project".to_owned(),
                    held.and_then(|row| row.get("_parent"))
                        .and_then(Value::as_str)
                        .map_or(Value::Null, |parent| json!({"id": parent})),
                );
                let key = held
                    .and_then(|row| row["team"].as_str())
                    .unwrap_or(DEFAULT_TEAM_KEY);
                fields.insert(
                    "team".to_owned(),
                    json!({"id": team_id(data, key), "key": key}),
                );
            }
            for child in fields.values_mut() {
                widen(child, data);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| widen(item, data)),
        _ => {}
    }
}

/// The id of the team `key` names.
fn team_id(data: &Value, key: &str) -> String {
    data["_linear_teams"]
        .as_array()
        .and_then(|teams| teams.iter().find(|team| team["key"] == key))
        .and_then(|team| team["id"].as_str())
        .unwrap_or(DEFAULT_TEAM_ID)
        .to_owned()
}

fn row<'a>(data: &'a Value, id: &str) -> Option<&'a Value> {
    data["tasks"]
        .as_array()?
        .iter()
        .find(|row| row["id"] == id || row["identifier"] == id)
}

fn row_mut<'a>(data: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    data["tasks"]
        .as_array_mut()?
        .iter_mut()
        .find(|row| row["id"] == id || row["identifier"] == id)
}

impl crate::fixtures::LinearWorkspace {
    /// The issue row this workspace holds under `id` — its backend id or its identifier — as a
    /// journey reads what a plan's write left: its `title`, its `team`, and its `_parent`.
    pub fn issue_row(&self, id: &str) -> Option<Value> {
        row(&self.state.lock().unwrap(), id).cloned()
    }

    /// Take the issue `id` from under its plan issue, as a person moving it out of one does.
    pub fn unfile_sub_issue(&self, id: &str) {
        let mut data = self.state.lock().unwrap();
        let row = data["tasks"]
            .as_array_mut()
            .and_then(|rows| rows.iter_mut().find(|row| row["id"] == id))
            .unwrap_or_else(|| panic!("the workspace holds {id}"));
        row.as_object_mut().map(|row| row.remove("_parent"));
    }

    /// Every issue row this workspace holds.
    pub fn issue_rows(&self) -> Vec<Value> {
        self.state.lock().unwrap()["tasks"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// Every file uploaded under `name`, oldest first: the content type its `fileUpload` asked
    /// for and the bytes its `PUT` sent.
    pub fn uploads_named(&self, name: &str) -> Vec<(String, Vec<u8>)> {
        let held = self.state.lock().unwrap();
        let mut uploads: Vec<(u64, String, Vec<u8>)> = held["_linear_uploads"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, upload)| upload["filename"] == name)
            .map(|(number, upload)| {
                (
                    number.parse().unwrap_or_default(),
                    upload["contentType"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    upload["content"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_u64)
                        .map(|byte| byte as u8)
                        .collect(),
                )
            })
            .collect();
        uploads.sort_by_key(|(number, _, _)| *number);
        uploads
            .into_iter()
            .map(|(_, kind, bytes)| (kind, bytes))
            .collect()
    }
}
