# Narrowing a project's attestation check, and `task list --not-status`

The filters a whole-project attestation check takes, and the `task list` flag that shares their
status vocabulary.

<!-- llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] Every claim below is held by the journeys in `crates/onetaskgraph-e2e/tests/e2e/attestation_filters.rs` — `each_filter_lists_exactly_the_tasks_it_keeps_in_listing_order`, `a_filter_without_tasks_is_refused_as_an_invocation` and `task_list_not_status_drops_the_categories_it_names` — which drive the binary and fail when the behaviour stated here moves. -->

## Checking a project and its outputs together

```sh
onetaskgraph project attestation check-all board:ISSUE-1 \
  --require plan-review=bar-1 --require design-approval=bar-2 \
  --status todo --not-status done --state void --metadata output/type=design --json
```

`check-all` checks the project itself, every task filed under it, and its documents.
Repeat `--require KIND[=BAR]` for independent kinds and optional bars. Task `--status`,
`--not-status` and `--state` filters have the same meaning as `check --tasks`; the state
filter applies to each kind's answer. `--metadata KEY[/SEGMENT...]=VALUE` keeps documents
matching every predicate, as `document list --metadata` does. Neither filter removes the
project's own answers.

JSON answers `{project, entries}`. Each entry carries `id` (qualified), `record`
(`project`, `task` or `document`), `kind`, `state` and `reason` (null unless void), plus
`attestation` when present. Exit 0 means every included answer is valid; exit 3 means at
least one is void or absent. A source error refuses the check with exit 1.

The check is one reading of the plan, whatever the number of kinds. On a GitHub board that is
**one request**: where the board's cache is on and nothing moved since this host last read the
plan, a small one that carries no body; with nothing held, one that carries every body. Bodies
that moved are fetched together in one more, and so is what says the kind of an issue outside the
plan that a task waits on. A plan of more than 45 items is read in pages until this host holds it.
Sources with no such read answer identically through their separate ones.

Library callers use `Engine::check_project_attestations_batch` with one
`AttestationRequirement` per kind/bar, a `TaskCheckFilter` and document `MetadataMatch` values — or
take the reading first, and check that: `Engine::read_project` answers a `ProjectReading`, the
project with its tasks, its documents and each one's edges at one moment, and
`Engine::check_reading` what the check answers of it, asking the source only about a dependency
that lies outside the plan. `Engine::held_project` answers the plan as this host last read it and
asks its source nothing: true then, perhaps not now. `ProjectReading::unanswered` names each task
a source declared private could not be asked about, and `edges_of` a task's edges, those such a
source records for it among them; a check of the reviews turns on neither and asks no such source.

## `project attestation check --tasks` and its three filters

```sh
onetaskgraph project attestation check <PROJECT-ID> --kind <KIND> --tasks \
  [--status CATEGORY]... [--not-status CATEGORY]... [--state STATE]... [--bar LABEL] [--json]
```

| Flag | Keeps a task when | Values |
| --- | --- | --- |
| `--status CATEGORY` | its status category is one of those named | `draft`, `backlog`, `todo`, `queued`, `in-progress`, `in-review`, `done`, `cancelled`, `unknown` |
| `--not-status CATEGORY` | its status category is none of those named | the same nine |
| `--state STATE` | its check answers one of the states named | `valid`, `void`, `absent` |

- **Each flag is repeatable, and repeats of one flag are alternatives**: `--status todo --status
  in-progress` keeps a task at either category.
- **Different flags intersect**: a task is listed only when it passes every flag given. So
  `--status done --state valid` lists the done tasks whose record holds, and `--status done
  --not-status done` lists nothing. Unlike `task list`, the check does not refuse that pair —
  it answers an empty list, which exits `0`.
- **A task its status leaves out is not read for its record.** The status flags are decided on
  the project's listing; `--state` is decided on each remaining task's check.
