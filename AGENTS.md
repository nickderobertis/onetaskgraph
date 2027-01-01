<!-- llmlint: ignore-file[agents_md_durable_and_terse] every section this rule reads as
     non-terse is a required property of this repository rather than an authoring choice:
     the create-repo baseline checker fails when the composition is missing, and this
     repository's own acceptance criteria require it to record the enforcement mechanisms,
     the three affected selections and the journey inventory here. Tightening the wording
     is tracked as follow-up; removing the content is not available. -->
<!-- llmlint: ignore-file[instruction_layer_localized] judged whole, this file still carries
     sections scoped to one project — the hosted plugins' live-lane detail, Linear's schema
     provenance, the engine's reference rewriting and schema golden, and the script
     conventions — that belong in nested `AGENTS.md` files beside the code they govern, as
     `crates/AGENTS.md` and `screenshots/AGENTS.md` already do for theirs. Moving them is the
     same follow-up as tightening this file, above; until it lands they stay here. -->
# AGENTS.md

Durable constraints for humans and agents working here. Terse on purpose — this is
always-loaded context, so it carries what the commands, the code and the gate cannot say
for themselves. `CLAUDE.md` is a symlink to this file; edit only this one.

## What this repo is

One interface over the ticketing systems the user's work lives in (Linear, GitHub
Projects, local Markdown), released two ways from one engine: a Rust CLI and a TypeScript
SDK. The Python SDK stays here with its tests and is no longer released.

## Two standing goals on every task

The user's request is the priority, but carry these two into every task: fold either in
when it is the lowest-error path to what was asked, and record the rest as follow-ups.

1. **Engineer the context for next time.** Leave the next agent seeing more for less:
   realistic end-to-end journeys for what a user actually sees, scripts that automate a
   repeated step and print only signal, and terse notes here for what the code does not
   make obvious.
2. **Keep the codebase and environment clean and reproducible.** `just bootstrap` from a
   clean clone, one pinned toolchain, and the same checks locally as in CI.

## Stack and composition

- **Product shape:** `cli`.
- **Language(s):** Rust (the engine, the plugins and the binary), Python (the unreleased SDK
  and the maturin build of the CLI), TypeScript (the SDK and the npm launcher).
- **References composed (11):** `base.md`, `project-graph.md`, `shapes/cli.md`,
  `languages/rust.md`, `languages/python.md`, `languages/typescript.md`,
  `intersections/rust-cli.md`, `intersections/python-cli.md`, `ci.md`, `llmlint.md`,
  `releasing.md`.
- **Excluded, and why:** web-app / React / Next.js (no web surface), asdf-plugin
  (distribution is crates.io, npm and the GitHub Release), skills-repo (this is a product, not a skills
  collection). Nothing non-negotiable is excluded.
- **Nx is a deliberate inclusion**, and the create-repo baseline now requires a project
  graph of every repository too; the reason it is here is the user's own: *affected selection
  is the gate, so a change touching one plugin does not run the other plugins' tests.*
  With seven crates and two SDK packages over three toolchains that is the difference
  between a usable pull-request cycle and an unusable one. Putting Node on the critical
  path of the Rust gate is the accepted cost and is not reopened.
- **`onetaskgraph-plugin-api` exists for that same reason.** With the trait inside the
  engine crate, every plugin would depend on the engine, every engine change would mark
  every plugin affected, and affected selection would buy nothing for the six crates where
  it matters most.

## The plugin contract

It lives in **two** crates, and which one a type is in is the contract, not a detail.

This inventory is not prose alone: `scripts/check-contract-inventory.sh` reconciles it
against the api crate's real exports on every `check`, so the two cannot drift apart in
silence. See the note on `Health` below for the one difference it carries deliberately.

- **`onetaskgraph-plugin-api`** — exactly what a plugin author needs, and nothing else:
  the traits `TaskSource`, `SourcePlugin` and `SecretResolver`; the work types `Task`,
  `Project`, `Document`, `Location`, `Label`, `Status`, `StatusCategory`, `Priority`,
  `TaskRef`,
  `Repository`,
  `DependencyEdge`, `DependencyEndpoint`, `Designator`, `EndpointRefusal`, `ItemKind`,
  `DependencyKind`,
  `Direction`, `NativeId`, `SourceName`, `Classification`; the destination-reality types
  `Visibility` and `WriteTarget`; the query and paging types `TaskQuery`,
  `ProjectQuery`, `DocumentQuery`, `TextQuery`, `TextFields`, `LabelFilter`,
  `MetadataMatch`, `ProjectFilter`, `PageRequest`, `Page`, `Cursor`; the capability types `Capabilities`,
  `Support`, `DependencySupport`; the write types `ItemWrite`, `WriteSupport`,
  `MetadataKey`, `MetadataRecord`, `WriteGuard` and `BodySize`; the targeted-update types `TaskUpdate`,
  `TaskUpdateOutcome` and `UpdatedField`; the batched-write types `BatchUpdate`,
  `BatchComment` and `BatchAnswer`; the relation types `Relations`, `ParentWrite`,
  `ParentAnswer`, `TaskLink`, `LinkDirection`, `NativeLink`, `NativeWord`, `LinkTypes` and
  `LinkTypeConfig`; the
  comment types `Comment`, `CommentBody`, `NewComment`, `CommentOrigin`, `CommentCopy`,
  `AuthorKind`, `TaskDetailRead`, `DocumentComment` and `WrittenBy`; the whole-project types
  `WholeOf`, `WholeProject`, `SeenComment` and `SeenDocument`; the section types `StoredHeading`, `BodyMarkup` and `SharedBodyMarkup`; the
  document-titling type `TitleTemplate`; the
  metering types `Metering` and `Metered`; the quota types `QuotaReading`, `RequestGate`,
  `GatedRequest`, `AdmittedRequest`, `ReportedCost`, `RequestReport` and `RequestOutcome`; the metadata-projection types `ProjectedValue` and `ProjectedField`; the `status_mapping` types `StatusMapping`,
  `StatusNames`, `StatusName` and `UnmappedStatus`; the image-asset types `Asset`,
  `AssetName`, `AssetContentType`, `AssetPayload`, `AssetUpload`, `AssetUploads`, `AssetWrite`
  and `AssetsWritten`; the clock types `Clock`, `SharedClock` and `WaitCause`; the held-write type `HeldVersion`;
  the stored-form migration types `StoredFormMigration`, `MigratedItem` and `MigrationFailure`;
  the closure types `IssueRef`,
  `IssueHolding`, `HeldTask`, `Completion`, `ClosedAs`, `StatusContradiction` and
  `ContradictedItem`; the local-cache types
  `Coverage`, `VersionCoverage`, `ProjectVersionCoverage`, `DocumentVersionCoverage`,
  `WriteJournal`, `JournalEntry`, `RequestKind`, `PartOutcome`,
  `Shown` and `WholeTask`; the public-copy screen types `Address` and `AddressedRecord`; and
  `SourceError`.
  **It depends on no other crate of this workspace.**
- **`onetaskgraph-core`** — the engine, plus the reporting types `QueryResponse`,
  `QueryPlan`, `SourcePlan`, `Predicate`, `PageToken`, `SourceFailure` and `GlobalId`.

A type needed on both sides goes in the api crate, because the dependency only runs one
way. `NativeId`, `SourceName`, `Page`, `PageRequest`, `Cursor` and `SourceError` are there
although the engine handles all six: each appears in a trait signature. `GlobalId` is
**not**, deliberately — a plugin never sees a qualified id.

**Keep the api crate still.** Every change to it rebuilds and re-tests every plugin. When a
new type could sit on either side, put it in `onetaskgraph-core` unless a trait signature
names it.

> **Open contract question — `Health`.** The approved enumeration of the api crate's
> contents is exhaustive and does not name `Health`, but `TaskSource::health` returns it
> and that trait is in the api crate, so the enumeration and the trait as written cannot
> both stand. It sits in the api crate today because that is the only placement that
> compiles; see the note on the type. Resolving it — add it to the enumeration, or
> redesign `health` so no such type crosses the boundary — belongs to the contract's owner.
> Do not read the enumeration's silence as an answer.
>
> The disagreement is open, not unwatched. `scripts/check-contract-inventory.sh` — a target
> in `check` — reconciles the inventory above against what the api crate really exports and
> fails on any difference, carrying `Health` as one named exception with this reason. So a
> type added on either side without the other fails in seconds, and settling this question
> means deleting that exception and this note in the same change rather than quietly
> editing a bullet.

### The three capability rules

Every implementation of `TaskSource` is bound by all three, and the engine's compensation
is only correct while they hold:

1. A plugin **applies** every predicate it declares `Native`.
2. A plugin **ignores** every `Support`-typed predicate it declares `Unsupported` — it
   returns the *wider* result set, never a narrower one. Silently dropping rows for a
   predicate it did not declare is the one failure no test above the plugin can catch.
   This reaches the `Support`-typed predicates alone. A corollary the in-memory source
   proves: a predicate a source can only *half* apply (a `title-or-content` search where
   only titles are native) must be ignored outright, because half-applying it narrows.
3. The engine compensates transiently — at most one source page plus the caller's page,
   nothing written down. For a `ForwardOnly` source it answers `DependedOnBy` by a bounded
   page-by-page scan and reports it as emulated. A dependency read is never ignored and
   never silently empty.

`Capabilities.documents` is `Support`-typed and is nevertheless **not** one of the
predicates rule 2 reaches. It says whether the source has documents at all, in the shape
`projects` uses, so there is no wider result set to return and nothing to compensate: the
engine reads it once at the handshake, exactly as it reads `writes`, never asks a source
declaring `Unsupported` for a document, and reports such a source as holding none rather
than as having failed. A source with no documents therefore *refuses* a document read
rather than answering an empty page — a plugin says what it cannot do and is then not
asked, instead of degrading into an answer indistinguishable from a source that has
documents and holds none.

A `Document` carries **no status** and **no dependencies**, and both omissions are the
contract: a document is not work, so it has no place in a status filter and none in a
dependency graph. `ItemKind` therefore gains no document variant — that enum names what a
dependency endpoint points at, and nothing may point at a document. `Location` is where an
entity is, as a link (`{"url": …}`) or as an absolute path on the machine the source runs
on (`{"path": …}`); it sits on `Task`, `Project` and `Document`, defaults to absent, and
does not touch, replace or derive from the `url` field those types already carry.

`DependencySupport` has no unsupported variant on purpose: dependency traversal is a
guaranteed capability of this product, not one a source may opt out of. `Support` — which
governs the filters and the searches — is a different enum and keeps its `Unsupported`
variant, because in-memory compensation for those is sound. Do not conflate the two.

## Invariant: no work data outside a plugin

Nothing of a user's work is stored, cached, indexed or mirrored outside the plugin that
owns it. The engine compensates transiently and writes nothing down. Extend these three
mechanisms rather than rediscovering the rule; each says how it fails, not how it works.

**Named exception: the local cache of a remote source, and only where a configuration
turns it on.** `sources.<name>.cache.enabled` (off unless set) keeps a GitHub board's or a
Linear source's tasks, projects, documents and verified image bytes under `${XDG_CACHE_HOME:-$HOME/.cache}/onetaskgraph/<digest>` or
`cache.dir`, keyed on the change token alone and served only at the version a caller pinned
or a later one (`crates/onetaskgraph-core/src/cache/`, README "A local cache of a remote
source"). It is the one write of a user's work outside its plugin, asked for in configuration
rather than assumed, and it never answers a read the token cannot vouch for. The mechanisms
below hold everything else to the rule: with `cache.enabled` unset nothing is written
anywhere, and `no_persistence.rs` still proves it; with it set, the GitHub Projects suite's
`with_caching_on_the_cache_directory_is_the_only_place_a_file_changes` proves only the cache
directory changes.

**What the cache holds of a whole plan is not served by a token.** `cache/plans.rs` keeps a
project as it was last read whole and what each approval key was made of. A GitHub board's next read
takes a body from it only where the time of its last edit is unchanged and had settled a minute
before it was read, and asks outright for everything no time shows: each title, state, blocker,
member and comment, and what each held label and option is called now. **A source call added for it
passes both wrappers, `CachedSource` and `HeldOff`**: one left out falls back to the separate reads
with nothing failing but the two seconds budgets.

**Named exception: producer-owned projection write authority.**
`task_projection::IntentStore` keeps the producer's recovery state in the directory its
caller explicitly selects; [the journal](crates/onetaskgraph-core/src/task_projection/intent.rs)
defines its contents. Supply the existing cache's source identity digest, not a second
identity scheme. This journal authorizes a write; it never answers a work query and holds
no task title or body. OS locks serialize local owners, a create claim must be committed
before a create is sent, and a failed commit requires reopening the claim. A pending create is
bound only by one verified origin match — or, when its origin finds nothing, by the one
origin-less issue carrying its payload digest, whose unwritten fields are written before it is
bound; zero, multiple or unindexed matches refuse, never authorize another create. Only the
source's own confirmed take-back of a refused create releases its intent. Never use stored work content as current terminal-write
authority. The placement a projection keeps between processes — ids under a plugin-owned
setup-context token, never work content — sits beside `designator.json` in the source's cache
directory on the same terms. See [the projection intent API](docs/task-projection.md).

**Named exception: the record of each GitHub request.** The GitHub Projects source writes one
`onevcs-usage` record for every HTTP request it sends into that crate's store (README, "The
record of each GitHub request"). It holds the request's route, repository, cost and quota
reading and no task title, body or credential, and no query is answered from it. **Nothing cargo
starts here records** (`.cargo/config.toml` sets `ONEVCS_USAGE_DISABLE`), because every suite's
GitHub is a stand-in and its requests would be false lines in the machine's or CI job's account;
`scripts/live-crate-test.sh` turns it back on for the credentialed journeys alone. The source
follows redirects itself (`src/usage.rs`) so that each hop is a record: a client built with a
redirect policy of its own hides them.

**A destination write is not a cache, and the difference is stated rather than assumed.**
A destination write is at the user's explicit request, names its destination, goes through
that source's own write interface into that source's own store, and is never read back to
answer a query. A cache is a write nobody asked for that the engine reads back. The
invariant above does not move: `copy` writes *into a plugin*, which is the one place a
user's work is allowed to be. The same terms settle a cross-source dependency edge —
storing the far end's qualified id on the near item, inside the plugin that owns it, at
the user's explicit request, is not the state `DependencyEdge`'s own documentation
forbids, because the engine holds nothing between calls and reads nothing back to answer a
later query.

**A task copy leaves out, up front, every task its destination says it cannot represent**
(`TaskSource::check_task_write`, asked of every planned task before the first write), answering
each `failed`; what follows holds of the tasks it then writes, and of every project copy whole.

**A copy is either complete or it never happened, and undoing one is not a delete verb.**
A copy that cannot finish removes the items *it created in that run* and writes back the
items it overwrote, through `TaskSource::delete_task` and `TaskSource::delete_project`.
Nothing a user types deletes anything, and no item this run did not write is ever touched:
what is undone is this engine's own writes, from a journal that lives for the length of one
`copy` call and is dropped with it. The reason is not tidiness — a half-written project has
to be run again, and the re-run is the mutation burst that trips a hosted destination's
secondary rate limiter, which then refuses even reads for the next fifty minutes. A
destination that will not take one of its items back is not papered over: the copy refuses
with `EngineError::CopyNotUndone`, naming why it failed, why it could not be undone, and
what is still there. A create the destination answered malformed is the one write the journal
cannot name — the plugin may have stored the item under an id it never said — so after undoing
every write it can identify the copy refuses with `EngineError::CopyDestinationUncertain`,
naming the destination and the plugin method whose answer was malformed and saying to inspect
that destination before copying again; a malformed answer to any other call keeps its own
failure. Taking an item back stays the source's duty (§4.9), so the plugin contract is unchanged.

1. `deny.toml` refuses every embedded store, index and cache crate, and `deny` runs in the
   required `lint` job — so reaching for one cannot merge.
2. `crates/onetaskgraph-e2e/tests/e2e/no_persistence.rs` sandboxes `HOME`, every `XDG_*` and
   `TMPDIR` into one tree, plants sentinels in a source's work, drives every verb, and
   compares the tree with itself: it fails, naming the path, if any file was created or
   changed during the run, and says which sentinels a new file held. It asserts on the
   effect, so it catches caching by any technique. It drives `copy` too, which is the one
   verb that writes: the named destination's own store is the only place a file may
   change, and every other path in the tree is held to exactly the rule above.
3. `crates/onetaskgraph-core/tests/no_reuse.rs` catches the half a filesystem scan cannot
   see: one query asked twice must reach the source twice.

## Invariant: no plugin crate depends on the engine

Not as a dependency, not as a dev-dependency, at no depth — and the same for
`onetaskgraph-plugin-api` depending on anything of this workspace. Prose does not hold
this; the first worker who wants one helper out of the engine will reach for it. So
`deny.toml` permits the engine exactly one wrapper (the binary, failing `deny`, which the
required `lint` job runs) and `scripts/check-plugin-isolation.sh` reads the real `cargo metadata` graph
inside `just check`, failing in seconds instead of minutes.

Both are watched failing rather than trusted: `scripts/check-isolation-enforced.sh`
introduces the forbidden edge in a scratch clone — as a dependency, as a dev-dependency,
through an intermediate crate at depth two, and from the api crate — and asserts on both
the refusal and the diagnostic. Its fifth case is `cargo deny` refusing a dev edge to the
engine, because a *normal* edge is a Cargo cycle that cargo rejects before `deny` runs, so
the wrapper restriction is what actually stands between a dev-dependency and a merge. A guard nobody has
watched fail is a guard nobody knows works, and two of this one's cases exist because it
was wrong in exactly those ways. Keep its cases; extend them when the rule grows.

`scripts/check-hook-safety.sh` guards the guards: they clone, and callers may run checks
from a Git hook, where `GIT_DIR` overrides `git -C`. Both clone through
`scripts/scratch-clone.sh` for that reason.

## The four selections the project graph owes

The split buys exactly one thing and it is a build-graph thing, so the graph is not
correct until it *selects* this way. `scripts/check-affected-selection.sh` proves it
against real Nx; reasoning about the configuration does not count.

1. Editing `onetaskgraph-plugin-api` selects **every** plugin crate.
2. Editing `onetaskgraph-core` outside it selects **no** plugin crate. This is the return
   on the split and the one that fails silently — an over-broad `implicitDependencies`
   entry or a too-wide `namedInputs` glob makes every engine commit run every plugin's
   tests, and nothing complains.
3. Editing one plugin selects that crate and its dependents — never a sibling plugin, and
   never the e2e suite of a sibling plugin: a change to the Linear plugin selects
   `onetaskgraph-linear-e2e` and not `onetaskgraph-github-projects-e2e` or
   `onetaskgraph-status-options-e2e`, and the GitHub Projects plugin the other way round.
   Editing the engine or the binary selects every e2e suite's stand-in journeys and no
   GitHub live session: the GitHub e2e suite's credentialed asset journey is a project of its
   own, `onetaskgraph-github-projects-e2e-live` (`crates/onetaskgraph-github-projects-e2e/live/`),
   which only the GitHub lane's own inputs select — the plugin crate (with the live crates it
   depends on), that suite's own files and `scripts/live-crate-test.sh` — and each selects it
   together with the plugin's `test`, the lane's main session, in every CI test job
   (`scripts/ci-job.sh` adds the main session where the graph selects the asset journey
   without it). `scripts/check-affected-selection.sh` holds each CI test job's own plan to
   this on an engine diff and on a diff of each of those three inputs, and
   `scripts/check-live-lane-selection.sh` holds it for an engine diff and a plugin diff.
4. Editing a script selects `scripts` and `workspace`, and **no** crate. `scripts/` is a
   project like any other; before it was, Nx mapped none to it and a script-only change
   selected nothing at all, so the checks that change could break ran only because a
   recipe ran them unconditionally.

Nx cannot read a Cargo manifest, so each Rust `project.json` mirrors its crate's Cargo
dependencies as `implicitDependencies`; `scripts/check-nx-graph.sh` fails when the two
disagree either way, because a missing edge under-runs the gate and an extra one over-runs
it. A `layer:e2e` crate is reconciled by a rule of its own, because what it exercises is
not all an edge: each Cargo dependency it has is an `implicitDependencies` entry or a
`{workspaceRoot}/crates/<crate>/**/*` entry of its `default` named input, the binary is always
the latter, and an edge may also name a crate the binary links — never anything else.

**The `scripts` project depends on nothing, and the edge that exists runs the other way.**
`workspace` depends on it, because a dozen of the checks that project owns are scripts, so
editing one has to re-run them. Nothing in `scripts/` is reachable from a crate, and adding
an edge that way round would put the release journeys and the shell guards behind every
crate's change — which is selection 4 failing in the direction the other three fail in.

