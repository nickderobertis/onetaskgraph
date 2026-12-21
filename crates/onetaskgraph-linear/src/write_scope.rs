//! Which Linear items a source may write: `write_teams` and `write_items`.
//!
//! **Every write is held, before it is sent, to where its target is now.** The one place every
//! mutation crosses — [`LinearSource::answer_keeping`](super::LinearSource) — hands each one here
//! first, an aliased batch alias by alias, while either setting is given. Each root names its
//! targets in its own variables: the item an update, a delete or a comment edit addresses, the
//! team and project a create lands in, the parent it is filed under, both ends of a relation.
//! Each target is read afresh for the write, never from anything an earlier read held, so an
//! issue a person moved to another team since this source last read it is refused as where it is
//! now. A root this module does not know is refused rather than let through.
//!
//! - **`write_teams`** names the teams a write may reach. An issue's team, every team a project is
//!   shared with, a document's team or its project's teams, the team a create or a workflow state
//!   names: each must be one of them, or nothing is sent. A project status belongs to the whole
//!   workspace, so creating one is refused while the setting is given.
//! - **`write_items: own`** writes only to the items this source created and the issues adopted
//!   into a plan with `project copy --into`. Under it, every long form a write sends carries
//!   [`OWNED_KEY`] in its slot, and every answer is read with it taken back off, so no caller and
//!   no other part of this source ever sees it; an issue carrying [`ADOPTED_KEY`] is owned too.
//!   A write to any other item — its fields, status, comments, attachments, parent, or a relation
//!   at either end — is refused. A new issue created in a person's project, or under a person's
//!   plan issue, is a write to the new issue alone, and is allowed. An item written only while the
//!   setting was `any` carries no marker, and is not this source's under `own`.
//!
//! With neither set, nothing here runs and every request is what it was.
//!
//! An item the read cannot find is let through to the write, which Linear then refuses as naming
//! nothing, exactly as it does with neither setting: the refusal of a target outside the scope is
//! about a target that is there.

use std::collections::BTreeMap;

use onetaskgraph_plugin_api::{NativeId, SourceError};
use serde_json::{Value, json};

use super::plans::ADOPTED_KEY;
use super::{Keep, LinearSource, Refusal, Under400, graphql, plans, slot};

/// The reserved key every long form a `write_items: own` source writes carries in its slot,
/// `true`: what tells this source later that it created the item.
pub const OWNED_KEY: &str = "onetaskgraph.owned";

/// Which items a `linear` source may write; see [`LinearConfig`](super::LinearConfig)'s
/// `write_items`.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    serde::Deserialize,
    serde::Serialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "LinearWriteItems")]
pub enum WriteItems {
    /// Any item the credential can write: what this source has always done.
    #[default]
    Any,
    /// Only the items this source created, and the issues adopted with `project copy --into`.
    Own,
}

tokio::task_local! {
    /// The issue an adoption in progress writes, which `own` lets that write reach.
    static ADOPTING: String;
}

/// `future`, run with the issue `id` writable under `write_items: own` while it is adopted.
pub(crate) async fn adopting<F: std::future::Future>(id: String, future: F) -> F::Output {
    ADOPTING.scope(id, future).await
}

/// What one write reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    /// An existing item the write changes: held to both settings.
    Item(Item),
    /// An existing item a new one is filed in or under: held to `write_teams` alone.
    Into(Item),
    /// A team, by id, a write lands in.
    Team(String),
    /// Something of the whole workspace, which no team holds.
    Workspace(&'static str),
    /// A root this module does not know.
    Unknown(String),
}

/// An item a target names, by kind and id.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Issue(String),
    Project(String),
    Document(String),
    Comment(String),
    IssueRelation(String),
    ProjectRelation(String),
}

/// One item as the scope read answers it: its id, the keys of the teams it is in or shared with,
/// and whether this source created or adopted it.
struct Held {
    id: String,
    alias: Option<String>,
    /// The Linear project whose teams a document's are, named in a refusal.
    within: Option<String>,
    teams: Vec<String>,
    owned: bool,
}

