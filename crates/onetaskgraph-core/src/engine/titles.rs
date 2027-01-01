//! What a write records of how a document is titled, and the `sources migrate --document-title`
//! that records it on the documents a tracker already holds.
//!
//! The title template's key, grammar and titling are
//! [`TitleTemplate`]'s. A source that holds its documents as issues
//! ([`TaskSource::titles_documents`](onetaskgraph_plugin_api::TaskSource::titles_documents))
//! records one on every document it writes and never on a task or a project, so the engine writes
//! each such item as holding exactly that: what it compares with the destination, and the digest
//! the destination keeps of it, are then of what the destination holds.

use std::collections::BTreeMap;

use onetaskgraph_plugin_api::{SourceError, SourceName, TitleTemplate};
use serde_json::Value;

use super::boundary::Exposure;
use super::{Engine, EngineError, ResolvedSource, StoredFormsMigrated};
use crate::GlobalId;

/// `metadata`, of an item written to `source` over one holding `held`, with the title template
/// that source records for a document — the one it states, else the one held, else its own title
/// alone — and with none for anything else. Unchanged for a source to which the entry is
/// ordinary metadata.
///
/// An entry that is not a title template is left as it is: the source refuses it by name.
pub(super) fn settle(
    source: &ResolvedSource,
    document: bool,
    metadata: &mut BTreeMap<String, Value>,
    held: Option<&BTreeMap<String, Value>>,
) {
    if !source.source().titles_documents() {
        return;
    }
    if !document {
        metadata.remove(TitleTemplate::METADATA_KEY);
    } else if let Ok(titled) = TitleTemplate::of_write(metadata, held) {
        titled.record(metadata);
    }
}

/// Refuse, before `source` is read, a document `named` whose `metadata` states a title template
/// that is not one and whose issue `source` would title through it.
pub(super) fn held_to_grammar(
    source: &ResolvedSource,
    named: &GlobalId,
    metadata: &BTreeMap<String, Value>,
) -> Result<(), EngineError> {
    if !source.source().titles_documents() {
        return Ok(());
    }
    TitleTemplate::from_metadata(metadata)
        .map(|_| ())
        .map_err(|rule| EngineError::SourceRefused {
            name: source.name().to_string(),
            error: SourceError::Refused {
                message: format!(
                    "document {named}: {rule}; nothing was written; next: state one line of text \
                     with exactly one `{{{{ title }}}}`"
                ),
            },
        })
}

impl Engine {
    /// Record as a document every item of `source` whose title is `title`'s text around a title
    /// and which records no title template, but never one `except` names — unless `dry_run`,
    /// which sends reads only and reports what would be recorded.
    ///
    /// Every item recorded gains that one metadata entry and nothing else. A source that does not
    /// hold its documents as issues has nothing to record and is sent nothing.
    ///
    /// # Errors
    ///
    /// [`EngineError::TitleTemplateAddsNothing`] for a template with no text of its own, which
    /// every item would fit, and [`EngineError::ExceptElsewhere`] for an exception naming another
    /// source's item, each before anything is read; the refusals
    /// [`migrate_stored_forms`](Engine::migrate_stored_forms) owes; and, for a source not
    /// declared private while the boundary is active, the write policy's over the template's text
    /// — the one thing written that the source does not already show.
    pub async fn record_document_titles(
        &self,
        source: &SourceName,
        title: &TitleTemplate,
        except: &[GlobalId],
        dry_run: bool,
    ) -> Result<StoredFormsMigrated, EngineError> {
        if title.adds_nothing() {
            return Err(EngineError::TitleTemplateAddsNothing {
                title: title.clone(),
            });
        }
        if let Some(elsewhere) = except.iter().find(|id| &id.source != source) {
            return Err(EngineError::ExceptElsewhere {
                item: elsewhere.clone(),
                source_name: source.clone(),
            });
        }
        let resolved = self.built(source)?;
        if resolved.source().titles_documents() && self.screens_writes_to(source) {
            // Recorded exactly as given or not at all, so nothing of it is the policy's to replace.
            self.check(
                resolved,
                // Unnamed: a refusal never prints the text it refused.
                "the title template",
                &Exposure::metadata([title.as_str().to_owned()]),
            )
            .await?;
        }
        let except: Vec<_> = except.iter().map(|id| id.native.clone()).collect();
        let migrated = resolved
            .source()
            .record_document_titles(title, &except, dry_run)
            .await
            .map_err(|error| EngineError::SourceRefused {
                name: source.to_string(),
                error,
            })?;
        Ok(StoredFormsMigrated::of(source, dry_run, migrated))
    }
}