**Its `distribution-check` and `distribution-test` targets sit outside the `check` fan-out
on purpose**, and `just distribution-check` / `just distribution-test` invoke them by name
so they run on every gate, exactly as they did as plain recipes. What they read is the
whole publishable surface — every manifest, both release workflows, `release-targets.toml`,
`config/registry-interfaces.toml` — and several of them clone this repository and drive the
real release tool over its git history. No input glob describes that, so affected selection
would silently stop checking a release and a cache hit would be a claim about a tree that
has since changed. `workspace:deny` is outside the fan-out for the same kind of reason.

## Tests

The suite is the only QA loop; realism and completeness are rules, not preferences.

- **Never mock the layer under test.** Every journey drives the compiled binary as a
  subprocess and asserts on exit code, stdout and stderr.
- **A request budget lives in its domain's own Nx project, and onebudgetspec is its only
  judge.** The Linear budgets are `crates/onetaskgraph-linear-e2e/budgets.yaml`: the suite's
  ordinary `test` target records each figure as telemetry, its declared output, and the cached
  `budgets` target, which `check` depends on and `just test` runs affected, analyses that
  through the one runner every budget names. No measuring code reads a threshold, and no
  command names a shell or a script, because the Windows lane runs them too.
  The janitor follows the same rule: its offline journey records every request of the
  realistic workload; its portable runner reports that telemetry to onebudgetspec on
  Linux, macOS and Windows, through `budgets` (`budget-check` is an alias).
- **A figure in seconds of the binary's own is timed in an executable of its own.**
  `crates/onetaskgraph-github-projects-e2e/tests/seconds` holds the two journeys
  `plan-approval-seconds` and `plan-read-seconds` are taken from. GitHub's own latency leaves each
  under a fifth of a second of its limit, so beside the suites a wait for a core alone breaks it.
  So `lane_runner.py budgets` discards what an earlier run recorded, times both with the ordinary
  binary, and judges them — in `test-linux` alone, in the phase `scripts/ci-job.sh` gives that
  project after every suite and before any other budget. Elsewhere they are tests like the rest.
  By hand: `ONETASKGRAPH_TIMES_COMMANDS=1` and `lane_runner.py budgets --offline plan-read-seconds`.
  The loopback holds nothing back, and each request's recorded latency is added once.
- **The copy verb is proven twice, deliberately.** The journeys drive the binary the way a
  user does, and `crates/onetaskgraph-core/tests/copy.rs` drives the engine's own
  `Engine::copy` as a library call. The second is not a duplicate: this product is exposed
  three ways from one engine, and the consumer a command-line-only copy would strand is
  the Rust caller that links the crate.
- **A document copy is proven against a destination that outlives the invocation.** One
  command line is one process, so an `in-memory` destination cannot be read back by a later
  command and `local-md` declared, when this was written, that it holds no documents —
  which once left the document copy observable only through the report it printed.
  `onetaskgraph-document-store` closes it: a file-backed peer spawned over a real pipe, so
  what one invocation writes the next one reads. **It is Python, and that is not
  incidental.** A spawned plugin can never be measured — the engine clears the child's
  environment (§3.1), which takes `LLVM_PROFILE_FILE` with it, and
  `bin/onetaskgraph-source.rs` sits at 0% for exactly that reason — so a peer of any size
  written in Rust would be permanently uncovered lines in the binary crate. Being another
  language also makes the journeys test the seam's actual claim, that a plugin can be
  written against the protocol document alone, rather than restating the engine's own half
  back to itself. `python3` is already what every guard under `workspace:lint` runs on all
  three platforms, so it costs the gate nothing. **Do not replace that round trip with a
  destination pre-populated as the copy would leave it and an assertion that nothing
  changed.** That proves what a copy *would* write; it does not prove one landed, and the
  difference is the whole of what the journey is for.