impl Held {
    /// How a refusal names this item, reached through `item`: by the noun of what it is, a
    /// comment's or a relation's by the item it is on, and a document by its project too.
    fn named(&self, item: &Item) -> String {
        let id = match &self.alias {
            Some(alias) if *alias != self.id => format!("{} ({alias})", self.id),
            _ => self.id.clone(),
        };
        match &self.within {
            Some(project) => format!(
                "{} {id}, filed in the Linear project {project},",
                noun_of_owner(item)
            ),
            None => format!("{} {id}", noun_of_owner(item)),
        }
    }
}

/// The root field a single-root document selects.
fn root_of(single: &str) -> &str {
    let body = single
        .split_once('{')
        .map_or("", |(_, body)| body)
        .trim_start();
    body.split(|c: char| c == '(' || c == '{' || c.is_whitespace())
        .next()
        .unwrap_or_default()
}

/// A string member at `pointer` of `variables`.
fn string_at(variables: &Value, pointer: &str) -> Option<String> {
    variables
        .pointer(pointer)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Every target one single-root mutation reaches, read off its variables.
fn targets_of(single: &str, variables: &Value) -> Vec<Target> {
    let root = root_of(single);
    let id = || string_at(variables, "/id");
    let input = |member: &str| string_at(variables, &format!("/input/{member}"));
    let mut targets = Vec::new();
    let mut push = |target: Option<Target>| targets.extend(target);
    match root {
        "issueCreate" => {
            push(input("teamId").map(Target::Team));
            push(input("projectId").map(|id| Target::Into(Item::Project(id))));
            push(input("parentId").map(|id| Target::Into(Item::Issue(id))));
        }
        "issueUpdate" => {
            push(id().map(|id| Target::Item(Item::Issue(id))));
            push(input("teamId").map(Target::Team));
            push(input("projectId").map(|id| Target::Into(Item::Project(id))));
            push(input("parentId").map(|id| Target::Into(Item::Issue(id))));
        }
        "issueDelete" => push(id().map(|id| Target::Item(Item::Issue(id)))),
        "projectCreate" => {
            for team in variables
                .pointer("/input/teamIds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                push(Some(Target::Team(team.to_owned())));
            }
        }
        "projectUpdate" | "projectDelete" => {
            push(id().map(|id| Target::Item(Item::Project(id))));
            for team in variables
                .pointer("/input/teamIds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                push(Some(Target::Team(team.to_owned())));
            }
        }
        "documentCreate" => {
            push(input("projectId").map(|id| Target::Into(Item::Project(id))));
            push(input("teamId").map(Target::Team));
        }
        "documentUpdate" | "documentDelete" => {
            push(id().map(|id| Target::Item(Item::Document(id))));
            push(input("projectId").map(|id| Target::Into(Item::Project(id))));
        }
        "commentCreate" => {
            push(input("issueId").map(|id| Target::Item(Item::Issue(id))));
            push(input("projectId").map(|id| Target::Item(Item::Project(id))));
            if input("documentContentId").is_some() {
                push(Some(Target::Unknown("commentCreate on a document".into())));
            }
        }
        "commentUpdate" | "commentDelete" => push(id().map(|id| Target::Item(Item::Comment(id)))),
        "issueRelationCreate" => {
            push(input("issueId").map(|id| Target::Item(Item::Issue(id))));
            push(input("relatedIssueId").map(|id| Target::Item(Item::Issue(id))));
        }
        "issueRelationDelete" => push(id().map(|id| Target::Item(Item::IssueRelation(id)))),
        "projectRelationCreate" => {
            push(input("projectId").map(|id| Target::Item(Item::Project(id))));
            push(input("relatedProjectId").map(|id| Target::Item(Item::Project(id))));
        }
        "projectRelationDelete" => push(id().map(|id| Target::Item(Item::ProjectRelation(id)))),
        "workflowStateCreate" => push(input("teamId").map(Target::Team)),
        "projectStatusCreate" => push(Some(Target::Workspace("a project status"))),
        // An upload's bytes reach no item until the write that references them, which is held.
        "fileUpload" => {}
        other => push(Some(Target::Unknown(other.to_owned()))),
    }
    targets
}

/// Whether `metadata`, an item's raw slot, says this source created or adopted it.
fn owned_by(metadata: &BTreeMap<String, Value>) -> bool {
    metadata.get(OWNED_KEY) == Some(&Value::Bool(true))
        || metadata.get(ADOPTED_KEY) == Some(&Value::Bool(true))
}

/// The raw slot of `long_form`, or an empty one.
fn raw_slot(long_form: Option<&str>) -> BTreeMap<String, Value> {
    long_form
        .and_then(|text| {
            let tail = slot::tail(text).ok()??;
            tail.metadata(text).ok()
        })
        .unwrap_or_default()
}

/// The keys of every team node in `nodes`.
fn keys_of(nodes: Option<&Value>) -> Vec<String> {
    nodes
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|node| node.get("key").and_then(Value::as_str).map(str::to_owned))
        .collect()
}

