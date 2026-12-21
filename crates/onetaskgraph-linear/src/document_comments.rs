//! Where a document's comments are: on the document itself, and on the project it is filed in.
//!
//! Linear refuses every new comment thread on a document through its API — `New comment threads
//! on documents and descriptions must highlight text` — so this source writes a document's
//! comment on that document's project instead. A comment an earlier release left on the document
//! is still read, edited and removed there.
//!
//! **Whose a project comment is.** A project's comments are everybody's, so one written here
//! opens with a line naming and linking its document ([`Placement::write`]), which a read takes
//! off again. A project comment is a document's when this source's own key wrote it, that line
//! opens it, and the line's last address ends in the document's slug id — the part of a Linear
//! address a rename leaves alone, and which survives Linear putting the address in angle
//! brackets.
//!
//! **Finding it.** The root `comments(filter:)` query, never `Project.comments`, which answers
//! without such a comment and without an error: see the note on `Project` in
//! `tests/fixtures/schema.graphql`.
//!
//! **What the list may be missing.** The filtered list may trail a write by
//! [`COMMENT_FILTER_LAG`], so [`Recent`] holds what this source wrote for that long.

use std::collections::HashMap;
use std::time::Duration;

use onetaskgraph_plugin_api::{
    CommentBody, Cursor, DocumentComment, NativeId, Page, PageRequest, SourceError, WrittenBy,
};
use serde_json::{Value, json};

use super::{
    COMMENT_FILTER_LAG, LinearAddress, LinearSource, MAX_PAGE_SIZE, MutationRoot, Refusal,
    backend_id, document_comment, filed_under, graphql, linear_address, mutation_payload, optional,
    optional_str, page_next, str_at, written_document_comment,
};

/// What opens a project comment written for a document, up to its link's text.
const LINE_OPEN: &str = "onetaskgraph comment on the document [";

/// The start of every Linear web address.
const LINEAR_WEB: &str = "https://linear.app/";

/// What opens a cursor into a document's project comments, which no cursor of Linear's does:
/// what follows is how many of them were already answered.
const PROJECT_CURSOR: &str = "onetaskgraph.project:";

/// The project a document is filed in, and how a comment there says it is that document's.
#[derive(Clone)]
struct Placement {
    document: NativeId,
    project: NativeId,
    title: String,
    url: String,
    slug: String,
}

impl Placement {
    /// Where the comments of the document `id` go, or `None` for one filed in no project.
    fn of(
        id: &NativeId,
        project: Option<NativeId>,
        title: &str,
        url: &str,
    ) -> Result<Option<Self>, SourceError> {
        let Some(project) = project else {
            return Ok(None);
        };
        let Some(LinearAddress::Document(slug)) = linear_address(url) else {
            return Err(SourceError::Malformed {
                message: format!(
                    "Linear answered document {} with {url:?}, which is no document address",
                    id.0
                ),
            });
        };
        Ok(Some(Self {
            document: id.clone(),
            project,
            title: title.to_owned(),
            url: url.to_owned(),
            slug,
        }))
    }

    /// `body` as it is written on the project: the line naming and linking the document, then
    /// `body`.
    fn write(&self, body: &CommentBody) -> String {
        format!(
            "{LINE_OPEN}{}]({}):\n\n{}",
            link_text(&self.title),
            self.url,
            body.as_str()
        )
    }

    /// What `stored` says below its line, when that line links this document.
    fn read<'a>(&self, stored: &'a str) -> Option<&'a str> {
        let (line, rest) = stored.split_once('\n').unwrap_or((stored, ""));
        let link = line.strip_prefix(LINE_OPEN)?;
        let address = &link[link.rfind(LINEAR_WEB)?..];
        let address = address
            .split([')', '>', ' ', '\t'])
            .next()
            .unwrap_or_default();
        (linear_address(address) == Some(LinearAddress::Document(self.slug.clone())))
            .then(|| rest.strip_prefix('\n').unwrap_or(rest))
    }

    /// `comment` as this document's, its line taken off, when it is one.
    fn own(&self, mut comment: DocumentComment) -> Option<DocumentComment> {
        if comment.written_by != WrittenBy::ThisSource {
            return None;
        }
        let body = self.read(&comment.comment.body)?.to_owned();
        comment.comment.body = body;
        Some(comment)
    }
}

/// `title` as the text of a Markdown link on one line, each character Markdown or a tracker
/// reads as formatting, a tag or a mention escaped.
fn link_text(title: &str) -> String {
    let mut text = String::with_capacity(title.len());
    for word in title.split_whitespace() {
        if !text.is_empty() {
            text.push(' ');
        }
        for character in word.chars() {
            if character.is_ascii_punctuation() && !"-.,:;'\"/?=%+".contains(character) {
                text.push('\\');
            }
            text.push(character);
        }
    }
    text
}