- **Coverage: 92.88% lines on the LCOV basis, over every measured crate's cached report, and
  92% for each SDK.** Each crate's `coverage` target is a coverage unit: its tests under
  instrumentation, reduced by `scripts/coverage-unit.sh` (a copy of create-repo's, with
  `scripts/coverage-merge.mjs`; edit only the source) to `target/coverage-units/<crate>.lcov`,
  which Nx caches, so a unit whose inputs did not change replays. `workspace:coverage` depends
  on every unit and holds their merge to `MIN_LINES` in `scripts/rust-coverage.sh`. The floor
  is the user's 92 of 2026-10-30 over `cargo llvm-cov report`, plus the 0.8775 points by
  which LCOV reads higher on the same run, rounded up: no commit that fails the old floor at
  that measurement passes this one. By that same decision the live crates' own suites
  (`onetaskgraph-github-projects` and `onetaskgraph-linear`, tagged `coverage:uninstrumented`)
  run every case uninstrumented in `test` and are outside the merge: the Linear plugin's
  `coverage` target is a no-op, and the GitHub Projects plugin's only builds instrumented the
  two test binaries its e2e suite's measured entry-point pairs run (`plugin` and `live`), and
  is uncached like `onetaskgraph:coverage-build`, which every e2e unit depends on, so the
  journeys find the instrumented binary when `onetaskgraph:coverage` replays. Each SDK measures
  itself. **A key that misses something the run reads lets a stale result pass the floor**, so
  a unit's inputs cover its own crate, its dependencies' sources (`^coverageDependency`; a
  dependency's `tests/` reach no other run, and those that do are named), version-free
  manifests, `Cargo.lock`, the toolchain and tool pins, each coverage tool's reported version
  (`coverageUnit` in `nx.json`), `ONETASKGRAPH_TESTS_UNDER_COVERAGE`, the platform, and, for an
  e2e unit, every crate its spawned binary links and every workspace file its journeys read.
  Reads outside a unit's own crate are listed in `scripts/coverage-read-sets.json` and hashed
  through a runtime input: a `{workspaceRoot}` file input marks its project affected, which
  would break selection rule 3.
  `.github/nx-policy/tests/coverage-units.test.mjs` proves all of that against real Nx. A
  package version stays out of a unit's key unless its result depends on the value: it is kept
  only by `onetaskgraph-e2e` (`surface.rs`) and `onetaskgraph-linear-e2e` (`health.rs`), which
  compare a crate's declared version to the binary's. The units that write `budgets` telemetry
  (`onetaskgraph-e2e`, `onetaskgraph-linear-e2e`, `onetaskgraph-github-projects-e2e`,
  `onetaskgraph-live-janitor`)
  declare it as an output too, so a replay restores what `budgets` reads. Nothing in the
  merge's directory is read except the units' own reports, so a report left behind refuses
  the merge rather than reaching the total. The measurement is skipped on Windows with a printed notice
  (instrumentation there does not attribute subprocess coverage); the functional lanes
  still gate that platform. **The pull-request jobs measure on Linux alone**, by the user's
  decision of 2026-10-17: `test-macos` and `test-windows` run every suite once,
  uninstrumented (`scripts/ci-job.sh`).
- **One target directory per clone, and the binary the journeys spawn is built once.**
  `.cargo/config.toml` points every cargo invocation inside a clone at `<clone>/target` and
  builds dev and test at `debug = 0`, with no debuginfo; nothing in the tree names a target directory of its
  own but crate publication, whose packaging verification builds under other `RUSTFLAGS`
  and so verifies in `target/crate-publication` — inside that one target, where the
  `release-cd` journeys running beside the e2e suites cannot relink the file they spawn. The Rust e2e suites, both SDKs' tests and generators and the distribution
  journey all spawn `target/debug/onetaskgraph`, and the binary crate's `test` target once
  kept a private directory because another target's `cargo build` could replace that file
  between a test resolving it and spawning it. What replaced the private directory is
  structure, held by `scripts/check-workspace-config.sh`: `onetaskgraph:build` is the test
  target's own command with `--no-run`, so it links the very unit the tests link and their
  own build step finds it fresh — `cargo build` and `cargo test` of that package are
  *different* units, because dev-dependencies widen the features the dependencies are built
  with, and every switch between them replaces the file; every target that spawns the file
  depends on that build; no other target invokes cargo on the package; and no source a
  spawner runs invokes cargo at all. The inventory of spawners lives in that guard and is
  reconciled against a scan of `sdks/` and `scripts/` for the path, both ways; every
  `layer:e2e` crate is a spawner by its tag, and never builds the `onetaskgraph` package
  itself — it finds the file beside its own test executable, so an instrumented run finds the
  instrumented build `onetaskgraph:coverage-build` made, which its `coverage` target depends on.
- **The tests that reach a real API are ordinary tests, and that reverses an earlier
  decision.** They were a separate `test-live` target on every project, run by a workflow of
  their own on a schedule and on every pull request, deliberately outside the required set —
  because a required check a third party can turn red is a check that stops being trusted.
  **That arrangement is what let a query GitHub refuses outright merge:** the advisory lane
  failed on the pull request that introduced it, with GitHub's own node-limit error, and
  auto-merge squashed it anyway, because auto-merge waits only on *required* checks and
  nobody was there to read a red advisory one. So there is now no separate live-test workflow, no live-test
  job, no live target, no live recipe and no `#[ignore]`: change the GitHub Projects plugin,
  the GitHub e2e suite's own files or `scripts/live-crate-test.sh` and both GitHub live
  contributors run in the required check and can fail it, change the Linear plugin and its
  Linear tests do, change another plugin and neither runs, and change the engine or the
  binary and no GitHub live session opens, because affected selection does not select them. `scripts/check-live-lane.sh`, a target in
  `check`, asserts the whole of that shape so no part of it can be quietly undone — and it
  is watched failing rather than trusted, by `scripts/check-live-lane-enforced.sh` under
  `scripts:test`, because two of its assertions were passing while covering less than they
  said. It refused a journey marked `#[ignore]` but not one the build leaves out with
  `cfg`, and it accepted a credentialed step that merely *named* the demand, which
  `ONETASKGRAPH_LIVE_REQUIRED: 0` does. Keep its cases; extend them when the rule grows.
  **A third party being down now blocks a merge, and that is the accepted cost** — the
  answer is to re-run once it answers, never to bypass the check, and never to reinstate a
  signal the merge does not wait on. It is a different outcome from a session that
  *declined*: an outage makes a run that happened fail, and a decline is a run that never
  happened, which says so on its face and is not read as a defect in the code.
- **A version bump is not a reason to reach a real API, and one decision says so.**
  Affected selection is the edge those tests sit behind, and a release defeats it:
  release-plz rewrites `Cargo.lock`, which is a global selection input, so every project in
  the workspace is selected and both hosted lanes open a session for a diff that reaches no
  plugin behaviour at all. That is not a hypothetical — it is why the default branch went
  red with the account's whole GraphQL allowance exhausted, which then refuses ordinary
  reads against this repository from anywhere else.
  `scripts/live-lane-selection.sh` is the second half of that edge and the ONE
  implementation of it: asked about one live crate and one base ref, answering `run` or
  `not-selected`, and every caller reads that answer rather than restating the rule. Its
  only `not-selected` is a version bump and its changelogs — inside the crate's own
  directory nothing but its manifest's `version` field and its `CHANGELOG.md`, and outside
  it nothing but four whole paths — the repository-root `Cargo.lock` and `Cargo.toml`, and
  a workspace member's own `Cargo.toml` and `CHANGELOG.md`, the members expanded from
  `[workspace] members` against the tree — each changed only in lines that are
  byte-for-byte the same line with the version substituted.
  **The set is whole paths rather than basenames, and a file outside it is `run` whatever
  its change looks like.** A nested `Cargo.toml` that is a test fixture and a
  `CHANGELOG.md` belonging to something that is not a workspace crate are both `run`: a
  basename is not a location. A version substitution is likewise evidence about a line
  rather than about a file, and both SDKs declare a version constant in ordinary source —
  so a release that also moves `pyproject.toml`, a `package.json`, `bun.lock`, `uv.lock`
  or one of those constants answers `run` and does open the lanes. Widening the set to
  cover a release in full is a change to this contract, not a repair to the script.
  **Any question it cannot answer is `run`**: an unresolvable base, an unreadable blob, a
  diff it cannot explain. It fails toward spending the budget, never toward skipping the
  lane, because that is the direction a wrong answer is recoverable in.
  A lane it refuses reports that it was **not selected**, in words a reader can tell from a
  lane whose credential is missing. `ONETASKGRAPH_LIVE_REQUIRED` keeps exactly the meaning
  it has, so a defect in this decision cannot make an absent credential read as an
  unselected lane.
  **Every path that can open a session consults the one decision**: CI's one path is
  `test-linux`'s `just ci-test-linux`, which reads it before it runs the tests, and a
  contributor's `just check` and `just gate` reach it through `just test`.
  CI sets `NX_BASE` and `NX_HEAD` once from the event’s base and head SHAs; Nx
  normalises the base to the merge base, including when main has advanced. Pushes run no repository checks;
  contributors can run `NX_BASE=<ref> just check` or `just gate` manually. A push to main
  does build, testing nothing, the Rust cache `test-linux`, `test-windows` and `test-macos`
  restore (`.github/workflows/rust-cache-warm.yml`): a pull request restores only a cache
  saved on its own ref or on main, so nothing else could give a new one a warm build.
  `scripts/check-live-lane-selection.sh`, a command in `scripts:test`, holds all of that:
  it puts the five diffs to the real decision over real git states, drives a contributor's
  two gates through the real recipes, holds every credentialed CI step to the shared
  event-derived comparison, puts three diffs to real Nx, and ENUMERATES the paths from
  the workflow rather than listing them — so a path added or rewired later
  cannot silently bypass the decision. Nothing it runs has a credential and nothing it runs
  reaches an API.
- **One gate, because the next precondition has to govern every path.** A live test cannot
  hold its credential except from `onetaskgraph_live::Session::open`
  (`crates/onetaskgraph-live`), which runs every precondition first and hands the credential
  back only if they pass. That is where a precondition governing every path by which these
  tests reach a real API is added — one place rather than one per lane — and
  `check-live-lane.sh` fails when a journey stops opening it. Its three answers are not
  interchangeable: **run**; **skip**, when a credential or a nomination was not given and
  none was expected, which is a contributor with no keys and a pull request from a fork,
  where the host supplies no secrets; and **declined**, when the session could have run and
  a precondition refused it. A decline is not a pass — it fails the run, so the required
  check concludes neither success nor any conclusion (`neutral`, `skipped`) branch
  protection accepts in place of success — and its message leads with the tests not having
  run, so a refusal is not read as a code defect.
  `ONETASKGRAPH_LIVE_REQUIRED=1` turns a skip into a failure, which is what stops the
  required lane passing green merely because a credential went missing where one was
  expected; `.github/workflows/ci.yml` sets it everywhere but a fork pull request.
  `scripts/check-live-decline.sh`, a command in each hosted plugin's own `test` target,
  drives all three outcomes without a credential and without reaching the API.
- **A live session that the account cannot afford declines, and that is the second producer
  of the third outcome.** The share it may never touch is `RETAINED_BUFFER` in
  `onetaskgraph-live` — twenty per cent of each budget's **whole allowance**, one constant
  for every lane, and nothing lowers it — and `affordable` there is the arithmetic. What
  belongs to a lane is the *read*: before it does anything else the GitHub Projects journey
  reads `GET /rate_limit` — which GitHub documents as not counting against the REST rate limit
  and which answers both of its budgets — GraphQL's own `rateLimit` object, and that object's
  answer's headers. **Before the buffer, the 40% rule:** a budget is the least of every reading
  of it (`onetaskgraph_live::pace`), and one under `PAUSE_BELOW` — forty per cent of its limit —
  is a reason to *pause* until its reset, not to decline, unless the burn rate since its window
  began says it resets before the session would exhaust it — then it goes on with no wait and
  no retained-buffer refusal at that decision, the buffer deciding only at or above forty per
  cent; it is read again after the wait,
  every pause is on the session's report, and every recheck below — the cleanup's included —
  applies the same rule. The
  product's own copy keeps its rate-limit backoff and never pauses this way.
  `tests/pause_gate.rs` drives admission, recheck and cleanup on a virtual clock. The estimate it decides
  on is derived offline from that plugin's own per-call record of the session and a cost
  model stated once in `tests/journey/budget.rs`, so it needs no credential and moves with
  the session rather than with an edit; node count is **not** that estimate and cannot stand
  in for it. **That read is the first decision and not the last.** It has been observed
  disagreeing with the `x-ratelimit-*` headers about the same credential in the same
  seconds — a whole allowance claimed while the headers on a real call reported none left —
  and a gate deciding on it alone started two sessions that then failed inside the journey
  with the allowance already exceeded, reported as this repository being broken. So the
  session is decided again on the headers its own first real call carries, which the
  accounting records for every request anyway: `budget::recheck` puts them to
  `still_affordable` in `onetaskgraph-live` — the same estimate, buffer and arithmetic — and
  a session they refuse is *declined* on them, after that one call and before anything is
  written, with `Unaffordable::Contradicted` naming both readings. A call refused for a rate
  limit, or answered without an allowance the session could read, declines the same way; one
  refused for anything else and carrying no figures says nothing about the budget, so it
  goes on and fails as itself — a journey that cannot reach its host is a defect, not a
  decline. The free read stays first; each recheck reads the budgets again, the same three
  ways, before it decides on the least of them — unless the session's own last answer already
  declines it, which no lower reading could undo, and then it reads nothing more. `tests/recheck_gate.rs` drives
  all of that against a loopback stand-in. `scripts/check-budget-decline.sh`, a command in that plugin's `test`
  target, follows a decline on each reading through to the conclusion the required check
  reads, because a test that asserts a panic passes and the half worth proving is that the
  check goes red.
- **Artifact ownership has two forms, declared in `onetaskgraph_live::artifact`.**
  Machine stamps are `<host>-<process>-<micros>`; an exclusive operating-system
  registration lock proves when that process is over. Machine-stamped residue stays the
  lock sweep's on the machine that wrote it; a foreign machine's residue is never swept.
  `STALE_AFTER` is an extra margin, never the authorisation. Linear keeps writing machine
  stamps everywhere, with its lock sweep unchanged. The scheduled Linear document sweep
  below also recovers documents from discarded CI machines.
  GitHub Projects writes `ci-<run id>-<attempt>-<micros>` under `GITHUB_ACTIONS=true`,
  naming the run that wrote it, and refuses missing or invalid run id or attempt before
  writing. Outside Actions its machine stamp is unchanged. Each process's own cleanup
  recognises its whole stamp, keeping another process of the same attempt's artifacts.
  **One bound:** a CI stamp has no process field, so two credentialed processes of one
  attempt stamping in the same microsecond spell identical artifacts and each cleanup
  would take the other's. It cannot happen while the lane runs in exactly one process per
  attempt — the other steps clear the credential — so a change that runs a second
  credentialed process per attempt must revisit it; `tests/sweep_gate.rs` pins it.
  The asset entry point is the main one's second process and still writes after it, never
  beside it: its project's test target (`onetaskgraph-github-projects-e2e-live:test`) does not
  wait on the plugin's, so it is built during the main session, but the asset journey makes no request until the
  main record is complete, which follows the main journey's own cleanup, or the main entry
  point has ended without it (`wait_for_current_main` in that suite's `tests/live.rs`).
  **The scheduled janitor is cleanup, not a test lane.**
  `.github/workflows/live-janitor.yml` runs hourly or by human dispatch, never from a
  project's `test` or `coverage` target. It enumerates issues, their board #1 items,
  labels in the scratch repository, board #1's fields and the owner's run boards — a
  session's own copy of board #1, never board #1 itself — and removes only exact CI-stamped
  artifacts whose run in this repository reads back as `completed` — a cancelled run
  included — immediately before each delete batch.
  A re-run in progress protects every attempt; failed, missing or undecodable reads
  protect the artifacts. A batch contains only artifacts listed before that read.
  There is no waiting period: that read alone decides, so a finished run's artifacts go
  on the next pass whatever their age, rather than filling the board the live lane
  refuses when it is too full for a day.
  **Linear documents also have scheduled recovery.** The separate `--linear` invocation
  receives only `LINEAR_API_KEY` and `LINEAR_WRITE_TEAM`. It removes documents whose exact
  `onetaskgraph live cleanup <Stamp or CiStamp>` title is older than 24 hours and whose
  direct team, or sole project team, matches that nomination. Fresh, unstamped, malformed,
  unvouched, shared-project and other-team documents stay. It lists every page before
  writing, refuses incomplete enumeration, and caps reads at 50 and deletes at 150, one
  second apart. This deliberately replaces the earlier rule that the janitor never reads
  Linear: a discarded CI machine can never release a registration where another machine
  can inspect it, and interrupted journeys otherwise accumulate documents indefinitely.
  Every live document, including the asset journey's, carries that stamp and still has its
  journey's own cleanup. The 24-hour expiry is a document-specific recovery policy; the
  existing local lock sweep and GitHub run-status ownership rules do not change.
  **Standing identities: the one set it retires, and everything it never touches.** The same
  pass retires the pre-pool CI set the 16-member pool superseded on 2026-10-31 —
  `onetaskgraph live cleanup retained-v1 ci <TEAM> <slot>` with no `pool-N`, four documents
  and their `parent` project, of the nominated team alone — documents before the project,
  each once Linear's `updatedAt` says it is a day untouched (an unreadable time is never
  old), the project only when no such document stays, so a run still on a pre-pool branch
  keeps its set while it may be using it. It never touches a current pool member's slots, a
  lease issue (it lists no issues), a local invocation's set, another team's set, or any
  `retained-`/`lease-` title no current scheme parses. A lane's standing discovery passes over
  every title that is not the exact identity it asks for, an unparsed one included, so no
  stray in the shared workspace can fail a live run
  (`pool::every_linear_lane_passes_over_standing_identities_no_current_scheme_owns` for the
  plugin lane, and `the_asset_journey_passes_over_standing_identities_no_current_scheme_owns`
  in `onetaskgraph-linear-e2e`, which drives the real asset journey).
  **A cancelled run cleans up after itself, and a pre-flight never refuses a finished run's
  residue.** Each credentialed `ci.yml` job — `check`'s Linux leg and `test-linux` — runs
  the janitor on cancellation: `--cancelled-run`, which removes exactly that run attempt's
  stamps, board copies included, and reads no run; and `--linear --release-leases
  target/linear-leases`, which releases exactly the pool leases the job recorded there
  (`ONETASKGRAPH_LINEAR_LEASE_DIR`) while each still reads back as recorded
  (`scripts/check-live-janitor.sh` holds all four steps' shape; the two lane guards exempt
  exactly those commands). The lane's board
  pre-flight (`journey::preflight_board`) removes a stamped field whose run reads
  `completed` before it counts the board — and, when the board holds more items than the
  registered workload, such a run's issues in the lane's repository and their items — says so, and keeps and counts
  any other, because one leftover field from a cancelled run once held every branch red.
  Within the workload's items it lists nothing, so an ordinary session's requests are as
  they were.
  `tests/preflight_gate.rs` drives both against a stand-in board.
  Machine stamps remain the owning machine's lock sweep's. Cleanup never touches
  `onetaskgraph.origin`, draft items or other repositories' items; shared-board
  enumeration skips non-scratch issues before inspecting their titles. Only scratch
  owners' single-run Actions reads address the core repository.
  The janitor reads `/rate_limit` first and writes nothing when `affordable` refuses.
  It caps writes at 150, at least one second apart, and reads at
  250 REST and 50 GraphQL queries; incomplete enumeration fails closed and red. Its exit
  statuses, stated once in `crates/onetaskgraph-live-janitor/src/main.rs`, tell a decline
  from a failure, and a decline is red too, because the allowance is shared.
  **Both lanes used to sweep at startup with a predicate that recognised any run's
  artifacts,** which is what made two concurrent runs delete each other's in-flight items
  and made a seat the only thing between them; the rule that replaced it recognised any
  run's artifacts that were old enough, which is the same failure against a *slow* run.
  That sweep now runs at the END of a run and reaches only what the kernel says is nobody's.
  **Each lane has a `tests/sweep_gate.rs` that drives its own real cleanup against a loopback
  stand-in**, with no credential and no third party, and both hold every half — a **real
  second process**, holding a real registration, keeps its artifacts through a sweep whose
  window they are already ten times older than and loses them to the very same sweep once it
  is killed, and a delete of an artifact another deleter took first leaves the cleanup
  successful rather than failing the run. Linear's is what the extraction of
  `crates/onetaskgraph-linear/tests/cleanup/` is for: one cleanup that the credentialed
  journey and that stand-in both drive, rather than a second spelling of it beside the first.
- **Three things still hold one session per lane per run, and the first is the one a fold
  that stops at the test target gets wrong**: `scripts/rust-coverage.sh` clearing the
  credentials, because `just check` performs the affected `test` target **and** the affected
  `coverage` target, and coverage is `cargo llvm-cov --no-report nextest --package <crate>`,
  which re-runs the very same integration tests — so a fold that stops at `test` opens a second session per
  lane; `.github/workflows/ci.yml` handing the credentials to exactly one of its three test
  jobs, `test-linux`, so the count is one session per run rather than three; and
  `scripts/check-fixture-discrimination.sh` clearing them too, because it runs the WHOLE
  `onetaskgraph-github-projects` package — twice, in a scratch copy — and that package's
  `tests/live.rs` is an ordinary test of it. **That step is outside the affected-selection
  fan-out on purpose, which is what made it the worst of the three**: the edge keeping a
  live session off a diff that reaches no plugin behaviour IS affected selection, and this
  step is on the far side of it, so with the credentials intact it opened a real session on
  every gate of every branch — and refused unrelated work, by drawing down an allowance
  another consumer was admitted against. Nothing is lost by clearing them there: what it
  asserts is that a fixture substitution turns the suite red, which reaches no API at all.
  So the rule is a property of a *step* rather than of two named files: **a step that
  re-runs a live crate's package from outside the `test` target clears
  `GH_PROJECTS_TOKEN`, `LINEAR_API_KEY` and `ONETASKGRAPH_LIVE_REQUIRED` — the demand with
  the credentials, or the skip that clearing produces fails the step for a session it is
  deliberately not running.** `scripts/check-live-lane.sh` holds every such step to it, and
  **which steps those are is not a list it keeps** — it reconciles them, both ways, against a
  scan of `scripts/` for a `cargo test`/`nextest` run that names a package and no `--test`
  target, because a hand-kept inventory at one entry is precisely what let the second run
  credentialed unnoticed. A run that names its test target is left to itself, which is what
  `scripts/check-live-decline.sh` does on purpose. That guard is itself watched refusing a
  step that drops the line, by `scripts/check-live-lane-enforced.sh`. But that guard reads the TEXT of a script, and the
  property is about what a process receives — the defect lasted as long as it did because
  the guard could see one step and nothing at all could see a process — so
  `scripts/check-fixture-discrimination-credential-free.sh` drives the real step with all
  three seeded present, behind a stand-in `cargo` that records the environment of every
  invocation, and refuses any that carries one of the three. A sentinel seeded beside them
  has to arrive in each recording, because a recording that captured nothing would report
  every credential absent and read exactly like a pass. If you are changing which job carries them, the
  coverage target or that step, those three are what have to stay true, and the note in each
  script says it where you will meet it.
  **A seat is no longer part of that, and the GitHub Projects lane takes none** — it opens
  `Exclusivity::Shared`, so two sessions of it on one machine no longer exclude one another.
  A seat was always a file on one machine, which excluded nothing on another, and the hosted
  check runs on three. The Linear lane keeps one for a different reason: it is the one
  precondition that can decline that lane without a credential and without reaching Linear,
  which is what `scripts/check-live-decline.sh` drives through to a red check.
  Two crates take that seat — the plugin's live journey and `onetaskgraph-linear-e2e`'s asset
  journey — so `onetaskgraph-linear:test` is `parallelism: false`: run side by side in one
  `just check`, the second to start was declined and the required check went red.
  `scripts/check-live-seat-serialised.sh`, in `scripts:test`, finds every seat-holder by scan
  and proves against real Nx that none overlap. That script
  reads the lane to find out which precondition it has, and **refuses a lane that opens
  `Shared` unless another `check-*-decline.sh` in that crate's own `test` target drives its
  decline** — for GitHub Projects that is `scripts/check-budget-decline.sh` — so a lane
  cannot lose its proven decline by quietly giving up its seat.
- **No lock serialises the live lanes: every run works in a namespace of its own.** No
  workflow holds a concurrency group over a job that runs a live suite, and
  `.github/linear-documents-policy/policy.test.mjs` fails if one is reintroduced, at job or
  workflow level. **Each GitHub session copies the nominated board** with `copyProjectV2` —
  fields, `Status` options and draft items — under `onetaskgraph live board <stamp>`, runs on
  the copy, and deletes it however it ends (`journey::run_board`), so a session's items,
  fields, origin field and counts are its own; board #1 is a template no session writes to,
  filled once by `just github-live-template`. A copy carries its **drafts** alone, and the copy is what
  the preflight counts, so the template must hold 51 to 90 drafts (60 are filled); its issue items
  never reach a copy, and a template emptied by hand fails every session's preflight until refilled. **Each Linear session leases one member of a
  16-set standing slot pool** (`tests/document_lifecycle/lease.rs`): the team's document
  limit counts trash, so documents are reused rather than made per run, and a lease is the
  atomic create of an issue under an id derived from the member and its generation, released
  on every way out and reclaimable six and a half hours after it was claimed, when no hosted
  job can still hold it; `just linear-document-pool` fills the pool once. Each lane's own
  requests pass a namespace guard that refuses, before sending, one naming another run's
  board or record. `crates/onetaskgraph-github-projects/tests/run_board_gate.rs` and the
  `pool` module of `crates/onetaskgraph-linear/tests/live.rs` drive sessions side by side —
  two of each entry point, and eight runs against every limit — on loopback doubles that
  enforce the account's and the team's limits. Issues and labels in the scratch repository
  stay run-stamped, as above.
- **A live lane that writes names what it writes to.** The GitHub Projects lane takes the
  board it copies from `GH_PROJECTS_OWNER` and `GH_PROJECTS_NUMBER` and the repository it creates its
  issues in from `GH_PROJECTS_REPOSITORY`, nominated as
  `nickderobertis/onetaskgraph-live-scratch` in both credentialed CI steps. The scratch
  and refused core repositories, the board the janitor reads and the lane's two artifact
  prefixes are declared once in `crates/onetaskgraph-github-live` — the GitHub lane's own
  policy, kept out of `onetaskgraph-live` so a GitHub nomination never selects Linear —
  and the lane and janitor import those declarations. The lane refuses the core repository
  before opening a session or making a request, regardless of the live demand. A machine
  fixes `GH_PROJECTS_REPOSITORY` in its onetaskgraph `secrets.env`, or in the environment
  it pushes from (for example this host's ai-orchestrator `.env`). A repository's spelling
  is trimmed and compared case-insensitively for that refusal. A project there is an
  issue and a board has no repository of its own. All three nominations are required
  alongside
  `GH_PROJECTS_TOKEN`, and skips with a printed reason when any is absent —
  `ONETASKGRAPH_LIVE_REQUIRED=1` turning that skip into a failure, the same pairing the
  credential has. It never asks GitHub which project was updated most recently: that rule once
  retargeted the credentialed lane from the fixture board onto the board plans are authored on.
  Requiring the board to be named is what keeps the lane off a board nobody nominated. The
  lane's separate sweep of orphaned artifacts is self-healing after an interrupted run — it
  recovers residue a killed process left behind, and it is not what bounds where the lane may
  write. **The Linear lane names its scratch team the same way**, through
  `LINEAR_WRITE_TEAM`, which is the `LINEAR_WRITE_TEAM` repository variable
  on this repository — a variable rather than a secret, because a nomination has to be
  readable for anyone reviewing where a credentialed write may land, and it names the
  scratch team the operator set aside for it. A run that reaches that lane without the
  nomination fails naming the variable and how to set it, rather than skipping: a nomination
  is not a credential, and collapsing the two would rebuild, one level in, the silent skip
  this arrangement exists to remove.

### The journeys this repository owes

The Linear row is backed by a real local HTTP server in the shared e2e process. Its
responses and the crate fixtures under `crates/onetaskgraph-linear/tests/fixtures/`
follow Linear's published GraphQL schema and Relay connection documentation as recorded
on 2026-08-24, `projectDelete` as re-observed there on 2026-08-29, and the whole document
contract — `document`, `documents`, `Document`, its connection, filter, two inputs and both
payloads, and the three document mutations — as re-observed there on 2026-09-01. The checked-in `schema.graphql` there is the pinned source artifact, and
`pinned_schema_checks_selected_fields_arguments_and_fixture_keys` fails when a production
operation drifts from it. Each fixture records whether it was live-captured or
documentation-derived.

**Where the real API contradicts that documentation, the API wins and the file says so.**
`Query.projectStatuses` was pinned from the published schema as taking a
`ProjectStatusFilter`; Linear refuses that argument outright, failing the whole document
with `GRAPHQL_VALIDATION_FAILED`, which is why every live project write did. So the plugin
asks for that connection unfiltered and matches the status name itself. Do not reconcile a
correction like that back to the documentation it disagrees with — a refusal observed from
Linear is evidence about Linear that a published schema does not outrank.

Each drives the real binary as a subprocess, and each runs against **every** configured
source kind through one shared fixture table —
`crates/onetaskgraph-e2e-support/src/fixtures.rs` — so a plugin is never proven by a suite of
its own writing. That coverage is not a habit:
`scripts/check-journey-matrix.sh`, a target in `check`, reconciles the table against the
registry both ways and fails naming the plugin, so a plugin that lands without a row
cannot merge. A plugin whose source has not landed carries a `Pending` row, which is a
journey of its own — it asserts that plugin refuses with its own message — rather than a
placeholder.

**The journeys live in test-only workspace members split by the crate each exercises, never
in the binary crate's own `tests/`.** `crates/onetaskgraph-e2e` holds the engine's and the
command line's own; `crates/onetaskgraph-linear-e2e`, `crates/onetaskgraph-github-projects-e2e`
and `crates/onetaskgraph-status-options-e2e` hold the journeys that exercise only that one
crate. Each is `publish = false`, holds nothing but `tests/`, and has a `test` target that
depends on `onetaskgraph:build`; the harness they share — the sandbox, the runner and how it
finds that build without `CARGO_BIN_EXE_*`, the loopback servers and the table above — is
`crates/onetaskgraph-e2e-support`, once. A plugin suite's graph edge is its plugin alone, and
the binary, the engine and the harness are named in its own `default` named input instead: Nx
treats a change to a `{workspaceRoot}` input as touching the project, which is what selects it
when the binary or the engine changes, without the edge through them that would make a change
to the *other* hosted plugin select it too. What those inputs select is a suite's stand-in
journeys: the GitHub suite's `test` runs every journey with the lane not selected, and its one
credentialed journey is the separate `onetaskgraph-github-projects-e2e-live` project, which
those inputs never reach. A journey that crosses more than one plugin is the
engine's, and goes in `onetaskgraph-e2e`.

The list grows as features land, and the suite is what says which of
them do; this is the inventory of what is owed, not a status board.

1. List tasks from one source.
2. List tasks from several named sources at once, and from every configured source.
3. Show one task by its qualified id.
4. List projects; show one project.
5. A task belonging to no project is listed by default and selected on its own.
6. List labels across sources.
7. Filter tasks by one label, by several at once, and by exclusion.
8. Filter tasks by status category.
9. Search by title only, by content only, and by either — over tasks and projects.
10. Task dependencies forward and reverse — reverse against a `BothDirections` source, and
    again against a `ForwardOnly` one where the bounded scan answers and the plan says so.
11. Project dependencies, forward and reverse, both ways again.
12. A source declaring a predicate unsupported still returns the correct rows, and the plan
    names that predicate as applied locally.
13. A source declaring a predicate native has it pushed down and the plan says so — one
    query against two sources of differing capability, one correct answer, two plans.
14. One source failing leaves the others' results intact, names the failure, and exits
    non-zero unless partial results were allowed.
15. Paging: a limit smaller than the result set walks to exhaustion in a stable order.
16. Configuration precedence: file; environment over file; flag over environment; and the
    effective-configuration verb naming which layer each setting came from.
17. A field of one **named source** set at each of those three layers in turn.
18. The secrets file supplies a variable a config names, and does not override one the
    process environment already defines.
19. Every journey above, again, through a subprocess-wrapped source.
20. The no-persistence sentinel journey.
21. Machine-readable output validates against the schema the binary itself emits.
22. Failure and recovery: unknown source name, malformed configuration, unknown id, and an
    unreachable source each exit non-zero with the problem and a suggested next action on
    stderr.
23. Caller-defined metadata and repository origins come back out of every source kind with
    their JSON types intact, and the keys this product reserves are read while every other
    key is passed through untouched.
24. A dependency edge that leaves the source — across projects, across the task and project
    levels, and across sources — is reported by qualified id and item kind, is never
    reported in reverse, and is never followed to the far source.
25. One relationship reads the same from either end: `from` is the item that depends,
    whichever way a backend spells the relationship, so a source that stores it from the
    blocking side reports the same edge rather than its mirror.
26. A reserved-key far end the near item's own backend could have named is refused, naming
    the entry and what to record instead; so is one this interface cannot represent.
27. A task copies out of every source kind into a folder of Markdown with every field it
    read intact, and a second copy of the same item updates that one rather than
    duplicating it.
28. The round trip: a task is copied out of a destination, the Markdown is edited, and the
    copy back updates the item it came from — exactly one item where there was one before,
    the edited field changed, and every field the edit did not touch byte-for-byte what it
    was.
29. Every refusal a copy owes: a destination configured with no write side, one that
    cannot carry a metadata key, an origin naming an item the destination no longer holds,
    and an id or a destination nothing configures. Plus the escapes — `--recreate`,
    `--match-by` — and `--dry-run`, which reads everything and writes nothing.
30. A project copy carries the tasks in it, matches each independently on a second copy,
    and reports a destination item the source no longer holds as orphaned rather than
    deleting it.
31. A copy that cannot finish leaves the destination as it found it: an item's write is
    made to fail after another item has already landed, and the destination afterwards
    holds none of that copy's items. A destination that will not take one back is refused
    with both halves of the reason and the name of what is still there.
32. A copy resolves a dependency on an item it created earlier in the same run — including
    one in another project of the same command, and against a destination whose own read
    of itself is behind. No item a copy created is ever reported as not found.
33. Documents are listed, narrowed to a project, selected on their own when they are in
    none, filtered by label and by exclusion, and searched by title, by content and by
    either; one is shown by its qualified id, and a limit smaller than the result set walks
    to exhaustion in a stable order. `document list` has no status filter and `document`
    has no dependency verb: both are refused as invocations rather than accepted and
    ignored, because a document is not work.
34. A source declaring it has no documents is reported as holding none rather than as
    having failed — a document list spanning one exits zero with the plan naming the
    predicate unavailable, and a document copy naming it at either end is refused before
    anything is read, naming the source and its plugin.
35. Both renderings report where an entity is, for documents, tasks and projects alike: the
    human rendering says which kind of place it is, the machine rendering carries the
    contract type's own JSON so a consumer branches on which key is present, and a location
    the source did not give is absent rather than a third variant.
36. A document copies into another document-bearing source with every field and every
    caller-defined metadata key it was read with, its JSON types intact, and a second copy
    of the same document updates the one already there rather than adding a duplicate.
37. A copied document names the **destination's** records for the things copied alongside
    it. Both topologies, against stores that outlive the invocation: the one-level fan-out
    the two keys resolve, and the two-hop chain they cannot, which comes through
    byte-for-byte and is counted unresolved. A location string occurring inside a longer
    location-like string is left alone, every copy reports what it rewrote, what it left
    unresolved and how many of those were ambiguous, and a dry run reports the same figures
    and writes nothing.
    <!-- llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] This list is the inventory of journeys, and this sentence is held by the three it names in `crates/onetaskgraph-e2e/tests/e2e/rendered.rs`: `a_rendering_whose_references_a_copy_rewrites_records_the_digest_of_what_it_was_given`, `a_copy_carries_provenance_it_cannot_vouch_for_verbatim` and `a_rendering_whose_references_a_copy_leaves_alone_carries_its_provenance_unchanged`. -->
    A rendered document whose references a copy rewrote arrives with
    `body_digest` the digest of the rendering as the copy rewrote its references, its other
    three provenance fields carried; its stored answers and `answers_digest` still name the
    pre-copy locations, so the copy is not a fresh rendering of them. A hand-edited
    rendering, a missing or foreign entry, and a copy that rewrote nothing carry the entry
    verbatim, and a later copy of an unchanged source repairs an earlier release's stale
    digest.
    <!-- llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate] -->
38. A comment is added to a task, listed, edited and deleted through the binary on every
    source that keeps what it is given — a folder of Markdown, a GitHub board, a Linear
    workspace — over the in-process boundary and the stdio plugin protocol alike: its body
    comes from a file or from standard input and comes back byte for byte, an edit moves that
    comment's body and time and nothing else, a delete removes that comment alone, and
    `task show` carries what is left — top-level in its machine output, after the body in its
    human one, and absent for a source whose tasks have none. An in-memory source, whose work
    dies with its process, is driven against comments seeded in its configuration instead, and
    its add-then-list is proven as a library call.
39. Every refusal a comment verb owes exits non-zero with the problem and a next action: an
    unknown task, an unknown comment, a source without comments — a stdio plugin whose
    handshake predates them is refused before it is sent anything — a source whose comments
    cannot be written, a GitHub draft issue, an author given to a source that records its own,
    and an empty or unreadable body.
40. Without `--comments`, a task copy, a project copy and a document copy each neither read
    nor write a comment at either end: neither board is sent a comment request, both ends'
    comments are as they were, and nothing the copy wrote carries a comment of what it was
    copied from. The one read is a task copy by query narrowed by `--commented-since`, which
    reads each matched task's comments once to confirm the match and still writes none.
