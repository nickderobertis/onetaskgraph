# Whole-project attestation batch read proof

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
budget limit or weakening a guard. The added pricing probes account for the
session's move from 241 requests / 336,057 nodes to 243 requests / 356,057 nodes.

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