- **The filters need `--tasks`.** Given without it, each is refused as an invocation (exit `2`)
  naming `--tasks`.
- **No filter answers what the check always answered**: every task filed under the project.

### What it answers

The order is the order the source lists the project's tasks in — the unfiltered check's order,
with the tasks a filter leaves out removed and nothing reordered.

The JSON shape does not change with the filters. `--json` answers
`{"project", "kind", "tasks": [...]}`, each entry carrying `id`, `kind`, `state`, `reason` and
`record` exactly as the unfiltered check carries them; a filter only decides which entries are
in `tasks`.

The exit code is decided over the tasks listed, not the project's whole set:

| Exit | When |
| --- | --- |
| `0` | every task listed is `valid` — including when the filters list none |
| `3` | at least one task listed is `void` or `absent` |

So the work a review still owes is one call:

```sh
onetaskgraph project attestation check notes:plan-1 --kind plan-review --tasks \
  --not-status done --not-status cancelled --state void --state absent --json
```

It lists the open tasks holding no valid `plan-review` record, and exits `0` exactly when there
are none. Note that `--state valid` alone always exits `0`, because every task it lists is
valid; read `tasks` to see what it kept.

## `task list --not-status`

```sh
onetaskgraph task list [--status CATEGORY]... [--not-status CATEGORY]... ...
```

`--not-status` takes the same nine categories and drops the tasks at any it names, as
`--status` keeps the tasks at any it names. Alone, it keeps every task at a category it does
not name — `--not-status draft` over a project with no drafts lists every task. Beside
`--status`, a task is kept at a category `--status` names and `--not-status` does not.

A pair that leaves no category at all — `--status done --not-status done` — could match
nothing, so it is refused as `no-status-left`, exiting non-zero and naming `--not-status` on
standard error, rather than being read as no filter.

<!-- llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate] -->

## Attestations across copies

Copy validates each source record against the actual source authored inputs, under the digest
version the record names, before transferring it. It preserves kind, attester, timestamp, bar, note
and exclusions, and writes the record as `digest_version` 4: the digest taken over the canonical
Markdown form of the content the destination reports storing, its dependency endpoints by their
graph identities, and the content digest of every local image that content references, as the
destination's own `onetaskgraph.assets` record of what it uploaded states it. It does so wherever that content is canonically equal to the source's or equivalent
under the comparison below — or equal once each link Linear made of an address the source held
bare is read as that address: an issue's under its identifier, and a document's or a project's
under the title the copy wrote it with — a document or project the copy did not write is not read
for its title, so its address relabelled is a change of wording — so a record from any release, version 1 included, is rebound onto a
copy that checks valid under its tracker's later rewrites. Invalid source records are carried unchanged and cannot
acquire clearance through copying; if destination formatting would accidentally validate a stale record, it is
omitted instead. A stored record is a JSON object of its named members, and nothing else: a
positional array holding every member checks non-valid on its source, exactly as the check reads
it, and is never re-keyed into a valid record on the copy.
A check against a different bar still refuses clearance.

The store's Markdown comparison in `engine/stored.rs` accepts equivalent bullet markers,
emphasis spelling, table delimiter formatting, escaped prose, self-labelled autolinks and prose
layout whitespace. Markdown structure remains significant: heading levels and text, list nesting
and item order, table cells and alignment, link destinations, code and substantive prose must
match. Unknown or ambiguous rewrites fail closed. The binary journeys in the Linear suite's
`stored_digest.rs` reconcile this boundary against the measured Linear Markdown fixtures and
against meaningful edits. In particular, Linear's measured lazy ordered-item rewrite changes
list structure and is refused; URL decoding cannot erase a reserved path separator such as `%2F`.
The version-2 canonical form (`onetaskgraph_core::attestation::canonical`) refuses it too, by
decision: pulldown-cmark reads the sent `- item\n3. line` as a bullet list followed by a second
list ordered from 3, and Linear's stored `3\. ` as the item's own words, so list structure
differs, and absorbing it would take a rule written for that one rewrite. A record checked
directly against it reads void, as one does when the ordered list's start number moves.