41. Without `--comments`, a copy into a Markdown task keeps that file's comments section byte
    for byte, and no comment of the copy's source enters it.
42. A task's status is set on its own through the binary — on a folder of Markdown, whose
    record is byte-identical apart from its `status`, over the in-process boundary and the
    stdio plugin protocol alike, and on a GitHub board, whose only mutations are the `Status`
    option update or the close or reopen the category's target needs — and `task show` reads
    everything else back unchanged.
43. Every refusal `task status set` owes exits non-zero with the problem and a next action: an
    unqualified id, an unknown source, a missing task, a category the source has disabled, and
    a source that cannot write a status.
44. A task's `delivers` and a delivered task's `delivered_by` come back qualified out of a
    folder of Markdown and a GitHub board, neither is ever free metadata, and an entry that is
    not a task id, names its own task or repeats is refused by name.
45. A copy rewrites a `delivers` entry naming a member of the copied set to the destination's
    id, carries every other entry qualified, never takes `delivered_by` from its source and
    keeps the destination's own on a total replacement, counts what it rewrote, and keeps every
    delivered task's back-reference in step — removing it from a task it dropped.
46. Every row of the delivered-task rule and every branch of its result, through the binary:
    one deliverer followed through `queued`, `in-progress` and `done`; a release; `draft` and
    `backlog` writing nothing; two deliverers; a task the rule may not touch; a re-copy that
    re-evaluates; a deliverer read as not found pruned and one in an unconfigured source failed
    with exit `4`; a dropped task released over the deliverers that remain; and a Markdown task
    keeping a GitHub ticket's column and closed state in step.
47. A delivered task the destination refuses — a board lacking `Queued` — is reported failed
    with the failure document, the deliverer's own write lands and reads back, and the verb
    exits `4`.
48. One metadata key of a task, a project and a document is set through the binary on a
    folder of Markdown, over the in-process boundary and the stdio plugin protocol alike: the
    file changes by that one entry and no other byte, a later invocation reads the key back
    beside every other field as it was, the answer validates against `MetadataSet`, and
    setting the value a key already holds writes nothing.
49. Every refusal a metadata set owes exits non-zero with the problem and a next action: an
    unqualified id, a key with no dot or an empty segment or in the `onetaskgraph.`
    namespace, and a value that is not JSON — each before any source is started — and an
    unknown source, a source with no write side, a record the source does not hold, and a
    stdio plugin whose handshake does not declare the write, which is never asked.
50. A task's priority comes back out of every source kind — the machine rendering writing
    `none` out rather than leaving it absent, the human one naming a priority only when one is
    set; `task list --priority` keeps exactly the tasks at any priority it
    names on a source that applies the filter and on one the engine narrows for; and
    `task priority set` answers with what the source reads back and moves nothing else.
51. A copy carries a task's priority on create and on update, back to `none` included; a copy
    or a `task priority set` that would write one to a source holding none — a GitHub board
    with no `priority_mapping`, a stdio plugin whose handshake predates priorities — is
    refused by name before that source is asked anything.
52. `task content set` replaces a task's content with a file's bytes on every source that
    writes, and every other member reads back unchanged; on a GitHub board a metadata write
    and a content write in either order both read back.
53. `sources fields` plans without writing, creates a missing `Priority` field with the mapped
    options in order, adds a missing option to either field, preserves every existing
    option and every item's values, answers `unchanged` on a board already set up, and
    refuses drift with recovery data, a board with no `Status` field and a source that is not
    a board.
54. `template variables` lists a template's declared set, merged down an `extends`,
    `include` and `import` chain found through `--search-path` directories, with a digest
    stable across runs that moves when any chain file does; a `type` or `items`
    redeclaration is refused naming both files, and malformed front matter by its key. A
    template an expression names joins the chain for the answers that name it: its front
    matter is declared, answered and redeclared like any chain file's, and its bytes are in
    the digest.
55. `template render` resolves each variable from `--var`, then the answers file on a path or
    standard input, then its default; every refused answer exits `2` naming it — every
    unanswered required variable in one refusal, and an interactive run on a non-terminal
    standard input naming `--no-interactive` — and an undeclared name fails the render naming
    it and its file.
56. With a pseudo-terminal as standard input, `template render` asks for each unanswered
    variable in declaration order, asks again for a malformed value rather than exiting, and
    renders multi-line answers as they were typed.
57. `task create` and `document create` make an item on a folder of Markdown and a GitHub
    board from a template, a loader document, a body file or standard input; `task show` reads
    back every field given, a rendered item records `onetaskgraph.template` provenance whose
    two hashes are its content's and its resolved answers', a plain one records none, and a
    reserved `--metadata` key and a source with no write side are refused, writing nothing.
58. The answers are kept in the folder's own file and nowhere else: `task answers` prints them,
    a board refuses naming the item, an issue created from a template with over 30,000
    characters of answers holds only its content and a slot of the caller's keys and the
    provenance, a copy carries none either way, and a hand-written block survives every other
    write byte for byte.
59. `task render` and `document render` regenerate in place: a changed answer renders afresh,
    `--unset` drops one, the digest moves exactly when a chain source does, every other field
    stays, an unchanged render and `--dry-run` write nothing, and answers out of step with the
    provenance — or a board's, which keeps none — need every required answer, refused as
    `supply every required answer` until given.
60. A loader document supplies the template to `create`, `render`, `template variables` and
    `template render`, its `reference` recorded verbatim and never run or resolved; a malformed
    or incomplete one, a digest it misstates, `--answers -` beside `--template-loader -`, and
    a regenerate whose recorded reference is not a file and names no loader are each refused.
61. A rendering write made to fail — a file or a folder that cannot be written — leaves the
    item's previous file byte-identical and no staging file behind.
62. A source hosted over the stdio plugin protocol refuses a task or document create from a
    template, a read of stored answers and a regenerate — dry run included — each naming the
    source and the operation and writing nothing, while a plain-body create still crosses.
63. `task update` writes every field it names and nothing else on every source kind — title,
    status, priority, metadata keys set and removed, `delivers`, dependencies — reports
    exactly the fields it wrote, and writes nothing, reporting none, when every field named
    already holds its value; a folder of Markdown changes by exactly the named entries, over
    the in-process boundary and the stdio plugin protocol alike, and a status named by a word
    of its own keeps that word there and lands on the mapped option on a GitHub board.
64. On a GitHub board an update of an existing issue is one read of it, the `Status` and
    `Priority` field writes together in one request, the `blockedBy` difference, and last
    one `updateIssue` carrying title, body and state together; one naming only what the
    issue holds is the read alone. Linear sends one `issueUpdate` of what differs.
65. An update keeps the tasks it delivers in step exactly as `task status set` does when it
    names a status or a `delivers` list — the dropped ticket released — and re-evaluates
    nothing when it names neither; an update naming no field, a key both set and removed, a
    reserved key, an unqualified id and a missing task are each refused writing nothing.
66. GitHub's "API rate limit already exceeded" answer is a transient rate limit carrying the
    reset GitHub states, never a refusal.
67. `task list --commented-since` keeps exactly the tasks with a comment created or edited at
    or after the instant — alone, with `--status` and with `--source` — over folders of
    Markdown in process and over the stdio plugin protocol alike; both SDKs answer what the
    command line answers; and an instant without an offset, or one that does not parse, is
    refused naming the flag.
68. A task, a project and a document copied out of a folder of Markdown record where they
    landed in their own file, over the in-process boundary and the stdio plugin protocol
    alike, and the next copy of each is found by that link; one whose metadata the folder
    cannot edit narrowly is copied and reported as not having recorded it; a link naming a
    deleted copy is refused until `--recreate`; and a task re-copied into a GitHub board by
    its link sends no board read and no board-scoped search.
69. `task list --metadata` keeps exactly the tasks holding every string it names at its key
    and nested path, and `task list --origin` exactly the tasks copied from that qualified id
    and never one it only begins or ends with — on every source kind, with the plan naming
    each predicate pushed down or applied locally; both SDKs answer what the command
    line answers; and a location with an empty key or segment, a value with no `=`, and an
    origin that is not a qualified id are each refused naming the flag.
70. A source's `routes` are refused at load, naming the source and the entry, for an unknown
    `to`, a `to` naming the source itself or a source with routes of its own, an empty
    `repositories` and a malformed pattern — a combined `{repositories, classification, to}`
    entry's as a repository entry's, and a combined `classification: private` entry whose `to`
    is not declared private; set by `--set` or the environment alone they route
    `sources route` and a copy, and `config show` names their layer; `sources route` answers
    from configuration alone and refuses an unknown source and a malformed origin by name.
71. A mixed plan copied to a GitHub board routing `github.com/widgetco/*` to Linear lands its
    home, its document and its other tasks on the board and its widgetco tasks in a Linear
    member project, the two naming each other and their edges recorded both ways; an
    all-widgetco plan lands wholly in Linear with its document; a member copy adding a widgetco
    task creates the member once and reuses it; and a re-copy creates nothing.
72. Over two folders of Markdown, `task create`, `task copy`, `document copy`, `project copy
    --no-tasks` and `project copy --member` each place by the rule, a home wholly routed keeps
    its place when a later task routes back, a project with no task left routing elsewhere
    lands wholly in the routed source, a dry run reports the placement the copy then makes and
    writes nothing, and every report names each outcome's destination and route entry.
73. A routed copy refuses, before any write, an item whose counterpart sits where it no longer
    routes, and `metadata set` refuses both member keys; a routed copy failing in its second
    source after writing its first leaves both reading as they did.
74. `task list --project <home> --members` reads the home's and every member's tasks under
    their own sources across pages, drops and repeats nothing, and reports a member it cannot
    read as an error; both SDKs answer what the command line answers.
75. `task show-many` answers one detail per id, in request order, each exactly what
    `task show` prints for that id — with its comments or, under `--no-comments`, without
    them — and an id naming no task, no configured source, or a GitHub draft's comments
    carries its failure in its own detail without refusing the others, the verb exiting
    non-zero exactly when some detail does; a GitHub board reads `n` items with their
    comments in `ceil(n / DETAIL_BATCH)` requests.
76. `task copy --create` creates each task without the correspondence lookup — no origin
    query reaches a GitHub board — and a later read in the same process finds what it
    created; it is refused beside `--match-by` or `--recreate`, and for a task whose own
    link or origin already names an item at the destination, naming that item, writing
    nothing.
77. A bound re-copy of a GitHub board task changing any of its title, body, status,
    priority and metadata is one read of it and at most two writes, and applies each change
    alone and all of them together; a `task update` and a bound
    re-copy each have every write they make refused in turn — whole, and as one aliased
    field failing after the one before it landed — and leave the item's body and metadata
    exactly as they stood.
