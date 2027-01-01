//! The contract every onetaskgraph source is written against.
//!
//! This crate holds exactly what a plugin author needs in order to implement a
//! source, and nothing else: the two traits, the work types, the query and paging
//! types, the capability declaration, and the error enum. The engine that drives
//! sources lives in `onetaskgraph-core`, and **no plugin crate may depend on it**:
//! `deny.toml` permits that crate exactly one wrapper, the binary, failing the
//! required `deny` job, and `scripts/check-plugin-isolation.sh` reads the real
//! `cargo metadata` graph inside `just check`.
//!
//! Keeping this crate still is the point. Every change here rebuilds and re-tests
//! every plugin, which is exactly the cost the split exists to avoid paying on an
//! ordinary engine change. When a new type could plausibly sit on either side, it
//! belongs in `onetaskgraph-core` unless a trait signature names it.
#![deny(missing_docs)]

mod address;
mod asset;
mod batch;
mod cache;
mod capability;
mod clock;
mod comment;
mod error;
mod guard;
mod held;
mod id;
mod issue;
mod metadata;
mod metering;
mod migration;
mod projection;
mod query;
mod quota;
mod relation;
mod section;
mod source;
mod status_mapping;
mod update;
mod visibility;
mod whole;
mod work;
mod write;

pub use address::{Address, AddressedRecord};
pub use asset::{
    Asset, AssetContentType, AssetName, AssetPayload, AssetUpload, AssetUploads, AssetWrite,
    AssetsWritten, asset_references, asset_sha256, assetless, body_digest, is_sha256,
    rewrite_asset_references, serve_asset_references,
};
pub use batch::{BatchAnswer, BatchComment, BatchUpdate, decided_on, version_at};
pub use cache::{
    Coverage, DocumentVersionCoverage, JournalEntry, PartOutcome, ProjectVersionCoverage,
    RequestKind, Shown, VersionCoverage, WholeTask, WriteJournal,
};
pub use capability::{Capabilities, DependencySupport, Support};
pub use clock::{Clock, SIMULATED_CLOCK_VARIABLE, SharedClock, WaitCause, system_clock};
pub use comment::{
    AuthorKind, Comment, CommentBody, CommentCopy, CommentOrigin, DocumentComment, NewComment,
    TaskDetailRead, WrittenBy, commentless,
};
pub use error::SourceError;
pub use guard::WriteGuard;
pub use held::HeldVersion;
pub use id::{NativeId, SOURCE_NAME_PATTERN, SourceName};
pub use issue::{
    ClosedAs, Completion, ContradictedItem, HeldTask, ISSUE_REF_PATTERN, IssueHolding, IssueRef,
    StatusContradiction,
};
pub use metadata::{MetadataKey, MetadataRecord, unwritable_metadata};
pub use metering::{Metered, Metering};
pub use migration::{MigratedItem, MigrationFailure, StoredFormMigration};
pub use projection::{ProjectedField, ProjectedValue};
pub use query::{
    Cursor, DocumentQuery, LabelFilter, MetadataMatch, Page, PageRequest, ProjectFilter,
    ProjectQuery, TaskQuery, TextFields, TextQuery,
};
pub use quota::{
    AdmittedRequest, GatedRequest, QuotaReading, ReportedCost, RequestGate, RequestOutcome,
    RequestReport,
};
pub use relation::{
    LINKS_HEADING, LinkDirection, LinkTypeConfig, LinkTypes, NativeLink, NativeWord, ParentAnswer,
    ParentWrite, Relations, TaskLink, arrow, link_line, read_content, relationless, relinked,
    strip_links_section, with_links_section,
};
pub use section::{BodyMarkup, SharedBodyMarkup, StoredHeading};
pub use source::{Health, SecretResolver, SourcePlugin, TaskSource};
pub use status_mapping::{StatusMapping, StatusName, StatusNames, UnmappedStatus};
pub use update::{TaskUpdate, TaskUpdateOutcome, UpdatedField};
pub use visibility::{Visibility, WriteTarget};
pub use whole::{SeenComment, SeenDocument, WholeOf, WholeProject};
pub use work::{
    Classification, DependencyEdge, DependencyEndpoint, DependencyKind, Designator, Direction,
    Document, EndpointRefusal, ItemKind, Label, Location, Priority, Project, Repository, Status,
    StatusCategory, Task, TaskRef, TitleTemplate,
};
pub use write::{BodySize, ItemWrite, WriteSupport, documentless, unwritable, unwritable_field};