impl Item {
    const fn noun(&self) -> &'static str {
        match self {
            Self::Issue(_) => "issue",
            Self::Project(_) => "Linear project",
            Self::Document(_) => "document",
            Self::Comment(_) => "comment",
            Self::IssueRelation(_) => "issue relation",
            Self::ProjectRelation(_) => "project relation",
        }
    }
}

impl LinearSource {
    /// Whether either setting is given, so writes are held here.
    pub(crate) fn scoped(&self) -> bool {
        self.write_teams.is_some() || self.write_items == WriteItems::Own
    }

    /// Whether long forms a write sends carry [`OWNED_KEY`].
    pub(crate) fn stamps_ownership(&self) -> bool {
        self.write_items == WriteItems::Own
    }

    /// Refuse `query`, a mutation sent with `variables`, when it reaches anything outside the
    /// configured scope; nothing is sent then.
    pub(crate) async fn hold_to_scope(
        &self,
        query: &str,
        variables: &Value,
    ) -> Result<(), SourceError> {
        if !self.scoped() {
            return Ok(());
        }
        let singles: Vec<(&str, Value)> = match graphql::decomposed(query) {
            Some(singles) => singles
                .into_iter()
                .enumerate()
                .map(|(at, single)| (single, graphql::alias_variables(variables, at)))
                .collect(),
            None => vec![(query, variables.clone())],
        };
        let mut targets = Vec::new();
        for (single, variables) in &singles {
            for target in targets_of(single, variables) {
                if !targets.contains(&target) {
                    targets.push(target);
                }
            }
        }
        self.hold_targets(targets).await
    }

    /// Refuse, before any asset is uploaded, an issue write — of the issue `existing` names, or
    /// a create filed in `project` under the running placement — outside the configured scope: an
    /// upload is sent before the write that references it, so the write's own hold would come
    /// too late.
    pub(crate) async fn hold_issue_upload(
        &self,
        existing: Option<&NativeId>,
        project: Option<&NativeId>,
    ) -> Result<(), SourceError> {
        if !self.scoped() {
            return Ok(());
        }
        if let Some(id) = existing {
            return self
                .hold_targets(vec![Target::Item(Item::Issue(id.0.clone()))])
                .await;
        }
        if self.write_teams.is_none() {
            return Ok(());
        }
        let mut targets = vec![Target::Team(self.team_id().await?.0)];
        targets.extend(
            self.filed_in(project, "task")?
                .map(|id| Target::Into(Item::Project(id))),
        );
        targets.extend(
            plans::placed()
                .and_then(|placed| placed.parent)
                .map(|id| Target::Into(Item::Issue(id))),
        );
        self.hold_targets(targets).await
    }

    /// [`Self::hold_issue_upload`] for a Linear document: the one `existing` names, or a create
    /// filed in `project` — or in the configured team when it names none.
    pub(crate) async fn hold_document_upload(
        &self,
        existing: Option<&NativeId>,
        project: Option<&NativeId>,
    ) -> Result<(), SourceError> {
        if !self.scoped() {
            return Ok(());
        }
        if let Some(id) = existing {
            return self
                .hold_targets(vec![Target::Item(Item::Document(id.0.clone()))])
                .await;
        }
        if self.write_teams.is_none() {
            return Ok(());
        }
        let target = match self.filed_in(project, "document")? {
            Some(id) => Target::Into(Item::Project(id)),
            None => Target::Team(self.team_id().await?.0),
        };
        self.hold_targets(vec![target]).await
    }

