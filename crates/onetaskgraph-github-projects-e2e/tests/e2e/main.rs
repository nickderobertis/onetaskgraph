//! The GitHub Projects plugin's journeys, driven through the compiled binary the way a user
//! drives them.
//!
//! Every journey spawns the binary `onetaskgraph:build` made against the loopback board of
//! `onetaskgraph_e2e_support::fixtures` — beside a folder of Markdown where one is the other end
//! of a copy — with no credential and no network, and asserts on its exit code, stdout and
//! stderr and on every request the board was sent. They live in a test-only member of their
//! own, whose project names the GitHub Projects plugin as what it exercises, so a change to that
//! plugin selects them and a change to a sibling plugin does not. The plugin's own half is
//! proven behind the same edge in its own `tests/`.

use onetaskgraph_e2e_support::{common, fixtures};

// GitHub's static validation of a request, from the GitHub Projects plugin's tests, which own
// it: what the loopback board refuses requests by, called directly where a journey proves a
// document the board does not answer is one GitHub runs.
#[allow(dead_code)] // these journeys call `validate` alone
#[path = "../../../onetaskgraph-github-projects/tests/github_schema/mod.rs"]
mod github_schema;

mod approval;
mod attestation_batch;
mod attestation_copy;
// Opt-in assignees on a board, against the loopback board.
mod assignees;
// The `plan-approval-seconds` workload runs in this crate's `test` target, whose saved telemetry
// its reporter reads and whose `budgets` target judges it, as every budget of this crate does;
// it is loopback-only and seconds long, beside the plan copy it builds on.
mod approval_seconds;
mod batched_calls;
// The `github-batched-find-points` workload runs in this crate's `test` target, whose telemetry its
// reporter reads and whose `budgets` target judges it, as every budget of this crate does.
mod batched_find_cost;
mod boundary;
mod cache;
mod cache_assets;
mod cache_budget;
mod cache_kinds;
mod cache_writes;
mod closed_status;
mod comments_since_cache;
mod connections;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] The github-project-copy-back-requests workload must run in this crate's `test` target, whose saved telemetry its reporter reads and whose `budgets` target judges it, as every budget of this crate does (`relation_batch`, `store_cost`); it is loopback-only and seconds long.
mod copy_back_cost;
mod copy_cost;
mod copy_recopy;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] The github-copy-requests-many-repositories workload must run in this crate's `test` target, whose saved telemetry its reporter reads and whose `budgets` target judges it, as every budget of this crate does (`copy_back_cost`, `relation_batch`); it is loopback-only and seconds long.
mod copy_repositories;
mod copy_status;
mod copy_unsettled;
mod creation_owners;
mod duplicate_close;
mod fields;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] The github-points-per-follow-up-cycle workload must run in this crate's `test` target, whose saved telemetry its reporter reads and whose `budgets` target judges it, as every budget of this crate does (`plan_copy`, `store_cost`); it is loopback-only and seconds long.
mod follow_up_cycle;
mod github_status_by_kind;
mod graph;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] The human-task-projection-points workload must run in this crate's `test` target, whose saved telemetry its reporter reads and whose `budgets` target judges it, as every budget of this crate does (`plan_copy`, `store_cost`); it is about six seconds of loopback-only work, and its default inputs are the crate's own, shared by every journey here.
mod human_cost;
mod human_items;
mod human_reporters;
mod human_routing;
mod locate;
mod member_copy;
mod metadata_fields;
mod narrow_write_cost;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] The github-open-board-list-requests workload must run in this crate's `test` target, whose saved telemetry its reporter reads and whose `budgets` target judges it, as every budget of this crate does (`relation_batch`, `store_cost`); it is loopback-only, on the simulated clock, and seconds long.
mod open_list;
mod oversize;
mod plan_copy;
mod plan_locations;
mod plan_pacing;
mod plan_reads;
mod plan_writes;
mod private_home;
mod project_status;
mod projected_listing;
mod public_copy_screen;
mod quota;
mod refused_link;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] The github-points-per-relation-batch workload must run in this crate's `test` target, whose saved telemetry its reporter reads and whose `budgets` target judges it, as every budget of this crate does (`follow_up_cycle`, `store_cost`); it is loopback-only and under a second long.
mod relation_batch;
mod relations;
mod request_gate;
mod routed_counterpart;
// `sources sanitize` against the loopback board, screened by the pinned onevcs release.
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Loopback-only and seconds long, like every journey of this crate; it drives the sweep through this plugin's own search and comment reads, so this plugin's edge is the one it belongs behind, beside the screened plan copy that already runs the same pinned onevcs.
mod sanitize_sweep;
// `Engine::screen` over the loopback boards, screened by the pinned onevcs release.
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Loopback-only and seconds long, like every journey of this crate; it screens writes to this plugin's boards with the pinned onevcs release `sanitize_sweep` above already runs, so this plugin's edge is the one it belongs behind.
mod screen;
mod status_complete;
mod status_reconcile;
mod status_state;
mod store_cost;
mod store_startup;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] The github-plan-document-read-requests workload must run in this crate's `test` target, whose saved telemetry its reporter reads and whose `budgets` target judges it, as every budget of this crate does (`open_list`, `relation_batch`); the journeys are loopback-only and seconds long.
mod titled_documents;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] The github-unscoped-list-seconds workload must run in this crate's `test` target, whose saved telemetry its reporter reads and whose `budgets` target judges it, as every budget of this crate does (`open_list`, `store_cost`); it is loopback-only, nothing in it sleeps, and it is seconds long.
mod unscoped_list;
mod write_order;
mod write_rollback;

mod asset_board;
mod assets;
mod budget_runner;
mod usage;
mod visibility_cost;
