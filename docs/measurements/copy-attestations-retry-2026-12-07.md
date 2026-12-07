# Copy attestation retry verification — 2026-12-07

The retry starts at `227a3bb0`, retaining the implementation and regression journeys
from `740477e9`, malformed-record protection from `d7d50532`, the dependency security
update from `9111ffc7`, and the standalone document fixture correction from `227a3bb0`.
The comparison base is `d80b1711` (v0.18.1).

## Linux timeout diagnosis

The latest failed run's complete log was read with
`gh run view 47822609618 --log`. Its startup measurement did not hang:

```text
13:03:03 store_startup::compare_store_startup: ignored
13:03:05 store_startup::a_command_builds_no_client_for_a_source_it_sends_nothing: ok (1.803889422s)
13:03:07 store_startup::unrelated_hosted_sources_are_never_contacted: ok (3.801329769s)
13:03:08 GitHub loopback e2e suite: 572 passed, 0 failed, 1 ignored
13:07:51 GitHub lane_wiring suite: 5 passed, 0 failed
13:06:08 GitHub main live session: pausing 1702 s under the 40% rule
13:21:21 GitHub live asset contributor: current main contribution unavailable ... 1500 seconds
13:21:21 live asset test result: FAILED ... finished in 1500.49s
13:21:24 The operation was canceled.
```

Times are UTC. The main contributor's quota pause alone exceeds the asset contributor's
25-minute wait. The startup tests also completed in runs `47809987853` (2.11s/4.98s)
and `47814524459` (2.49s/5.58s), with the comparison ignored in each. The second run
also records a real 771-second quota pause at 12:21:37 UTC. The many 1800-second
pause messages in those logs include simulated quota journeys and are not evidence
of wall-clock sleep by themselves.

`git diff --quiet d80b1711 -- crates/onetaskgraph-github-projects/src
crates/onetaskgraph-github-projects/tests/live.rs
crates/onetaskgraph-github-projects-e2e/tests/live.rs
crates/onetaskgraph-github-live scripts/ci-job.sh` exits 0: the live session,
quota policy, wait bound and CI runner are unchanged by this branch.

Manager ruling `a5` confirms the shared GitHub quota problem is outside this diff,
requires leaving quota policy unchanged, and requests a short offline comparison.
The follow-up draft `coordinate-github-live-contributor-wait-with-quota-pauses`
records the scheduling mismatch. No timeout or enforcement configuration was changed.

## Focused regression results

Both builds used `cargo test -p onetaskgraph --all-features --locked --no-run` in
separate worktrees with the pinned Rust toolchain. Compilation is excluded from
runtime comparisons.

```text
cargo test --locked -p onetaskgraph-linear-e2e --test e2e stored_digest -- --nocapture
test result: ok. 21 passed; 0 failed; 0 ignored; 0 measured; 319 filtered out; finished in 9.78s

cargo test --locked -p onetaskgraph-core --all-features --test copy
test result: ok. 99 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.16s

cargo test --locked -p onetaskgraph-github-projects-e2e --test e2e attestation_copy -- --nocapture
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 572 filtered out; finished in 1.85s

cargo test --locked -p onetaskgraph-e2e --test e2e a_document_copies_into_a_linear_workspace_and_the_next_invocation_reads_it -- --nocapture
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1220 filtered out; finished in 0.55s
```

The Linear group includes source-valid task/project/document reviews, dependency lineage,
repeat copies, destination-only design approval with unchanged record fields, meaningful
source/destination edits, malformed and stale records, changed bars, measured safe/unsafe
Markdown rewrites, and existing stored-content divergence refusals. Its two-team journey
checks distinct document IDs, project association, body content, actual diagram retrieval,
unchanged first-destination state, and repeat-copy reuse of the second destination.

For regression sensitivity, the newly compiled Linear test executable was copied beside
the base product binary, so the same external API double and assertions drove v0.18.1.
Both selected tests failed for the intended defect (exit 101):

```text
copied_attestations_cover_stored_markdown_and_destination_design_approval_survives_recopy:
  state: void, reason: content-moved; expected successful attestation check
one_plan_copied_to_two_linear_teams_keeps_each_design_and_diagram_in_its_own_project:
  assertion left != right failed: both destinations returned the same native document ID
```

The authoritative `src/attestation.rs` record and digest implementation has no diff from
the base; no public API or serialized schema changed.

## Offline runtime comparison

The already-built test executables were invoked with `--exact <name>`; every invocation
reported one passed test. Two rounds alternated base/branch then branch/base, with
`time.monotonic()` measuring the entire test subprocess. These are short diagnostic
samples on a shared host, not a performance budget or a claim of improvement.

| Binary-driven journey | Base seconds, rounds 1/2 | Branch seconds, rounds 1/2 |
| --- | --- | --- |
| GitHub `store_startup::unrelated_hosted_sources_are_never_contacted` | 2.577 / 1.898 | 1.321 / 1.325 |
| GitHub `plan_copy::a_plan_copied_with_its_documents_in_one_command_lands_whole_first_changed_and_unchanged` | 2.396 / 2.289 | 1.859 / 1.887 |
| Linear `stored_digest::a_copied_plan_reads_back_from_linear_as_the_digest_its_provenance_records` | 0.453 / 0.454 | 0.457 / 0.504 |
| Linear `stored_digest::a_repeat_copy_of_an_unchanged_plan_writes_nothing_to_linear` | 0.212 / 0.234 | 0.220 / 0.216 |

These initial/repeat-copy and startup samples show no material offline slowdown that could
explain a 40-minute job timeout. Together with the completed loopback suites in the CI log
and the explicit live quota sleep, they locate the observed blocker outside this branch.

## Lint

```text
just lint-llm-diff d80b1711
57 rules: 18 passed, 0 failed, 30 skipped, 9 not relevant
history: 20261207T134629Z-e11d2
```

<!-- llmlint: ignore-block[work_goes_through_command_surface] This is a historical transcript of the focused Rust checks actually run for this dispatch, not an alternative gate. The task explicitly requests focused affected checks rather than the complete repository gate; these commands are the affected Rust projects' own target commands, and recording their exact invocation preserves reproducible evidence. -->
`cargo fmt --all -- --check` and affected-crate Clippy both exit 0. Clippy used
`cargo clippy --quiet --locked -p onetaskgraph-core -p onetaskgraph-linear
-p onetaskgraph-e2e-support -p onetaskgraph-linear-e2e
-p onetaskgraph-github-projects-e2e --all-targets --all-features -- -D warnings`.
<!-- llmlint: ignore-end[work_goes_through_command_surface] -->
