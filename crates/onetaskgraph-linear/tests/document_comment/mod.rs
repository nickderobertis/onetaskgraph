//! A document's approval comment, against Linear itself: added on the document's project, listed
//! as that document's, edited in place and deleted, leaving none behind.
//!
//! The listings are read through a second source, which wrote nothing and so remembers nothing:
//! what it answers is what Linear lists, not what this lane's own source knows it wrote.
//!
//! Every session of the lane spends the one key's hourly requests, so each read here answers a
//! question no other one does.

use onetaskgraph_plugin_api::{
    CommentBody, NativeId, PageRequest, SecretResolver, SourceName, SourcePlugin, TaskSource,
    WrittenBy,
};
use secrecy::SecretString;
use serde_json::{Value, json};

use super::LiveRun;
use super::document_lifecycle::Mode;
use super::settle::{LINEAR_INDEX, settled};

/// What the filed document holds above its metadata section: what a published design does — a
/// list, a table and a code block under headings — in the form Linear stores as it is sent.
pub const DESIGN: &str = "# Synthetic design

This text is temporary: the live lane writes and removes it.

## Goals

* First synthetic goal
* Second synthetic goal with **bold text**

## Budgets

| Budget | Limit |
| -- | -- |
| synthetic-budget | 10 requests |

## Contracts

```json
{\"synthetic\": true}
```";

const COMMENT: &str = "query($id:String){ comment(id:$id){ id body projectId documentContentId } }";

struct Key(String);
impl SecretResolver for Key {
    fn get(&self, _: &str) -> Option<SecretString> {
        Some(SecretString::from(self.0.clone()))
    }
}

/// An approval as the engine spells one for Linear, approved at minute `minute`.
fn approval(minute: u32) -> CommentBody {
    CommentBody::new(format!(
        "✅ Design approved by synthetic · 9 Dec 2026, 14:{minute:02} UTC\n\n\
         +++ Approval details\n\n\
         * Approved content: `sha256:{digest}`\n\
         * Recorded by: `user:synthetic`\n\n\
         ```json onetaskgraph-approval\n\
         {{\"schema\":1,\"kind\":\"design-approval\",\"label\":\"Design\",\
         \"content_digest\":\"sha256:{digest}\",\"digest_version\":2,\"bar\":\"bar-1\",\
         \"board_copy\":\"live:synthetic\",\"actor\":\"user:synthetic\",\"on_behalf_of\":null,\
         \"at\":\"2026-12-09T14:{minute:02}:00Z\"}}\n\
         ```\n\n\
         +++\n",
        digest = "ab".repeat(32),
    ))
    .expect("an approval is a comment body")
}

/// Drives the comment of `document`, filed under `project` at `url`, and removes it however that
/// ends.
pub async fn drive(
    run: &LiveRun,
    source: &dyn TaskSource,
    document: &NativeId,
    project: &NativeId,
    url: &str,
) -> Result<(), String> {
    let listing = onetaskgraph_linear::Plugin
        .build(
            &SourceName::new("live").map_err(|error| error.to_string())?,
            &json!({"endpoint": run.endpoint}),
            &Key(run.key.clone()),
        )
        .map_err(|error| format!("the listing source could not be built: {error}"))?;
    let outcome = add_edit_and_delete(run, source, listing.as_ref(), document, project, url).await;
    if outcome.is_err() {
        // What the failure left; its own problem is the one reported.
        for (id, _) in own(source, document).await.unwrap_or_default() {
            let _ = source.delete_document_comment(document, &id).await;
        }
    }
    outcome
}

async fn add_edit_and_delete(
    run: &LiveRun,
    source: &dyn TaskSource,
    listing: &dyn TaskSource,
    document: &NativeId,
    project: &NativeId,
    url: &str,
) -> Result<(), String> {
    let (first, second) = (approval(2), approval(3));
    let added = source
        .add_document_comment(document, &first)
        .await
        .map_err(|error| format!("the approval comment was not added: {error}"))?
        .ok_or("the document was not there to comment on")?;
    ensure!(
        added.written_by == WrittenBy::ThisSource && added.comment.body == first.as_str(),
        "the added comment was answered as {added:?}"
    );
    let id = added.comment.id;
    listed(source, listing, document, &id, &first).await?;

    let edited = source
        .edit_document_comment(document, &id, &second)
        .await
        .map_err(|error| format!("the approval comment was not edited: {error}"))?
        .ok_or("the comment was not there to edit")?;
    ensure!(
        edited.comment.id == id && edited.comment.body == second.as_str(),
        "the edited comment was answered as {edited:?}"
    );
    stands(run, &id, project, url, &second).await?;

    let removed = source
        .delete_document_comment(document, &id)
        .await
        .map_err(|error| format!("the approval comment was not deleted: {error}"))?;
    ensure!(
        removed.as_ref() == Some(&id),
        "the delete answered {removed:?}"
    );
    // What Linear says of a comment it no longer holds is asked once a day, with the throwaway
    // documents, rather than on every run's share of the key's requests.
    if run.document_mode == Mode::Fresh {
        gone(run, &id).await?;
    }
    unlisted(run, &id, project).await
}