73. A `github-projects` or `linear` source's `status_mapping` — one grammar: a name for every
    kind, `null`, or an object naming a `task` and a `project` — writes every category as the
    name it gives the written item's kind, through `task status set`, `task update`, `task
    create` and a copy, a Linear project write and a routed member project included; reads an
    item at a name its kind maps back as that category under the name and any other name as
    `unknown`; and `--status` returns exactly the items that read as each category, for each
    kind. A status write it gives that kind no name for, or whose name the kind's vocabulary
    lacks, is refused naming the source, the kind, the category and the key to set, before any
    mutation, and a Linear source without the key refuses every one; a malformed mapping and
    two categories on one name of one kind are refused when the configuration is read. On a
    GitHub board a category the mapping does not mention keeps its shipped default for both
    kinds, and a closed issue reads by its state; on Linear nothing has a default.
74. A Linear source configured with `project` reads only that project's issues, projects and
    documents, files a task copied in with no project under it, and refuses one naming another
    project, naming both; without the key it reads team-wide.
75. On a Linear task, project and document, `metadata set` and `render` change only the
    trailing metadata slot — and, for a render, the body and its provenance — every other byte
    as it was; a copy out of Linear records its link on the Linear item; and a Linear ticket
    delivered from another source moves through its mapped `Queued`, `In Progress` and `Done`,
    while one at `Proposed` or `Backlog` is left alone.
76. The follow-up searches — metadata, origin, priority, comment activity, title and content —
    are sent to Linear and return exactly what matches, a decoy whose prose carries the phrase
    and one whose slot holds another value kept out; and a cross-source edge written to a
    Linear source is established in both directions and never taken from an issue of another
    team, or of another project when the source is scoped.
78. `sources fields` reports every name a source's `status_mapping` gives each kind against that
    kind's vocabulary — a board's `Status` options; a Linear team's workflow states and its
    workspace's project statuses, each with its type — and `--apply` creates every missing one,
    a Linear name of the type its category derives, never renaming, retyping or deleting one
    that is there, reports what it created and creates nothing a second time; a create Linear
    refuses fails the command naming the name and its kind, beside what it had created.
79. A Linear source reads its team, workflow states and project statuses once per instance,
    reads them once more on a miss, and holds nothing a failed call answered; a status write is
    one mutation and no read once they are held, a settlement-shaped update one read and one
    mutation, and `crates/onetaskgraph-linear-e2e/budgets.yaml` holds each of those figures —
    beside the cache-on hour's absolute shares of the key's hourly requests and complexity.
80. `Engine::end_command`, called between two units of work on one engine, makes every source
    drop what a person can change: a GitHub board settlement after it keeps a body a person
    edited and moves a card from where they left it — in process and over the stdio plugin
    protocol — where the same two settlements without it overwrite the edit and leave the card,
    and a board listing and a metadata search after it read a card moved and a value rewritten
    that the same two without it miss; a Linear status write after it sends no team, workflow-state or project-status read; and a
    folder of Markdown and an in-memory source answer across it as before.
81. A project's description is created and regenerated from a template through `project
    create`, `project render` and `project answers`, from a file and a loader document, with
    the provenance a task's records; `project create --id` over a held project replaces its
    rendering and keeps its status, labels, repositories, other metadata and dependencies; a
    folder of Markdown keeps its answers block through a metadata write and a copy over it; and
    a copy into another folder, a board or a Linear workspace carries the content, the caller's
    keys and the entry, and no answers — with about ten kilobytes of JSON under one caller key
    reading back whole on the board's body slot and in a Linear project's `content`.
82. A task and a document store the image assets `--asset` names on a folder of Markdown —
    one of every accepted extension, upper and mixed case included — and `show --json` lists
    each as `{name, sha256, content_type, path}` in the order the content first references it,
    `[]` for a record holding none; every link outside `![alt](./<name>)` is stored, shown and
    copied as written, and so is an image escaped or inside code, which is no reference —
    copied into a folder of Markdown and into a plugin serving assets alike. Each refusal a create owes names the file or the reference and writes
    nothing; a render keeps, replaces by name and drops; two records keep their own bytes under
    one name; and a record replaced or removed takes its assets with it.
83. A copy carries a record's assets: into a folder of Markdown byte for byte with the content
    unchanged; into a stdio plugin that serves them at URLs with every reference rewritten, its
    `onetaskgraph.assets` recorded, the rendering's `body_digest` re-recorded, and only changed
    bytes sent again; into a source declaring none refused naming the source, the record and the
    asset before anything is written for it. A record referencing an asset it does not hold is
    refused naming both, and a record referencing none sends no asset member to any plugin.
84. The simulated clock advances only while every attached process and every loopback handler
    is waiting, never sleeps in real time, and gives the same virtual times on every run; the
    binary attaches to it as the client its environment names, and to nothing without it.
85. `project graph` prints a project's tasks and edges as the Mermaid text and the JSON document
    its `--help` and the README state, byte for byte: topological order with its title and id
    tie-breaks, `n`/`x` numbering, edge order, label escapes, the direction `auto` picks on the
    measured plan shapes, `--group-by`'s blocks and its refusal of a non-string group; the same
    bytes twice and from another store; and over a GitHub board, one request per listing page
    and no part of a graph when a later page or a dependency read is refused.
86. An explicitly private task, project or document is refused onto every source not declared
    private while the boundary is inactive, and everything else writes as it did; active, a task
    naming a private or unknown repository is refused onto a public source on create and copy,
    and every narrow write — status, priority, content, metadata, update, comment — to a private
    item a public source holds is refused, each before anything is written.
87. A public write is refused when the released onevcs check finds a private term in its text,
    title, metadata or asset names, neutrally; a missing, failing or out-of-schema check never
    passes; and the caller's term scope — `--term-scope`, `--term-scope-empty`, the SDKs'
    `term_scope` and `Engine::with_term_scope` — decides which registered private identities'
    terms are derived, a malformed third identity making only an unscoped check unavailable.
88. A mixed project goes, with every task and document in it, wholly to the private source a
    `classification: private` route names, over any repository route; with none reachable it is
    refused whole. A combined entry matches an item of its classification every one of whose
    repositories it names, never one naming none, and is tried before every classification and
    repository entry wherever written: two owners' private work, routed by combined entries to two
    private sources beside a repository entry, is answered by `sources route --classification
    private` and lands by `task copy` each in its own private source, the mixed owner's public
    task where the repository entry sends it, a plan of both homing in the combined entry's
    private source with its public task seen only as a view there, and `config show` prints the
    entry with both fields and its layer; a private member is refused by a project held public; a task's classification
    is its own, never tightened by its project, while a project and its documents stay private
    by what they hold; and a project stays private after its private members are removed.
89. A copy out of a private source into a public one records no origin naming it, and keeps
    its correspondence on the private side; a copy's dependency edges and `delivers` entries,
    and a delivered task's `delivered_by`, leave out every id naming an item of a private
    source or classified private — read from outside the copy while the boundary is active, a
    reference it cannot classify refused — on a public write, kept in the private store's own
    record and unchanged between public items, whatever the term lists hold, while a
    `--depends-on` or `--delivers` naming one is refused before any write; a stdio-hosted
    source is never verified private.
90. A GitHub board declared private is held, at every write, to its Project and the issue's
    repository both reading private, read with its own credential once per destination per copy —
    a change during one copy refused by the next, an unreadable read never guessed, a missing
    `read:project` named; and a
    Linear source declared private is verified once per instance inside the cold resolution,
    spending no request a declared-nothing source does not, an unverifiable one refused.
91. The pinned onevcs boundary schema is what the released `boundary schema --json` prints, and
    every payload the store sends and every verdict it reads is held to it.
92. A task's `version` is in the JSON of every read on a GitHub board, a folder of Markdown and
    Linear, and one board task changed by each kind — a comment added, edited and
    deleted, a body, title, status, priority, label, board-field, metadata and dependency
    change — carries a token the store orders as later, while no other task's moves.
93. `task copy --comments` and `project copy --comments` carry comments from a board into
    Markdown over both boundaries, from Markdown onto a board, between Linear and Markdown, and
    from a board into a second board and into Linear: each copy names its origin's task, id,
    author, times and address, Markdown keeps it natively and a board as a marker read back out
    of the body, an edit and a deletion at the source are followed, a comment written at the
    destination is never touched, a chain names the first origin, a copy back from either hop
    echoes nothing, and each outcome counts what it did.
94. A `--comments` copy or a copy by query reports a task unchanged at both ends `skipped`,
    sending its source nothing but the listing; one change of each kind reads that task again
    and no other; a copy adding `--comments` carries them and then skips; a flagless copy
    between two comment copies advances the record so the second carries what changed; an edit
    or deletion of a copied comment at the destination is restored and a comment written there
    costs one skip; and the destination check reads nothing a copy does not.
95. `task copy --to` with `--source`, `--commented-since` and `--metadata` copies what `task
    list` answers, reads each task's comments once, and is refused beside ids; `--no-link`
    writes nothing to the source and the next copy finds the counterpart by its origin.
96. A copy into a folder lands one revision of each item — a board task changed after its
    listing or between its comment pages, a Linear task at the same points, a task file
    rewritten between reads — and a board task changed again while it is read again is
    reported `failed`, written nowhere, while the rest land and the command exits `4`; the
    folder's copy stays byte-identical until the next copy.
97. A repeat copy by query of twenty of eighty board tasks sends four listing pages and nothing
    else, and after five changed, those pages and one batched read carrying their comments and
    their edges; both are written to the GitHub Projects suite's telemetry.
98. A `--comments` copy refused part way takes back every comment write it made — a deleted copy
    written again, an edit reverted, an addition removed — or names the task still holding one
    the destination would not take back; one into a source whose tasks hold no comments, named
    or routed to, is refused before anything is read; a copy deleted at the destination before
    its edit is written afresh; a dry run counts what the copy then writes and sends no write;
    and a stdio peer predating `comment_copies` and `task_details` is sent each copy as a marked
    comment, never the methods it did not declare, and reads back every origin.

99. With a source's `cache.enabled` on a loopback GitHub board, a pinned `task show`, `task
    comment list` and `task show-many` of a task cached at that version or a later one sends
    nothing, and one cached older, incomparably or not at all, or unpinned, makes the one read;
    a write advances the entry only to what its own response shows whole, and an `--expect`
    write sends only its mutations, falling back to one read — and, for a re-minted option,
    the one named extra request — reporting each part `landed`, `rejected` or `unknown`; the
    settings take every layer, `cache clear` empties what it names, an entry another release
    wrote or a racing writer left behind is a miss, the command line, both SDKs and a Rust
    caller share one cache, and a Linear source's reads are bypassed, saying why.
100. A pinned `project show` and `document show` on a loopback GitHub board are answered from
    their entries, a document's manifest and image bytes with them, and a newer, unordered or
    absent pin is the one read; a label or option renamed or recoloured, a far end deleted and
    an item's own kind changed are each read again rather than served, and a far end's kind flip
    is read in every edge; a byte file that no longer hashes is read again; every project and
    document write retires its entries before it is sent, or refuses; `cache clear` reclaims
    a source's items and bytes together; and a listing fills nothing.
101. On a loopback Linear with the cache on, a task's fields and forward edges, a project's and a
    document's fields are a cold load, a hit on an unchanged pin and a miss on a newer one; every
    change `spike-linear-coverage` measured or the facets cover by construction is read again
    pinned to the new `lin1` token; a token Linear cannot vouch for — 50 labels, a relations page
    past 10 rows or reporting another — is never kept or served; every listing, `labels`,
    `health`, `visibility` and `status_names` reach Linear every time; with the
    cache off every document sent is 0.6.0's, and with it on every document that differs adds only
    what a token reads.
102. A repeat copy skips a task only when its source's token covers every part the copy writes:
    a comment added in Linear, and a relation added to a Linear source with no cache, are each
    carried by the next copy; and a board's far end turned into a project is kept as it was by a
    skipping recopy and carried by the next copy that reads the task depending on it; with a
    Linear source's cache on, a comment added is carried by the next `--comments` copy and an
    unchanged one is skipped.
103. On a loopback Linear with the cache on, a task's comments — listed, and read beside the task
    by `task show` and a copy — its reverse edges and a project's edges both ways are a cold load,
    a hit on an unchanged pin and a miss on a newer one; a comment added, edited or deleted, a
    project relation added or removed from either end, and a relation another issue adds or
    removes with the task are each read again pinned to the new token as an uncached read answers
    them, and a trashed far end reads as an uncached read does; a copy filing under two or more
    projects reads one page of them, served thereafter, and one filing under a single project
    reads none; more than ten comments, relations or inverse
    relations, an unordered pin and the earlier spelling are never kept or served; a comment
    author renamed is the one member served as it was; and every comment write, relation write
    and copy taken back takes the entries it can change out of service.
104. A plan copied from a public folder to a public one routing a task to a private one keeps
    the public home task's dependency on the private member task: `task deps` reads it from
    either end and `project graph` draws it, while nothing on the public folder names the
    private task; a second copy writes nothing and keeps one edge, dropping the edge at the
    draft takes it off, and a record a private source answers with, or a recorded entry, that
    does not say what it names fails the read rather than dropping the edge.
105. That public home copied on to another public folder routing to a private one carries its
    member's task and the recorded edge between their copies, read from either end and drawn
    by `project graph`, with nothing on that folder naming either private task; a second copy
    writes nothing anywhere and keeps one edge.
106. A private source that could not be asked — its credential absent — leaves `task deps` of
    a public task and `project graph` of a public project exiting 0 with every other edge,
    naming that source on standard error and in `unanswered`, never `errors`, through the binary
    and the linked engine alike; `--complete` refuses that answer, and a read of an item that
    lives in that source still fails naming it.
107. A closed issue reads as its closure says on a GitHub board — completed or no reason `done`,
    not planned or duplicate `cancelled` — named by its card's option when the mapping reads that
    option the same way or not at all and otherwise by the option the mapping gives the
    category, through `task show`, `task list --status` and a copy into a folder of Markdown.
108. `task status reconcile` moves exactly each closed task's contradicting card to its
    closure's option, reading the board through its `is:closed` filter alone, confirming every
    candidate, pacing every write, answering `would-update` under `--dry-run` and `failed` per
    refused write; a source whose status is its closure answers nothing and is sent nothing; and
    a project's issue, closed against its card, is never listed or written — both verbs reach
    task items only, and `task status complete` answers it `absent`.
109. `task status complete` asks every configured source declaring `complete_by_issue`, one read
    per 50 references and no board read, answering `updated`, `unchanged`, `skipped`, `absent`
    and `failed` per reference and source, closing an issue at most once, keeping delivered
    tasks in step, listing every other source `unsupported`; `Engine::complete_issues` answers
    the same.
110. `task copy --status` keeps only the tasks at the named categories, by query — a GitHub
    board read through its own `is:open` item filter alone when every category is open — and
    beside ids, where a task at another category is answered `skipped` without its comments
    being read.
111. A task copy leaves out each task its destination says it cannot represent — a status,
    content or `delivers` — answered `failed` and exit `4`, the rest landing and an edge to it
    written as one outside the copy; every check precedes the first write; any other refusal,
    and a project copy holding such a task, writes nothing; and a ticket write onto a board
    refused part way leaves no item behind and no issue closed behind an unwritten card.
112. A plan copied onto a GitHub board — `project copy` then `document copy` of a generated
    10-item plan, first, after one task's body changed and unchanged — sends no page of the
    board's items or of its issue search and the same requests, by operation, at 2,000 and
    20,000 items, and leaves the board holding exactly the plan; a task taken out of it is
    reported orphaned and left as it was. Its counterparts are read in aliased batches of at
    most `COPY_DETAIL_BATCH` and never one by one, and with the cache on only those no listed
    token answers are read, an edited one before it is written.
113. `task list --project`, `document list --project`, `project show` and `document show` on a
    board read the project's own records, and `project list --origin` lists exactly the
    projects copied from that origin in `project list`'s rows and JSON; each sends no page of
    the board and the same requests at 2,000 and 20,000 items.
114. A plan task, a project description and a design document rendered in a folder of Markdown
    and copied to a Linear source, and each created and re-rendered in Linear itself, read back
    through the binary as content whose SHA-256 is the `body_digest` their
    `onetaskgraph.template` records, against a loopback storing every long form as spike
    `spike-linear-stored-content` measured Linear storing it: the content is sent as composed,
    what Linear stored is read off the write's own answer, and each item Linear rewrote takes
    exactly one follow-up write and no read after either write. A code span and a fenced block
    come back byte for byte, a hand edit's provenance is carried unrestamped, a repeat copy of
    the unchanged plan writes nothing — the copy record recognising each project, task and
    document — a re-render with the same template, answers and assets over unedited content
    writes nothing, an edit at either end is written back alone, and a backend storing its own
    stored content otherwise on the follow-up refuses each item as `stored-content-diverged` —
    naming its id, the line and both texts — on a create, an update and a render alike.
115. A routed project copy places its home by the tasks naming repositories and the project's
    own: a task naming none follows the home; voters that disagree keep it in the named source,
    or, while the boundary is active and the plan holds private work, send it to the one
    private source its private voters route to — refused naming each when they route to two,
    and refused when an existing home sits somewhere not private — with every task canonically
    beside that private home and the public work seen only through journey 118's views, a view
    the check refuses refusing the whole copy before anything is written. A copy that would
    create a second project of a plan in a source takes over the member already there, found by
    either link alone.
116. `project copy --member … --members-only` lands the named tasks under the project a folder of
    Markdown or a GitHub board already holds, reported as `--member` reports them, sending
    nothing that compares or rewrites that project; one with no counterpart is refused before
    any write, naming the `project copy` that creates it.
117. Approving a plan on a board — `project show`, `task list --project`, `document list
    --project`, then `document metadata set --expect` the version that listing reported — lists
    each kind in one request of one point with every record and its order intact, carries the
    document whole as `document show` would, writes the approval behind one read and waits on the
    clock for nothing; a document write expecting a version the board has moved past — a person's
    edit nothing has read included, with the cache on or off — is refused, writing nothing.

118. A private plan copied to a private destination routing its public work to a public folder
    or a GitHub board stand-in lands every task and edge there, and one neutral view per public
    task where it routes — an opaque `Public work` project, each view only its screened title,
    content, repositories, status and edges to other views — with the map at
    `onetaskgraph.public_projections` on the private project alone; no request, file, link or
    metadata at the public side names the private plan; a repeat writes nothing, a copy
    interrupted before it recorded a view finds it again by its opaque id — and on a board or in
    Linear, which issue their own ids, a view by what it says and the public project by the
    allocation recorded privately before it was created, never an unrelated `Public work` beside
    it, a project left behind resumed into rather than made twice — a view edited by hand
    is put back and changes nothing of the plan, and `task status set` mirrors the category alone.
119. A view naming private material in its title or content, or linking a local path, a private
    plan copied to a public home, and a projection map naming a private source are each refused,
    writing nothing.
120. `task locate --to` answers, for a task classified private by its recorded classification or
    by a repository the write policy answers private, and for a public one — a task of a source
    declared private, naming none, included — the destination, route and class the `task copy`
    after it lands it with; its counterpart `via` link in a public destination and `via` scan in
    a private one, every carrier across origin-query pages, a copy-back `via` origin and none for
    a task never copied, each the item that copy then updates; a stale link, a misrouted
    counterpart and a private task bound for a public source refused with that copy's kind,
    message and exit code; `--target-native` answering the named item `via` target-task past a
    stale or withdrawn link, refused as `--target-task` refuses it, and beside two ids or
    `--no-counterpart` before anything is read; and `creates_in`, by
    `TaskSource::creation_repository`, the repository a GitHub board's create then files the issue
    in — a task naming one, a parentless task naming several, a task under a project issue in
    another repository — `null` for Linear and a folder of Markdown, `--no-counterpart` reading
    nothing but that project issue. It writes no file, runs no boundary check and reads no live
    visibility but the one a GitHub board declared private needs to place a task naming one
    repository, at most once per destination.
121. `sources route` answers `reachable`: the source itself, then each route target in written
    order, each once, whatever the repositories and classification asked about, and the source
    alone for one with no routes.
122. A mixed plan copied onto a GitHub board declared private lands every canonical task there,
    one naming only a public repository in a private one — its project issue's, else the
    configured — still naming its public repository, with its view on a public board; each
    destination's visibility read once per copy before its first mutation, a repository made
    public during one copy refused by the next, an engine copying twice over one set of sources
    reading afresh, a re-copy creating nothing, an interrupted copy run again into one issue and
    one view each; and every visibility refusal still firing, writing nothing, with placement
    unchanged on a board not declared private and for a repository that reads private.

123. `task project-human` creates one ticket per `item_id` on a GitHub board and in a Linear
     plan project, answers its canonical issue URL, answers a bound retry sending nothing,
     settles a terminal state once — completed, dismissed without and with a reason — and
     refuses a conflicting one, another host, a changed payload and every malformed or question
     request, writing nothing.
124. Killed after the tracker applied a chosen write, a projection recovers a lost create answer
     by its one verified origin match and a lost terminal answer by one read, and refuses a
     pending create with no, an unverifiable or two matches without creating again;
     simultaneous managers share one ticket.
125. Human-task routes send public work to the public board, private and mixed work only to the
     private one and an organization's to its Linear plan project, refuse private work with no
     private route and a project of another source, and are never taken without their purpose.
126. A later cold process takes the kept placement behind its setup-context token and reads it
     afresh once an option changes; a person's body edit survives every terminal projection;
     and an approval creates and resolves its review task through `task project-human`, a stale
     version refusing the approval and leaving the review open.
127. A task, project or document copy stopped at a point of a create — after its intent, with
     its create's answer dropped, before its link — and run again leaves exactly one destination
     item carrying the source's origin on a folder, a board and Linear, reported `via: "intent"`
     where the item existed, with the link recorded and no `onetaskgraph.creating` left; an
     uninterrupted create writes its intent before its first destination write and none after,
     the created item carries `onetaskgraph.create_key` (Linear: its v4-shaped transform as its
     id), a dry run writes neither, `metadata set` refuses the key, `task locate` answers the
     counterpart `via: "intent"` writing nothing, another attempt's live lease refuses
     `create-in-progress` before any destination write, and a copy whose every write is taken
     back leaves the copied file byte for byte; a folder's lock beside the file is held by one
     live copy process at a time and, its holder killed, taken by the next at once whatever its
     file is dated; and a `--no-link` create and one from a source that cannot keep the intent
     record none.
128. `task copy --when-destination-status … --otherwise refuse|preserve-destination` writes over a
     counterpart only at the named categories, answers any other `failed` as `destination-status`
     with `held` and exits `4` — or keeps its status — and `--when-destination-priority` keeps a
     priority a person set while writing every other field; both are decided on the copy's own
     read — from the cache under `--expect`, with no read of the destination — cost no request,
     leave a create alone, report `status_condition` and `priority_condition`, and a later
     unguarded copy of the unchanged source writes what was kept; a status guard beside
     `preserve-destination`, and `--otherwise` alone, are refused before any request.
129. A GitHub Projects source's `creation_owners` refuses, as `creation-owner` and writing
     nothing, a create filed in another owner's repository by `task copy`, `--create`, a member
     create and a dry run; allows an owner spelled in another case; never refuses an update; holds
     a routed copy to the destination it placed it at; refuses a malformed login at load; and
     `task locate` answers it as `creates_in.refused` without failing.
130. Every landed copy outcome's `result` — and `task update`, `status set`, `priority set`,
     `content set` and `metadata set`'s — holds the status and priority `task show` then reads,
     and its version wherever it is not `null` (a board's, after a write), on a
     folder, a board and Linear; a refusal after the copy's read carries `held`, `task comment add`
     answers `item`, and both SDKs pass the guards and parse every new member.
131. A holder renews its lease before each destination write after its create — on a board
     and on Linear before each write request inside the plugin call that sent the create, a
     Linear create's relations and the whole write finishing one answered as an id held
     included, through the `WriteGuard` the engine installs — and one that finds another attempt holding its intent
     stops `create-in-progress`, writing nothing more, a board's delete of what it made included;
     a keyed Linear create answered under another id, or none, is refused for every kind; two
     copies from a hosted source paused at every interleaving of read, create and relist make at
     most one link — on a board when both creates landed first, the holder refusing
     `create-duplicated` and the other stopping `create-in-progress` after its `createIssue`,
     one issue under one id on Linear — and a malformed board listing by key refuses before any
     create is sent again.
132. Every task copy and task write verb sends the board and Linear exactly the requests the v0.12.13
     binary sent for the same commands, but the one relist a board create from a hosted source
     owes and the one read by id a Linear create owes when its lookup by origin listed nothing.
133. A section link copied from a folder of Markdown — by a path relative to the linking file or
     by the referent's absolute location, and to a heading of the same record — lands in a
     folder of Markdown, on a GitHub board and in Linear in that destination's form: the
     relative path and `#<slug>`; `https://www.github.com/…/issues/<n>#user-content-<slug>`
     against the `<a id>` anchor written before every heading, which a read strips; and
     `<record URL>#heading-<slug>-<id8>` naming the id the heading is stored under, the two
     `## Budgets` told apart. A fragment naming no heading is carried and counted, and a
     repeat copy writes nothing.
134. Every ordered pair of local-md, github-projects and linear, same kind included, writes the
     section links its source holds in that source's own form in its own; the chain local-md →
     github → linear → local-md ends with every link resolving to the authored record's
     counterpart with a byte-equal `#<slug>`; a canonical-host GitHub link and a Linear link
     with a wrong slug and the right id are read by what they name, and one outside the
     project is left; and every repeat writes nothing.
135. Each heading of the captured `TES2` editor states is linked by the fragment its fixture
     states; Linear's heading ids cost no request and no read after a write, as many requests
     as the record-URL form; a link to a record written later, or to the same record, is
     finished in the follow-up the copy already sends or in one counted update; a later copy
     reads each target once; and a heading the stored state lacks, or a write answered with no
     state, leaves the record's URL alone, counted unaddressable.
136. A carried comment's section links, and a public view's links to its own headings, land in
     the destination's form; a rewritten task's provenance is restamped and its answers still
     regenerate the content as authored.
137. The credentialed live lane copies such a project to board #1's scratch repository and to
     Linear team `TES2`, and onward from the board to a second `TES2` project, and holds the
     stored bodies and editor-state ids to those forms; in a real Chromium each GitHub section
     link lands on its heading opened directly and clicked inside the copied issue.

138. With a `sanitize_command`, a create, update, comment and copy to a public folder land with a
     declared term replaced in every rewritable field by one call — through the binary, the
     Python SDK and a linking caller's own policy — the same term in a fixed field is refused
     writing nothing, a private destination gets the original, and a replacement set in the
     document, the environment and `--replace` takes effect in that order of precedence over every
     declaration level onevcs reads.
139. With `write_policy.sanitize_stored_on_write` on, a narrow write to a task already carrying a
     term sanitises it and its comments first and names each change; `--sanitize-dry-run` writes
     nothing with it on or off; and, on or off, an item whose stored
     `repositories` already name a private repository is refused saying so, with
     `"predates_write": true`.
140. `sources sanitize` reads a folder whole, and searches a GitHub board — naming every class
     of record a search could not cover and exiting 3 — or reads it whole with `--complete`;
     every record in its report is a screened locator, one carrying a term redacted and
     numbered from 1, and an undecided policy exits 2.
141. A section link between two public tasks of a private plan lands in each view on a GitHub
     board or in a folder of Markdown as a link to the other's view in that destination's form,
     from a draft in a folder and from a plan held in Linear, whichever copy wrote that view; two
     views linking each other both land theirs, and a repeat writes nothing. A link to a private
     task, the plan's document or a view elsewhere, and every link in a view on a public Linear
     source, is its text alone; a carried fragment naming private material is refused.
142. A document copied from a private folder to a public folder, board, Linear workspace or
     stdio peer holding the task or document it names points a table cell and a reference-style
     definition at that counterpart, in the destination's form, one rewritten per occurrence, and
     a repeat writes nothing.
143. With no counterpart there, every inline link, definition, location and bare relative path
     naming the private record is removed from the public body and counted unresolved.
144. A fragment carried on a bare path in a view, or on a comment's link whose target lands later
     in the same project copy, reaches the boundary check: refused when it names private
     material, and landing with the term replaced under a policy that rewrites.

145. A section link written inline, as a reference-style definition or as a relative path alone
     lands identically on a Linear source, a folder of Markdown and a GitHub board declared
     private, a design document's budget link on its copied task's heading, and in a comment;
     a path naming no record is left as written, one naming a record with no counterpart is
     left and counted unresolved, and with no source declared private both forms stay as written.
146. On a GitHub board a link to a heading of an issue's own body is that issue's own URL on the
     www host with `#user-content-<slug>`: a first copy sends the create and one follow-up writing
     it, a repeat copy writes nothing, and a copy out of the board reads it as a same-record link.
147. Under a `sanitize_command` or a linking caller's own rewriting policy, each narrow write on
     a GitHub board sends exactly the requests it sends with only a `check_command`, its own text
     stored replaced; a term already stored stays until `sources sanitize` rewrites it.
148. A design document whose budget table links each budget as `[name][n]`, with `[n]:
     ../tasks/<file>.md#<slug>` after the table, copied with its project to a Linear source declared
     private, one declared public and one undeclared, lands on a Linear that normalizes what it
     stores with each cell an inline link in the heading-link form and no definition, and a repeat
     writes nothing; a private folder's table copied to a public Linear holds each cell as a link or
     as its text alone; a carried comment and a public view are written inline too; and through a
     private Linear back to a folder each is a relative path with the authored `#<slug>`.
149. A follow-up finishing a link in a copy to Linear, answered with its own URL autolinked under the
     issue's identifier, is not refused: the answer is written back with what the copy records, a word
     Linear linked as an address when first written ends a link to the heading, and a repeat writes
     nothing; a design document naming an issue by its URL beside its budget table lands the same way,
     and two naming each other by a bare path each land the other's address under its title; and an
     answer also holding a line a person added, or such a link under any other text, is refused as
     `stored-content-diverged`, naming it.
150. A `related` relation Linear adds between two tasks of one copy, whose sent bodies link one from
     the other on either end, is no change, so a repeat writes nothing; one between two tasks whose
     bodies do not link each other is still reported `updated`.
151. A plan copied from a folder that records no link into a Linear source declared private is
     found again while Linear's filtered and searched reads lag its writes: a document copied
     straight after its project resolves every budget link and its link to the other document, a
     repeat straight after and one after the lag has passed write nothing, a repeat on a host
     holding nothing of the first creates nothing, each create lands under the id its origin's
     create key derives, and a create whose id holds its counterpart is refused naming it,
     creating nothing; a counterpart deleted on Linear is created again under its own id and one
     trashed under the next, one plan copied to two Linear destinations lands once in each, and
     a copy out of a folder declared private into a Linear source that is not sends no id derived
     from it and leaves nothing there naming it.
152. A template's `object` or `list` variable declaring a `schema` holds its answer to it through
     `template render` and the create and render verbs of a task, a project and a document: a
     conforming answer renders, a violating one is refused exit `2` naming the variable and the
     JSON pointer of the first violation, writing nothing — a refused render leaves the stored
     content and answers as they were — and a template declaring none renders as before.
