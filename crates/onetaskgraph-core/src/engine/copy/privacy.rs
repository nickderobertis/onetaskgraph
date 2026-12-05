//! Private record addresses are removed before a public copy is rendered.
//!
//! An address is either spelling a record of a source declared private has: the location its
//! source reports for it, and its qualified id, `<source>:<native id>`. One inventory holds both
//! ([`PrivateInventory`]), read once per copy invocation. A public body or carried comment has
//! each private id it names pointed at the public counterpart the record's own
//! `onetaskgraph.copies` link names, and every other private address taken out; a title or a
//! carried metadata value naming one refuses the write, because nothing can say what it should
//! read instead.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{
    Engine, EngineError, Item, Level, Planned, Running, carried_from_source, content_of, described,
    fits, link_of, located, location_of, metadata_of, metadata_ref, refused, set_content,
    stops_a_location, stored,
};
use crate::config::SourceVisibility;
use crate::engine::boundary::{self, Exposure, SanitizeVerdict, WriteVerdict};
use crate::section_links::SectionForm;
use onetaskgraph_plugin_api::{
    DocumentQuery, PageRequest, ProjectQuery, SourceError, SourceName, Support, TaskQuery,
};

/// Every address of a record of a source declared private, held for one copy invocation and
/// never persisted.
#[derive(Debug, Clone, Default)]
pub(super) struct PrivateInventory {
    /// Each record's reported locations, in every spelling of its source's form, and its
    /// qualified id — sorted and deduplicated.
    addresses: Vec<String>,
    /// Each record's qualified id, with the counterpart its `onetaskgraph.copies` link names in
    /// each destination — `None` where two records sharing that id name different ones.
    counterparts: BTreeMap<String, BTreeMap<SourceName, Option<String>>>,
}

impl PrivateInventory {
    /// Every private address: locations and qualified ids alike.
    pub(super) fn addresses(&self) -> &[String] {
        &self.addresses
    }

    /// `content` with each private qualified id it names as a whole address written as the
    /// counterpart the record links to in `to`, where it links to exactly one. Every other
    /// private address is left for [`without_private_links`] to remove.
    fn with_counterparts(&self, content: &str, to: &SourceName) -> String {
        let mut out = content.to_owned();
        for (id, links) in &self.counterparts {
            let Some(Some(counterpart)) = links.get(to) else {
                continue;
            };
            let mut from = 0;
            while let Some(at) = out[from..].find(id.as_str()).map(|found| from + found) {
                if private_address_at(&out, at, id).is_some() {
                    out.replace_range(at..at + id.len(), counterpart);
                    from = at + counterpart.len();
                } else {
                    from = at + id.len();
                }
            }
        }
        out
    }

    /// Whether `text` names any private address as a whole address.
    fn named_in(&self, text: &str) -> bool {
        self.addresses.iter().any(|address| {
            text.match_indices(address.as_str())
                .any(|(at, _)| private_address_at(text, at, address).is_some())
        })
    }

    /// The first field of `item` a write of it would carry a private address in, said as a
    /// refusal names it: its title, or a metadata key the copy writes as the item holds it —
    /// a caller's own key, at any depth of its value, or a reserved key no copy settles itself.
    fn named_by_field(&self, item: &Item) -> Option<String> {
        let (title, metadata) = described(item);
        if self.named_in(title) {
            return Some("its title".to_owned());
        }
        metadata
            .iter()
            .filter(|(key, _)| carried_from_source(key))
            .find(|(_, value)| strings(value).any(|text| self.named_in(text)))
            .map(|(key, _)| format!("its metadata key `{key}`"))
    }
}

/// Every string in `value`, at any depth of its objects and arrays.
fn strings(value: &Value) -> Box<dyn Iterator<Item = &str> + '_> {
    match value {
        Value::String(text) => Box::new(std::iter::once(text.as_str())),
        Value::Array(values) => Box::new(values.iter().flat_map(strings)),
        Value::Object(entries) => Box::new(entries.values().flat_map(strings)),
        Value::Null | Value::Bool(_) | Value::Number(_) => Box::new(std::iter::empty()),
    }
}