/// Linear holds the comment `id` on `project`, its first line naming and linking the document at
/// `url` and everything below it `body`, byte for byte.
async fn stands(
    run: &LiveRun,
    id: &NativeId,
    project: &NativeId,
    url: &str,
    body: &CommentBody,
) -> Result<(), String> {
    let read = run
        .linear(COMMENT, json!({"id": id.0}), "comment read-back")
        .await?;
    let held = &read["comment"];
    let stored = held["body"].as_str().unwrap_or_default();
    let (line, below) = stored.split_once("\n\n").unwrap_or_default();
    ensure!(
        held["projectId"] == json!(project.0) && held["documentContentId"] == Value::Null,
        "the comment is not on the document's project alone"
    );
    ensure!(
        line.starts_with("onetaskgraph comment on the document [") && line.contains(url),
        "the comment's first line does not name and link its document: {line:?}"
    );
    ensure!(
        below == body.as_str(),
        "the approval came back changed: {below:?}"
    );
    Ok(())
}

/// Linear answers a read of the deleted comment `id` with the refusal this source reads as no such
/// comment. Sent raw, because the lane's own sender reports no refusal's words.
async fn gone(run: &LiveRun, id: &NativeId) -> Result<(), String> {
    use onetaskgraph_linear::graphql;
    let answer: Value = reqwest::Client::new()
        .post(&run.endpoint)
        .header("Authorization", &run.key)
        .json(&json!({"query": COMMENT, "variables": {"id": id.0}}))
        .send()
        .await
        .map_err(|error| format!("the read of the deleted comment was not answered: {error}"))?
        .json()
        .await
        .map_err(|error| format!("the read of the deleted comment is not JSON: {error}"))?;
    let error = &answer["errors"][0];
    ensure!(
        error["message"] == graphql::COMMENT_NOT_FOUND_MESSAGE
            && error["extensions"]["userPresentableMessage"]
                == graphql::COMMENT_NOT_FOUND_PRESENTABLE,
        "Linear answered a read of a deleted comment with {error}, which this source no longer \
         reads as gone: update graphql::COMMENT_NOT_FOUND_MESSAGE and \
         COMMENT_NOT_FOUND_PRESENTABLE to what it says"
    );
    Ok(())
}

/// The comments of `document` the key's own user wrote, each its id and body.
async fn own(
    source: &dyn TaskSource,
    document: &NativeId,
) -> Result<Vec<(NativeId, String)>, String> {
    let mut found = Vec::new();
    let mut page = PageRequest {
        cursor: None,
        limit: 50,
    };
    loop {
        let read = source
            .document_comments(document, &page)
            .await
            .map_err(|error| format!("the document's comments could not be listed: {error}"))?
            .ok_or("the document was not there to list")?;
        found.extend(
            read.items
                .into_iter()
                .filter(|held| held.written_by == WrittenBy::ThisSource)
                .map(|held| (held.comment.id, held.comment.body)),
        );
        match read.next {
            Some(next) => page.cursor = Some(next),
            None => return Ok(found),
        }
    }
}

/// Once Linear's list has caught up, `document`'s own comments are the added one alone: found by
/// the line linking the document, with everything below it as it was written. One a run killed
/// part way left on this standing document is removed as it is met.
async fn listed(
    source: &dyn TaskSource,
    listing: &dyn TaskSource,
    document: &NativeId,
    id: &NativeId,
    body: &CommentBody,
) -> Result<(), String> {
    settled(
        LINEAR_INDEX,
        "the document's comments",
        &[body.as_str().to_owned()],
        || async {
            let mut held = Vec::new();
            for (listed, body) in own(listing, document).await? {
                if listed == *id {
                    held.push(body);
                } else {
                    source
                        .delete_document_comment(document, &listed)
                        .await
                        .map_err(|error| format!("an earlier run's comment stayed: {error}"))?;
                }
            }
            Ok(held)
        },
    )
    .await
}

/// Once Linear's list has caught up, it no longer lists the comment `id` on `project`: the
/// first page, where Linear lists the newest comments.
async fn unlisted(run: &LiveRun, id: &NativeId, project: &NativeId) -> Result<(), String> {
    use onetaskgraph_linear::graphql;
    settled(LINEAR_INDEX, "the deleted comment", &[], || async {
        let page = run
            .linear(
                graphql::PROJECT_COMMENTS,
                json!({"projectId": project.0, "first": 50, "after": null}),
                "project comment listing",
            )
            .await?;
        let rows = page["comments"]["nodes"]
            .as_array()
            .ok_or("the project's comments were not listed")?;
        let held = rows.iter().filter(|row| row["id"] == json!(id.0));
        Ok(held.map(|_| id.0.clone()).collect())
    })
    .await
}