153. An attestation recorded on a task, a project and a document — a folder of Markdown, a GitHub
     board and a Linear workspace alike — checks `valid`; an edit of its body, title, a template
     answer, a dependency edge, its repositories or a caller key not excluded voids it as
     `content-moved`, an excluded key or a status change does not, another `--bar` answers
     `bar-moved`, and a project copied with its documents lands copies holding the source's
     records, each `valid` — a dependent task's too where its source is declared private and the
     copy records no origin naming it, its far end named through the private item's link to its
     copy, on a board, a folder, Linear and a board copied on from that board.
154. A project template declaring `members` creates the project and every member task, each from
     its own template — a loader document's included — with its answers stored, its provenance
     recorded and its `depends_on` as `blocks` edges; a member its schema refuses refuses the
     whole create naming it and writes nothing, `--dry-run` prints the plan and writes nothing,
     and a template with no `members` creates the project alone, as before.
155. A store configured as another orchestrator repository would configure it — three Linear team
     sources, none a default and no routes, `drafts` and `authoring` folders, and its own
     templates, personas and status vocabulary — runs a plan graph, attestations, a copy to one
     named team and a schema'd template through the binary.
156. `document attest` on the board copy of a private, screened 10-item plan's design document is
     one read and one screened write.

152. Every task write verb — `task update`, `priority set`, `content set`, `metadata set`,
     `status set`, `comment add`, `comment edit` and `task copy` — held by `--if-version` lands at
     the task's version and, after another writer moved it, is refused as `version-moved` naming
     the version it is at, writing nothing, on a folder, an in-memory source, a board and Linear,
     each hosted one with its cache on and off; two held writes racing at one version land
     exactly one, across processes on a folder and within one on an in-memory source.
153. `task priority set --when-priority` writes over a priority it names (`none` a task with
     none) and otherwise answers `held`; `task update --repository` replaces the repositories
     alone and `--no-repositories` clears them; each refused at a stale `--if-version`.
154. `task comments <SOURCE> --since` answers every newer and edited comment, oldest first, with
     `author_kind` `bot` and `person`, across pages of tasks and of comments, narrowed by
     `--metadata`, `--status` and `--item`, in exactly the contract's members; a comment read again
     from the watermark carries the same id and version, and one a board's search indexed late,
     inside its window, is read from the earlier read's watermark.
155. `task list --all` answers every item of a board over three pages long once, and a source
     repeating a cursor is refused; `task show --with-deps` answers the edges `task deps` does.
156. An orchestrator configured with three Linear team sources and no route, folders of its own
     named `drafts` and `authoring`, and its own personas, templates and status vocabulary drives
     every feature above through the binary against a named team.
157. Every item a copy writes is sized before the first write: a `task copy`, a `project copy`
     — `--documents` included — and a `document copy` dry run report each item's composed body
     size, and answer an item over a GitHub board's 65,536 characters `oversize` with that
     limit, one whose content fits and whose metadata slot and rewritten image links do not
     among them; each copy itself fails `oversize`, listing every such item, with no request
     that writes reaching the board — a valid task planned before the oversize one included —
     and nothing written at the source.
158. A public copy is put to the write policy as one batch: one `check_command` input whose
     `text`, `paths` and `metadata` are the multiset union of what its writes are each screened
     as, one `visibility_command` run per repository it names; a term planted in one task refuses
     the whole copy without printing it, an unavailable check writes nothing, and a task copied
     alone is a batch of one.
159. `project copy --documents` lands a plan's project, tasks and documents in one command, each
     document's references to the plan's tasks pointed at their copies; and a store configured
     by configuration alone — Linear team sources with no default and no route, folders of
     Markdown `drafts` and `authoring`, templates of its own — copies a plan to a named team,
     its dry run sizing every item, and lands every item there and nowhere else.
160. Over a folder of Markdown and an in-memory source, `task find` answers each of its queries
     with exactly its matches across pages and refuses an unnarrowed one naming its key; `task
     copy --if-version <ID>=<VERSION>`, `task comment add-many` and `task update-many` write
     every item but one another writer moved, answered `version-moved` with its version, one a
     priority guard `held` and one naming no task `error`, each update's fields landing all or
     none; and `task update --when-priority` writes every field only while the guard holds.
161. Over folders of Markdown and an in-memory source, `task parent set-many` writes a two-level
     chain `task relations` reads back from either end, re-parents and removes one edge alone,
     and refuses a cycle and a parent in another source for that edge while the rest is written;
     `task link add-many` and `remove-many` record a link at both ends — across two sources too —
     read with its type and direction, `exists` on a repeated add and `absent` on a second
     removal, its `## Links` section in the file and never in the content a read answers, a lost
     end read `missing` and restored by repeating the add; `task content set`, `task update` and
     a copy over a linked task keep its section, the copy its parent too; a copy of a linked
     child carries neither; and a task holding no relation is stored as before relations existed.
162. On a GitHub board under `sub_issues: parent` an issue with sub-issues is a task whose child
     `task relations` reports, written through `addSubIssue`, eight levels and a hundred children
     accepted and the next refused alone; a project write there is refused naming the setting,
     and a default board's plan and members read as before, members with no parent; two sources
     on one board with different `sub_issues` are refused at load naming both.
163. On a GitHub board and in Linear a mirrored link type is written as `addRelatesTo` or a
     `related` `issueRelationCreate` beside its metadata and removed from both, the native
     relation kept until the last mirrored link between a pair goes; an unmirrored type sends no
     native mutation; a three-level chain and both kinds of link read from either end in a fresh
     process; a version moved answers `version-moved`, an end made to fail `partial`, completed by
     repeating; a content set and an update of a linked task keep its section; on Linear a
     mirrored link is no `related` dependency and survives a `depends_on` rewrite; a native word
     that is not the destination's — `blocks`, `blocked-by`,
     `duplicate`, `similar` or unknown — is refused at load naming the source, type and word; and
     a task holding no relation is written byte for byte as before.
164. On a GitHub board a mirror batch of more than 30 links goes in documents of at most 30
     aliases, each aliased field charged to the pacing record, and a document answered 504 after
     landing part of its links answers each from a read-back, a repeat writing only what had not
     landed; on Linear a stored `## Links` section with `*` bullets and extra blank lines reads
     back without it. Both record one relation batch's cost as telemetry
     (`github-points-per-relation-batch`, `linear-requests-per-relation-batch`).
165. A task, a project and a document a `linear` source creates, updates, copies in and writes
     with a `Fields` section end in exactly the collapsed `+++ onetaskgraph metadata` block — after
     a `* `-bulleted `+++ Fields` section and the `` `onetaskgraph.fields` `` sentinel when one is
     configured — and the text a person sees with every collapsed node closed holds no metadata
     and no HTML comment; each legacy comment spelling reads as before, its first write sends one
     update writing the block and its repeat none; and a caller's own expandable block of any
     summary reads back as itself, one ending the content refused only when no metadata follows.
166. `sources migrate` rewrites each Linear item still in a legacy spelling with one update,
     reports what it left, fails an item Linear refuses with exit 1, rewrites nothing a second
     time and nothing under `--dry-run`; a folder of Markdown and a stdio peer declaring no
     migration are reported as holding nothing to migrate and are sent nothing.
167. A status write on a GitHub board — `task status set`, `task update`, `update-many`, a
     settlement through the linked engine, and a source with its cache on — leaves each issue
     open or closed as its status requires: an open issue under a terminal card is closed, a
     closed one whose target is an open column reopened, one closed as completed under a
     `Cancelled` card closed again as not planned, and a card already at its option sent no write.
168. A task listing naming every open category reads a GitHub board through its own `is:open`
     item filter alone and answers exactly what the whole board's walk answers filtered in
     process — drafts, an unmapped option and open issues under terminal cards included — with
     no page of the unfiltered board and no issue search; its cost is
     `github-open-board-list-requests`.
169. `sources quota` answers every resource a board's `GET /rate_limit` returns, asked afresh
     with its cache on; a Linear source's last response's headers, nothing in a fresh process;
     nothing for a folder of Markdown or a stdio peer not declaring `quota`, which is never sent
     it; and a declaring peer's readings; `Engine::quota` answers the same.
170. A task closed as a duplicate — `task status set … cancelled --duplicate-of`, `task update
     --duplicate-of`, an `update-many` entry — reads `cancelled` with its `duplicate` link at both
     ends: on a board through one `closeIssue` as `DUPLICATE` naming the survivor, on Linear
     through its duplicate relation; another status, a survivor in another backend, the task
     itself and a stdio peer not declaring `duplicate_closes` are refused, writing nothing.
171. A caller's request gate (`Engine::with_request_gate`) is asked before every request a
     board, a Linear source, a folder's record write and a stdio peer's method send, and told
     each response's own readings, two windows of one resource apart; a wait holds only its
     source, on the simulated clock; a refusal stops the call, every later item answering it,
     and a second call of those items lands them without writing any twice.
172. A board project copied back into a folder of Markdown — `--update-fields status --metadata
     KEY=null`, the board's cache warmed by the copy that put it there and cold — writes the
     moved statuses, removes the key, keeps every edge and link, and reads no task on its own:
     every request but the members listing's pages is the same at 3 tasks and at 27.
173. A task at the name its source's `status_mapping.in-review` gives it reads `in-review` in
     `task show` and `task list --status in-review`, and `task status set <ID> in-review` writes
     that name, on a GitHub board and in Linear; a source mapping none reads the same item
     `unknown` and refuses the write naming `status_mapping.in-review.task`, sending no mutation;
     a folder of Markdown reads `in-review` and `in review` and writes `in-review`; and a
     delivered task follows a deliverer into `in-review`, or into `in-progress` where its own
     source has no name for it, with no refused write.
174. A `task find` search naming a `limit` answers exactly the first `limit` matches its
     unlimited answer lists, in order, `complete: true` and `limited: true` when the source
     offered more, and every match `limited: false` when it ran out first — over a folder of
     Markdown, an in-memory source, an in-memory source over the stdio protocol whose status the
     engine applies, and a GitHub board whose status the source applies — each page asking no
     more rows than the hits it still lacks and none asked once it holds them, one limited to 21
     of a term matching 1,000 issues leaving its neighbours' answers as they were; a `limit` of
     `0` is refused naming its key, reading nothing; an answer without `limited` reads `false`.

175. A batched `task find` of a ten-draft prepare's 77 searches and 10 origin lookups on a GitHub
     board of 2,138 issues answers each search exactly the board's matches in its order up to its
     limit, each task whole as a listing reads it, `limited` exactly when more matched; each page
     asks no more rows than its search lacks nor than 100, nothing once it holds its limit or has
     ended, a text asked twice is sent once, and each hit is read whole in one detail slot.
176. A routed task copy to a public board files each task under its project's counterpart on the
     board it lands on — a private board's made once, as private as its task, recorded on the
     source project's links and found again by the next copy — and a copy holding a refused or
     unplaceable task is refused whole, making no counterpart.
177. `Engine::screen` places each planned task and comment as its write would and judges it as its
     write's own sanitisation does, after the copy's link rewriting, naming the surface and the
     declared terms, sending no board a request for a write whose body names no record; the
     real copies and comment writes then agree with every verdict.
178. `task list --projected` and `task comments --since --projected` keep exactly the tasks whose
     projected board field holds the value now — a field a person edited to it or away from it,
     another case, an item the board's field index left out and a closed one — answering each
     task's `projected` values, a shortened one included, and each commented task once under
     `tasks`, with no `updated:` board filter and no item read after the listing; a folder of
     Markdown, projecting nothing, holds the same match to its stored metadata.
179. `document approval snapshot` answers a document's key and writes nothing; `record` under
     that key writes the kind's attestation — `by` the actor, its note both identities as JSON —
     which checks `valid`, and under a key the content or the bar has moved past answers the
     current key, writing nothing; `undo` removes the record its key made, repeatably and
     whatever the document and the bar have become, refuses a record another key made, and
     leaves every other kind and metadata key — in a folder of Markdown, the request on standard
     input or from `--input`.
180. A file edited while an approval's write is admitted is refused `approval-moved`, writing
     nothing and approving nothing; an older key never undoes a newer approval, nor any key a
     stored record that does not read as one; and a request that is not one, a key of another
     form, a `--label` that is not one line, a source with no write side or no documents and an
     unknown document each exit non-zero answering no approval. The README's three examples are
     what the binary answers, reads and records for the document they name, and its approval
     comment is what the store renders for the record it carries.
181. A second approval of one file — a newer record, and an undo against one both ways round —
     started after the first's last read and before its write waits for it and is decided on
     what it left, and an ordinary document write made at that same moment waits for the
     approval's write and lands beside it.
182. On a GitHub board a record adds one comment to the document, and in Linear, which
     refuses every new thread on a document, one to the document's project under a line
     naming and linking the document: the approval's one line outside its collapsed block —
     `<details>` and Linear's `+++` section — names the `--label`, the approver by name and the time; it checks `valid`, `void` `bar-moved` against
     another bar and `content-moved` after an edit; a stale key answers the current key, leaving
     no approval; approving again adds another comment and the newest counts, also where an older
     one would check valid; an undo deletes every one of the kind and checks `absent`,
     and a second undo writes nothing; the document's body and metadata, every other comment and
     every other kind stand through every verb. The same block in another author's comment is
     ignored; one past the first page of more than 100 comments
     is read and deleted. In Linear, two documents approved in one project and a person's
     comment there are each left alone by the other's verbs; a renamed document keeps its
     comments; one moved to another project reads `absent` until recorded again; one in no
     project is refused, writing nothing; and a comment an earlier release left on the document
     counts until a newer one does and is deleted with it. A source hosted over the stdio plugin protocol is refused
     `approval-unconditional`, its file byte for byte.
183. A caller's request gate is handed one `RequestReport` for every HTTP request a GitHub board
     sends — GraphQL, the quota read, the repository-visibility read and each attachment stage —
     in the order sent, each retry as the next `attempt`, after that response's readings and
     cost and before its end, whether it was answered, rate-limited, refused, closed unanswered
     or cut short after its headers, and none for a request its admission refused; no report
     holds the credential, a title, a body or an image's bytes; and with no gate, or one that
     keeps no reports, the board receives the same requests.
184. A GitHub board's request after a pause longer than `IDLE_CONNECTION_BOUND`, the calling
     thread parked and its runtime not driven, is answered on a connection opened after the
     pause — a read, a mutation and an attachment read alike — and a mutation or an upload
     whose connection closes unanswered, or whose answer is cut short, is sent exactly once and
     fails naming the operation, that the write's outcome is unknown, and the idle time.
185. Every HTTP request a GitHub board is sent — each page, retry, followed redirect, unanswered
     request, visibility check and quota read — is one record in the usage store under the
     configured token's fingerprint, its source and its verb, saying the status, outcome, cost and
     window its own answer gave; the same operations send the same requests with recording on and
     off (`board-recording-added-requests`), and nothing is written with it off. The binary names
     the verb a person typed, a board behind the stdio protocol records beside it, and a spawned
     plugin is given where to record and no credential.
186. A copy of a task, project or document holding a valid review and a titled link — inline or
     reference-style — into a Linear source, in process or over the stdio protocol, a dry run's
     included, is refused `link-titles-dropped` naming each item and link, writing nothing; with
     the title removed it copies, its review void at both ends until it is reviewed again; and one
     with no review, one into a source that keeps titles or a stdio plugin declaring nothing, and
     `--update-fields status` over a counterpart copy as before.
187. `document list` and `project list` naming no project answer, on a GitHub board of more than
     1,000 issues, the very items and fields a read of the whole board does — a draft recorded as a
     document, one whose body GitHub's search left out, one added a moment ago that no index has, and
     one the board's own items are behind on among them, whatever a document's title — in one order a
     page at a time, sending no page of the board or of its whole issue search, and reading the
     board only where it counts an issue more than the search does; a text more than 1,000 issues hold is answered
     whole; and a list GitHub cannot give whole is refused saying it would be incomplete.
     `github-unscoped-list-seconds` holds the slower of the two, each request charged its recorded
     latency once, and a kind of request with none recorded fails the journey naming it.
188. A first copy of a plan whose tasks each name a repository of their own files each in its own,
     asking the board for every repository in one request; one GitHub does not know refuses the copy
     as it refuses that task alone, leaving nothing on the board.
189. With a Linear source's cache on, `task find` and `task show-many` are batched as they are with
     it off, at most 50 reads to a request: each search answers as it does alone, one Linear refuses
     ends alone, searches it would be sent alike are sent once, and the cache afterwards holds what
     single reads leave.
190. On a fresh engine that has listed nothing, `Engine::task_details` answers each ticket's
     projected board fields as a narrowed listing does, a person's later edit of one included, and
     `TaskSource::projected_fields` then answers the same, the board having been sent only reads of
     the tickets asked for — with the cache off, on, and filled by an earlier process before the
     edit; a Linear source, projecting onto no field, has none to answer.
191. An issue of a GitHub board, or of a Linear source with `plans: issue`, is a document exactly
     when its metadata records `onetaskgraph.title_template`, whatever its title: a plan copied
     with documents titled through four templates — none, two labels and text on both sides — is
     listed by a process holding no template under each document's own title and found by origin,
     its tasks may be titled as any document, a template changed at the origin and a title a
     person changed are written back on the same issue, and `github-plan-document-read-requests`
     and `linear-plan-document-read-requests` hold the listing and the look-up.
192. `sources migrate --document-title` over a tracker as 0.22.0 leaves it names each fitting
     issue under `--dry-run` and writes nothing, then records that one key on each, open or
     closed, its title, text, reviews and approvals standing; leaves an `--except` and every
     non-fitting item; repeats with no write; reports a refused item and records the rest; and
     refuses a template with no text of its own before any read, and on a public source one the
     write policy refuses before anything is sent, never printing it. A copy of a document whose
     issue is unrecorded is refused naming it and the command, `--recreate` or not.
193. A template's `title_template` is stored by `document create` and `document render`, the
     nearest declaration of a chain winning, one declaring none leaving the document's own, and no
     task keeping it; each form outside its grammar is refused naming the key and the rule — in
     front matter, on a hosted write before anything is sent, and on a read.
194. A plan on a GitHub board — `read_project`, and `project attestation check-all`, over 20 tasks
     and a design — is one light request while nothing moved since this host held it, and after any
     one change somebody else makes — a title, a body, one in the second it was read, a dependency,
     a status, a board field, an option or a label renamed, the description, the design, its title
     or its image, a task added or removed, an approval added or withdrawn — is what the separate
     reads and single checks say with nothing held; a plan held unreadably, torn or by another
     release is read whole; `held_project` is the last whole reading with every approval recorded or
     undone here since, asking nothing; `cache clear` leaves none of it; and a folder of Markdown and
     Linear answer the same calls, a task a private source could not be asked about named.
195. `document approval record` on a board, under a key this host holds, is the one update that adds
     the comment, screened first; a body or a title changed before it lands has the comment taken
     back and the current key answered; a body edited within the minute has that update answer the
     document itself; a refused update is not recorded; one whose answer never arrived leaves a
     whole approval, and approving again succeeds; with nothing held the document is read first; and
     `snapshot` leaves the plan held, `--content-digest` making the same key with no request.

## The public boundary

Classification, a source's declared `visibility`, classification routes and `write_policy`
are the store's; which repositories are public and whether text names a private one are the
caller's policy, never this repository's. `crates/onetaskgraph-core/src/engine/boundary.rs` is
the one seam every write passes, before its first mutation, and README's "The public boundary"
is where its activation rule is stated for a user — **an inactive store consults no repository
visibility**, which is what keeps every request sequence and budget above unchanged until a
store opts in.

A sweep's `requests.total` is the source's own request count. Its `page_operations`,
`detail_operations` and `rewrite_operations` count engine operations, not a partition of
HTTP requests. The page bound is on engine-held work: provider-owned per-command read
caches may retain records until command end; releasing them per page needs its own source
seam and request-budget verification. GitHub may prefetch its HTTP pages before returning
the first caller page; the ordering guarantee is over the engine's source-API pages.
Sweep coverage is every record kind a source stores — tasks with their comments, projects and
documents — and `coverage.kinds` says how each was reached (`read`, `searched`, `unsupported`
where the source holds none, `uncovered`). A project or document is rewritten only while a read
just before its write finds it as the sweep read it; otherwise it is a `conflict`. On a GitHub
board a project or document search reuses the task search's pages for the same term, and a
whole listing reuses the board walk the complete task listing already made, so neither budget
moves.

- **No production dependency on onevcs.** The command adapter speaks onevcs's versioned
  boundary schema, pinned at `engine/boundary/onevcs-boundary-schema-v4.json`; the release the
  journeys drive is pinned once, as `ONEVCS_CLI` in `crates/onetaskgraph-e2e-support/src/onevcs.rs`,
  and provided by `uv`. Moving it means re-pinning that schema, which the reconciliation journey
  refuses to let drift.