/// Whether `content` holds a word shaped like a qualified id of one of `sources`: a source's name
/// and `:` starting a word, followed by anything that continues one.
fn names_an_id_of<'a>(content: &str, mut sources: impl Iterator<Item = &'a SourceName>) -> bool {
    sources.any(|source| {
        let prefix = format!("{source}:");
        content.match_indices(&prefix).any(|(at, _)| {
            stops_a_location(content[..at].chars().next_back())
                && !stops_a_location(content[at + prefix.len()..].chars().next())
        })
    })
}

impl Engine {
    /// Write `item`'s body and carried comments with each reference-style link inline when its
    /// destination would keep such a link only as text, before anything reads them for what they
    /// name: an inlined link is then rewritten, screened and counted as any inline link is. A
    /// rendering's provenance moves with its body, as a rewrite of its references moves it.
    fn inline_reference_links(&self, item: &mut Planned) -> Result<(), EngineError> {
        if !SectionForm::for_kind(self.writable(&item.to)?.kind())
            .is_some_and(SectionForm::inlines_reference_links)
        {
            return Ok(());
        }
        if let Some(content) = content_of(&item.item).map(str::to_owned) {
            let inlined = crate::section_links::inline_reference_links(&content);
            if inlined != content {
                stored::restamp(metadata_of(&mut item.item), &[&content], &inlined);
                set_content(&mut item.item, inlined);
            }
        }
        for comment in item.carried.iter_mut().flatten() {
            comment.body = crate::section_links::inline_reference_links(&comment.body);
        }
        Ok(())
    }

    /// Remove private addresses before the boundary check sees a public body's content.
    pub(super) async fn prepare_public_body(
        &self,
        item: &mut Planned,
        running: &mut Running,
    ) -> Result<(), EngineError> {
        self.inline_reference_links(item)?;
        if self.declared(&item.to) == SourceVisibility::Private {
            return Ok(());
        }
        if let Some(refusal) = self.private_field_refusal(item, running).await? {
            return Err(refusal);
        }
        let body = content_of(&item.item).is_some_and(|content| self.could_address(content))
            || item
                .carried
                .iter()
                .flatten()
                .any(|comment| self.could_address(&comment.body));
        if !body {
            return Ok(());
        }
        let inventory = self.spike_inventory_for(item, running).await?;
        // A private id whose record already has a counterpart where this body lands names that
        // counterpart instead; every other private address is removed below.
        if let Some(content) = content_of(&item.item).map(str::to_owned) {
            let named = inventory.with_counterparts(&content, &item.to);
            if named != content {
                stored::restamp(metadata_of(&mut item.item), &[&content], &named);
                set_content(&mut item.item, named);
            }
        }
        for comment in item.carried.iter_mut().flatten() {
            comment.body = inventory.with_counterparts(&comment.body, &item.to);
        }
        // Read links while their private source spellings still identify their referents.
        // The renderer screens every public result and uses opaque pending links until a
        // counterpart has landed.
        if !inventory.addresses().is_empty() {
            self.rewrite_references(
                std::slice::from_mut(item),
                &running.resolvable,
                running.carries_work,
                &mut running.references,
                Some(inventory.addresses()),
            )
            .await?;
            return Ok(());
        }
        let source = self.readable(&item.source.source)?;
        let form = SectionForm::for_kind(source.kind());
        let own = located(location_of(&item.item));
        let stored = source
            .source()
            .stored_headings(item.item.level().record(), &item.source.native);
        if let Some(content) = content_of(&item.item) {
            let authored = form.map_or_else(
                || content.to_owned(),
                |form| form.read_same_record(content, own.as_deref(), stored.as_deref()),
            );
            let clean = without_private_links(
                &authored,
                &[],
                (form == Some(SectionForm::LocalMd))
                    .then_some(own.as_deref())
                    .flatten(),
            );
            if clean != content
                && let Some(provenance) =
                    super::stored::restamped(metadata_ref(&item.item), &[content], &clean)
            {
                metadata_of(&mut item.item).insert(
                    crate::template::TemplateProvenance::KEY.to_owned(),
                    provenance.to_value(),
                );
            }
            set_content(&mut item.item, clean);
        }
        if let Some(comments) = &mut item.carried {
            for comment in comments {
                comment.body = without_private_links(
                    &comment.body,
                    &[],
                    (form == Some(SectionForm::LocalMd))
                        .then_some(own.as_deref())
                        .flatten(),
                );
            }
        }
        Ok(())
    }