/// What this source last did to one project comment.
#[derive(Clone)]
enum Wrote {
    /// It holds this, its line included.
    Holds(Box<DocumentComment>),
    /// It was removed.
    Removed,
}

/// The project comments this source wrote or removed within the last [`COMMENT_FILTER_LAG`], by
/// id, each with its project and the instant it was written.
#[derive(Default)]
pub(crate) struct Recent(HashMap<NativeId, (NativeId, Duration, Wrote)>);

/// Where a comment named by id is.
enum Placed {
    OnDocument,
    OnProject(Placement),
}

impl LinearSource {
    /// One page of `document`'s comments: those on the document itself, then those on its
    /// project. `None` when this source holds no such document.
    pub(crate) async fn comments_of_document(
        &self,
        document: &NativeId,
        page: &PageRequest,
    ) -> Result<Option<Page<DocumentComment>>, SourceError> {
        let project_from = page
            .cursor
            .as_ref()
            .and_then(|cursor| cursor.0.strip_prefix(PROJECT_CURSOR))
            .map(|from| {
                from.parse::<usize>().map_err(|error| SourceError::Config {
                    message: format!("a document comment cursor does not name a position: {error}"),
                })
            })
            .transpose()?;
        // A page of the project's comments still reads the document, which says which project.
        let on_document = match project_from {
            Some(_) => &PageRequest {
                cursor: None,
                limit: 1,
            },
            None => page,
        };
        let Some((placement, own)) = self.comments_on_document(document, on_document).await? else {
            return Ok(None);
        };
        let mut items = Vec::new();
        if project_from.is_none() {
            if own.next.is_some() {
                return Ok(Some(own));
            }
            items = own.items;
        }
        let Some(placement) = placement else {
            return Ok(Some(Page::last(items)));
        };
        let from = project_from.unwrap_or_default();
        let filed = self.comments_on_project(&placement).await?;
        let total = filed.len();
        let room = (page.limit as usize).saturating_sub(items.len());
        items.extend(filed.into_iter().skip(from).take(room));
        let answered = from.saturating_add(room);
        Ok(Some(Page {
            items,
            next: (answered < total).then(|| Cursor(format!("{PROJECT_CURSOR}{answered}"))),
        }))
    }

    /// Add `body` as a comment of `document`'s, on the project it is filed in.
    ///
    /// # Errors
    ///
    /// [`SourceError::Refused`], with nothing written, for a document filed in no project.
    pub(crate) async fn add_comment_of_document(
        &self,
        document: &NativeId,
        body: &CommentBody,
    ) -> Result<Option<DocumentComment>, SourceError> {
        let Some((held, _)) = self.document_held(document).await? else {
            return Ok(None);
        };
        let url = held.url.as_deref().unwrap_or_default();
        let Some(placement) = Placement::of(&held.id, held.project, &held.title, url)? else {
            return Err(SourceError::Refused {
                message: format!(
                    "Linear accepts no new comment thread on a document through its API, so a \
                     comment on document {} is kept on its project, and it is filed in none; \
                     next: file the document in a Linear project, then approve it again",
                    document.0
                ),
            });
        };
        let viewer = self.viewer_id().await?;
        let data = self
            .send(
                graphql::DOCUMENT_COMMENT_CREATE,
                json!({"input":{"projectId":placement.project.0,"body":placement.write(body)}}),
            )
            .await?;
        let written = written_document_comment(&data, MutationRoot::CommentCreate, &viewer)?;
        self.wrote_project_comment(&placement, &written);
        owned(&placement, written).map(Some)
    }

    /// Replace the body of `document`'s comment `comment`, where it is.
    pub(crate) async fn edit_comment_of_document(
        &self,
        document: &NativeId,
        comment: &NativeId,
        body: &CommentBody,
    ) -> Result<Option<DocumentComment>, SourceError> {
        let Some(placed) = self.place_comment(document, comment).await? else {
            return Ok(None);
        };
        let body = match &placed {
            Placed::OnDocument => body.as_str().to_owned(),
            Placed::OnProject(placement) => placement.write(body),
        };
        let viewer = self.viewer_id().await?;
        let data = self
            .send(
                graphql::DOCUMENT_COMMENT_UPDATE,
                json!({"id":comment.0,"input":{"body":body}}),
            )
            .await?;
        let written = written_document_comment(&data, MutationRoot::CommentUpdate, &viewer)?;
        if written.comment.id != *comment {
            return Err(SourceError::Malformed {
                message: format!(
                    "Linear answered an edit of comment {} with comment {}",
                    comment.0, written.comment.id.0
                ),
            });
        }
        match placed {
            Placed::OnDocument => Ok(Some(written)),
            Placed::OnProject(placement) => {
                self.wrote_project_comment(&placement, &written);
                owned(&placement, written).map(Some)
            }
        }
    }

