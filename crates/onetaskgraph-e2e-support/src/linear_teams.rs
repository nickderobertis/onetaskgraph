//! How the loopback Linear answers the documents about teams — which a credential can see, and
//! which team owns a team's workflow states — and the controls that give a workspace more than
//! its one team.
//!
//! The workspace's own team is `FIX`, as it always was; [`LinearWorkspace::add_team`] holds more
//! beside it, a sub-team among them, and [`LinearWorkspace::hide_team`] takes one out of what the
//! credential can see, so every document naming it, or an issue or project of it, answers as
//! Linear answers an id naming nothing. Real Linear answers `inheritWorkflowStatuses: true` with
//! `parent: null` for a top-level team (observed on 2026-12-20 for every team of the scratch
//! workspace), so the default team does too.
//!
//! A child of the fixture module, so it answers from the same held workspace the rest of the
//! loopback does; `linear_response` hands it these documents first.

use onetaskgraph_linear::graphql;
use serde_json::{Value, json};

use crate::fixtures::LinearWorkspace;

/// The key of the team every fixture workspace holds.
pub const DEFAULT_TEAM_KEY: &str = "FIX";
/// The id of that team, as the resolution read answers it.
pub const DEFAULT_TEAM_ID: &str = "TEAM-1";
/// That team's display name.
pub const DEFAULT_TEAM_NAME: &str = "Fixture";

/// Every team the workspace holds, the default one first, hidden ones included.
pub(crate) fn teams(data: &Value) -> Vec<Value> {
    let mut teams = vec![json!({
        "id": DEFAULT_TEAM_ID, "key": DEFAULT_TEAM_KEY, "name": DEFAULT_TEAM_NAME,
        "inheritWorkflowStatuses": true, "parent": null,
    })];
    for team in data["_linear_teams"].as_array().into_iter().flatten() {
        let key = team["key"].as_str().unwrap_or_default();
        if key.eq_ignore_ascii_case(DEFAULT_TEAM_KEY) {
            teams[0] = merged(&teams[0], team);
        } else {
            teams.push(merged(
                &json!({"name": key, "inheritWorkflowStatuses": true, "parent": null}),
                team,
            ));
        }
    }
    teams
}

fn merged(base: &Value, over: &Value) -> Value {
    let mut merged = base.clone();
    for (member, value) in over.as_object().into_iter().flatten() {
        merged[member] = value.clone();
    }
    merged
}

/// Whether the credential may see the team keyed `key`: every team the workspace holds, but one
/// [`LinearWorkspace::hide_team`] hid.
pub(crate) fn team_visible(data: &Value, key: &str) -> bool {
    !data["_linear_hidden_teams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|hidden| hidden.eq_ignore_ascii_case(key))
}

/// The key of the team an issue row is in: its own `team`, or the default team's.
pub(crate) fn issue_team(row: &Value) -> String {
    row["team"].as_str().unwrap_or(DEFAULT_TEAM_KEY).to_owned()
}

/// The keys of the teams a project row is shared with: its own `_teams`, else the `team` it was
/// created in, else the default team.
pub(crate) fn project_teams(row: &Value) -> Vec<String> {
    match (row["_teams"].as_array(), row["team"].as_str()) {
        (Some(teams), _) => teams
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        (None, Some(team)) => vec![team.to_owned()],
        (None, None) => vec![DEFAULT_TEAM_KEY.to_owned()],
    }
}

/// Whether the credential may read an issue row: whether its team is visible.
pub(crate) fn issue_visible(data: &Value, row: &Value) -> bool {
    team_visible(data, &issue_team(row))
}

/// Whether the credential may read a project row: whether any team it is shared with is.
pub(crate) fn project_visible(data: &Value, row: &Value) -> bool {
    project_teams(row)
        .iter()
        .any(|team| team_visible(data, team))
}

/// One team as a team node selects it, with its parent chain as far as `depth`.
fn node(data: &Value, team: &Value, depth: usize) -> Value {
    let mut node = json!({
        "id": team["id"], "key": team["key"], "name": team["name"],
        "inheritWorkflowStatuses": team["inheritWorkflowStatuses"],
        "parent": null,
    });
    if depth > 0
        && let Some(parent) = team["parent"].as_str()
        && let Some(held) = teams(data)
            .into_iter()
            .find(|held| held["key"].as_str() == Some(parent))
    {
        node["parent"] = self::node(data, &held, depth - 1);
    }
    node
}

/// The answer to `operation` when it is one of the team documents, `None` otherwise.
// llmlint: ignore[code_lands_in_the_domain_that_owns_it] AGENTS.md places every loopback server in this shared harness, once, so a Linear suite cannot answer a request of the loopback Linear from outside it; this is that loopback's answer to the Linear plugin's team documents.
pub(super) fn answer(
    operation: &str,
    vars: &Value,
    data: &mut Value,
) -> Option<Result<Value, &'static str>> {
    if operation == graphql::VISIBLE_TEAMS {
        let nodes: Vec<Value> = teams(data)
            .into_iter()
            .filter(|team| team_visible(data, team["key"].as_str().unwrap_or_default()))
            .map(|team| json!({"key": team["key"], "name": team["name"]}))
            .collect();
        return Some(Ok(json!({"teams": {"nodes": nodes}})));
    }
    if operation == graphql::TEAM_STATUS_OWNER {
        let key = vars["key"].as_str().unwrap_or_default();
        let nodes: Vec<Value> = teams(data)
            .into_iter()
            .filter(|team| {
                team["key"]
                    .as_str()
                    .is_some_and(|held| held.eq_ignore_ascii_case(key))
                    && team_visible(data, key)
            })
            .map(|team| node(data, &team, 3))
            .collect();
        return Some(Ok(json!({"teams": {"nodes": nodes}})));
    }
    if operation == graphql::PROJECT_VISIBLE {
        let id = vars["id"].as_str().unwrap_or_default();
        let Some(row) = data["projects"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == id))
            .filter(|row| project_visible(data, row))
        else {
            return Some(Err(graphql::PROJECT_NOT_FOUND_MESSAGE));
        };
        let teams: Vec<Value> = project_teams(row)
            .into_iter()
            .map(|key| json!({"key": key}))
            .collect();
        return Some(Ok(
            json!({"project": {"id": row["id"], "teams": {"nodes": teams}}}),
        ));
    }
    None
}

