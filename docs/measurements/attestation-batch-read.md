# Whole-project attestation batch read proof

**Superseded on 2027-01-01:** on a GitHub board the check is now one request
(`graphql::PLAN_LIGHT` or `graphql::PLAN_WHOLE`), which `attestation_batch.rs` and
`plan_reading.rs` hold. What follows is the record of the three-request read before it.

`project attestation check-all ID --require KIND[=BAR] ... --json` uses
`Engine::check_project_attestations_batch`. The fixture drives the real engine and
GitHub Projects plugin over the counting GraphQL board. Prices come from
`request_point_cost`, the plugin's GitHub connection-pricing implementation.

The one-page workload has a project, two tasks and three documents, checked for two
kinds. One document's approval exists only as a trusted comment. GitHub's existing
`SUB_ISSUES` listing serves **both** task and document listings; preserving that reuse
makes the absolute bound three requests, rather than four separate listing reads.

| Request, in order | GitHub points |
| --- | ---: |
| `ISSUE`: project | 1 |
| `SUB_ISSUES`: tasks and documents together | 1 |
| `DOCUMENT_COMMENTS`: all listed documents and viewer identity | 1 |

Adding a task, adding a document, and adding a third kind are checked separately;
each retains this exact breakdown. Crossing the second and third `SUB_ISSUES` pages
adds exactly one request/point per page. Crossing the second and third comment pages
likewise adds exactly one request/point per page. No other request is allowed.

With dependencies between listed tasks, an outside-project task, and a copied target,
the exact batch sequence is `ISSUE`, `SUB_ISSUES`, three target `ISSUE` reads, and
`DOCUMENT_COMMENTS`, each one point. Its project/task portion is five requests, versus
six for the previous project-own check plus one-kind `check --tasks` on the same
records. The document listing shares `SUB_ISSUES`; document comments add one request.
No dependency or lineage semantics were narrowed.

Parity covers both workloads on the native plugin and a compatibility adapter that
exposes the same real plugin through its older, per-document comment contract. It
compares every item's answer with the individual checks, including valid records under
a bar, content-moved, bar-moved, absent, no-bar checks, comment-only approvals, and
`ApprovalAmbiguous`. The CLI journey checks two kind/bar pairs, status, excluded status,
state and document metadata filters, and every required JSON field. Answers round-trip;
an absent attestation is omitted.

## Commands and output

```text
cargo test -p onetaskgraph-github-projects-e2e --test e2e attestation --offline -- --nocapture
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 595 filtered out

cargo test -p onetaskgraph-e2e --test e2e attestation --offline -- --nocapture
test result: ok. 33 passed; 0 failed; 0 ignored; 0 measured; 1233 filtered out

cargo test -p onetaskgraph-core --all-features --test engine --test attestation_filter --test document_approval --offline
test result: ok. 1 passed; 0 failed
test result: ok. 9 passed; 0 failed
test result: ok. 12 passed; 0 failed

cargo test -p onetaskgraph-github-projects --test point_cost --test node_count --offline
test result: ok. 7 passed; 0 failed
test result: ok. 9 passed; 0 failed

bun test sdks/typescript/tests/attestations.test.ts
7 pass
0 fail
```

The new tests were also observed failing deliberately. Temporarily suppressing all
batch answers and ambiguity checking produced `0 passed; 5 failed`. Temporarily
replacing the native comment batch with per-document reads produced `0 passed;
1 failed`, with the extra document and comment reads named in the absolute breakdown.
Both mutations were restored before the green runs above.

Schema bundle 81 adds the batch answer root, with its version golden and regenerated
SDK models. Existing attestation behavior and tests remain in place.

## SDK and static checks

```text
uv run --frozen --directory sdks/python pytest tests/test_attestations.py tests/test_artifact.py --no-cov -k 'not wheel'
9 passed, 1 deselected in 3.55s

uv run --frozen --directory sdks/python ty check
All checks passed!

uv run --frozen --directory sdks/python ruff check .
All checks passed!
```

`--no-cov` is the Python Nx functional test target's configured mode. The standalone
artifact installation test also passed, as did its other four contract checks. Both
SDK generation checks, TypeScript type checking, Rust formatting, contract inventory,
and clippy for the changed product crates and GitHub journey crate passed.

An exploratory Python subset run without Nx's functional flags hit the package-wide
coverage floor, as a subset cannot cover the whole SDK. No threshold was changed.
The broader default suite exposed five failures in untouched copy/status/comment
fixtures: host user configuration leaked into their reads, including unrelated sources
without credentials. It was interrupted after 118 passes and those five failures.
Manager ruling a115 directs leaving that work outside this node and drafting a follow-up;
the manager reports the last three main CI runs green. The follow-up includes every
failing test id and the reproduction command. The focused acceptance checks above pass;
this report does not claim the full Python suite passed on this host.

## Publication repair verification, 2026-12-15

The rejected lint run exposed two missing bookkeeping updates: the protocol guard's
explicit inventory of methods the subprocess protocol does not carry, and the
whole-session query-pricing measurement. Both are reconciled without changing a
budget limit or weakening a guard. After binding every required probe variable,
the single batched document-comment pricing probe accounts for the session's move
from 241 requests / 336,057 nodes to 242 requests / 346,057 nodes.