    /// Remove `document`'s comment `comment`, where it is.
    pub(crate) async fn delete_comment_of_document(
        &self,
        document: &NativeId,
        comment: &NativeId,
    ) -> Result<Option<NativeId>, SourceError> {
        let Some(placed) = self.place_comment(document, comment).await? else {
            return Ok(None);
        };
        let data = self
            .send(graphql::COMMENT_DELETE, json!({"id":comment.0}))
            .await?;
        mutation_payload(&data, MutationRoot::CommentDelete)?;
        if let Placed::OnProject(placement) = placed {
            self.remember_comment(comment, &placement.project, Wrote::Removed);
        }
        Ok(Some(comment.clone()))
    }

    /// One page of the comments on the sub-issue a document is under `plans: issue`, each marked
    /// whether this source's key wrote it; `None` when Linear holds no such issue.
    pub(crate) async fn comments_of_plan_document(
        &self,
        document: &NativeId,
        page: &PageRequest,
    ) -> Result<Option<Page<DocumentComment>>, SourceError> {
        if self.commented_issue(document).await?.is_none() {
            return Ok(None);
        }
        let viewer = self.viewer_id().await?;
        let after = page.cursor.as_ref().map(|cursor| cursor.0.as_str());
        let data = self
            .send(
                graphql::ISSUE_AUTHORED_COMMENTS,
                json!({"issueId":document.0,"first":page.limit.min(MAX_PAGE_SIZE),"after":after}),
            )
            .await?;
        comment_page_after(&data, after, &viewer).map(Some)
    }

    /// Add a comment to the sub-issue a document is under `plans: issue`.
    pub(crate) async fn add_comment_of_plan_document(
        &self,
        document: &NativeId,
        body: &CommentBody,
    ) -> Result<Option<DocumentComment>, SourceError> {
        if self.commented_issue(document).await?.is_none() {
            return Ok(None);
        }
        let viewer = self.viewer_id().await?;
        let data = self
            .send(
                graphql::DOCUMENT_COMMENT_CREATE,
                json!({"input":{"issueId":document.0,"body":body.as_str()}}),
            )
            .await?;
        written_document_comment(&data, MutationRoot::CommentCreate, &viewer).map(Some)
    }

    /// Replace the body of a comment on the sub-issue a document is under `plans: issue`.
    pub(crate) async fn edit_comment_of_plan_document(
        &self,
        document: &NativeId,
        comment: &NativeId,
        body: &CommentBody,
    ) -> Result<Option<DocumentComment>, SourceError> {
        if !self.comment_is_on(document, comment).await? {
            return Ok(None);
        }
        let viewer = self.viewer_id().await?;
        let data = self
            .send(
                graphql::DOCUMENT_COMMENT_UPDATE,
                json!({"id":comment.0,"input":{"body":body.as_str()}}),
            )
            .await?;
        let written = written_document_comment(&data, MutationRoot::CommentUpdate, &viewer)?;
        if written.comment.id != *comment {
            return Err(SourceError::Malformed {
                message: format!(
                    "Linear answered an edit of comment {} with comment {}",
                    comment.0, written.comment.id.0
                ),
            });
        }
        Ok(Some(written))
    }

    /// Where `comment` is, when it is one of `document`'s.
    ///
    /// Asked before an edit or a removal, because `commentUpdate` and `commentDelete` address a
    /// comment by its id alone.
    async fn place_comment(
        &self,
        document: &NativeId,
        comment: &NativeId,
    ) -> Result<Option<Placed>, SourceError> {
        let Some(found) = self.comment_beside(document, comment).await? else {
            return Ok(None);
        };
        if let Some(on) = &found.on_content {
            return Ok((*on == found.content).then_some(Placed::OnDocument));
        }
        Ok(found
            .placement
            .filter(|placement| {
                found.on_project.as_ref() == Some(&placement.project)
                    && placement.own(found.comment).is_some()
            })
            .map(Placed::OnProject))
    }

