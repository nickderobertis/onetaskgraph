//! A spike's probe: which comments Linear's API lets a client create for a document.
//!
//! It creates one throwaway project and one document in it on the scratch team
//! `LINEAR_WRITE_TEAM` names, records Linear's answer to each case, removes everything it
//! created and reads that back. Every line it prints is the probe's own synthetic text or
//! Linear's refusal, with ids and addresses replaced, because the CI log is public.
//!
//! `cargo test --locked -p onetaskgraph-linear --test comment_probe -- --nocapture`
//!
//! `fixtures/approval-comment.md` and `approval-comment-edited.md` are what
//! `ApprovalComment::body("linear")` of `onetaskgraph-core` rendered for two synthetic
//! records; no plugin crate may depend on the engine, so they are held as its output.
use std::{
    env,
    io::Write,
    time::{Duration, Instant},
};

use onetaskgraph_linear::{LIVE_ARTIFACT_TITLE_PREFIX, graphql};
use onetaskgraph_live::artifact::{Run, Stamp, now_micros};
use onetaskgraph_live::{Credential, Exclusivity, Session, missing, required};
use serde_json::{Value, json};
use uuid::Uuid;

const APPROVAL: &str = include_str!("fixtures/approval-comment.md");
const APPROVAL_EDITED: &str = include_str!("fixtures/approval-comment-edited.md");

const CONTENT: &str = r#"# Probe design