// llmlint: ignore-block[code_lands_in_the_domain_that_owns_it] Controls of the loopback Linear's private state, which only its request loop answers from: like `limit_children` they can only be methods of its handle, and the Linear suite's team journeys drive them.
impl LinearWorkspace {
    /// Hold a team keyed `key` named `name` beside the default one, with the id `TEAM-<key>`:
    /// a sub-team of `parent` taking its workflow states from it when `inherits`, and a team
    /// owning its own otherwise. Its workflow states are the workspace's, as a sub-team's are its
    /// parent's.
    pub fn add_team(&self, key: &str, name: &str, parent: Option<&str>, inherits: bool) {
        let mut data = self.state.lock().unwrap();
        let team = json!({
            "id": format!("TEAM-{key}"), "key": key, "name": name,
            "inheritWorkflowStatuses": inherits, "parent": parent,
        });
        match data["_linear_teams"].as_array_mut() {
            Some(teams) => teams.push(team),
            None => data["_linear_teams"] = json!([team]),
        }
    }

    /// Take the team keyed `key` out of what the credential can see: every read naming it, or an
    /// issue or project of it, answers as one naming nothing does.
    pub fn hide_team(&self, key: &str) {
        let mut data = self.state.lock().unwrap();
        match data["_linear_hidden_teams"].as_array_mut() {
            Some(hidden) => hidden.push(json!(key)),
            None => data["_linear_hidden_teams"] = json!([key]),
        }
    }

    /// Move the issue `id` into the team keyed `team`, as a person moving it in Linear does.
    pub fn move_issue_to_team(&self, id: &str, team: &str) {
        let mut data = self.state.lock().unwrap();
        let row = data["tasks"]
            .as_array_mut()
            .and_then(|rows| rows.iter_mut().find(|row| row["id"] == id))
            .unwrap_or_else(|| panic!("the workspace holds {id}"));
        row["team"] = json!(team);
    }

    /// Share the project `id` with exactly the teams `teams`.
    pub fn share_project(&self, id: &str, teams: &[&str]) {
        let mut data = self.state.lock().unwrap();
        let row = data["projects"]
            .as_array_mut()
            .and_then(|rows| rows.iter_mut().find(|row| row["id"] == id))
            .unwrap_or_else(|| panic!("the workspace holds project {id}"));
        row["_teams"] = json!(teams);
    }

    /// The key of the team the issue `id` is in.
    #[must_use]
    pub fn team_of(&self, id: &str) -> Option<String> {
        let data = self.state.lock().unwrap();
        data["tasks"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == id))
            .map(issue_team)
    }
}
// llmlint: ignore-end[code_lands_in_the_domain_that_owns_it]