Commands rerun on the repaired tree:

```text
bash scripts/check-protocol-contract.sh
(exit 0; no output)

bash scripts/check-protocol-contract-enforced.sh
(exit 0; no output)

cargo test -p onetaskgraph-github-projects --test plugin a_whole_session_of_the_live_journey_costs_what_the_record_beside_it_says --offline -- --nocapture
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 378 filtered out

cargo test -p onetaskgraph-github-projects-e2e --test e2e attestation --offline -- --nocapture
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 595 filtered out

cargo test -p onetaskgraph-e2e --test e2e attestation --offline -- --nocapture
test result: ok. 33 passed; 0 failed; 0 ignored; 0 measured; 1233 filtered out

cargo test -p onetaskgraph-core --all-features --test engine --test attestation_filter --test document_approval --offline
test result: ok. 1 passed; 0 failed
test result: ok. 9 passed; 0 failed
test result: ok. 12 passed; 0 failed
```

The first full local `just ci-lint` rerun passed the affected format/lint/type
checks, SDK generation and dependency checks, but its distribution check exposed
unbound required variables in the new query's dry-run pricing probe. The probe
now binds all 100 document ids, selectors and cursors, at the existing full-page
price. The existing regression test was observed red before the fix and green
after it:

```text
cargo test -p onetaskgraph-github-projects --test reconciliation_gate --offline
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

The next full run caught a fixture restating the design-title prefix; it now uses
the plugin's shared constant, and all 10 GitHub attestation journeys pass again.
Binding the pricing variables also makes the new query's two probe rounds
identical, so they share one request. Manager ruling `a116` authorized reconciling
the measurement only after three identical runs. Each of three repetitions of
the session-cost command above reported:

```text
requests 242: 156 read, 86 write; 241 answered, 1 refused, 0 rate-limited
node count 346057 over 226 GraphQL requests that have one
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 378 filtered out
```

The one request over the original 241 is the single `DOCUMENT_COMMENTS` capability
pricing probe of the batched comment read, adding 10,000 nodes. No live journey
operation or budget limit changed.

Final post-ruling verification on the corrected tree:

```text
just ci-lint
(exit 0)
ci-job: lint: ran ... scripts:distribution-test ... workspace:lint ...
```

The successful invocation ran affected format, lint and type checks, SDK generation,
dependency checks, and the complete distribution/fixture-discrimination phase.

## Windows publication repair, attempt 3

The preserved Windows log (`a-554d6f93e447`) showed stale contract expectations:
CLI inventories omitted `project attestation check-all`, the subprocess schema
test expected bundle 80 rather than the already-versioned 81, Python's exhaustive
typed export tables omitted `ProjectAttestationBatch`, and reconciliation tests
expected 35 documents instead of the reported 36. These expectations now cover
the batch surface. The original Windows failures supply their red proof.

After the document-count assertion passed locally, the next assertion reported
`left: 39, right: 38` at `live_pair.rs:654`. The `DOCUMENT_COMMENTS` pricing probe
accounts for this additional request; the exact expectation is now 39. No budget
threshold or enforcement rule changed. This repair changes tests and this report.

Commands and final output on Linux:

```text
cargo test -p onetaskgraph --all-features --locked --no-run
Finished `test` profile

cargo test -p onetaskgraph --all-features --locked --bin onetaskgraph
test result: ok. 8 passed; 0 failed

cargo test -p onetaskgraph-e2e --test e2e schema_emits_a_bundle_covering_every_contract_root_and_plugin_config --offline
test result: ok. 1 passed; 0 failed

cargo test -p onetaskgraph-github-projects --test plugin --test live --offline --no-run
Finished `test` profile

cargo test -p onetaskgraph-github-projects-e2e --test live --offline --no-run
Finished `test` profile

cargo test -p onetaskgraph-github-projects-e2e --test live_pair --offline
test result: ok. 15 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 13.84s

cargo test -p onetaskgraph-github-projects-e2e --test e2e attestation --offline
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 595 filtered out; finished in 7.23s

cargo test -p onetaskgraph-e2e --test e2e attestation --offline
test result: ok. 33 passed; 0 failed; 0 ignored; 0 measured; 1233 filtered out; finished in 7.70s

cargo test -p onetaskgraph-core --all-features --test engine --test attestation_filter --test document_approval --offline
test result: ok. 1 passed; 0 failed
test result: ok. 9 passed; 0 failed
test result: ok. 12 passed; 0 failed

uv run --frozen --directory sdks/python pytest tests/test_typed_surface.py --no-cov
6 passed in 6.93s

uv run --frozen --directory sdks/python ruff check tests/test_typed_surface.py
All checks passed!

uv run --frozen --directory sdks/python ty check
All checks passed!

cargo fmt --all -- --check
(exit 0; no output)

git diff --check
(exit 0; no output)
```

Initial direct session-pair invocations lacked prebuilt subprocess executables;
after the prerequisite builds above, the complete suite passed. Windows is not
available on this host; its required lane must verify this commit after publication.
