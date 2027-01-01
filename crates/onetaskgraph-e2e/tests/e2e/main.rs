//! Every journey of the engine and the command line, driven the way a user drives them.
//!
//! Each test spawns the compiled binary as a subprocess and asserts on its exit code,
//! stdout and stderr — never an in-process `run()` call, and nothing about the process is
//! mocked. `AGENTS.md` carries the list of journeys this repository owes; the modules
//! below are where the engine's and the CLI's own live, and each hosted plugin's own are in
//! the e2e suite named after it.
//!
//! This is a test-only workspace member of its own rather than the binary crate's `tests/`, so
//! a change the engine and the binary cannot see does not run it. It drives the binary
//! `onetaskgraph:build` made, found by `onetaskgraph_e2e_support::binary`, and
//! `onetaskgraph_e2e_support::fixtures` is the table that makes a journey written once run
//! against every source kind — `scripts/check-journey-matrix.sh` fails when a plugin the
//! registry knows has no row in it.

use onetaskgraph_e2e_support::{common, fixtures, linear_vocabulary, onevcs};

// Image assets on tasks and documents: stored, listed, rendered and copied through the
// binary against folders of Markdown and the Python asset store over a real pipe.
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network:
// every journey drives the binary against folders of Markdown and a Python peer over a pipe,
// and the module finishes in seconds. Nothing in it exercises a hosted plugin; what it proves —
// the reference convention in `onetaskgraph-plugin-api`, the copy that carries assets in
// `onetaskgraph-core`, the binary's `--asset` — is the engine's and the binary's, so there is
// no plugin crate's edge narrower than this suite's for it to sit behind, and the task that
// added it places it here, as the suite for journeys not specific to one plugin.
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journey drives the binary against folders of Markdown and three loopback Linear workspaces in
// a few seconds. What it proves — that the follow-up features are adopted by configuration
// alone — spans the engine, the binary and two plugins, so no one plugin crate's edge is
// narrower.
mod adoption;
mod assets;
// No credential and no network: every journey drives the binary against folders of Markdown
// and in-memory sources.
mod assignees;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network:
// every journey drives the binary against a folder of Markdown, the loopback board and the
// loopback Linear workspace in seconds. Recording and checking an attestation, and its digest,
// are the engine's, and the copy they survive crosses plugins, so no one plugin crate's edge is
// narrower.
mod attestations;
// `project attestation check --tasks` narrowed by status and check state, and `task list
// --not-status`, over a folder of Markdown: no credential and no network.
mod attestation_filters;
// The batched store calls — `task find`, `task update-many`, `task comment add-many`, a copy
// held per item and a priority-guarded update — over a folder of Markdown and an in-memory
// source, with no credential and no network.
mod batch;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network:
// every journey drives the binary against folders of Markdown and the released onevcs
// boundary commands over an onevcs home this run owns, holding synthetic identities, in a few
// seconds. Classification, routing by it and the write gate are the engine's and the
// configuration's, so they cannot sit behind one plugin crate's edge, which AGENTS.md forbids
// depending on the engine at any depth.
mod boundary;
// The runner every budget of `budgets.yaml` names, and the recorder its journeys write through.
mod budget_runner;
// The simulated clock: its coordinator driven by real client processes over loopback, and the
// binary attaching to it. No source and no third party; nothing waits in real time but the
// deliberate few hundred milliseconds of computing a scenario needs to prove time holds still.
mod clock;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the binary against two folders of Markdown,
// in process and over the stdio plugin protocol, with no credential and no network, in about a
// second. The flag and the engine's narrowing are the binary's and the engine's, so they cannot
// sit behind a plugin crate's edge, which AGENTS.md forbids depending on the engine at any
// depth.
mod commented_since;
// `task digest` over a folder of Markdown: no credential and no network.
mod content_digest;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journeys drive the binary against the loopback board and folders of Markdown in seconds. What
// they prove is a contract member of every plugin read through the engine — a task's change
// token, ordered by the engine's own reader — so no one plugin crate's edge is narrower.
mod change_tokens;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journeys drive the binary against a folder of Markdown and the Python store over a real pipe,
// in about a second. What they prove — that the engine refuses each malformed answer a source
// can give `status_contradictions`, `issue_holdings`, `set_task_status` and `check_task_write`
// — is the engine's reading of its own protocol, so no one plugin crate's edge is narrower.
mod closure_answers;
mod comments;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journeys drive the binary against a folder of Markdown, an in-memory source, the loopback
// board and the loopback Linear workspace, in seconds. The listing and its watermark are the
// engine's, composed over every plugin's own reads, so no one plugin crate's edge is narrower.
mod comments_since;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journey drives the binary against two folders of Markdown and three loopback Linear stand-ins
// in seconds. It proves the store adopted by configuration alone — a plan graph, attestations,
// a copy and a template schema together — which is the engine's and crosses plugins, so no one
// plugin crate's edge is narrower.
mod configured_lifecycle;
mod copy;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journeys drive the binary between loopback boards, a loopback Linear workspace and folders of
// Markdown in seconds. The rule they prove is the engine's copy, which carries comments between
// every pair of plugins, so no one plugin crate's edge is narrower.
// A copy back from a public folder into the private one it was copied from, with the status
// alone and metadata overrides: no credential and no network.
mod copy_back_status;
mod copy_comments;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journeys drive the binary from a folder of Markdown into the loopback board and the loopback
// Linear workspace in seconds. The guards they prove are the engine's copy, decided on the read
// it makes of any destination, so no one plugin crate's edge is narrower.
mod copy_guards;
mod copy_link;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journeys drive the binary from a folder of Markdown into a second folder, the loopback board
// and the loopback Linear workspace, about twenty seconds in all, most of it one-second leases
// run out. A create safe to retry is the engine's copy, resolved against every destination and
// taken on every source, so no one plugin crate's edge is narrower.
mod copy_retry;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journeys drive the binary from a loopback board and a folder of Markdown into a folder of
// Markdown and the Python store over a real pipe, in a few seconds. Which tasks a copy leaves
// out is the engine's copy, across plugins, so no one plugin crate's edge is narrower.
mod copy_per_item;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journeys drive the binary between loopback boards and a folder of Markdown in seconds, and
// read the boards' own request logs. What they prove — a copy's skip and its copy by query — is
// the engine's, so no one plugin crate's edge is narrower.
mod copy_skip;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journeys drive the binary against a loopback board, a loopback Linear workspace and a folder
// of Markdown behind a Python relay, in seconds. What they prove — that a copy writes one
// revision of an item and never a mix — is the engine's read, so no plugin crate's edge is
// narrower.
mod copy_snapshot;
// A copy whose create the destination answers malformed, against the Python asset store over a
// real pipe.
mod copy_uncertain;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the binary against folders of Markdown and a
// loopback fixture board, with no credential and no network, and the whole module finishes in
// under a second. What it proves is the engine's own rule — `task status set` and the
// delivered-task propagation live in `onetaskgraph-core` — so it cannot sit behind a plugin
// crate's edge, which AGENTS.md forbids depending on the engine at any depth, and AGENTS.md
// requires a journey to drive the compiled binary rather than the engine in process.
mod delivery;
// `document approval snapshot`, `record` and `undo` against a folder of Markdown, the loopback
// board and the loopback Linear workspace: no credential and no network. The protocol is the
// engine's and its writes differ by store, so it is proven across all three here.
mod document_approval;
mod document_store;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the engine the binary links against the
// loopback GitHub board and Linear workspace, a folder of Markdown and the stdio host, with no
// credential and no network, in about a second. `Engine::end_command` is the engine's, so it
// cannot sit behind a plugin crate's edge, which AGENTS.md forbids depending on the engine at
// any depth; the protocol's half is proven in `onetaskgraph-core`'s own `tests/subprocess.rs`.
mod end_command;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the binary against folders of Markdown and
// loopback Linear workspaces, with no credential and no network, in a few seconds. Which sources
// a dependency read asks, and how a public write names a private prerequisite, are the engine's
// rules, so they cannot sit behind a plugin crate's edge, which AGENTS.md forbids depending on
// the engine at any depth.
mod edge_scope;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the binary against folders of Markdown and the
// loopback GitHub board and Linear workspace, with no credential and no network. Translating a
// block between destinations is the engine's (`expandable_blocks` in `onetaskgraph-core`), and a
// copy between two plugins cannot sit behind one plugin crate's edge.
mod expandable_blocks;
mod failures;
// A file that is not an image stored beside its record, copied, and refused by a board: folders
// of Markdown and the loopback board, with no credential and no network.
mod file_assets;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the binary against folders of Markdown, with
// no credential and no network, in a few seconds. `project graph` is the engine's and the
// binary's — the layout lives in `onetaskgraph-core` — so it cannot sit behind a plugin crate's
// edge, which AGENTS.md forbids depending on the engine at any depth; what the GitHub Projects
// plugin owes it is proven behind that plugin's own edge, in its e2e suite.
mod graph;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journeys drive the binary against folders of Markdown, an in-memory source, the loopback
// board and the loopback Linear workspace, in seconds. A write held to a version is the
// engine's, made good where every source call passes, so no one plugin crate's edge is
// narrower.
mod held_writes;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no narrower edge for it: it drives the binary against a loopback board and Linear workspace with no credential and no network in about a second. Routing a human task across two plugins is the engine's and the configuration's, so it cannot sit behind one plugin crate's edge, which AGENTS.md forbids depending on the engine at any depth.
mod human_routes;
mod journeys;
// `task locate` against the copy after it: placement, counterpart and refusals.
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the journeys drive the binary against folders of Markdown, the loopback board and a counting Linear stand-in, with the released onevcs boundary commands behind a recorder, in seconds. What they prove — that locate places and looks up through the copy's own path — is the engine's, so no plugin crate's edge is narrower, and AGENTS.md forbids any plugin crate to depend on the engine.
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journeys drive the binary against the loopback board in about a second. Walking every page of
// a listing is the engine's, over whatever cursor a plugin answers, so no one plugin crate's
// edge is narrower.
mod listing;
mod locate;
mod machine;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the binary against folders of Markdown and
// the Python stdio peer, with no credential and no network, in about a second. The verbs are
// the engine's and the binary's — the refusals it proves happen before any plugin is built —
// so they cannot sit behind a plugin crate's edge, which AGENTS.md forbids depending on the
// engine at any depth.
mod metadata;
// `sources migrate` on the sources whose plugins have only ever written one stored form — a
// folder of Markdown and the Python stdio peer — with no credential and no network.
mod migrate;
mod multi_source;
mod no_persistence;
// A duplicate close on a folder of Markdown, and its refusal over a stdio peer that does not
// declare it — no credential and no network.
mod duplicate_close;
// `sources quota` on a folder of Markdown and the Python stdio peer, with and without `quota` in
// its handshake — no credential and no network.
mod quota;
// A caller's request gate over a folder of Markdown and a stdio peer, through the linked engine —
// no credential and no network.
mod request_gate;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the binary against the shared rows — folders
// of Markdown, in-memory sources, the loopback Linear workspace and GitHub board, and the
// Python stdio peer — with no credential and no network, in a few seconds. What it proves is
// the engine's own refusal and the contract every plugin shares, so it cannot sit behind one
// plugin crate's edge, which AGENTS.md forbids depending on the engine at any depth.
// No credential and no network: each journey drives the binary against one folder of Markdown
// in about a second. A plan graph is the template engine's and the engine's create, which every
// source shares, so no plugin crate's edge is narrower.
mod plan_graph;
mod priority;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the binary against folders of Markdown, an
// in-memory source and the loopback GitHub board, with no credential and no network, in a few
// seconds. Creating and regenerating a project is the engine's, so it cannot sit behind a
// plugin crate's edge, which AGENTS.md forbids depending on the engine at any depth.
mod project_render;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the binary against folders of Markdown, in
// process and over the stdio plugin protocol, and an in-memory source, with no credential and no
// network, in about a second. `project status set` and its refusals are the engine's and the
// binary's, so they cannot sit behind a plugin crate's edge, which AGENTS.md forbids depending on
// the engine at any depth; the GitHub board's and the Linear workspace's halves are proven behind
// their own plugins' edges, in their e2e suites.
mod project_status;
mod projected_listing;
mod public_copy_screen;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the binary against folders of Markdown, an
// in-memory source and the loopback GitHub board, with no credential and no network, in a few
// seconds. Creating and regenerating an item is the engine's, so it cannot sit behind a plugin
// crate's edge, which AGENTS.md forbids depending on the engine at any depth.
mod rendered;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey drives the binary against folders of Markdown and an
// in-memory source, with no credential and no network, in a few seconds. Parents and links are
// the engine's verbs, and a link across two sources crosses plugins, so they cannot sit behind
// one plugin crate's edge, which AGENTS.md forbids depending on the engine at any depth.
mod relations;
mod section_links;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the binary against folders of Markdown and
// the loopback Linear workspace and GitHub board, with no credential and no network, and the
// module's thirty-eight journeys finish in under two seconds. Routing and member projects are
// the engine's and the configuration's — a copy spanning two plugins is placed and undone by
// `onetaskgraph-core` — so they cannot sit behind one plugin crate's edge, which AGENTS.md
// forbids depending on the engine at any depth.
mod routes;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: it drives the binary against the shared fixture rows and a loopback
// fixture board, with no credential and no network, in a few seconds. `task show-many` is the
// engine's verb, so it cannot sit behind a plugin crate's edge, which AGENTS.md forbids
// depending on the engine at any depth.
mod show_many;
mod source_host;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: no credential and no network, a few seconds against one loopback GitHub
// serving two boards, a loopback Linear workspace, a folder of Markdown and a Python peer over a
// pipe. Which configured sources a completion asks is the engine's decision, across every plugin
// kind at once, so it cannot sit behind one plugin crate's edge, which AGENTS.md forbids
// depending on the engine at any depth.
mod status_complete;
mod surface;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: the template journeys configure no source, reach no network and finish
// in under a second, and `template` is a verb of this binary, so this suite of the binary's own
// journeys is the narrowest project that can own a journey driving it as a subprocess — the
// library half is proven in `onetaskgraph-core`'s own `tests/templates.rs`, behind that crate's
// edge.
mod templates;
// No credential and no network: each journey drives the binary against one folder of Markdown
// in well under a second. A variable's schema is the template engine's, which every rendering
// verb shares, so no plugin crate's edge is narrower.
mod template_schemas;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] Not expensive, and there is no
// narrower edge for it: every journey here drives the binary against the shared rows — folders
// of Markdown, in-memory sources, the loopback Linear workspace and GitHub board, and the stdio
// host — with no credential and no network, in about a second. The targeted update is the
// engine's (`Engine::update_task` decides what is reported and which delivered tasks move), so
// it cannot sit behind one plugin crate's edge, which AGENTS.md forbids depending on the engine
// at any depth; each plugin's own half is proven behind its own edge in its own tests.
mod title_templates;
mod update;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journeys drive the binary from a folder of Markdown into a second folder, the loopback board
// and the loopback Linear workspace in seconds. What a write reports it left is the engine's
// copy and write verbs read across every plugin, so no one plugin crate's edge is narrower.
mod write_results;
// llmlint: ignore[expensive_tests_stay_behind_their_own_edge] No credential and no network: the
// journey drives the binary into the loopback board and Linear workspace in seconds, and holds
// what it sends to a golden recorded from the v0.12.13 binary. The copy and the write verbs are
// the engine's, across plugins, so no one plugin crate's edge is narrower.
mod release_requests;
