//! A project read whole: what [`TaskSource::read_whole_project`](crate::TaskSource::read_whole_project)
//! answers and is handed back, and what a comment added to a document somebody has read comes to.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{DependencyEdge, Document, DocumentComment, NativeId, Project, Task};

/// Which project a whole read is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WholeOf<'a> {
    /// The project of this id.
    Project(&'a NativeId),
    /// The project the document of this id is filed in.
    Document(&'a NativeId),
}

/// A project with everything filed under it, as its source held it at one moment.
///
/// It is handed back to the source that answered it — in a later command, or another process —
/// as what this host last held, so a source that can tell an unchanged body from its times
/// fetches only what moved. Every record in it carries no change token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WholeProject {
    /// The project itself.
    pub project: Project,
    /// Every task filed under it, in the source's order.
    pub tasks: Vec<Task>,
    /// Every document filed under it, in the source's order.
    pub documents: Vec<Document>,
    /// The forward dependency edges of the project and of each task, by its id: exactly what
    /// the source's own dependency reads answer.
    pub edges: BTreeMap<NativeId, Vec<DependencyEdge>>,
    /// Every comment on each document, by the document's id, in the source's own order: empty for
    /// a source keeping none.
    pub comments: BTreeMap<NativeId, Vec<DocumentComment>>,
    /// What [`TaskSource::add_document_comment_seen`](crate::TaskSource::add_document_comment_seen)
    /// compares a document with, for each one whose source can tell by it that the document is
    /// still the one read. One edited too recently for that has none.
    pub marks: BTreeMap<NativeId, Value>,
    /// What the source itself needs to tell what has moved since: its own, read by nobody else.
    pub context: Value,
}

/// A comment added to a document by one update, with what that same update's answer says of the
/// document.
#[derive(Debug, Clone, PartialEq)]
pub struct SeenComment {
    /// The comment as the source now holds it.
    pub comment: DocumentComment,
    /// The document as the update left it.
    pub document: SeenDocument,
}

/// What an update's own answer says of the document it commented on.
#[derive(Debug, Clone, PartialEq)]
pub enum SeenDocument {
    /// It is still the one its mark was read from.
    Unmoved,
    /// Its title or its body is no longer the one its mark was read from.
    Moved,
    /// No mark was given, so this is the document itself.
    Whole(Box<Document>),
}