    /// The comment `id` names and what it is on, beside where `document`'s comments go, in one
    /// request. `None` when Linear holds no such comment or no such document.
    async fn comment_beside(
        &self,
        document: &NativeId,
        id: &NativeId,
    ) -> Result<Option<FoundComment>, SourceError> {
        let viewer = self.viewer_id().await?;
        let Some(data) = self
            .send_to_read(
                graphql::DOCUMENT_COMMENT,
                json!({"document":document.0,"id":id.0}),
                |refusal| refusal.document_missing() || refusal.comment_missing(),
            )
            .await?
        else {
            return Ok(None);
        };
        let Some((placement, content)) = self.commented_document(&data, document)? else {
            return Ok(None);
        };
        optional(&data, "comment", |held| {
            let answered = backend_id(held, "id")?;
            if answered != id.0 {
                return Err(SourceError::Malformed {
                    message: format!(
                        "Linear answered the lookup of comment {} with comment {answered}",
                        id.0
                    ),
                });
            }
            Ok(FoundComment {
                placement: placement.clone(),
                content: content.clone(),
                on_content: optional_str(held, "documentContentId")?.map(str::to_owned),
                on_project: optional_str(held, "projectId")?.map(|id| NativeId(id.to_owned())),
                comment: document_comment(held, &viewer)?,
            })
        })
    }

    /// Where the comments of the document `id` go and one page of the comments on the document
    /// itself, each marked whether this source's key wrote it.
    async fn comments_on_document(
        &self,
        id: &NativeId,
        page: &PageRequest,
    ) -> Result<Option<(Option<Placement>, Page<DocumentComment>)>, SourceError> {
        let viewer = self.viewer_id().await?;
        let after = page.cursor.as_ref().map(|cursor| cursor.0.as_str());
        let Some(data) = self
            .send_to_read(
                graphql::DOCUMENT_COMMENTS,
                json!({"id":id.0,"first":page.limit.min(MAX_PAGE_SIZE),"after":after}),
                Refusal::document_missing,
            )
            .await?
        else {
            return Ok(None);
        };
        let Some((placement, _)) = self.commented_document(&data, id)? else {
            return Ok(None);
        };
        let comments = comment_page_after(&data["document"], after, &viewer)?;
        Ok(Some((placement, comments)))
    }

    /// Where the comments of the document `data` answers for `id` go, and its content record.
    /// `None` when this source holds no such document, one in Linear's trash included.
    fn commented_document(
        &self,
        data: &Value,
        id: &NativeId,
    ) -> Result<Option<(Option<Placement>, String)>, SourceError> {
        let held = optional(data, "document", |node| {
            let answered = backend_id(node, "id")?;
            if answered != id.0 {
                return Err(SourceError::Malformed {
                    message: format!(
                        "Linear answered the comments of document {} with document {answered}",
                        id.0
                    ),
                });
            }
            let project = filed_under(node)?;
            if !self.in_scope(project.as_ref()) {
                return Ok(None);
            }
            let url = optional_str(node, "url")?.unwrap_or_default();
            Ok(Some((
                Placement::of(id, project, str_at(node, "title")?, url)?,
                backend_id(node, "documentContentId")?.to_owned(),
            )))
        })?;
        Ok(held.flatten())
    }

    /// Every comment on `placement`'s project that is its document's, its line taken off.
    async fn comments_on_project(
        &self,
        placement: &Placement,
    ) -> Result<Vec<DocumentComment>, SourceError> {
        let viewer = self.viewer_id().await?;
        let mut listed = Vec::new();
        let mut after: Option<String> = None;
        loop {
            let data = self
                .send(
                    graphql::PROJECT_COMMENTS,
                    json!({"projectId":placement.project.0,"first":MAX_PAGE_SIZE,"after":after}),
                )
                .await?;
            let page = comment_page_after(&data, after.as_deref(), &viewer)?;
            listed.extend(page.items);
            match page.next {
                Some(next) => after = Some(next.0),
                None => break,
            }
        }
        self.settle_recent(placement, &mut listed).await?;
        Ok(listed
            .into_iter()
            .filter_map(|comment| placement.own(comment))
            .collect())
    }

