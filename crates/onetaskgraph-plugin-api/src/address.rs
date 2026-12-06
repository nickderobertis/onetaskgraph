//! What a public copy asks a private source about: the addresses its text names, and the
//! records of the source they name.
//!
//! The engine finds every candidate in the texts a public copy carries and hands them to each
//! source declared private through [`TaskSource::addressed_records`](crate::TaskSource::addressed_records).
//! The engine never decides whether an address is a given source's; the source never decides
//! what the engine does with the answer.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::{Location, MetadataRecord, NativeId};

/// One address a public copy's text names, as the engine found it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Address {
    /// A link destination, URL or path, absolute where the engine could resolve it.
    Location(String),
    /// The native-id half of a qualified id naming this source.
    Native(NativeId),
}

/// A record of this source that one or more candidate addresses name.
#[derive(Debug, Clone, PartialEq)]
pub struct AddressedRecord {
    /// Which kind of record it is.
    pub kind: MetadataRecord,
    /// Its native id.
    pub id: NativeId,
    /// Every location this source reports for the record, its URL included.
    pub locations: Vec<Location>,
    /// The record's metadata as a read of it returns it, which the engine reads its
    /// `onetaskgraph.copies` links from.
    pub metadata: BTreeMap<String, Value>,
}

impl AddressedRecord {
    /// The record a read of it reported, its `url` among its locations: what the listing default
    /// of `addressed_records` answers for each record it keeps.
    #[must_use]
    pub fn reported(
        kind: MetadataRecord,
        id: NativeId,
        location: Option<&Location>,
        url: Option<&str>,
        metadata: &BTreeMap<String, Value>,
    ) -> Self {
        let mut locations: Vec<Location> = location.cloned().into_iter().collect();
        if let Some(url) = url {
            let url = Location::Url(url.to_owned());
            if !locations.contains(&url) {
                locations.push(url);
            }
        }
        Self {
            kind,
            id,
            locations,
            metadata: metadata.clone(),
        }
    }

    /// Whether `candidate` names this record: its native id, or exactly one of its locations.
    #[must_use]
    pub fn named_by(&self, candidate: &Address) -> bool {
        match candidate {
            Address::Native(id) => *id == self.id,
            Address::Location(address) => self.locations.iter().any(|location| {
                let (Location::Url(held) | Location::Path(held)) = location;
                held == address
            }),
        }
    }
}