This synthetic document has **bold text** and [a link](https://example.com/probe) in a paragraph.

## Goals

The violet lighthouse counts seven paper boats at noon.

* First synthetic goal
* Second synthetic goal with **bold text**

## Budgets

| Budget | Limit |
| -- | -- |
| probe-budget | 10 requests |

## Contracts

```json
{"probe": true}
```

+++ Probe details

A collapsed synthetic paragraph.

+++

+++ onetaskgraph metadata

`{"onetaskgraph.item_kind":"document","probe.key":"probe value"}`

+++"#;

const TEAM: &str =
    "query($key:String!){ teams(filter:{key:{eqIgnoreCase:$key}}){nodes{id}} viewer{id} }";
const PROJECT_CREATE: &str =
    "mutation($input:ProjectCreateInput!){ projectCreate(input:$input){success} }";
const DOCUMENT_CREATE: &str =
    "mutation($input:DocumentCreateInput!){ documentCreate(input:$input){success} }";
const DOCUMENT: &str = "query($id:String!){ document(id:$id){ documentContentId content archivedAt trashed comments{nodes{id quotedText}} } }";
const PROJECT: &str =
    "query($id:String!){ project(id:$id){ archivedAt trashed comments{nodes{id}} } }";
const CREATE: &str = "mutation($input:CommentCreateInput!){ commentCreate(input:$input){success comment{id quotedText}} }";
const UPDATE: &str = "mutation($id:String!,$input:CommentUpdateInput!){ commentUpdate(id:$id,input:$input){success comment{id}} }";
const COMMENT: &str = "query($id:String){ comment(id:$id){ id } }";
const LISTED: &str = "query($document:ID!,$project:ID!){ documents(filter:{id:{eq:$document}}){nodes{id}} projects(filter:{id:{eq:$project}}){nodes{id}} }";

struct Probe {
    key: String,
    /// Each id this run handles, with the placeholder printed for it.
    known: Vec<(String, &'static str)>,
    project: String,
    document: String,
    /// The approval comment, while it may still exist.
    comment: Option<String>,
}

/// What a read by one route held for the approval comment, and when.
const ROUTES: [(&str, &str, &str); 4] = [
    (
        "Project.comments",
        "query($project:String!){ project(id:$project){ comments{nodes{id body editedAt projectId documentContentId user{id}}} } }",
        "/project/comments/nodes",
    ),
    (
        "Project.comments(includeArchived)",
        "query($project:String!){ project(id:$project){ comments(includeArchived:true){nodes{id body editedAt projectId documentContentId user{id}}} } }",
        "/project/comments/nodes",
    ),
    (
        "comments(filter: project)",
        "query($project:ID!){ comments(filter:{project:{id:{eq:$project}}}){nodes{id body editedAt projectId documentContentId user{id}}} }",
        "/comments/nodes",
    ),
    (
        "comment(id)",
        "query($comment:String){ comment(id:$comment){ id body editedAt projectId documentContentId user{id} } }",
        "/comment",
    ),
];

impl Probe {
    /// `text` with every id this run knows, every other UUID and every Linear address replaced.
    fn redacted(&self, text: &str) -> String {
        let mut text = text.replace(&self.key, "<key>");
        for (id, name) in &self.known {
            text = text.replace(id, name);
        }
        text.split_inclusive(|c: char| !(c.is_ascii_alphanumeric() || "-:/._".contains(c)))
            .map(|word| {
                let end = word
                    .trim_end_matches(|c: char| !c.is_ascii_alphanumeric())
                    .len();
                let (token, rest) = word.split_at(end);
                if token.contains("linear.app") {
                    format!("<address>{rest}")
                } else if Uuid::parse_str(token).is_ok() {
                    format!("<id>{rest}")
                } else {
                    word.to_owned()
                }
            })
            .collect()
    }

    /// One line on the real standard error, which libtest does not capture from a passing test.
    fn say(&self, case: &str, what: &str) {
        let line = format!("probe | {case} | {}\n", self.redacted(what));
        std::io::stderr()
            .write_all(line.as_bytes())
            .expect("standard error");
    }

    /// Linear's data, or its refusal: each error's message, code and type, and the HTTP status.
    async fn send(&self, query: &str, variables: Value) -> Result<Value, String> {
        let response = reqwest::Client::new()
            .post("https://api.linear.app/graphql")
            .header("Authorization", &self.key)
            .timeout(Duration::from_secs(30))
            .json(&json!({"query":query,"variables":variables}))
            .send()
            .await
            .map_err(|error| format!("unreachable: {}", error.without_url()))?;
        let status = response.status().as_u16();
        let body: Value = response
            .json()
            .await
            .map_err(|_| format!("HTTP {status} with no JSON"))?;
        match body.get("errors").and_then(Value::as_array) {
            Some(errors) if !errors.is_empty() => Err(errors
                .iter()
                .map(|error| {
                    let extension = |name: &str| error["extensions"][name].clone();
                    json!({
                        "http": status,
                        "message": error["message"],
                        "code": extension("code"),
                        "type": extension("type"),
                        "userPresentableMessage": extension("userPresentableMessage"),
                    })
                    .to_string()
                })
                .collect::<Vec<_>>()
                .join(" ")),
            _ => Ok(body["data"].clone()),
        }
    }

    async fn confirmed(&self, query: &str, variables: Value, at: &str) -> Result<Value, String> {
        let data = self.send(query, variables).await?;
        if data.pointer(at) == Some(&Value::Bool(true)) {
            return Ok(data);
        }
        Err(format!("Linear did not confirm {at}"))
    }

    /// The new-thread cases on the document's content, each answered or refused.
    async fn document_cases(&self, content: &str, round: &str) {
        for (case, quote) in [
            ("1a metadata heading", Some("onetaskgraph metadata")),
            ("1b text inside the metadata section", Some("probe value")),
            (
                "1c sentence occurring once",
                Some("The violet lighthouse counts seven paper boats at noon."),
            ),
            ("1d heading text", Some("Goals")),
            ("control: no quotedText", None),
        ] {
            let case = format!("{case} ({round})");
            let mut input = json!({"documentContentId":content,"body":"Synthetic probe comment."});
            if let Some(quote) = quote {
                input["quotedText"] = json!(quote);
            }
            self.say(&case, &format!("sent commentCreate {input}"));
            match self.send(CREATE, json!({"input":input})).await {
                Err(refusal) => self.say(&case, &format!("REFUSED {refusal}")),
                Ok(data) => self.say(
                    &case,
                    &format!(
                        "ACCEPTED success={} quotedText={}",
                        data["commentCreate"]["success"],
                        data["commentCreate"]["comment"]["quotedText"]
                    ),
                ),
            }
        }
    }

    /// Reads the approval comment by every route until each answers `expected`'s approval
    /// block (or, with none expected, no longer holds the comment) or a minute has passed.
    async fn read(&self, case: &str, id: &str, expected: Option<&str>, viewer: &str) {
        let started = Instant::now();
        let mut waiting = ROUTES.to_vec();
        loop {
            let last = started.elapsed() > Duration::from_secs(60);
            let mut still = Vec::new();
            for route in waiting {
                let (name, query, at) = route;
                let variables = if name == "comment(id)" {
                    json!({"comment":id})
                } else {
                    json!({"project":self.project})
                };
                let answer = self.send(query, variables).await;
                let held = answer
                    .as_ref()
                    .ok()
                    .and_then(|data| match data.pointer(at) {
                        Some(Value::Array(nodes)) => nodes.iter().find(|node| node["id"] == id),
                        Some(Value::Null) | None => None,
                        one => one,
                    });
                let body = held.and_then(|comment| comment["body"].as_str());
                let met = match expected {
                    Some(sent) => body.is_some_and(|body| block(body) == block(sent)),
                    None => held.is_none(),
                };
                if !met && !last {
                    still.push(route);
                    continue;
                }
                let seconds = started.elapsed().as_secs_f32();
                self.say(
                    case,
                    &format!(
                        "by {name} after {seconds:.1} s: as expected={met} holds the comment={}{}",
                        held.is_some(),
                        answer
                            .as_ref()
                            .err()
                            .map(|refusal| format!(" REFUSED {refusal}"))
                            .unwrap_or_default()
                    ),
                );
                if let (Some(sent), Some(comment)) = (expected, held) {
                    self.compare(&format!("{case}, by {name}"), sent, comment, viewer);
                }
            }
            if still.is_empty() {
                return;
            }
            waiting = still;
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }

    fn compare(&self, case: &str, sent: &str, read: &Value, viewer: &str) {
        let body = read["body"].as_str().unwrap_or_default();
        self.say(
            case,
            &format!(
                "READ fenced block byte for byte={} whole body byte for byte={} \
                 edited={} on this project={} documentContentId is null={} author is this key's user={}",
                block(sent).is_some() && block(sent) == block(body),
                sent == body,
                !read["editedAt"].is_null(),
                read["projectId"] == self.project.as_str(),
                read["documentContentId"].is_null(),
                read["user"]["id"] == viewer,
            ),
        );
        self.say(case, &format!("stored body {}", json!(body)));
    }

    async fn project_case(&mut self, viewer: &str) -> Result<(), String> {
        let input = json!({"projectId":self.project,"body":APPROVAL});
        self.say("2 create", &format!("sent commentCreate {input}"));
        let created = match self.send(CREATE, json!({"input":input})).await {
            Ok(data) => data,
            Err(refusal) => {
                self.say("2 create", &format!("REFUSED {refusal}"));
                return Ok(());
            }
        };
        let comment = created["commentCreate"].clone();
        self.say(
            "2 create",
            &format!("ACCEPTED success={}", comment["success"]),
        );
        let id = comment["comment"]["id"]
            .as_str()
            .ok_or("the created comment has no id")?
            .to_owned();
        self.comment = Some(id.clone());
        self.known.push((id.clone(), "<commentId>"));
        self.read("2 read after create", &id, Some(APPROVAL), viewer)
            .await;

        let input = json!({"body":APPROVAL_EDITED});
        self.say("2 edit", &format!("sent commentUpdate {input}"));
        match self.send(UPDATE, json!({"id":id,"input":input})).await {
            Err(refusal) => self.say("2 edit", &format!("REFUSED {refusal}")),
            Ok(data) => self.say(
                "2 edit",
                &format!(
                    "ACCEPTED success={} same id={}",
                    data["commentUpdate"]["success"],
                    data["commentUpdate"]["comment"]["id"] == id.as_str()
                ),
            ),
        }
        self.read("2 read after edit", &id, Some(APPROVAL_EDITED), viewer)
            .await;

        self.say("2 delete", "sent commentDelete of that id");
        match self.send(graphql::COMMENT_DELETE, json!({"id":id})).await {
            Err(refusal) => self.say("2 delete", &format!("REFUSED {refusal}")),
            Ok(data) => self.say(
                "2 delete",
                &format!("ACCEPTED success={}", data["commentDelete"]["success"]),
            ),
        }
        self.read("2 read after delete", &id, None, viewer).await;
        Ok(())
    }

    async fn cases(&mut self, team: &str, viewer: &str, title: &str) -> Result<(), String> {
        self.confirmed(
            PROJECT_CREATE,
            json!({"input":{"id":self.project,"name":title,"teamIds":[team]}}),
            "/projectCreate/success",
        )
        .await?;
        self.confirmed(
            DOCUMENT_CREATE,
            json!({"input":{"id":self.document,"title":title,"content":CONTENT,"projectId":self.project}}),
            "/documentCreate/success",
        )
        .await?;
        // Two rounds a minute apart, so a refusal is not an editor state still being built.
        for round in ["just created", "one minute later"] {
            if round != "just created" {
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
            let data = self.send(DOCUMENT, json!({"id":self.document})).await?;
            let stored = data["document"]["content"].as_str().unwrap_or_default();
            self.say(
                "document",
                &format!(
                    "({round}) stored content equals sent={} ",
                    stored.trim_end() == CONTENT
                ),
            );
            if round == "just created" {
                self.say("document", &format!("stored content {}", json!(stored)));
            }
            let content = data["document"]["documentContentId"]
                .as_str()
                .ok_or("the document has no content id")?
                .to_owned();
            self.known.push((content.clone(), "<documentContentId>"));
            self.document_cases(&content, round).await;
        }
        self.project_case(viewer).await
    }

    /// Removes every comment, the document and the project, then reads all three back.
    async fn remove(&self) -> Result<(), String> {
        let mut problems = Vec::new();
        // The approval comment by its id too, should the project's listing not hold it.
        let mut comments: Vec<String> = match &self.comment {
            Some(id) => match self.send(COMMENT, json!({"id":id})).await {
                Ok(_) => vec![id.clone()],
                Err(_) => Vec::new(),
            },
            None => Vec::new(),
        };
        for (query, id, at) in [
            (DOCUMENT, &self.document, "/document/comments/nodes"),
            (PROJECT, &self.project, "/project/comments/nodes"),
        ] {
            match self.send(query, json!({"id":id})).await {
                Ok(data) => comments.extend(
                    data.pointer(at)
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|comment| comment["id"].as_str().map(str::to_owned)),
                ),
                Err(problem) => problems.push(problem),
            }
        }
        comments.sort();
        comments.dedup();
        for id in &comments {
            if let Err(problem) = self
                .confirmed(
                    graphql::COMMENT_DELETE,
                    json!({"id":id}),
                    "/commentDelete/success",
                )
                .await
            {
                problems.push(problem);
            }
        }
        for (query, id, at) in [
            (
                graphql::DOCUMENT_DELETE,
                &self.document,
                "/documentDelete/success",
            ),
            (
                graphql::PROJECT_DELETE,
                &self.project,
                "/projectDelete/success",
            ),
        ] {
            if let Err(problem) = self.confirmed(query, json!({"id":id}), at).await {
                problems.push(problem);
            }
        }
        self.say(
            "removal",
            &format!(
                "deleted {} leftover comment(s), the document and the project; problems={problems:?}",
                comments.len()
            ),
        );
        // The approval comment is read again here even when its own case already deleted it.
        comments.extend(self.comment.clone());
        comments.sort();
        comments.dedup();
        for id in &comments {
            let gone = match self.send(COMMENT, json!({"id":id})).await {
                Ok(data) => data["comment"].is_null(),
                Err(refusal) => refusal.contains("Entity not found"),
            };
            self.say("read after removal", &format!("comment by id: gone={gone}"));
            if !gone {
                problems.push("a comment is still there".into());
            }
        }
        let ids = json!({"document":self.document,"project":self.project});
        let mut left = usize::MAX;
        for _ in 0..10 {
            let data = self.send(LISTED, ids.clone()).await?;
            let count = |of: &str| data[of]["nodes"].as_array().map_or(usize::MAX, Vec::len);
            let (documents, projects) = (count("documents"), count("projects"));
            left = documents.saturating_add(projects);
            if left == 0 {
                self.say(
                    "read after removal",
                    "documents with the probe's id=0 projects with the probe's id=0",
                );
                break;
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        for (name, query, id) in [
            ("document", DOCUMENT, &self.document),
            ("project", PROJECT, &self.project),
        ] {
            let read = match self.send(query, json!({"id":id})).await {
                Ok(data) => format!(
                    "{name} by id: trashed={} archived={} comments={}",
                    data[name]["trashed"],
                    !data[name]["archivedAt"].is_null(),
                    data[name]["comments"]["nodes"]
                        .as_array()
                        .map_or(0, Vec::len)
                ),
                Err(refusal) => format!("{name} by id: REFUSED {refusal}"),
            };
            self.say("read after removal", &read);
        }
        if left == 0 && problems.is_empty() {
            return Ok(());
        }
        Err(format!("the probe left something behind: {problems:?}"))
    }
}

/// The lines of `body`'s approval block, between its fences.
fn block(body: &str) -> Option<&str> {
    let (_, rest) = body.split_once("```json onetaskgraph-approval\n")?;
    rest.split_once("\n```").map(|(record, _)| record)
}

/// A v4-shaped id of this run's own, so what it creates is known before Linear answers.
fn fresh_id(title: &str, what: &str) -> String {
    let seed = Uuid::new_v5(&Uuid::NAMESPACE_URL, format!("{title} {what}").as_bytes());
    uuid::Builder::from_random_bytes(*seed.as_bytes())
        .into_uuid()
        .to_string()
}

#[tokio::test]
async fn linear_answers_each_approval_comment_placement() {
    let demanded = required(
        env::var(onetaskgraph_live::REQUIRED_VARIABLE)
            .ok()
            .as_deref(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let named = |name: &str| env::var(name).ok().filter(|value| !value.trim().is_empty());
    let (Some(key), Some(team)) = (
        named("LINEAR_API_KEY").and_then(Credential::new),
        named("LINEAR_WRITE_TEAM"),
    ) else {
        let reason = missing(
            demanded,
            "Linear comment probe",
            "LINEAR_API_KEY or LINEAR_WRITE_TEAM is not set",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        eprintln!("skipped the Linear comment probe: {reason}");
        return;
    };
    // `Shared`: it writes only its own stamped records, and runs beside the live journey.
    let session = Session::open("Linear comment probe", key, Exclusivity::Shared)
        .unwrap_or_else(|declined| declined.refuse());
    let title = format!(
        "{LIVE_ARTIFACT_TITLE_PREFIX}{}",
        Stamp::new(Run::current(), now_micros())
    );
    let (project, document) = (fresh_id(&title, "project"), fresh_id(&title, "document"));
    let mut probe = Probe {
        key: session.credential().expose().to_owned(),
        known: vec![
            (project.clone(), "<projectId>"),
            (document.clone(), "<documentId>"),
        ],
        project,
        document,
        comment: None,
    };
    let found = match probe.send(TEAM, json!({"key":team})).await {
        Ok(found) => found,
        Err(refusal) => panic!("the team lookup failed: {}", probe.redacted(&refusal)),
    };
    let id = |at: &str| found.pointer(at).and_then(Value::as_str).map(str::to_owned);
    let team = id("/teams/nodes/0/id").expect("LINEAR_WRITE_TEAM names no visible team");
    let viewer = id("/viewer/id").expect("the key has a user");
    probe.known.push((team.clone(), "<teamId>"));
    probe.known.push((viewer.clone(), "<viewerId>"));

    let outcome = probe.cases(&team, &viewer, &title).await;
    let removed = probe.remove().await;
    for problem in [&outcome, &removed]
        .into_iter()
        .filter_map(|r| r.as_ref().err())
    {
        probe.say("PROBE FAILED", problem);
    }
    assert!(
        outcome.is_ok() && removed.is_ok(),
        "see the probe's lines above"
    );
}