    /// Bring `listed`, a project's comments, up to what this source itself wrote there within
    /// the last [`COMMENT_FILTER_LAG`]. One it wrote that the list lacks is read by id, because
    /// the list may be late with it or somebody may have removed it since.
    async fn settle_recent(
        &self,
        placement: &Placement,
        listed: &mut Vec<DocumentComment>,
    ) -> Result<(), SourceError> {
        let recent: Vec<(NativeId, Wrote)> = {
            let now = self.clock.now();
            let mut recent = self.recent();
            recent
                .0
                .retain(|_, (_, at, _)| now.saturating_sub(*at) < COMMENT_FILTER_LAG);
            recent
                .0
                .iter()
                .filter(|(_, (project, ..))| *project == placement.project)
                .map(|(id, (_, _, wrote))| (id.clone(), wrote.clone()))
                .collect()
        };
        for (id, wrote) in recent {
            let at = listed.iter().position(|held| held.comment.id == id);
            match (wrote, at) {
                (Wrote::Removed, Some(at)) => {
                    listed.remove(at);
                }
                (Wrote::Removed, None) => {}
                (Wrote::Holds(held), Some(at)) => {
                    if listed[at].comment.updated_at < held.comment.updated_at {
                        listed[at] = *held;
                    }
                }
                (Wrote::Holds(_), None) => {
                    if let Some(found) = self.comment_beside(&placement.document, &id).await?
                        && found.on_project.as_ref() == Some(&placement.project)
                    {
                        listed.push(found.comment);
                    }
                }
            }
        }
        Ok(())
    }

    fn recent(&self) -> std::sync::MutexGuard<'_, Recent> {
        self.recent_comments
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn wrote_project_comment(&self, placement: &Placement, written: &DocumentComment) {
        self.remember_comment(
            &written.comment.id,
            &placement.project,
            Wrote::Holds(Box::new(written.clone())),
        );
    }

    fn remember_comment(&self, comment: &NativeId, project: &NativeId, wrote: Wrote) {
        let at = self.clock.now();
        self.recent()
            .0
            .insert(comment.clone(), (project.clone(), at, wrote));
    }
}

/// One comment read by id and what it is on, beside the document it was asked about.
struct FoundComment {
    /// Where that document's comments go, when it is filed in a project.
    placement: Option<Placement>,
    /// That document's content record.
    content: String,
    on_content: Option<String>,
    on_project: Option<NativeId>,
    comment: DocumentComment,
}

/// `written` without its line, which Linear answering it under a body that no longer links the
/// document makes a malformed answer: no later read would find it.
fn owned(placement: &Placement, written: DocumentComment) -> Result<DocumentComment, SourceError> {
    let id = written.comment.id.clone();
    placement
        .own(written)
        .ok_or_else(|| SourceError::Malformed {
            message: format!(
                "Linear answered the write of comment {} without the line linking its document",
                id.0
            ),
        })
}

/// The `comments` connection of `node`, one page asked for `after`.
fn comment_page_after(
    node: &Value,
    after: Option<&str>,
    viewer: &str,
) -> Result<Page<DocumentComment>, SourceError> {
    let connection = node.get("comments").ok_or_else(|| SourceError::Malformed {
        message: "missing document comments".into(),
    })?;
    let items = connection
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| SourceError::Malformed {
            message: "missing document comments nodes".into(),
        })?
        .iter()
        .map(|comment| document_comment(comment, viewer))
        .collect::<Result<Vec<_>, _>>()?;
    let next = page_next(connection)?;
    if next.as_ref().is_some_and(|next| after == Some(&next.0)) {
        return Err(SourceError::Malformed {
            message: "Linear answered a document's next comment page with the cursor it was \
                      asked from"
                .into(),
        });
    }
    Ok(Page { items, next })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(title: &str) -> Placement {
        Placement {
            document: NativeId("d1".into()),
            project: NativeId("P-1".into()),
            title: title.into(),
            url: "https://linear.app/acme/document/first-title-a1b2c3".into(),
            slug: "a1b2c3".into(),
        }
    }

    #[test]
    fn a_line_is_its_documents_through_linears_link_rewrite_and_a_rename() {
        let body =
            CommentBody::new("approved\n\nhttps://linear.app/acme/document/x-zzz\n").unwrap();
        for title in [
            "First title",
            "Odd ](https://linear.app/acme/document/other-ffff) title\nover two lines",
        ] {
            let written = placement(title).write(&body);
            let rewritten = written.replace(
                "(https://linear.app/acme/document/first-title-a1b2c3)",
                "(<https://linear.app/acme/document/first-title-a1b2c3>)",
            );
            assert_ne!(written, rewritten);
            let mut renamed = placement("Second");
            renamed.url = "https://linear.app/acme/document/second-a1b2c3".into();
            for stored in [&written, &rewritten] {
                assert_eq!(renamed.read(stored), Some(body.as_str()), "{stored}");
            }
            let mut other = placement(title);
            other.slug = "ffff".into();
            assert_eq!(other.read(&written), None);
        }
        assert_eq!(placement("First title").read(body.as_str()), None);
    }
}