    /// The private inventory this copy invocation reads at most once, read now if it has not
    /// been.
    pub(super) async fn inventory(
        &self,
        running: &mut Running,
    ) -> Result<std::sync::Arc<PrivateInventory>, EngineError> {
        if let Some(inventory) = &running.private_inventory {
            return Ok(inventory.clone());
        }
        let inventory = std::sync::Arc::new(self.private_inventory().await?);
        running.private_inventory = Some(inventory.clone());
        Ok(inventory)
    }

    /// SPIKE `spike-linear-screen-bytes` — a throwaway prototype, never landed. With
    /// `OTG_SPIKE_TARGETED_SCREEN` set, the inventory of only the records `item`'s own
    /// texts name, from each private source that can answer that, and the listing of every other
    /// private source; read afresh for each item. Unset, [`Self::inventory`] as on the base.
    async fn spike_inventory_for(
        &self,
        item: &Planned,
        running: &mut Running,
    ) -> Result<std::sync::Arc<PrivateInventory>, EngineError> {
        if std::env::var_os("OTG_SPIKE_TARGETED_SCREEN").is_none() {
            return self.inventory(running).await;
        }
        let (title, metadata) = described(&item.item);
        let mut texts = vec![title.to_owned()];
        texts.extend(content_of(&item.item).map(str::to_owned));
        texts.extend(
            metadata
                .iter()
                .filter(|(key, _)| carried_from_source(key))
                .flat_map(|(_, value)| strings(value).map(str::to_owned).collect::<Vec<_>>()),
        );
        texts.extend(
            item.carried
                .iter()
                .flatten()
                .map(|comment| comment.body.clone()),
        );
        Ok(std::sync::Arc::new(
            self.private_inventory_over(Some(&texts)).await?,
        ))
    }

    /// Whether `content` could name a private record: a location could be in it, or a word
    /// shaped like a qualified id of a source declared private.
    pub(super) fn could_address(&self, content: &str) -> bool {
        could_address(content) || names_an_id_of(content, self.private_sources())
    }

    /// Every configured source declared private.
    fn private_sources(&self) -> impl Iterator<Item = &SourceName> {
        self.sources
            .iter()
            .map(|source| source.name())
            .filter(|name| self.declared(name) == SourceVisibility::Private)
    }

    /// The public boundary's refusal of `item`'s write where it lands when its title, or a
    /// metadata value it carries, names a private record — `None` when nothing does, or it lands
    /// somewhere declared private. Nothing could say what such a field should read instead, so
    /// the write is refused, naming the field and never the address, before anything is written.
    pub(super) async fn private_field_refusal(
        &self,
        item: &Planned,
        running: &mut Running,
    ) -> Result<Option<EngineError>, EngineError> {
        if self.declared(&item.to) == SourceVisibility::Private {
            return Ok(None);
        }
        let (title, metadata) = described(&item.item);
        let could = self.could_address(title)
            || metadata
                .iter()
                .filter(|(key, _)| carried_from_source(key))
                .any(|(_, value)| strings(value).any(|text| self.could_address(text)));
        if !could {
            return Ok(None);
        }
        let Some(field) = self
            .spike_inventory_for(item, running)
            .await?
            .named_by_field(&item.item)
        else {
            return Ok(None);
        };
        let destination = self.writable(&item.to)?;
        let name = item.source.to_string();
        let exposure = boundary::located(destination, &name, Exposure::default());
        let answer = SanitizeVerdict {
            verdict: WriteVerdict::Refuse {
                reason: format!("{field} names a private record"),
            },
            text: Vec::new(),
            paths: Vec::new(),
            metadata: Vec::new(),
            replaced: 0,
            unfixed: Vec::new(),
            // Nothing in them is private: the destination is public, and the item is named as the
            // caller named it.
            locators: exposure
                .locators()
                .iter()
                .map(|locator| boundary::Locator::Plain(locator.value.clone()))
                .collect(),
        };
        Ok(Some(boundary::refusal(
            destination,
            &name,
            &exposure,
            &answer,
        )))
    }