- **A task owns its classification; projections are the copy domain's.** A task is classified
  by its own declaration and repositories, never its project (`boundary.rs`); the
  `onetaskgraph.public_projections` map has one definition, `PublicProjections` in
  `engine/copy/projections.rs`, published as a schema root both SDKs generate from.
- **Replacement is the policy's, and what is written is what it passed.** `WritePolicy` gains
  `sanitize_public_write` and `declared_terms` with default bodies (Contract 5): the default makes
  one `check_public_write` over every entry and every locator and rewrites nothing. Every screened
  write is one sanitisation in place of the check; `Rewrite` (in `boundary.rs`) maps each value the
  answer changed and each write site applies it — a value the store sends that is not in the
  exposure is a term let through, so a new field a write carries goes into `Exposure` first,
  rewritable or `fixed`. The shapes are the `privateterms` crate's, which turns on `serde_json`'s
  and `schemars`' `preserve_order` for the whole workspace — the reason the bundle's key order
  and `serde_json::Value`'s size moved with it. The store never matches a term itself. A narrow
  write to a task screens what it writes and costs the source what it costs with no rewriting
  policy; a term already stored is `sources sanitize`'s (`engine/sweep.rs`). Opted in by
  `write_policy.sanitize_stored_on_write`, or asked by `--sanitize-dry-run`, it is screened with
  the task and its comments as stored, and what that call rewrites of them is written back first
  (`admit_whole_task`), as a sweep does per item. Neither has a backend
  precondition: "conditional on the version" is a read immediately before the write, as
  `set_document_metadata_at` already does. An edit between that final read and the write can
  still be overwritten; the guard is not an atomic compare-and-set.
- **Destination reality is the plugin's own read** (`TaskSource::visibility`), never the
  policy's. A GitHub source reads each destination — the board, each repository — once per
  copy, before its first write, held by the engine's `hold_visibility` for that one operation
  and dropped at its end, so a long-lived caller reads afresh at each copy; the
  `visibility-reads-per-destination` budget holds one copy to one read of any destination. On a
  source declared private (`TaskSource::declare_visibility`) an item's one named repository
  places its issue only when it reads private — `creation_rule` in the GitHub plugin is the one
  function the create, the write-time read and `creation_repository` share. A Linear source is
  verified once per instance, by the manager's ruling, because a Linear workspace cannot become
  readable by anybody but its members.

## What a copied body's references are pointed at

<!-- llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] Held by the journeys numbered 37 and 133 to 137 below, which the sentences here summarise rather than restate; the section forms themselves are stated once, in `section_links` and README "Section links". -->
Every body a copy writes is rewritten — a task's, a project's and a document's `content`, and
each comment a `--comments` copy carries — together with the `body_digest` of its
`onetaskgraph.template` entry when the rewrite changed a rendering that still matched it, so
that entry stays true of what landed (the stored answers and `answers_digest` still name the
pre-copy locations, so the copy is not a fresh rendering of them). A public view has only its
links to its own headings and to other views of its destination rewritten; any other link to a
record is its text alone, or the copy is refused.
<!-- llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate] -->
A reference is a literal
occurrence in it of the exact location string a source reports for a related record — the
`String` inside `Location::Path` or `Location::Url` — or, read in a folder of Markdown, a
Markdown link to a path relative to the body's own file that resolves to one; and it becomes the
location string the *destination* reports for that record's counterpart. A reference-style link bound for
Linear, which keeps none, is first written inline (`section_links::inline_reference_links`), so it
is then read as an inline link is. A reference may carry
a fragment — a `#` straight after the location, as in `[budgets](<location>#budgets)`. **A
fragment naming a heading is a section link, and is written in the destination's own section
form**: one `SectionForm` entry per destination kind in `onetaskgraph-core`'s `section_links`
decides every spelling, every parse back of a tracker's own form, and GitHub's anchor markup,
which the engine hands the GitHub plugin through `TaskSource::attach_body_markup` because no
plugin may depend on the engine. A heading travels as its text and its position among headings
of that text, never as a slug. Linear's form names the id its editor stored the heading under,
read off each write's own answer through `TaskSource::stored_headings`; so a copy writes each
record a body links to before the body, and finishes a link it still cannot address in the
follow-up it already sends or in one update its report counts. A fragment naming no heading —
or bound for a destination kind with no form, a stdio plugin among them — is carried through
the rewrite unchanged, appended to the destination's location;
a location followed directly by any other character that can continue a path or a link, a
full stop included, is still not recognised at all. Both ends come from the plugins'
own reported `Location`; nothing composes an address from a name, an id or a root. It is
deliberately not a Markdown-link parser: the artifact this exists for holds bare absolute
paths inside backticks in a table cell, which `[text](target)` matching would have left
exactly as it found them. A body bound for a destination declared private also reads a relative
path written alone, a reference-style definition's included, exactly as it reads an inline link;
so does one bound for any other destination while private sources are configured, because the
screen must either carry it or remove it. With no source declared private such a path is left as
it is, so an inactive store's requests stay what they were.

The referent set is the document's **own project** — that project's record, the tasks filed
under it, and the other documents filed under it — so a reference to a record in another
project is never recognised at all and cannot appear in the unresolved figure either.
Widening it would need the unbounded destination walk this design refuses.

**Two keys, one recorded hop of ancestry on each side.** A destination record is a
referent's counterpart when its `onetaskgraph.origin` equals either the referent's own
qualified source id or the origin the referent itself records. So a single hop resolves,
and a one-level fan-out resolves — a record copied from one store into two, with the
document arriving by one route and naming records that arrived by the other. **A chain of
two or more hops does not, permanently**, because only one origin is ever recorded and
every hop overwrites it. Chasing the chain further would need the intermediate stores
configured and reachable, which would put a third party's availability inside a copy; a
durable lineage id would identify only records written after it landed. One now exists for
attestations alone — `onetaskgraph.lineage` (`GlobalId::LINEAGE_KEY`), the chain's root, which
names a dependency's far end in one read of it — and this resolution does not read it.

**A recorded location answers before either key, and only beside its link.** A referent whose
`onetaskgraph.copy_locations` entry names exactly the record its `onetaskgraph.copies` link names
at the destination is pointed at that entry's location and the destination is not read for it;
any other referent is resolved as below. The entry is written by a copy that knows the location
without asking (the counterpart's read, or `TaskSource::written_location` after a create), so a
plan copy's document copy reads none of the plan's tasks. A document whose counterpart already
sits under the project its project's link names is taken as filed there without that project
being read; a document a person moved elsewhere fails that test and is put back as before.

**Where the correspondence is not confident, no record is chosen and the text is left
byte-for-byte.** Two triggers: more than one destination record matching a referent's two
keys, and two referents reporting the same source location string. That is a **stricter
discipline than `Engine::scan`**, which takes the first hit and stops and must go on doing
so — it chooses the copy's own target, where a caller named the item, while this edits the
content of somebody's document, where a wrong answer is silent corruption of prose a person
will act on. The two lookups are meant to disagree on a destination holding duplicates.

`CopyReport` carries three figures over the whole invocation — rewritten, unresolved, and
how many of those were ambiguous. The human rendering prints all three in one line however
they read, because a reader there needs to be told the copy looked. The machine output
**omits a figure of zero** rather than writing a nought, so what a task or a project copy
emits is byte-for-byte the document it emitted before these figures existed; absence reads
back as zero, which is what `#[schemars(!skip_serializing_if)]` is for — it keeps the
`"default": 0` the skip would otherwise strip from the emitted schema, without which both
SDKs would model an absent figure as null instead of nought. They are three flat fields
rather than one nested object because schemars writes a non-required model-typed field's
whole default into the emitted schema and the Python generator renders that as a dict
literal `ty` refuses. The destination is walked for counterparts **once per copy
invocation**, and a copy whose documents hold no candidate reference makes no such walk at
all.

## The README's captures

Every image in the README is a rendering of this CLI's real output, produced by
`scripts/screenshots.sh` against the curated fixture in `screenshots/`, hashed, and refused
by the visual docs steps of `ci.yml`'s `lint` job the moment its bytes stop matching the
committed baseline at `shots/baseline/<arch>.json`; `.github/workflows/visual-docs.yml`
publishes the canonical gallery on a push to main, deletes a closed pull request's preview and
prunes the gallery's history. So a hand-written transcript is a second
statement of the surface and a hash-gated capture is not: the binary stays the one source
and the baseline is the drift gate.

**It is informational and outside every Nx gate.** No Nx target captures, and `just check`
and `just gate` cannot reach the capture; in CI it is steps of `lint` beside the gate rather
than part of it. Contributors capture and review changes manually with `just screenshots` and
`just screenshots-bless`. Pushes neither capture nor refresh baselines or galleries.
The capture drives `local-md` and `in-memory` only: no credential or socket.

## The budget report job

`ci.yml`'s `budgets` job is the released `onebudgetspec-github-action` alone, after the other jobs
however they ended, on every pull request and push to main; `.github/reporting` holds its budget
and `report-job:test`, the journeys that drive it. **A pull request's rows are saved results.** Each
`budgets` target `test-linux` runs passes `--save-results target/budget-results/<project>-budget-results.json`
(the name is what `.github/nx-policy` holds a cached output to) and declares it in its Nx `outputs`
where it is cached; `test-linux` uploads the directory as `budget-check-results-test-linux`, with
the release-only `just pool-maintenance-budget` it runs after its tests among them. The other
platforms run the same targets and upload nothing, so each figure stays a Linux figure.
`onetaskgraph-ci-check-time` and `onetaskgraph-ci-job-count` read the pull request's own run through
the figures script. **A push to main runs no test job:** each row takes the merged pull request's
figure, so a pull request's value and its baseline are one measurement.

**The job names the action by its moving `v1` tag, and each push to main has a concurrency group of
its own.** Each push saves the base history in the artifact `budget-history-rolling`: an entry of
every commit since the newest checkpoint, and, every 20 commits, a checkpoint `budget-history.json`
of up to 200. A group by branch would let a waiting push be replaced and lose its result, so the job
groups by pull request number or commit, and `ci.yml` has no workflow-level group, which would also
serialise the live suites. `.github/tests/ci-events.test.mjs` holds both. `.github/reporting/action-v1.yml`
is the copy of the action's definition the tests read; when `v1` moves to a release that changes it,
`report-job:release-copy` fails and prints the command that refreshes it. That target is uncached and
`report-job:test` depends on it, so a cached pass of the journeys never hides a moved tag.

**A budget labelled `not-measured-on-pr` has no row and runs no command here, and one line counts
them.** A pull request can neither measure nor move it, and its check elsewhere is unchanged: the
release tail, `just gate`, `budgets-host`. Put the label on a budget only once no CI job runs it. A
row with nothing saved reads `no saved result was found on this run`, naming no cause, because the job
cannot tell a target this change did not select from a result that was lost. So **a budget that needs
saved telemetry names that record in its command** (last argument, which the libtest filter or script
ignores): without a result the row then reads unavailable instead of a build starting on the runner or
the job going red. `enforcement-exclude-labels` still lists `release-tail`, so the CI-time pair and
`onetaskgraph-cache-headroom` report and enforce nothing here. The headroom command runs in this job
and **holds a figure at a fixed cost**: the workflow token's read of `actions/cache/storage-limit`
answers 403 and falls back to the documented 10 GiB, and the rest is eight reads whatever the cache
count — GitHub's `actions/cache/usage` total, one page per named Rust family (figure 0 once a family's
`total_count` passes two), one of the results and one of the 100 largest. It never pages the whole
listing, which once cost 644 requests and about 210 s at 5,620 caches and refused every pull request.
The usage total can lag the listing by a few hundred MB (506 MB measured on 2026-12-09 during
deletions), which a report-only figure accepts. The report journey's double serves no cache endpoint,
so there the row reads unavailable naming the refused read. `onetaskgraph-ci-check-time` carries `report-only` as well, and
`report-job:test` proves its figure and adverse flag; removing that label enforces it only where
`release-tail` is not excluded too.

## Recorded decisions

- **`SCHEMA_BUNDLE_VERSION` tracks the emitted document, not the set of root names.** A
  property added to an existing root is a new field in both SDKs' generated models exactly
  as a new root is a new model, so it moves the version. The golden that holds it to that is
  `PUBLISHED_BUNDLES` in `crates/onetaskgraph-core/tests/engine.rs`, which from version 10
  records every root beside a digest of the schema it emitted rather than its name alone —
  under the name-only rows a changed root was invisible, and `CopyReport` gaining three
  properties is the change that proved it. The table is append-only, its rows are the
  versions in order, no two rows may publish the same shape, and a row at or past version 10
  may not fall back to names. When the emitted document disagrees with it the test prints
  the row to paste. The cost is stated rather than discovered: a schemars upgrade that
  rewords one generated keyword moves a digest and demands a bump, which is the correct
  answer — the document really did change and both SDKs really are regenerated from it.
- **The SDKs drive the real binary as a subprocess.** They do not reimplement the engine
  and do not link it. One implementation of the query semantics means the CLI, a script
  and a TypeScript application cannot answer the same question differently — which is the
  whole reason this repository exists. The cost is a process spawn per call.
- **The stdio plugin protocol is the named upgrade path.** If a longer-lived session is
  ever wanted — to amortise the spawn, or to hold a connection open — the answer is the
  JSON-over-stdio seam the contract is already shaped for (`SourceError` carries owned data
  only for exactly this reason), not an in-process binding that would fork the engine.

## Commits, releases, and merging

- **A job handed a token of the account runs onevcs's `github-usage` action first** when its
  steps ask GitHub through `gh`, `onevcs` or `onetaskgraph`, so what it spends stays with the
  job; `.github/policy/tests/usage-action.test.mjs` holds the placement and lists the jobs whose
  only GitHub caller the action records nothing of.
- **Squash-merge only, via pull request, with auto-merge.** One PR is one commit whose
  subject is the PR title and whose body is the PR description. Queue it with
  `gh pr merge --auto --squash`.
- **Auto-merge proceeds on a required check that concludes success — and on any conclusion
  the required check accepts *in place of* success, which is the same hole under a gentler
  name.** `neutral` and `skipped` read as "did not run" and satisfy branch protection
  anyway. Everything about how a signal that never ran must conclude rests on this, and so
  does why an advisory check cannot substitute for a required one: a query GitHub refuses
  outright reached the default branch because auto-merge waited only on the required set
  while the advisory lane that caught it sat red.
- **Five required checks — `lint`, `test-linux`, `test-windows`, `test-macos` and `budgets`,
  the five jobs of `.github/workflows/ci.yml` — and they are the only thing that can refuse a
  merge here; `.github/governance.json` declares them, and `budgets` is added to branch protection
  only after it lands.** A pull request's last commit runs exactly those five and nothing else (`lint`
  carries the PR title, llmlint, notignored's comment, the supply chain and the visual docs
  capture as steps, and Linux's distribution journey as a phase), `lint` and `budgets` held to `timeout-minutes: 30` and the three test jobs to 40, by the
  user's decision of 2026-10-31, because passing runs reached 29.8 minutes. Re-apply or verify the whole
  arrangement with the create-repo skill's `setup_github_governance.py`, which is its source
  of truth. Two values in it are load-bearing rather than conventional: **zero required
  approvals**, because nobody reviews these pull requests and any other value makes
  auto-merge wait forever; and **`strict: false`** — branches need not be up to date with main
  before they merge, by the user's decision of 2026-10-18. **That is a trade, accepted:**
  two pull requests each green against an older main can merge into a main neither was tested
  as, and no workflow re-runs the tests on a push to main. What catches a merge that breaks
  the build is the Rust cache warmer (`.github/workflows/rust-cache-warm.yml`), whose job
  builds main on every push and fails when it does not build; a test that only fails on the
  combination is caught by the next pull request's own checks. Adding a required check costs a
  change in the orchestration repository too, which checks its inventory of this merge path
  against GitHub on every gate run. `.github/tests/ci-events.test.mjs` holds which jobs run:
  a pull request's five, and on a push to main release-plz, `budgets` alone from `ci.yml`, the
  warmer and the canonical gallery, which skips the release commit.
- **Only main saves Rust build caches, and results survive by room, not by cleanup.** GitHub
  removes whatever was read longest ago once a save finds the listing over 10 GiB, and results
  take about 3 MB, so a run's saves are what push them out. So `rust-cache-warm.yml` is the saver
  pull requests restore from and `release-plz` saves its own family on main; every Rust step of
  `ci.yml` and `release.yml` has `cache-save-if: false`, and `lint` restores `test-linux`'s family,
  whose warm leg builds `lint`'s compile lines too. Each warm leg's last ordinary step deletes its
  family's superseded copies (`scripts/actions-cache-prune.mjs`, a create-repo copy), which runs
  before that leg's save, so a family holds at most two copies. That job holds `actions: write`
  while building merged source: only that step is handed the token explicitly, but a setup action's
  own default input can read it, so this narrows the risk and does not close it. A fork's run
  writes no cache. `.github/policy/tests/rust-cache-warm.test.mjs` holds all of it, and
  `onetaskgraph-cache-headroom` shows the room going while it is still cheap to fix.
- **A crate's tasks read their Cargo closure, not every Cargo file.** A merge that moved a global
  input moved every proven hash, and the release pull request re-ran them. `nx.json`'s `default`
  names `cargoInputs`, empty there; each crate declares it as `scripts/nx-cargo-closure.mjs` over
  itself (an e2e suite over itself and the binary it spawns), so a lock entry or an e2e suite's
  manifest moves only the tasks whose dependency closure reaches it, and what is not Rust reads
  none. `workspace` keeps the whole digest, because its guards read every manifest; the targets
  spelling `--ecosystem cargo --keep-version` read versions on purpose and stay whole too.
  `.github/nx-policy/tests/nx-hashes.test.mjs` proves both directions against real Nx and cargo.
- **Nx results persist through the shared remote cache.** Check-tool versions come from
  `.tool-versions` through `scripts/ci-tool-pins.sh` before
  installation; every cached target hashes that file. Existing ecosystem locks and the
  Rust toolchain remain the version sources for their own tools. Each CI job runs the copied
  `nx-remote-cache.mjs` trust, readiness and report steps around its existing Nx work;
  `.nx/cache` has no Actions-cache entry. Fork and Dependabot pull requests are read-only.
  The existing release-plz job promotes trusted PR reports into the base scope before
  release operations; a promotion failure never blocks release-plz. A `cache-promote/**`
  push can promote without releasing, and every release operation requires a push to main.
  `.github/cache-policy` owns the Linux cache journeys: real Nx and the pinned sidecar,
  GitHub doubled at HTTP. `scripts/scratch-clone.sh` gives every shell guard clone a
  private `RUNNER_TEMP` and removes inherited remote-cache credentials. Node fixture harnesses
  load `.github/test-setup.mjs` first, which clears inherited recording and cache authority
  before any helper loads. Shell/Python guard targets use the same entry contract. Cache
  journeys supply their own recording tree and sidecar explicitly; the entry regression
  rejects a missing setup import or runner environment setting. Real outer/nested-Nx
  regressions audit these test tiers so fixture rows cannot enter the job's report.
  Shared script copies stay byte-identical to their upstream pins.
  `biome.json` excludes exactly the two upstream-owned JavaScript copies; the comment and
  exact-path digest map in `.github/cache-policy/tests/cache.test.mjs` hold their byte identity.
  It also excludes the captured Linear fixtures in `crates/onetaskgraph-e2e-support/fixtures/expandable_blocks/`,
  which their README holds byte for byte. `workspace:format-check` keys on every file type biome
  reads under the paths it formats: with only `project.json` files in its key it replayed a pass
  over those fixtures until a cache miss turned main's lint red.
  `.github/nx-policy` owns the cached platform/output checks and the uncached real-Nx hash
  matrix over the workspace input contracts and a fixed git baseline. Semantic manifest inputs
  use `nx-version-free-inputs.mjs`; format checks and linters that read their text retain raw
  inputs and re-run on a release. The workspace guard also retains raw Bun locks: its version
  reader matches their lines as text. SDK/e2e version-reading tests keep the version in their hashes.
- **Bump policy (pre-1.0):** `feat` → minor; `feat!` / `BREAKING CHANGE` → minor (a
  breaking change before 1.0 is *not* a major); `fix` / `perf` / `refactor` / `build` →
  patch; `chore` / `docs` / `ci` / `test` / `style` → no release. Post-1.0 a breaking
  change becomes a major. The PR title is what the release tool parses, which is why the
  required `lint` job checks it.
