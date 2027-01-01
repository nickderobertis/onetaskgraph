//! The shape of what the store's local cache writes, held to the schema number every entry
//! carries.
//!
//! The cache directory is shared by every release on a host, and a reader trusts an entry of
//! its own schema number as one it can read. So a change to what an entry holds that keeps the
//! number would have one release read another's entries as its own — the one failure a schema
//! number exists to prevent. Each number is recorded beside a digest of the shapes it publishes;
//! the table is append-only, and a shape changed without a new row fails here.

use onetaskgraph_core::cache::{ENTRY_SCHEMA, KIND_ENTRY_SCHEMA, entry_shapes, kind_entry_shapes};

include!("support/bundle_digest.rs");

/// Every entry schema number with the digest of the task and board entry shapes it publishes.
const PUBLISHED_ENTRIES: &[(u32, u64)] = &[
    (1, 0x9da1_0712_ef55_81f8),
    (2, 0x2616_f726_f856_0d98),
    (3, 0xabfb_68ff_ed88_0835),
    (4, 0xd0c5_7338_4fb1_bf48),
    (5, 0xf9ba_ff13_dd87_b3cb),
    (6, 0x7710_f00d_b7cc_8daf),
    (7, 0x57e3_dc67_9970_eeb7),
    (8, 0xa7cc_3b7b_cb47_002c),
    (9, 0xb48c_577b_e34c_564e),
];

/// Every project, document, edge and byte entry schema number with the digest of the shapes it
/// publishes — the same rule, for the kinds whose directories that number names.
const PUBLISHED_KIND_ENTRIES: &[(u32, u64)] = &[
    (1, 0xe94c_8da5_254a_45d2),
    (2, 0x75c8_dae9_dbc6_b859),
    (3, 0xa942_830c_4051_d5ad),
    (4, 0x77ac_ae1a_58aa_189e),
    (5, 0x3f1b_2fc2_8782_9ffd),
    (6, 0x75dc_c2b3_0f20_4347),
    (7, 0xecca_84a6_41af_d6e1),
    (8, 0xc03e_a815_25fe_9175),
];

#[test]
fn the_entry_schema_number_moves_whenever_the_entry_shape_does() {
    for (index, (version, _)) in PUBLISHED_ENTRIES.iter().enumerate() {
        assert_eq!(
            *version as usize,
            index + 1,
            "rows are the numbers in order"
        );
        assert!(
            !PUBLISHED_ENTRIES[..index]
                .iter()
                .any(|(_, earlier)| *earlier == PUBLISHED_ENTRIES[index].1),
            "number {version} republishes an earlier shape"
        );
    }
    let (version, recorded) = PUBLISHED_ENTRIES.last().expect("one row at least");
    assert_eq!(
        *version, ENTRY_SCHEMA,
        "ENTRY_SCHEMA is {ENTRY_SCHEMA} and the last row records {version}: append a row"
    );
    let emitted = digest(&entry_shapes());
    assert_eq!(
        emitted,
        *recorded,
        "the entry shape changed: bump ENTRY_SCHEMA and append ({}, {emitted:#018x}), or put \
         the shape back",
        ENTRY_SCHEMA + 1
    );
}

#[test]
fn the_kind_entry_schema_number_moves_whenever_a_kind_entry_shape_does() {
    for (index, (version, _)) in PUBLISHED_KIND_ENTRIES.iter().enumerate() {
        assert_eq!(
            *version as usize,
            index + 1,
            "rows are the numbers in order"
        );
        assert!(
            !PUBLISHED_KIND_ENTRIES[..index]
                .iter()
                .any(|(_, earlier)| *earlier == PUBLISHED_KIND_ENTRIES[index].1),
            "number {version} republishes an earlier shape"
        );
    }
    let (version, recorded) = PUBLISHED_KIND_ENTRIES.last().expect("one row at least");
    assert_eq!(
        *version, KIND_ENTRY_SCHEMA,
        "KIND_ENTRY_SCHEMA is {KIND_ENTRY_SCHEMA} and the last row records {version}: append a \
         row"
    );
    let emitted = digest(&kind_entry_shapes());
    assert_eq!(
        emitted,
        *recorded,
        "a kind entry's shape changed: bump KIND_ENTRY_SCHEMA and append ({}, {emitted:#018x}), \
         or put the shape back",
        KIND_ENTRY_SCHEMA + 1
    );
}

/// The shape of every file a whole plan and an approval key are held in, by the schema number
/// that wrote it: a row is appended when the number moves, and never changed once a release has
/// written files under it. The digest covers the documentation the schema carries too.
const PUBLISHED_PLANS: [(u32, u64); 1] = [(1, 0x57a3_23ba_8f53_1590)];

#[test]
fn the_plan_schema_number_moves_whenever_a_held_plan_s_shape_does() {
    let (number, shapes) = onetaskgraph_core::cache::plan_shapes();
    for (index, (version, _)) in PUBLISHED_PLANS.iter().enumerate() {
        assert_eq!(
            *version as usize,
            index + 1,
            "rows are the numbers in order"
        );
    }
    let emitted = digest(&shapes);
    assert_eq!(
        PUBLISHED_PLANS.last(),
        Some(&(number, emitted)),
        "a held plan's shape is not the last row's: bump PLAN_SCHEMA and append its number with \
         {emitted:#018x}, or put the shape back"
    );
}