    /// Every address of every record of each source declared private: its reported locations
    /// and its qualified id, with the counterparts its links name. A failed inventory refuses
    /// the copy before it can publish a body whose links have not been checked.
    async fn private_inventory(&self) -> Result<PrivateInventory, EngineError> {
        self.private_inventory_over(None).await
    }

    /// [`Self::private_inventory`], asking each private source that can answer it for only the
    /// records `texts` name when there are texts (SPIKE `spike-linear-screen-bytes`).
    async fn private_inventory_over(
        &self,
        texts: Option<&[String]>,
    ) -> Result<PrivateInventory, EngineError> {
        let mut inventory = PrivateInventory::default();
        let private: Vec<SourceName> = self.private_sources().cloned().collect();
        for name in private {
            let source = self.readable(&name)?;
            if let Some(texts) = texts
                && let Some(answer) = source.source().spike_addressed_records(texts).await
            {
                for (native, url, metadata) in answer.map_err(|error| refused(source, error))? {
                    if let Some(location) =
                        located(url.map(onetaskgraph_plugin_api::Location::Url).as_ref())
                    {
                        inventory.addresses.extend(
                            SectionForm::for_kind(source.kind()).map_or_else(
                                || vec![location.clone()],
                                |form| form.spellings(&location),
                            ),
                        );
                    }
                    let id = crate::GlobalId::new(name.clone(), native).to_string();
                    inventory.addresses.push(id.clone());
                    let links = inventory.counterparts.entry(id).or_default();
                    for linked in metadata
                        .get(onetaskgraph_plugin_api::MetadataKey::COPIES_KEY)
                        .and_then(Value::as_object)
                        .into_iter()
                        .flat_map(serde_json::Map::keys)
                        .filter_map(|to| SourceName::new(to).ok())
                    {
                        let Some(counterpart) = link_of(&metadata, &linked) else {
                            continue;
                        };
                        let counterpart = Some(counterpart.to_string());
                        links
                            .entry(linked)
                            .and_modify(|held| {
                                if *held != counterpart {
                                    *held = None;
                                }
                            })
                            .or_insert(counterpart);
                    }
                }
                continue;
            }
            for level in [Level::Task, Level::Project, Level::Document] {
                if (level == Level::Document
                    && source.source().capabilities().documents == Support::Unsupported)
                    || (level == Level::Project
                        && source.source().capabilities().projects == Support::Unsupported)
                {
                    continue;
                }
                let mut page = PageRequest {
                    cursor: None,
                    limit: source.source().capabilities().max_page_size.clamp(1, 100),
                };
                let mut visited = BTreeSet::new();
                loop {
                    let (held, next): (Vec<Item>, _) = match level {
                        Level::Task => {
                            let read = source
                                .source()
                                .query_tasks(&TaskQuery::default(), &page)
                                .await
                                .map_err(|error| refused(source, error))?;
                            fits(read.items.len(), page.limit)
                                .map_err(|error| refused(source, error))?;
                            (
                                read.items
                                    .into_iter()
                                    .map(|task| Item::Task(Box::new(task)))
                                    .collect(),
                                read.next,
                            )
                        }
                        Level::Project => {
                            let read = source
                                .source()
                                .query_projects(&ProjectQuery::default(), &page)
                                .await
                                .map_err(|error| refused(source, error))?;
                            fits(read.items.len(), page.limit)
                                .map_err(|error| refused(source, error))?;
                            (
                                read.items
                                    .into_iter()
                                    .map(|project| Item::Project(Box::new(project)))
                                    .collect(),
                                read.next,
                            )
                        }
                        Level::Document => {
                            let read = source
                                .source()
                                .query_documents(&DocumentQuery::default(), &page)
                                .await
                                .map_err(|error| refused(source, error))?;
                            fits(read.items.len(), page.limit)
                                .map_err(|error| refused(source, error))?;
                            (
                                read.items
                                    .into_iter()
                                    .map(|document| Item::Document(Box::new(document)))
                                    .collect(),
                                read.next,
                            )
                        }
                    };
                    for item in held {
                        let (reported, url) = match &item {
                            Item::Task(task) => (&task.location, &task.url),
                            Item::Project(project) => (&project.location, &project.url),
                            Item::Document(document) => (&document.location, &document.url),
                        };
                        let url = url.clone().map(onetaskgraph_plugin_api::Location::Url);
                        for location in reported.iter().chain(url.as_ref()) {
                            if let Some(location) = located(Some(location)) {
                                inventory.addresses.extend(
                                    SectionForm::for_kind(source.kind()).map_or_else(
                                        || vec![location.clone()],
                                        |form| form.spellings(&location),
                                    ),
                                );
                            }
                        }
                        let id = crate::GlobalId::new(name.clone(), item.id().clone()).to_string();
                        inventory.addresses.push(id.clone());
                        let links = inventory.counterparts.entry(id).or_default();
                        let metadata = described(&item).1;
                        for linked in metadata
                            .get(onetaskgraph_plugin_api::MetadataKey::COPIES_KEY)
                            .and_then(Value::as_object)
                            .into_iter()
                            .flat_map(serde_json::Map::keys)
                            .filter_map(|to| SourceName::new(to).ok())
                        {
                            let Some(counterpart) = link_of(metadata, &linked) else {
                                continue;
                            };
                            let counterpart = Some(counterpart.to_string());
                            links
                                .entry(linked)
                                .and_modify(|held| {
                                    if *held != counterpart {
                                        *held = None;
                                    }
                                })
                                .or_insert(counterpart);
                        }
                    }
                    let Some(next) = next else { break };
                    if !visited.insert(next.0.clone()) {
                        return Err(refused(
                            source,
                            SourceError::Malformed {
                                message: "private location inventory repeated a cursor".to_owned(),
                            },
                        ));
                    }
                    page.cursor = Some(next);
                }
            }
        }
        inventory.addresses.sort();
        inventory.addresses.dedup();
        Ok(inventory)
    }
}