- **Release driver: `release-plz`,** in its release-PR shape: the bot accumulates
  unreleased commits into a PR, merging it cuts the release, and the tag fires build and
  publish. It must authenticate with `RELEASE_PLZ_TOKEN` — a tag pushed by the default
  `GITHUB_TOKEN` fires no workflow, so the release would silently ship nothing.
  `.github/workflows/release-plz.yml` is one job, `release-plz`, whose `guard` step
  is the guard that was a job of its own: without both `RELEASE_PLZ_TOKEN` and
  `CARGO_REGISTRY_TOKEN` every later step is skipped. **The release PR merges itself**:
  its last step, `scripts/enable-release-automerge.py`, asks GitHub's
  `enablePullRequestAutoMerge` to squash-merge the newest open `release-plz-` pull request
  of this repository — never a fork's, never another branch, and never a direct merge — so
  it lands once its required checks pass, and a refusal fails the step visibly.
  `.github/tests/release-plz.test.mjs` drives the guard's four cases, that step against a
  GitHub double, and the release and preparation steps over a scratch repository with the
  real pinned release-plz. What GitHub answers those calls and the release's asset uploads
  with is pinned, with its provenance, in `config/github-interfaces.toml`, and
  `.github/tests/github-interfaces.test.mjs` holds both scripts and the double to it.
- **A release is six CD jobs, and each platform publishes its own artifacts.**
  `release-plz` cuts the tag and the GitHub Release; `.github/workflows/release.yml` then
  runs `build-linux` (x86_64 Linux), `build-linux-arm64` (arm64 Linux, native on GitHub's
  hosted `ubuntu-24.04-arm` runner), `build-macos` (Apple Silicon) and `build-windows`
  (x86_64 Windows) side by side, and `publish` after all four, each inside 30 minutes.
  Every step of them but `publish`'s release tail is one phase of one justfile recipe —
  `release-linux`, `release-linux-arm64`, `release-macos`, `release-windows`,
  `release-publish`, all `scripts/release_cd.py` — so nothing a release does is YAML only a
  release could run; the tail's two steps are run as written by
  `.github/policy/tests/release-tail.test.mjs`. A build job builds each of its
  targets once with maturin, packages the archive and the npm platform package from that one
  binary, installs and runs those exact files, publishes them (the archive to the GitHub
  Release, the package to npm), and installs each back out of its registry on its own OS and
  runs it. `publish` first confirms every registry
  serves every platform, then builds and publishes what is the same everywhere — the
  crates, the npm launcher and the TypeScript SDK, which it builds before publishing so the
  package carries `dist/` — and confirms each resolves. **Nothing is published to PyPI**: the
  command's project there reached its size limit, and the Python SDK pins that command. The
  wheel maturin builds is where the binary is taken from, is never published, and has its tag
  checked because the tag states the oldest glibc or macOS that binary runs on. No CD job
  re-runs the checks CI already ran. **A failed build job leaves the other platforms'
  artifacts published and the platform-independent ones unpublished until it is re-run**,
  and every publication skips what a registry already holds, so the re-run sends only
  what is missing. The platforms are `PLATFORM_TARGETS` in `scripts/release_products.py`,
  with the wheel tag each must carry: **Intel macOS is no longer released**, and the
  installer and the npm launcher refuse it by name, pointing at `cargo install onetaskgraph`. `.github/tests/release.test.mjs` holds the job set, which
  one step uploads each artifact, the order of test-install, publication and
  verification, and each platform's plan against `v0.7.1`'s published artifacts;
  `.github/tests/release-cd.test.mjs` drives the Linux recipe end to end and every
  publication against `scripts/loopback-release-registries.py`.
- **The release PR is prepared by `scripts/prepare-release-pr.sh`, never by
  `release-plz release-pr` alone.** release-plz writes the Cargo manifests and nothing
  else — no `package.json`, no `pyproject.toml`, not even the version under
  `[workspace.package]` — and it has no hook that could: the pinned release-plz refuses
  `pre_release_hook` as an unknown field and its own `generate-schema` lists no other. So a
  pull request it opens by itself fails `distribution-check`, one of the required checks its
  own merge waits on, and no release is cut at all. The script bumps with `release-plz
  update`, brings every other manifest to the version it chose with `scripts/set-version.sh`,
  and hands the whole tree to `release-pr --allow-dirty`, whose uncommitted changes become
  the release commit. `scripts/check-release-pr-sync.sh` drives that end to end on every
  `check` and refuses a workflow that goes around it. It stands in for release-plz rather
  than installing it — a required check must not depend on crates.io — so
  `scripts/scoped-release-plz.sh` pins the release-plz version, in one place for the
  workflow, for bootstrap and for every script, and that check fails when the pin and the
  version the stand-in was recorded from part. Moving the pin means re-observing the real
  tool.
- **release-plz is never the host's, and never on PATH.** Bootstrap used to install the pin
  into the global cargo bin directory, and other repositories on this host pin other
  versions of the same command there, so bootstrapping or publishing one repository
  invalidated another's gate until a person put the right version back (#1990). Now
  `scripts/scoped-release-plz.sh` is the one implementation of which release-plz this
  repository runs and where: a directory namespaced by tool and version under the user's
  cache home, which a fresh worktree and a publication's scratch clone both find without
  installing again, and which no other repository's pin can overwrite. Every recipe, hook
  and script resolves the binary through it, `just bootstrap` provisions it through it,
  the hosted release workflow provisions and runs it through it, and whatever `release-plz`
  is on PATH is neither consulted nor touched. `scripts/check-scoped-release-plz.sh`, a
  command in `scripts:test`, drives the provisioning against a stand-in tool location and
  installer, and refuses any invocation in `scripts/`, the justfile, the hooks or the
  workflows that goes around the resolver.
  The independently usable `scripts/provision-gate.sh` reports a missing or wrong
  scoped binary with the host-prerequisite marker. Pushes do not invoke provisioning.
- **A release tree skips only Rust instrumentation already measured on main.**
  `.github/release-shortcut.mjs` requires a passed main tree plus only release-owned
  version and changelog edits. Its versioned `rust_coverage` decision controls only
  Linux's Rust coverage phase and every budget whose telemetry a crate's `coverage` target
  declares among its outputs — `scripts/ci-job.sh` reads which from the project files, because
  a list kept by hand missed `onetaskgraph-e2e`'s and turned the v0.14.12 release red.
  Functional tests, SDK coverage, distribution checks and workflow budgets still run.
  An unreadable comparison runs Rust coverage; macOS and Windows never consult this
  decision. Raw Rust profiles and objects remain uncached because they cannot prove
  coverage after a version change.
- **One Mac job per run, and four Mac-spending runs per single-push lifecycle.**
  Every pull request runs `test-macos`, including release-plz’s branch, which replays
  proven test results through the same cache as other branches. No lint guard or branch
  condition substitutes for that run. The lifecycle counts the change PR, main’s build-only
  `warm-macos`, the release PR and the published release’s `build-macos`. A release-only
  main merge still omits the build-only warmer. `.github/policy/tests/` records real
  workflow scheduling as telemetry; its `budgets` target applies the one-job and four-run
  bounds in `.github/policy/budgets.yaml`. No scheduled or downstream event allocates Mac.
- **Ten budgets in the root `budgets.yaml` hold CI, CD and the local gate**, each
  `measure: reported` and read from telemetry or GitHub's own answers, never measured fresh.
  Nine are labelled
  `release-tail` and run `scripts/actions-budget-figures.sh` — a byte-identical copy of
  dero-skills' create-repo source, edited only there — over saved CI telemetry and read-only GitHub answers:
  `onetaskgraph-ci-check-time` (longest CI job of a release's pull requests, 1800 s),
  `onetaskgraph-cd-job-time` (longest CD job, 1800 s), `onetaskgraph-release-cycle-time`
  (a carried PR's checks plus its merge to the release tail, only when its merge changes a
  `.github/release-published-paths` path, 5400 s),
  `onetaskgraph-ci-job-count` (5) and `onetaskgraph-cd-job-count` (6), and
  `onetaskgraph-release-read-requests` (6), `onetaskgraph-pr-read-requests` (2),
  `onetaskgraph-nx-cache-use` (100% remote replay among attempt-qualified task/OS/hash
  executions, excluding local hits, a task whose base moved counted as a miss) and
  `onetaskgraph-cache-headroom` (at least 3.37 GB left under GitHub's 10 GiB line, counting each
  family the cleanup steps name at its newest copy). Cache-use reads saved executions and
  promotion receipts directly through GitHub and headroom reads GitHub's cache usage total less
  the named families' older copies, in eight reads whatever the cache count; the other figures
  retain onevcs. Cache-use's design threshold is revisited after real release-tail observations;
  missing evidence never passes. They are
  checked once, after the release, by the last step of `release.yml`'s `publish` —
  `onebudgetspec check budgets.yaml --label release-tail`, after a step installing the pinned
  onevcs and onebudgetspec, under a token granted `actions`, `contents` and `pull-requests`
  read — and are **reporting only**: over turns that step red with each figure's breakdown in
  its log, and nothing reads its result, so it never blocks, demotes or reverts a release. At
  pull-request time each job's `timeout-minutes` (30 for `lint`, 40 for the test jobs) is what
  fails a check that runs over.
  The ninth, `onetaskgraph-gate-time` (1800 s), is `host-variable`: `just gate` runs its whole
  body inside `scripts/gate-time.sh`, which records its start and end to the gitignored
  `.gate-time.json` and checks it, **warning** when over and failing only when the
  measurement errs or the file is invalid, because a development machine's timing varies too
  much to refuse on. No pre-push hook runs it — CI owns the gate. Every other check of the
  root file excludes both labels. **The three CD figures leave the Rust cache warmer and `budgets` out:**
  `onetaskgraph-cd-job-time`, `onetaskgraph-cd-job-count` and
  `onetaskgraph-release-read-requests` pass `--exclude-workflow "rust cache warm"` and
  `--exclude-workflow ci` — those workflows' `name:`s, and no others — because neither delivers
  anything, and each's run at the release commit would otherwise count as CD and read its jobs. A run concluded
  `skipped` is left out by the script itself and costs no read: v0.13.0's skipped "Visual docs"
  push run once made its release reads 7 against 6.
  `.github/policy/tests/release-tail.test.mjs` runs `publish`'s two tail steps as written over
  GitHub answers recorded from this repository's own v0.12.13 and v0.13.0
  (`.github/policy/tests/fixtures/release-tail/`), GitHub the one boundary doubled.
- **Registry lag alone never proposes a release.** `scripts/select-release-version.sh`
  recovers a partly failed publish only when `release-plz.toml`'s own `release_commits`
  policy — the single declared one, read rather than restated — accepts a commit since the
  release boundary. The lag itself says nothing: no registry can hold a version this
  pipeline tagged seconds earlier, so every push that merges a release pull request looks
  exactly like a publish to recover. Acting on the lag alone released v0.2.4 and v0.2.5
  from no source change at all, and auto-merge fed each proposal back in as the next push.
  **Release-plz's `local version > registry version` line is not the whole of the lag:** it
  stops each crate's walk at the commit that crate's version tag names, so with no crate
  changed since the tag it reports nothing however far crates.io is behind — which left
  v0.14.8 unpublished after a fix to `scripts/release_cd.py` alone. Then, and only for an
  eligible commit, the selector asks crates.io through `scripts/release-probe.sh
  crate:onetaskgraph`, and an unanswered probe fails it rather than reading as no lag.
  `scripts/check-release-tooling-selection.sh` and `scripts/check-real-release-preparation.sh`
  drive both decisions, the second against the real pinned tool over a real checkout.
- **`release-targets.toml` is what a consumer waits on, and its short names are frozen.**
  It declares every artifact this repository publishes in the canonical schema `onevcs`
  defines and reads, because a dependent that has to guess a release happened either
  launches too early or waits by hand. The set is frozen at three — `crate`, `npm`,
  `sdk-npm` — because that is how another repository names one of these and it cannot see
  this file to notice one moved or a fourth appeared. A name is one of the three when a
  dependent writes it down, which is why the TypeScript SDK is a target of its own. The two
  PyPI artifacts are `[[retired]]` entries, whose `why` says what to use instead, and the
  probe refuses them with it.
  Everything else this repository publishes — the four per-platform npm carriers, the
  sibling crates — is covered by the target whose release carries it. Both rules go
  through `scripts/check-release-targets.sh`, the drift gate that makes the second
  spelling safe and that reconciles the declared set against the plan
  `scripts/release_cd.py` gives each CD job both ways; each target's `published_by` names
  the jobs that publish it and everything it covers.
- **The probe's three answers are not interchangeable.** `scripts/release-probe.sh` prints
  a version, prints nothing when that registry serves none, or exits non-zero because the
  lookup could not be made — and a consumer holds indefinitely on the third and stops
  holding on the second, so reporting a failed lookup as "nothing published" is the one
  thing it must never do. It is a probe rather than a gate: it rules on no change. Each
  registry's request and the field read out of the answer are pinned with their provenance
  in `config/registry-interfaces.toml`; `scripts/check-release-probe.sh` holds the probe to
  that pin and drives all three answers against documents built from it, so what makes
  those answers evidence is the pin rather than a registry being reachable, and
  `crates/onetaskgraph/tests/live.rs` re-observes the real registries as an ordinary test of
  the binary crate — inside the required check, like every other test that reaches something
  real.

## Conventions

- **Scripts are context.** Quiet on success; on failure print the exact problem and a
  concrete next action.
- **They run on bash 3.2.** macos-latest ships it, and every script here declares
  `#!/usr/bin/env bash`, so on that runner each one IS a 3.2 script — which is why
  `mapfile` and `readarray`, one bash 4 builtin under two names, are refused by
  `scripts/check-bash4-array-builtins.sh`: reaching one there aborts the script with
  `command not found`, which reads as whatever it was proving having gone wrong rather than
  as a portability failure. Write `read_lines` from `scripts/read-lines.sh` instead.
  `scripts/check-bash4-array-builtins-enforced.sh` watches that guard refuse both spellings
  in every command position, and pass the name in a comment. Every path that guard names
  goes through one spelling, forward slashes, on all three platforms — python renders a path
  with the running platform's separator, so before it was normalised the same guard reported
  `scripts\check-distribution-contract.sh` on the Windows runner and failed every assertion
  written against the other two. `scripts/check-guard-path-spelling.sh` drives the guard and
  that enforcement again through a python whose paths spell with a backslash, so the lane
  that can fail on this is not the only lane that can catch it.
  The other 3.2 difference that bites here: a `source` whose file is missing ends that
  shell outright, so the handler after `||` never runs and the script says nothing about
  what to restore. Test the file, then source it. `scripts/check-line-reads.sh` drives every
  such load twice, the second under `set -o posix` — 3.2's behaviour in a bash the Linux and
  Windows lanes have, so a defect only macOS could otherwise report fails all three.
  `scripts/` is an Nx project, so `just check`'s own `lint` and `test` phases run these
  four whenever the diff reaches them: the scan is `scripts:lint`, and the three checks
  that watch it refuse are `scripts:test`. `just script-check` runs both by hand — it is
  the entry point their diagnostics name — and is not a phase of `check`, because the
  phases already cover it.
- **A tar stream piped into an extraction is drained, because macOS's tar does not.**
  bsdtar exits at the end-of-archive marker with the padding after it unread, so the
  producer's last write can land on a closed pipe and, with SIGPIPE ignored on the hosted
  runner, fails `tar: Write error` by timing alone — which refused one branch twice, on two
  guards that had never failed. Copy a tree with `copy_tracked_files` and extract with
  `extract_tar_stream`, both in `scripts/scratch-clone.sh`. `scripts/check-tar-drained.sh`
  in `scripts:lint` refuses any other extraction from a pipe, and
  `scripts/check-tar-drained-enforced.sh` in `scripts:test` watches it refuse and the drain
  leave no byte unread.
- **A value captured from python has to survive that python's line endings.** Python opens
  stdout in text mode, so on the Windows runner every `\n` it prints leaves as `\r\n`, and
  a command substitution strips the newline and keeps the carriage return. It then reads
  like the value it is not: that is what failed `check (windows-latest)` on the live-lane
  selection, where a bumped version captured as `0.2.24<CR>` went into a manifest as
  `version = "0.2.24<CR>"`, which python read back as two lines — so every version fixture
  answered `run` and eleven expectations failed against a decision that was correct. Strip
  it where it is captured, with `tr -d '\r'` as `scripts/check-plugin-isolation.sh` does,
  or hold the stream to `"\n"` where it is written, which is what
  `scripts/live-lane-selection.sh` does because it is the ONE implementation of an answer
  its callers compare a word against and a caller repairing that answer is a caller
  restating the rule. `scripts/check-selection-line-endings.sh`, a command in
  `scripts:test`, runs that decision and the check that drives it again through a python
  that ends its lines the Windows way — and refuses to run at all if the simulation did not
  take, because a shim that did nothing would look exactly like a pass.
- **And text a python reads back from a subprocess has to name the encoding it was written
  in.** Text mode with no encoding picks the *platform's* — UTF-8 on the Linux and macOS
  runners, the ANSI code page on the Windows one — so `git show` handed
  `scripts/live-lane-selection.sh` a manifest's `—` as `â€"` while the same file read off
  the disk as UTF-8 kept it. Every line carrying one then read as a line the diff had
  changed, every version-only diff answered `run`, and `check (windows-latest)` failed
  twice on a decision no other lane could see was broken. Write `encoding="utf-8"`, as that
  decision now does. `scripts/check-selection-code-page.sh`, a command in `scripts:test`,
  runs the decision and the check that drives it again through a python whose code page is
  the Windows runner's — and refuses to run when the shim did not take, or when no manifest
  a version-only diff touches carries a byte the two decodings disagree about, because
  either would look exactly like a pass.
- **And the interpreter a script resolves is absolute, because it will be run from somewhere
  else.** `command -v python3` answers with the PATH entry it matched, and an entry may be
  relative — a virtualenv activation, a direnv, or an orchestration host with no absolute
  worktree path to write when it builds a PATH all produce one. Bash caches that answer and
  carries it into every subshell, so a script that resolves its interpreter at this
  repository's root and then runs it inside a scratch clone dies `No such file or directory`,
  exit 127. That is indistinguishable from the command being absent, and each script reported
  it as its own subject having failed rather than as a portability failure: a product-version
  helper that "exited 127, expected 2", a path-spelling scan that "did not name" what it was
  looking for, live-session paths that "do not all consult the decision". The first of those
  refused this repository's own merge path. Resolve it once, absolutely, where the script
  resolves it. `scripts/check-relative-interpreter.sh`, a command in `scripts:test`, runs the
  scripts that need it again with a relative entry first on PATH — and refuses to run
  at all when the host cannot reproduce the defect, because a simulation that did not take
  would look exactly like a pass. The distribution journey is put to it whole on Linux alone
  (`lint` runs it under that check, beside the lint phases, because test-linux's coverage left
  it no room inside that job's timeout); elsewhere `scripts/test-python-call-sites.sh` puts
  each Python call site the journey reaches to it through the real scripts, by the user's
  decision of 2026-10-28, and `lint` fails when the journey started Python from a script
  that targeted pass did not (`scripts/check-python-call-sites-enforced.sh` watches it fail).
- **A loopback board keeps its connections alive, and a proxy in front of one forwards
  through `loopback::Upstream`.** Answering every request `Connection: close` cost a TCP
  connection per request — one run of the GitHub Projects suite opened about 37,000 and held
  up to about 16,700 loopback sockets in `TIME_WAIT` on Linux, against about 12,400 and 6,500
  kept alive. On the Windows runner, where `TIME_WAIT` lasts 120 seconds by default and
  listeners and ephemeral ports share one 16,384-port range, a late request of that suite
  failed `error sending request` against a board that was listening (run 39500544982). The
  binary did not print the socket error beneath that message. Keeping connections alive did
  not end it: with that in place, run 39531470241 failed the same way in `visibility_cost`,
  whose proxy then opened a connection to the board per request — 256 for its copy — and
  whose read of the board's answer was reset (`os error 10054`) while the board was serving.
  That proxy now keeps one board connection per connection of its own (`loopback::serve_each`,
  four for the same copy), so no loopback board here is sent a connection per request. **The
  cause is not established.** A failed request now names every cause beneath it, down to the
  socket error, and a loopback server or proxy says on standard error — shown beside the
  failing test — each accept, read or write it could not complete, so the next failure says
  which. `crates/onetaskgraph-e2e-support/src/loopback.rs` serves persistent HTTP/1.1 and
  closes a connection only once its client has, or asked to; a proxy that forwards and then
  reads to the end of the board's answer waits forever on it.
- **Suppress narrowly.** A diagnostic is an error or a suppression at that one site with a
  stated reason. `notignored` posts every suppression a PR adds, so they are read.
- **`gh-secrets.json` is tracked and load-bearing.** It declares the repository secrets
  this build needs and its only destination is the GitHub repository — it writes no local
  `.env` and is unrelated to `~/.config/onetaskgraph/secrets.env`, which is hand-managed.
  Its `RELEASE_PLZ_TOKEN` is sourced from the Bitwarden item named `GH_TOKEN` on purpose.
  Do not rewrite, regenerate or reformat it.
- **Keep the allowlist current**, and keep it to the command surface. `.claude/settings.json`
  grants the `just` recipes, read-only introspection, and `git add -A` / `git commit -m` —
  local and reversible. Every irreversible git operation (push, `reset --hard`, `clean`,
  force-checkout) is deliberately withheld, which is where the privilege boundary is.