    async fn hold_targets(&self, targets: Vec<Target>) -> Result<(), SourceError> {
        for target in targets {
            match target {
                Target::Unknown(root) => {
                    return Err(self.refused(&format!(
                        "it cannot tell which items the Linear write {root} reaches, so it sends \
                         none while write_teams or write_items is set"
                    )));
                }
                Target::Workspace(what) => {
                    if self.write_teams.is_some() {
                        return Err(self.refused(&format!(
                            "{what} belongs to the whole workspace, not to a team config.write_teams \
                             names"
                        )));
                    }
                }
                Target::Team(id) => {
                    if self.write_teams.is_some() {
                        let key = self.team_key(&id).await?;
                        if let Some(key) = key
                            && let Some(allowed) = &self.write_teams
                            && !allowed.iter().any(|team| team.eq_ignore_ascii_case(&key))
                        {
                            return Err(self.refused(&format!(
                                "the write lands in team {key}, and config.write_teams names only {}",
                                allowed.join(", ")
                            )));
                        }
                    }
                }
                Target::Into(item) => {
                    if self.write_teams.is_some() {
                        for held in self.read_held(&item).await? {
                            self.hold_teams(&held.named(&item), &held.teams)?;
                        }
                    }
                }
                Target::Item(item) => {
                    for held in self.read_held(&item).await? {
                        self.hold_teams(&held.named(&item), &held.teams)?;
                        if self.write_items == WriteItems::Own && !held.owned {
                            let adopting = ADOPTING.try_with(Clone::clone).ok();
                            let adopted_now = adopting.is_some_and(|adopted| {
                                adopted == held.id || Some(&adopted) == held.alias.as_ref()
                            });
                            if !adopted_now {
                                return Err(self.refused(&format!(
                                    "config.write_items is `own`, and the {} is neither one this \
                                     source created nor an issue adopted with `project copy --into`",
                                    held.named(&item).trim_end_matches(',')
                                )));
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Refuse an item in, or shared with, any team `write_teams` does not name.
    fn hold_teams(&self, what: &str, teams: &[String]) -> Result<(), SourceError> {
        let Some(allowed) = &self.write_teams else {
            return Ok(());
        };
        let outside: Vec<&String> = teams
            .iter()
            .filter(|key| !allowed.iter().any(|team| team.eq_ignore_ascii_case(key)))
            .collect();
        if outside.is_empty() {
            return Ok(());
        }
        let place = match teams {
            [only] => format!("is in team {only}"),
            _ => format!(
                "is shared with the teams {}, of which {} {} not named",
                teams.join(", "),
                outside
                    .iter()
                    .map(|key| key.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                if outside.len() == 1 { "is" } else { "are" }
            ),
        };
        Err(self.refused(&format!(
            "the {what} {place}, and config.write_teams names only {}",
            allowed.join(", ")
        )))
    }

    fn refused(&self, why: &str) -> SourceError {
        SourceError::Refused {
            message: format!(
                "source {} refused a write: {why}; nothing was sent; next: write to an item the \
                 setting allows, or change the source's write_teams or write_items",
                self.name
            ),
        }
    }

    /// A scope read, answered as Linear stored it — with [`OWNED_KEY`] still in each slot — or
    /// `None` when `missing` says the item is not there.
    async fn read_stored(
        &self,
        query: &str,
        variables: Value,
        missing: fn(&Refusal) -> bool,
    ) -> Result<Option<Value>, SourceError> {
        // Boxed: the read crosses the transport every mutation is held at, which is how it
        // reaches here.
        match Box::pin(self.answer_keeping(query, variables, Under400::Unavailable, Keep::Stored))
            .await?
        {
            Ok((_, stored)) => Ok(stored),
            Err(refusal) if missing(&refusal) => Ok(None),
            Err(refusal) => Err(refusal.into_error()),
        }
    }

    /// The key of the team `id` names, or `None` when there is none.
    async fn team_key(&self, id: &str) -> Result<Option<String>, SourceError> {
        let data = self
            .read_stored(graphql::SCOPE_TEAM, json!({"id": id}), |_| false)
            .await?;
        Ok(data
            .as_ref()
            .and_then(|data| data.pointer("/team/key"))
            .and_then(Value::as_str)
            .map(str::to_owned))
    }

    /// Each existing item `item` reaches — a comment's item, a relation's two ends — as the scope
    /// read answers it now; none when it is not there.
    async fn read_held(&self, item: &Item) -> Result<Vec<Held>, SourceError> {
        Ok(match item {
            Item::Issue(id) => self.held_issue(id).await?.into_iter().collect(),
            Item::Project(id) => {
                if self.issue_plans() {
                    return Ok(self.held_issue(id).await?.into_iter().collect());
                }
                self.held_project(id).await?.into_iter().collect()
            }
            Item::Document(id) => {
                if self.issue_plans() {
                    return Ok(self.held_issue(id).await?.into_iter().collect());
                }
                let Some(data) = self
                    .read_stored(
                        graphql::SCOPE_DOCUMENT,
                        json!({"id": id}),
                        Refusal::document_missing,
                    )
                    .await?
                else {
                    return Ok(Vec::new());
                };
                let document = &data["document"];
                let mut teams = keys_of(document.pointer("/project/teams/nodes"));
                if let Some(team) = document.pointer("/team/key").and_then(Value::as_str)
                    && !teams.iter().any(|held| held == team)
                {
                    teams.push(team.to_owned());
                }
                vec![Held {
                    id: id.clone(),
                    alias: None,
                    within: document
                        .pointer("/project/id")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    teams,
                    owned: owned_by(&raw_slot(document["content"].as_str())),
                }]
            }
            Item::Comment(id) => {
                let Some(data) = self
                    .read_stored(
                        graphql::SCOPE_COMMENT,
                        json!({"id": id}),
                        Refusal::comment_missing,
                    )
                    .await?
                else {
                    return Ok(Vec::new());
                };
                let comment = &data["comment"];
                if let Some(issue) = comment.pointer("/issue/id").and_then(Value::as_str) {
                    self.held_issue(issue).await?.into_iter().collect()
                } else if let Some(project) = comment["projectId"].as_str() {
                    self.held_project(project).await?.into_iter().collect()
                } else {
                    return Err(self.refused(&format!(
                        "the comment {id} is on neither an issue nor a project"
                    )));
                }
            }
            Item::IssueRelation(id) | Item::ProjectRelation(id) => {
                let issues = matches!(item, Item::IssueRelation(_));
                let (query, near, far) = if issues {
                    (
                        graphql::SCOPE_ISSUE_RELATION,
                        "/issueRelation/issue/id",
                        "/issueRelation/relatedIssue/id",
                    )
                } else {
                    (
                        graphql::SCOPE_PROJECT_RELATION,
                        "/projectRelation/project/id",
                        "/projectRelation/relatedProject/id",
                    )
                };
                let data = self
                    .read_stored(query, json!({"id": id}), |_| false)
                    .await?
                    .unwrap_or_default();
                let mut held = Vec::new();
                for end in [near, far] {
                    let Some(end) = data.pointer(end).and_then(Value::as_str) else {
                        return Err(self.refused(&format!(
                            "Linear did not say which items the {} {id} joins",
                            item.noun()
                        )));
                    };
                    if issues {
                        held.extend(self.held_issue(end).await?);
                    } else {
                        held.extend(self.held_project(end).await?);
                    }
                }
                held
            }
        })
    }

    async fn held_issue(&self, id: &str) -> Result<Option<Held>, SourceError> {
        let Some(data) = self
            .read_stored(
                graphql::SCOPE_ISSUE,
                json!({"id": id}),
                Refusal::entity_missing,
            )
            .await?
        else {
            return Ok(None);
        };
        let issue = &data["issue"];
        Ok(Some(Held {
            id: issue["id"].as_str().unwrap_or(id).to_owned(),
            alias: issue["identifier"].as_str().map(str::to_owned),
            within: None,
            teams: issue
                .pointer("/team/key")
                .and_then(Value::as_str)
                .map(|key| vec![key.to_owned()])
                .unwrap_or_default(),
            owned: owned_by(&raw_slot(issue["description"].as_str())),
        }))
    }

    async fn held_project(&self, id: &str) -> Result<Option<Held>, SourceError> {
        let Some(data) = self
            .read_stored(
                graphql::SCOPE_PROJECT,
                json!({"id": id}),
                Refusal::project_missing,
            )
            .await?
        else {
            return Ok(None);
        };
        let project = &data["project"];
        Ok(Some(Held {
            id: id.to_owned(),
            alias: None,
            within: None,
            teams: keys_of(project.pointer("/teams/nodes")),
            owned: owned_by(&raw_slot(project["content"].as_str())),
        }))
    }
}

/// What a refusal under `own` calls the item it names: a comment's or a relation's own words are
/// replaced by the item it is on, which the refusal names.
const fn noun_of_owner(item: &Item) -> &'static str {
    match item {
        Item::Issue(_) | Item::Comment(_) | Item::IssueRelation(_) => "issue",
        Item::Project(_) | Item::ProjectRelation(_) => "Linear project",
        Item::Document(_) => "document",
    }
}

/// `long_form`'s slot with [`OWNED_KEY`] taken off, as every answer is read: `None` when it held
/// no such key, and otherwise the slot it holds without it — empty when that was all it held.
pub(crate) fn without_owned(metadata: &BTreeMap<String, Value>) -> Option<BTreeMap<String, Value>> {
    metadata.contains_key(OWNED_KEY).then(|| {
        let mut rest = metadata.clone();
        rest.remove(OWNED_KEY);
        rest
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_write_names_its_targets_and_an_unknown_root_is_refused() {
        assert_eq!(root_of(graphql::ISSUE_CREATE), "issueCreate");
        assert_eq!(root_of(graphql::COMMENT_DELETE), "commentDelete");
        assert_eq!(
            targets_of(
                graphql::ISSUE_RELATION_CREATE,
                &json!({"input": {"issueId": "I-1", "relatedIssueId": "I-2"}})
            ),
            vec![
                Target::Item(Item::Issue("I-1".into())),
                Target::Item(Item::Issue("I-2".into()))
            ]
        );
        assert_eq!(
            targets_of(
                graphql::ISSUE_CREATE,
                &json!({"input": {"teamId": "T", "projectId": "P", "parentId": "I"}})
            ),
            vec![
                Target::Team("T".into()),
                Target::Into(Item::Project("P".into())),
                Target::Into(Item::Issue("I".into()))
            ]
        );
        let unknown = format!("{}{{ somethingNew(id:1){{success}} }}", "mutation");
        assert_eq!(
            targets_of(&unknown, &json!({})),
            vec![Target::Unknown("somethingNew".into())]
        );
        assert!(targets_of(graphql::FILE_UPLOAD, &json!({})).is_empty());
    }

    /// Every mutation root this crate sends — each mutation document literal, found as the plugin
    /// suite's classification test finds them — is one this module names the targets of,
    /// so no write this source makes is refused for its root alone.
    #[test]
    fn every_mutation_root_this_source_sends_is_one_the_scope_knows() {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut roots = Vec::new();
        for entry in std::fs::read_dir(&source).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (at, _) in text.match_indices("\"mutation") {
                let literal = &text[at + 1..];
                let Some(open) = literal.find('{') else {
                    continue;
                };
                if literal[..open].contains('"') {
                    continue;
                }
                let root: String = literal[open + 1..]
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if !root.is_empty() {
                    roots.push(root);
                }
            }
        }
        assert!(roots.len() > 10, "the scan found the mutations: {roots:?}");
        for root in roots {
            let document = format!("{}{{ {root}(id:$id){{success}} }}", "mutation");
            assert!(
                !targets_of(&document, &json!({}))
                    .iter()
                    .any(|target| matches!(target, Target::Unknown(_))),
                "{root} reaches targets the scope does not name"
            );
        }
    }
}