/// Reported record locations are URLs or absolute paths. A slash inside ordinary prose
/// (including a repository name) is not evidence that an unrelated private store must be read;
/// a word naming a Markdown file is, because a folder of Markdown's records are those files and
/// a body may name one by a relative path alone.
pub(super) fn could_address(content: &str) -> bool {
    content.contains("](")
        || content.contains("]:")
        || content.contains("://")
        || super::sections::bare_paths(content)
            .any(|(_, word)| word.split('#').next().unwrap_or_default().ends_with(".md"))
        || content.char_indices().any(|(at, character)| {
            (character == '/' || character == '\\')
                && super::stops_a_location(content[..at].chars().next_back())
                || character == ':' && content[at + 1..].starts_with(['/', '\\'])
        })
}

/// Keep link text, without the Markdown destination, for any private record address.
/// Literal addresses are removed too; fragments must never leave a private id behind.
pub(super) fn without_private_links(
    content: &str,
    locations: &[String],
    own: Option<&str>,
) -> String {
    without_private_links_keeping(content, locations, own, &[])
}

/// Resolved destination links may have the same relative spelling as private source links.
/// Only the renderer can authorize them, after verifying their destination counterparts.
pub(super) fn without_private_links_keeping(
    content: &str,
    locations: &[String],
    own: Option<&str>,
    destination_links: &[(std::ops::Range<usize>, String)],
) -> String {
    // Markdown unescapes backslashes before punctuation, including the `\.` in a
    // Windows temporary directory. Compare destinations in the parser's own spelling too.
    let parsed_locations = locations
        .iter()
        .filter_map(|location| {
            let link = format!("[record](<{location}>)");
            pulldown_cmark::Parser::new(&link).find_map(|event| match event {
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::Link { dest_url, .. }) => {
                    Some(dest_url.into_string())
                }
                _ => None,
            })
        })
        .collect::<Vec<_>>();
    let known = locations
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let private = |target: &str, range: &std::ops::Range<usize>| {
        if destination_links.iter().any(|(written, link)| {
            link == target && range.start <= written.start && written.end <= range.end
        }) {
            return false;
        }
        let path = target.split('#').next().unwrap_or_default();
        let resolved = own.and_then(|own| crate::section_links::resolve_relative(own, path));
        locations.iter().chain(&parsed_locations).any(|location| {
            target == location
                || resolved.as_ref() == Some(location)
                || target
                    .strip_prefix(location)
                    .is_some_and(|rest| rest.starts_with('#'))
        })
    };
    let bare_private = |path: &str| {
        let path = path.split('#').next().unwrap_or_default();
        own.and_then(|own| crate::section_links::resolve_relative(own, path))
            .is_some_and(|resolved| known.contains(resolved.as_str()))
    };
    let parser = pulldown_cmark::Parser::new(content);
    let mut replacements = parser
        .reference_definitions()
        .iter()
        .filter(|(_, definition)| private(&definition.dest, &definition.span))
        .map(|(_, definition)| (definition.span.clone(), String::new()))
        .collect::<Vec<_>>();
    for (event, range) in parser.into_offset_iter() {
        if let pulldown_cmark::Event::Start(pulldown_cmark::Tag::Link { dest_url, .. }) = event
            && private(&dest_url, &range)
        {
            let link = &content[range.clone()];
            replacements.push((range, link_label(link).to_owned()));
        }
    }
    // A path alone, as a table cell names a record. A word inside a link or definition just
    // replaced goes with it, and one inside a verified link is the counterpart's own spelling.
    for (at, path) in super::sections::bare_paths(content) {
        let range = at..at + path.len();
        let overlaps =
            |held: &std::ops::Range<usize>| range.start < held.end && held.start < range.end;
        if bare_private(path)
            && !replacements.iter().any(|(held, _)| overlaps(held))
            && !destination_links
                .iter()
                .any(|(written, _)| overlaps(written))
        {
            replacements.push((range, String::new()));
        }
    }
    replacements.sort_by_key(|(range, _)| range.start);
    let mut out = content.to_owned();
    for (range, text) in replacements.into_iter().rev() {
        out.replace_range(range, &text);
    }
    for location in locations {
        while let Some((at, end)) = out
            .match_indices(location)
            .find_map(|(at, _)| Some((at, private_address_at(&out, at, location)?)))
        {
            out.replace_range(at..end, "");
        }
    }
    out
}