On re-copy, a valid destination-only attestation, including design approval, also survives when its
approved body is formatting-equivalent to the incoming body and all other authored inputs match. Title, template
answers digest, caller metadata except explicit exclusions, repositories and dependency lineage
remain significant. Copy never refreshes a void approval or waives stored-content divergence.


Version 3 binds dependency endpoints to their destination-local `onetaskgraph.graph_identity`
when present, otherwise to their visible qualified IDs, without following lineage or consulting
private sources. A dependency endpoint needed by a valid copied review receives a fresh random
version-4 UUID when the copy creates it, independent of all source names, IDs and paths;
existing items never acquire one through copying. Each destination keeps its own identity on later copies. The producer's create intent
retains that destination identity across a retry, and a recovered counterpart supplies the
identity it actually holds. Sources without an intent retain their existing retry guarantees.
The source-derived version-5 `onetaskgraph.create_key` is never reused for this purpose. A reviewed private graph copied to a
public board therefore checks identically with its authoring source configured, absent, or
empty. Copying back to authoring and copying again rebinds only reviews valid at each copy.
Body, repository, caller quote metadata and dependency changes still void the review.

Versions 1 and 2 keep their released algorithms, including lineage and private correspondence
resolution. A legacy board review with dependencies may be valid on the authoring host and
void on a host without its private source; a missing or ambiguous correspondence can also
make it void on the authoring host. For the released private-copy fixtures with no public
origin and exactly one authoring-side correspondence, the dependent review is valid with
authoring configured and void (`content-moved`) when authoring is absent or empty; changes
to body, repositories, quote metadata or dependencies leave it void on both hosts.
No legacy review is upgraded merely by checking it.

## Reviews bind the image content they approved

A record of `digest_version` 4 binds every local image its item's body references
(`![alt](./<name>)`): its digest document adds `assets: {"<name>": "sha256:<hex>"}`, each from the
image's bytes as the source holds them, or on a hosted copy from that record's
`onetaskgraph.assets` (`{name: {sha256, url}}`), whose served URLs the canonical content reads back
as `./<name>` — so a source and its copy digest alike. A version-4 review checks `valid` only while
every referenced image's content digest matches; replacing an image's bytes under the same name
voids it (`content-moved`) at the source and on every later copy. A copy re-keys a review valid on
its source only where each uploaded image's SHA-256, as the destination records it, is the one
reviewed; otherwise the review is carried as it came and checks void where it lands.

Versions 1 to 3 keep their frozen algorithms, which read an image's reference and never its
bytes. On an item whose body references no local image they check exactly as before. On one that
does, each checks `void` with the reason `images-unbound`, whatever its digest says: the review
predates image binding, so the item must be reviewed again. The state is still one of `valid`,
`void` and `absent`.

## Endpoints a check or a copy already holds

Each check and each copy resolves its reviews' dependency endpoints through one resolver for the
whole operation, seeded with every item that operation has already read — a project check's
member listing and the project, a copy's every read of its source items and of their counterparts
— and reused only as the same source, item kind and id. A missing task endpoint is fetched once,
in one batched read per source where two or more are missing, and held for the rest of the
operation; nothing outlives it. The private-origin and missing-endpoint rules of each version are
unchanged.
Record one fresh attestation directly on the board copy to bind its visible graph under
version 3: no authoring record is needed, and that review checks on either host. A changed
body, repository, quote metadata or dependency never becomes valid through that compatibility
path without a fresh review.

A single-item check reads only its endpoints, so duplicate identities elsewhere are detected by
the project check (`project attestation check --tasks`), which checks uniqueness across every
listed member before applying output filters. Every review naming a duplicated identity goes
void; changing or removing an endpoint's identity also voids reviews naming it.
