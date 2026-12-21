//! Which Linear teams a source's credential can see, and which team owns a team's statuses.
//!
//! **A team, project or issue the credential cannot read is refused before any write, and the
//! refusal says what the credential can see.** Linear answers a team filter that matches nothing,
//! and an id it will not show this credential, exactly as it answers one naming nothing at all,
//! so a refusal cannot tell the two apart and says so: it names the setting, the value, and every
//! team this credential can see, read with [`graphql::VISIBLE_TEAMS`] on the refusal's own path
//! alone — a source whose team resolves sends nothing it did not send before. A credential Linear
//! rejects outright is a different refusal ([`SourceError::Auth`]), raised before any of this.
//!
//! **A sub-team that inherits its statuses owns none.** Linear refuses a workflow state created on
//! such a team ("Sub-teams cannot create their own workflow states"): it takes its states from its
//! parent (`Team.inheritWorkflowStatuses`), a state can be added only there, and it then appears
//! for every team that inherits it. Real Linear answers `inheritWorkflowStatuses: true` for a
//! top-level team too — observed on 2026-12-20 for every team of the scratch workspace, each with
//! `parent: null` — so the flag alone moves nothing: a team owns its statuses unless it inherits
//! them *and* has a parent. [`StatusTeam::owning`] walks up while both hold.

use onetaskgraph_plugin_api::{SourceError, SourceName};
use serde_json::{Value, json};

use crate::{LinearSource, graphql};

/// A Linear team as `sources fields` reports the one owning a source's statuses: its key and its
/// name, as Linear spells them.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct StatusTeam {
    /// The team's key, as Linear spells it (`ENG`).
    pub key: String, // llmlint: ignore[invalid_states_unrepresentable] Copied verbatim from Linear's answer, which the read already required to be a string; the report's simple public contract is the key Linear spells.
    /// The team's display name, as Linear spells it.
    pub name: String, // llmlint: ignore[invalid_states_unrepresentable] Copied verbatim from Linear's answer, as `key` is.
}

impl StatusTeam {
    fn of(node: &Value) -> Result<Self, SourceError> {
        let field = |member: &str| {
            node.get(member)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| SourceError::Malformed {
                    message: format!("missing team {member}"),
                })
        };
        Ok(Self {
            key: field("key")?,
            name: field("name")?,
        })
    }

    /// The team whose workflow states `node` — one node of [`graphql::TEAM_STATUS_OWNER`] — uses:
    /// itself, unless it inherits its statuses and has a parent, and then whichever team that
    /// parent takes them from, as far up as the document selects.
    pub(crate) fn owning(node: &Value) -> Result<Self, SourceError> {
        let mut at = node;
        loop {
            let inherits = at
                .get("inheritWorkflowStatuses")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            match at.get("parent").filter(|parent| parent.is_object()) {
                Some(parent) if inherits => at = parent,
                _ => return Self::of(at),
            }
        }
    }
}

/// A team's own key and name, and the team owning its statuses, as `sources fields` reads them.
pub(crate) struct TeamStatuses {
    /// The team itself.
    pub(crate) team: StatusTeam,
    /// The team whose workflow states it uses: [`Self::team`] unless it inherits them.
    pub(crate) owner: StatusTeam,
}

impl TeamStatuses {
    /// Whether the team takes its workflow states from another, so none can be created on it.
    pub(crate) fn inherited(&self) -> bool {
        !self.team.key.eq_ignore_ascii_case(&self.owner.key)
    }
}

/// What kind of thing a refusal names, in its words.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Unseen {
    Team,
    Project,
    Issue,
}

impl Unseen {
    const fn noun(self) -> &'static str {
        match self {
            Self::Team => "team",
            Self::Project => "Linear project",
            Self::Issue => "issue",
        }
    }
}

impl LinearSource {
    /// The refusal of a `what` this credential cannot read, which `setting` names as `value`:
    /// naming every team the credential can see, read here, on the refusal's own path.
    pub(crate) async fn unseen(&self, what: Unseen, setting: &str, value: &str) -> SourceError {
        let visible = match self.send(graphql::VISIBLE_TEAMS, json!({})).await {
            Ok(data) => visible_teams(&data),
            // A credential rejected outright is that refusal, not this one.
            Err(error @ SourceError::Auth { .. }) => return error,
            Err(_) => None,
        };
        let seen = match visible {
            Some(teams) if teams.is_empty() => "none".to_owned(),
            Some(teams) => teams.join(", "),
            None => "(could not be listed)".to_owned(),
        };
        unseen_refusal(&self.name, what, setting, value, &seen)
    }

    /// The configured team, and the team that owns its workflow states — refused, naming every
    /// team the credential can see, when the credential cannot see the configured one.
    pub(crate) async fn team_statuses(&self, team: &str) -> Result<TeamStatuses, SourceError> {
        let data = self
            .send(graphql::TEAM_STATUS_OWNER, json!({"key": team}))
            .await?;
        let nodes = data
            .pointer("/teams/nodes")
            .and_then(Value::as_array)
            .ok_or_else(|| SourceError::Malformed {
                message: "missing teams.nodes".into(),
            })?;
        match nodes.as_slice() {
            [] => Err(self.unseen(Unseen::Team, "config.team", team).await),
            [node] => Ok(TeamStatuses {
                team: StatusTeam::of(node)?,
                owner: StatusTeam::owning(node)?,
            }),
            several => Err(SourceError::Refused {
                message: format!(
                    "source {} cannot resolve the configured team {team:?}: found {} matches; \
                     next: set team to the key of exactly one team this credential can see",
                    self.name,
                    several.len()
                ),
            }),
        }
    }

    /// Refuse a configured Linear project this credential cannot read, naming every team it can.
    pub(crate) async fn project_visible(&self, project: &str) -> Result<(), SourceError> {
        match self
            .send_to_read(
                graphql::PROJECT_VISIBLE,
                json!({"id": project}),
                crate::Refusal::project_missing,
            )
            .await?
        {
            Some(data) if data.get("project").is_some_and(Value::is_object) => Ok(()),
            _ => Err(self
                .unseen(Unseen::Project, "config.project", project)
                .await),
        }
    }
}

/// Every team [`graphql::VISIBLE_TEAMS`] answered, as `KEY (name)`, or `None` when the answer
/// holds no list.
fn visible_teams(data: &Value) -> Option<Vec<String>> {
    let nodes = data.pointer("/teams/nodes")?.as_array()?;
    Some(
        nodes
            .iter()
            .filter_map(|node| {
                let key = node.get("key")?.as_str()?;
                Some(match node.get("name").and_then(Value::as_str) {
                    Some(name) => format!("{key} ({name})"),
                    None => key.to_owned(),
                })
            })
            .collect(),
    )
}

/// The words of a refusal of a `what` this credential cannot read: the setting, the value, that
/// it may not exist or not be visible, and the teams it can see.
pub(crate) fn unseen_refusal(
    source: &SourceName,
    what: Unseen,
    setting: &str,
    value: &str,
    seen: &str,
) -> SourceError {
    SourceError::Refused {
        message: format!(
            "source {source} cannot read the {noun} {value:?} that {setting} names: it may not \
             exist, or may not be visible to this credential; the teams this credential can see \
             are: {seen}; nothing was written; next: set {setting} to a {noun} of one of those \
             teams, or use a credential that can see it",
            noun = what.noun()
        ),
    }
}