/// What may end a sentence straight after an address: see [`private_address_at`].
const SENTENCE_PUNCTUATION: [char; 4] = ['.', '!', '?', ':'];

/// Where the private `location` occurring at `at` ends, when it occurs there as a whole
/// address to remove.
///
/// That is wider than reference rewriting's [`super::delimited_at`], which this screen does
/// not change: there `.`, `!`, `?` and `:` continue a location, so one ending a sentence is
/// never recognised. Here an address followed by any run of those and then whitespace or the
/// end of the text is a whole address too — whether private material stays private must not
/// hang on a full stop. The punctuation is kept. One continuing into a longer address
/// (`t.md.bak`, `…/1?q=2`) is still a different string, left alone unless it is private too.
fn private_address_at(content: &str, at: usize, location: &str) -> Option<usize> {
    let after = at + location.len();
    if super::delimited_at(content, at, location) {
        // A fragment goes with the address it belongs to.
        return Some(
            content[after..]
                .find(|c: char| stops_a_location(Some(c)))
                .map_or(content.len(), |end| after + end),
        );
    }
    if !content.is_char_boundary(at)
        || !content[at..].starts_with(location)
        || !stops_a_location(content[..at].chars().next_back())
    {
        return None;
    }
    let rest = &content[after..];
    let unpunctuated = rest.trim_start_matches(SENTENCE_PUNCTUATION);
    (unpunctuated.len() < rest.len() && unpunctuated.chars().next().is_none_or(char::is_whitespace))
        .then_some(after)
}

/// The authored label, including inline formatting and escaped or nested brackets. An
/// autolink's label is its private address itself, so none of that address is retained.
fn link_label(link: &str) -> &str {
    let Some(rest) = link.strip_prefix('[') else {
        return "";
    };
    let mut nested = 0;
    let mut escaped = false;
    for (at, character) in rest.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' => escaped = true,
            '[' => nested += 1,
            ']' if nested == 0 => return &rest[..at],
            ']' => nested -= 1,
            _ => {}
        }
    }
    ""
}
