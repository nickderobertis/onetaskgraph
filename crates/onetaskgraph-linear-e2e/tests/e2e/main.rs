//! The Linear plugin's journeys, driven through the compiled binary the way a user drives them.
//!
//! Every journey spawns the binary `onetaskgraph:build` made against the loopback Linear
//! workspace of `onetaskgraph_e2e_support::fixtures`, with no credential and no network, and
//! asserts on its exit code, stdout and stderr and on what the workspace was sent and holds.
//! They live in a test-only member of their own, whose project names the Linear plugin as what
//! it exercises, so a change to that plugin selects them and a change to a sibling plugin does
//! not. The plugin's own half is proven behind the same edge in its `tests/plugin.rs`.
//!
//! [`linear_budget`]'s `measure_*` journeys record the telemetry each Linear request budget of
//! `crates/onetaskgraph-linear-e2e/budgets.yaml` takes its figure from, as this target runs.

use onetaskgraph_e2e_support::{common, fixtures, linear_vocabulary};

// A plan copied into a named Linear team by a store configured by configuration alone.
mod adoption;
mod assignees;
mod batched_calls;
mod budget_commands;
mod budget_runner;
mod cache;
mod cache_budget;
mod cache_documents;
mod cache_parts;
mod collapsed_slot;
mod copy_skip;
mod duplicate_close;
mod follow_up_cycle;
mod health;
mod human_items;
// An existing issue adopted as a plan's counterpart with `project copy --into`.
mod issue_adoption;
// A plan held as a Linear issue, its tasks and its document as sub-issues.
mod issue_plans;
mod lagging_lookups;
mod linear;
mod linear_assets;
mod linear_boundary;
mod linear_budget;
mod linear_rewrites;
mod linear_status;
mod live_project_create;
mod metadata_fields;
mod origin_batch;
mod pinning_walk;
mod plan_copy;
mod plan_road;
mod project_create;
mod project_reading;
mod public_copy_screen;
mod quota;
mod relations;
mod request_gate;
// A routed copy into a Linear source configured with `project`, by its `new_projects`.
mod scoped_new_projects;
mod store_cost;
mod stored_digest;
// What a Linear source says about the teams its credential sees and owns its statuses.
mod teams;
mod telemetry;
mod titled_documents;
// Which Linear items a source may write: `write_teams` and `write_items`.
mod write_scope;
