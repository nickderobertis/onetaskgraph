# Main journey accounting golden

`session-cost.txt` records the loopback journey's outgoing requests and worst-case node
counts. It is not a measured real-GitHub primary bill.

The initial-board lookup now selects item and field totals from two connections bounded
at one. The observed loopback total changed from 272,519 to 272,521 nodes, with the same
163 requests. Selecting actual prices and the reconciliation alias adds no dispatches.

The main token leg reads every token through the plugin's own read by id — a source built
afresh, sending `ISSUE` — since the token became `gh3`, whose facets (the item's kind, its
board field values and its labels) a separate token-spelling query could only spell by
restating the plugin's rules. Those 15 reads replace the 15 `LiveChangeToken` queries that
had replaced them before, so the ledger is again 163 requests, now with 272,521 worst-case
nodes. No point moves: `ISSUE` costs one point, as `LiveChangeToken` did. The lane still
reads a fresh settled token after every mutation.

The six `gh3` legs that follow the task-token leg — the run's label renamed and recoloured on a
project and a document, a stamped scratch single-select field's option renamed, the run's first
project deleted under its dependent project and its document, and the orphan task given a
sub-issue — add 27 requests, to 190, and 278,469 worst-case nodes: 13 more reads by id (one
point each) for the tokens they hold, 12 modelled one-point mutations (the scratch field's
creation, value, rename and removal, two label attachments, the deletion, the sub-issue's
creation, filing and board item, and one board item lookup's write path) beside one more board
item lookup, and two REST label changes, which spend no GraphQL point. Against GitHub, each
token read waits out the settling margin and may be asked again, so the session pays somewhat
more there than on the loopback; the credentialed lane's own session-points accounting is what
measures it.

The change-kind legs then stopped waiting for one another. Against GitHub every token read
waits out the 62-second settling margin, and the task leg waited it once per change kind, one
after another on one task — over 15 minutes of the session doing nothing. Its kinds now run in
three lanes at once, each on a task of its own, so the leg writes two more tasks of this run's
own: 16 more requests, to 206, and 287,997 worst-case nodes — two issues created, added to the
board, given their status field, found on the board and later deleted, one dependency recorded
(the dependency lane's task starts depending on `first`, as `task` did), and three more reads by
id for the lanes' own first tokens. The facet legs read the project's and the document's tokens
at once after each change both see, and the sub-issue leg runs beside them; that moves no count.
The change-token phase measured 44 points against GitHub (below); these sixteen one-point
requests take it to about its 60-point allocation, which is unchanged, as is the 299 the
session's spend is held to.

Merging `main`'s issue-closure work (#3677) on top added its own three requests — a batch read
of issues by their references, the board's closed items, and one more board search — with their
reconciliations, taking the record to 209 requests and 302,377 worst-case nodes.

Merging `main` again (018a4b61) brought its own cuts and additions — #3679 to #3775 took its
record from 193 to 216 requests, among them four reads of a document with its project's members
and four fewer reads of one issue — on top of this branch's lanes. The two add: 232 requests and
275,837 worst-case nodes, with three more reads by id than `main` for the lanes' first tokens.

## Whole credentialed lane

The budget is `github-live-session-points`, max 304 in the GitHub e2e budgets file (299 until
the batched search's reconciliation, below).
One selected credentialed Linux job runs the main and asset entry points sequentially,
under one fresh session identity. Other platform and coverage runs remain credentialless.
The reporter reads both completed records and hands the attributed sum to onebudgetspec;
it makes no API request and applies no threshold. Admission and rechecks retain 20% of
the whole allowance, retire completed demand and reserve owned cleanup.

The spike's `spike-quota-report` and retained harness on
`nick/otg-live-github-under-300-plan/spike-quota-2` are partial evidence: 115 and 119
reported non-hypothetical points, each with 44 unpriced GraphQL calls and 18 hypothetical
probes. Neither reached assets. Its 24/32 observation calls are removed by recording
existing response facts. No candidate saving was measured; search page size 20 was
already in force, and ISSUE already costs one point. Fresh token queries reduce
hydration payload, not that call's point price. The main fixture, source and board
metadata are reused only where freshness does not matter. There is no board/schema cache.

Design allocations are admission 3, schema 12, reconciliation 20, setup 22,
capabilities 42, comments 12, remaining token cases 60, the six `gh3` facet legs 46, cleanup
15, orphan recovery 2, assets 91, observations/retries 18: 343 total (327 before each entry
point copied a board of its own; see the last paragraphs). The facet legs measure 27
requests and about 26 points on the loopback; their 46 is the higher figure because, against
GitHub, every token read waits out the settling margin and may be asked again. So the admission
estimate sits above the 299 budget by design: it is a reservation against the shared allowance,
and the 299 is the measured ceiling `github-live-session-points` holds a session's actual spend
to, unchanged. Before those legs the total was 281.
These are admission allocations, not measured savings or phase gates. The spike's
schema 10 and setup 14 are reported figures; capability 42/39 and comments 12 exclude
unknown prices. Assets 85 is an unvalidated reachable-document envelope; token 60 and
cleanup 15 are estimates.

Each executed query selects actual `rateLimit.cost`. The 18 dryRun probes preserve
hypothetical node-count/pricing evidence separately from the `actualCost` alias; the
executed read-only fallback preserves the same reconciliation when aliases are refused.
Mutations use the explicitly Modelled one-point primary price, with count and
[GitHub pricing documentation](https://docs.github.com/en/graphql/overview/rate-limits-and-query-limits-for-the-graphql-api).
That page documents a minimum call price, not an exact primary mutation tariff; its
secondary mutation price belongs to a different allowance. Missing query prices refuse a bill, except for the single deliberately refused
page-size-101 probe under manager rulings `c-7408370fba3af9d6ed0546b26f210c7b` and
`c-f3f629ad2efff2cc3377ad030549f02d`: if that GraphQL refusal reports no price,
the telemetry labels its one-point minimum as Modelled and reports its count separately.
The reader pins the operation hash, main capability phase, GraphQL-error outcome,
documentation URL, one-point price and single occurrence. A reported price wins. Headers only corroborate it: any internal reset switch invalidates the movement,
and unexplained movement is flagged without subtracting presumed other-host use.

Schema 3 records actual uploaded PNG sizes (74,666 and 479,959 bytes for each item kind)
and the generator targets (75,000 and 480,000) separately. This follows manager ruling
`c-99c85599e4fc9fdb1f91beaf5d1c3bd9`; the actual entry point checks the generator's
output against the shared workload and its documented tolerance. The target list is
optional and omitted when empty; the golden and both writers/reader move together.
Initial orphan population stays unknown; a recovery-time zero does not measure it.

## Retained real-board coverage matrix

This maps every assertion group in the spike's existing live coverage inventory to
its retained entry point. It describes the assertions, not a claim that the spike
completed them. Main helpers below are in `tests/journey/mod.rs`; assets are in
`onetaskgraph-github-projects-e2e/tests/live.rs`.

| Spike assertion group | Retained real-board journey |
| --- | --- |
| Admission and stamps | `enter`, `run`, Session admission, stamp checks and first-response allowance recheck |
| Ten schema requests | `verify_contract_schema`: DraftIssue membership arguments/return, 16 mutation contracts, 35 type inventories and two enum inventories |
| Eighteen pricing contracts | `reconcile_node_counts_and_point_costs`: every pinned document, hypothetical nodeCount/cost and separate executed price |
| Health, source setup, cursor walks and by-id equality | `settled_fixture` and `run`: complete capability declaration, exhaustive project/task walks, normalized categories, no duplicates, existing by-id equality, absent project, unique labels and origin/status fields |
| Two parents, one orphan, one separate document | `drive_every_declared_capability`: two projects, three tasks and one document; all six written and later removed |
| Title/body/either search and negative predicates | `drive_every_declared_capability`: own titles, body marker positive, title marker negative and either-field positive |
| Parent/orphan selection | `drive_every_declared_capability`: each parent's distinct task and explicit no-parent task |
| Labels | `drive_every_declared_capability`: positive/negative selection, own label listing and terminating paging |
| Todo/done and terminal issue reasons | `drive_every_declared_capability` and `terminal_status_parts`: normalized states; Done/COMPLETED and Cancelled/NOT_PLANNED |
| Dependencies | `drive_every_declared_capability`: task/project edges in both directions with item kinds |
| Paging and ceiling | `drive_every_declared_capability`: limit-one equals whole-page order, caller clamp, GitHub accepts 100 and refuses 101 |
| Document separation | `drive_every_declared_capability`: id/title/content/project/location round trip; absent from task/project lists |
| Typed metadata | `drive_every_declared_capability`: nested JSON type preservation and title/status read-back |
| Comment activity | `an_edited_comment_moves_its_issue_and_is_selected_since`: earlier threshold negative, updatedAt advances, later selection exactly the two owned tasks |
| Token comment add/edit/delete | `every_change_kind_moves_a_tasks_token`: fresh settled token after each; GraphQL errors are failures even at HTTP 200; deletion response facts logged before any body update |
| Eleven other unconditional token transitions | `every_change_kind_moves_a_tasks_token`: body, title, label, metadata, board origin field, dependency add/remove/replacement (unchanged edge count), parent removal/addition and final status |
| Native priority token | Same helper, conditional on native priority; unsupported priority does not claim this proof |
| Pre-existing capability gaps | Explicit priority/metadata/origin query-predicate positive/negative assertions were absent before this change and remain unproved |
| Task and document assets | `disposable_task_and_document_asset_copies`: Engine copies, four real upload/verification pairs, persisted asset records, markdown alt-text and attachment URL rewrites |
| Authenticated rendering and recovery | Same entry point: four authenticated reads; bounded retry of a 5xx or dropped connection, immediate failure on any other answer, per-attempt telemetry |
| Unchanged copies | Same entry point: end-command boundary then two re-copies, neither uploads again |
| Owned cleanup and orphan recovery | Main `remove_live_state`/`sweep_orphans` and asset owning-plugin deletions: stamp safety, issue/item/label cleanup, failure reporting |

`tests/live_pair.rs` in the GitHub e2e crate drives the two compiled live entry points
against one stateful GitHub-only double and then the actual reporter executable. It
checks the complete pair, all upload bytes and authenticated reads, preserves the 90
initial items, and proves partial cleanup cannot emit numeric success. The accounting,
reconciliation, allowance, reporter and rendering boundary journeys cover refused/missing
prices, unsupported aliases, retries, resets, shared movement, stale/mismatched/duplicate
records and the onebudgetspec threshold on either side. The real settling margin remains
60 seconds plus two; only the loopback server's already-settled Date avoids waiting.

Attachment HTTP calls remain in the ledger and session record. Under manager ruling
`c-525806e5edcaf01944951bfb35a7b430`, headerless uploads, GitHub attachment reads and
CDN rendering do not contradict the api.github.com Core REST allowance. Rechecks use
the latest response belonging to that budget; a declared attachment rate resource is
honoured, and an unread actual Core response still declines. The loopback pair returns
no invented Core headers on attachments and also proves a declared-but-unread Core
response stops completion after owned cleanup.

## Completed implementation measurement, 2026-10-13

The real main and asset entry points both exited 0, then the report-only command handed
**212 attributed points** to onebudgetspec. Its configured max 299 returned `within`,
with **87 points headroom**. Retained machine-produced records are
[`live-session-20261013/records/main.json`](live-session-20261013/records/main.json)
and [`assets.json`](live-session-20261013/records/assets.json); the exact checker result is
[`onebudgetspec-result.json`](live-session-20261013/onebudgetspec-result.json).
These records are historical implementation evidence, never inputs substituting for
current-session CI telemetry.

- Measured source revision: `ca86536a98dfe5a412598e3b4adac1749da228af`.
- Workspace source version: **0.6.0**. Both entry points use the Rust plugin/Engine APIs;
  no workspace CLI was spawned for this measurement.
- Authoring/plan-store CLI, separately captured on PATH: **onetaskgraph 0.4.0**.
- Session id: `implementation-s-b0f666475f66-1791893895`; internal record schema **3**.
- Both records complete: 182 GraphQL requests (116 queries, 66 mutations), plus 19 REST
  requests retained as detail and excluded from GraphQL points.
- Pricing: **146 response-reported query points + 66 Modelled mutation points** at one
  point/request; zero documented mutation points and zero modelled ceiling-refusal points.
  GitHub reported the deliberately refused page-size probe's actual price.
- Four additional fresh-token reads were recorded as retry attempts; no query price was
  unavailable. All 10 schema requests and 18 pricing contracts completed; both pricing
  aliases were supported by real GitHub.
- Corroborating account movement is unavailable because the observed reset windows switch
  internally. No presumed other-host use was subtracted.

| Phase | Combined attributed points |
| --- | ---: |
| Admission | 0 (REST detail) |
| Schema | 10 |
| Reconciliation | 30 |
| Setup | 41 |
| Capabilities | 39 |
| Comment activity | 15 |
| Change token | 44 |
| Cleanup | 20 (main 14, assets 6) |
| Orphan recovery | 1 |
| Asset setup | 1 |
| Asset task | 6 |
| Asset document | 5 |
| **Total** | **212** |

The phase labels follow the current journey's boundaries: Setup includes source
initialization and the first five fixture writes; the document write belongs to
Capabilities. The design allocations above are not phase gates or a measured baseline
for subtraction. No before/after point saving is claimed.

The measured board began with 90 items and 14 fields. Main wrote its two projects, three
tasks (one orphan) and one document; all six owned items/issues and the owned label were
removed. Recovery found zero eligible artifacts and labels; initial orphan population
and board peak remain unmeasured. Assets wrote two issues and four PNGs, verified each
upload, read authenticated renderings, checked markdown/record rewriting, re-copied both
items without another upload, and removed both disposable items/issues. Both entry
points completed their owned cleanup before setting their completion flags.

All fourteen unconditional token changes passed with the real settling margin. Around
deleting the comment, the fresh responses showed count **2 → 1**, issue updatedAt
**12:21:59 → 12:23:07 UTC**, and item updatedAt **12:22:01 → 12:23:10 UTC**; two reads
still withheld the token before a later settled token was observed. Only afterward did
the body update run. This establishes the deletion/read-after-write behavior on this
source revision. The earlier spike's discarded inner error remains unknown; HTTP 200
from that earlier attempt is not a diagnosis of UPDATE_ISSUE or a complete bill.

This is one authorized implementation measurement, not a CI verdict or merge-path check.
The later evidence commit retains these records and prose. A subsequent refactor shares
`MODELLED_MUTATION_POINTS = 1` between writer, admission, billing and reconciliation,
and rejects an unapproved model in the reader. It changes no requests or emitted prices;
before/after actual entry-point loopback pairs produced identical request sequences
(operation hashes, phases, attempts, kinds, outcomes), prices and attributed bills.
The final entry-point test also reconciles every emitted model with that constant. The measurement above remains explicitly about `ca86536a`; no live measurement
of those later edits is claimed.

## A create safe to retry, 2026-10-30

`ISSUES_BY_CREATION` joined the source's documents: a repository's issues newest first,
which a retried copy lists to find the issue its earlier attempt created by its create
key. The session's reconciliation of every document's node count and point cost now
covers it too, so the record moved by that one reconciliation call — 217 requests and
100 more nodes — and by nothing a credentialed session sends.

## Verification and scoped suppressions

Focused checks passed on the measured code: all nine actual-entry-point loopback
journeys; the real policy/Nx/bun/onebudgetspec wiring journeys; shared-schema/accounting
and admission tests; source execution-price/error/retry journeys; writer/reader bridge;
comment refusal/deletion and fresh-token regressions; reconciliation and main request
count golden; rendering recovery/failure and raw asset query journeys; reporter integer
fixtures on both sides of the configured boundary; live-lane shape/selection scripts;
changed-crate formatting and clippy. Judged diff lint run `20261013T121400Z-9c7d9` passed
35 rules with zero failures (12 skipped, 9 not relevant). Publication checks were not run.

Negative evidence is labelled as such: disabling the budget adapter's live exclusion
made its boundary assertion fail; bypassing the remaining-demand refusal made the
actual entry-point refusal journey fail; a scalar response with Date reproduced the
old parser panic before the shared envelope validation. The restored implementations
passed afterward. The two-process loopback pair also refused missing actual prices,
partial cleanup, unsupported/ignored aliases and malformed errors rather than inventing
a numeric success.

The diff's scoped suppressions, including standing scopes over changed lines, are:

| Site | Rule and reason |
| --- | --- |
| `github-live/src/quota.rs`: session id, source revision, workspace version, completion flag and operation hash | `invalid_states_unrepresentable`: the agreed wire requires String/bool; the reader validates identity, provenance, completion and hash |
| Same file: separate kind/outcome/charge fields | Same rule: the frozen shared wire names separate fields; admission and billing validate combinations rather than change that agreement |
| Same file: documented/modelled mutation URLs and modelled page-refusal URL | Same rule: agreed String fields; the reader pins documentation and each permitted pricing basis, including the exact refusal identity |
| `github-projects-e2e/budgets.yaml`: live command | `budget_commands_measure_directly`: the task fixes a named report-only command using saved telemetry and the existing SDK; only onebudgetspec judges 299 |
| Same crate `tests/e2e/budget_runner.rs`: `report_live_session` and its selector check | `tests_assert_real_behavior` / `budget_commands_measure_directly`: a command entry, not a standalone journey; executable reporter tests assert its result/refusal and the selector prevents a foreign budget receiving the figure |
| Same crate `project.json`: test's main dependency and budget's main dependency | `external_service_suite_stays_out_of_the_affected_tier`: this task requires the ordered main/assets pair; the repository requires live tests under their own affected domain edge |
| Same file: coverage target | `expensive_tests_stay_behind_their_own_edge`: AGENTS.md requires aggregate instrumented coverage; credentials are cleared and the pair uses GitHub loopback only |
| `github-projects/tests/plugin.rs`: fresh-token child and pair fixture child | `tests_assert_real_behavior`: subprocess helpers whose parents assert fresh reads, real entry points, prices, refusal, uploads and cleanup; ordinary runs omit the child selector |
| Same crate `tests/quota_writer.rs`: bridge child | Same rule: its parent drives the source over HTTP and asserts persisted prices, failure cleanup and refusal of an inappropriate pricing exception |
| `justfile`: standing affected-test block | `external_service_suite_stays_out_of_the_affected_tier`: the existing plugin edge and version-only selection policy remain; the adapter propagates that decision and fresh session identity |

No enforcement threshold, shared lint rule, public plugin/Engine interface, hook,
bootstrap file, branch protection, Linear implementation or orchestration code changed.

Each session then began working on a board of its own — a `copyProjectV2` of the nominated
board, deleted when the session ends — instead of on the nominated board itself, so runs can
execute the lane at once without reading, changing, counting or removing each other's items
and fields. That adds the template lookup, the copy, the copy's item-count reads until it
settles (five here, because this fixture board holds no items and so settles only on agreeing
reads; two on a template holding the journey's minimum) and the copy's deletion, and removes
the origin field's teardown — its removal and the two field walks around it — because the
field goes with the copy: 237 requests and 275,642 worst-case nodes. The schema freshness
check then held GitHub to that surface too — `copyProjectV2`, `deleteProjectV2`,
`addProjectV2DraftIssue`, their inputs and payloads, and `User.id` and `User.projectsV2` — in
two more introspection documents: 239 requests, and the `schema` allocation from 10 to 12.
The design allocations move with it — `setup` from 14 to 22 points, `assets` from 85 to 91,
and `schema` from 10 to 12 —
for each entry point's copy, its settling reads, its deletion and their freshness check; the 299 that
`github-live-session-points` holds a session's actual spend to is unchanged: the last measured
session spent 212, and a copy adds a handful of one-point requests to that.

Merged onto `main`'s #3838, whose own record was 233 requests and 275,937 worst-case nodes,
the same board-copy additions and removals land on top of it: 240 requests and 275,742
worst-case nodes.


## Waiting for a disposable copy to populate

The template lookup now requests its item count and the copy must report that count on
two consecutive reads, within 30 reads spaced two seconds apart. Repeated low counts
no longer authorize preflight. The loopback's empty template previously took five reads
and now takes two: the measured record moves from 241 requests / 300,892 worst-case nodes
to 238 / 300,890. The template lookup adds one node; three removed item-count reads
remove three nodes and three one-point GraphQL calls (226 to 223 attributed points;
the unchanged 15 REST calls account for the remaining requests). No budget ceiling changes.
A populated real template can require more reads while GitHub copies its items.

Counting the template's draft items separately from its total adds one template-item
listing request and 100 worst-case nodes. With that preflight, the offline session
records 239 requests / 300,990 nodes and 224 attributed GraphQL points. Only draft
items travel with a board copy; issues and pull requests stay on the template.
The copy waits for that draft count on two consecutive reads within the same bound.
No budget ceiling changes.

## The batched search's rounds share one page of resumed rows

`graphql::SEARCH_BATCH` — the twenty search slots and five origin slots `task find` sends in one
request — asked every resumed slot for a whole page of `SEARCH_PAGE_SIZE` rows, so a round in
which all of them walked on cost 22 points, and the reconciliation, which prices each document
at the largest request this source sends, spent those 22 on one request: a measured session went
from 292 points to 315 against the 299 `github-live-session-points` holds it to (Reconciliation
40 → 62). Every resumed page of one round now shares one `SEARCH_PAGE_SIZE` of rows
(`search_batch_resumed_page`); a query with more to answer is walked on over more rounds, every
page still read. The largest round this source sends is then every slot on its first page of
`SEARCH_BATCH_FIRST_PAGE` rows and one resumed slot asking all the shared rows
(`search_batch_largest_round`), 4 points: `tests/point_cost.rs` holds every round shape to it,
and the reconciliation prices the document under it. The worst case of every slot at a whole
page is still pinned at 22 by the same file and held under the node limit by
`tests/node_count.rs`. The offline record moves from 399,965 worst-case nodes to 325,488 at the
same 239 requests. A credentialed session of both entry points then measured 300 (Reconciliation
44, Setup 57, the rest as main's), and GitHub priced the largest round at 4 points, hypothetical
and executed. Those 4 are the new document's real cost over main's 292, and Setup's board-copy
polling spreads 52-57 between runs, so by the manager's ruling of 2026-11-11 the ceiling is 304.

| Phase | main (#3971) | branch, whole resumed pages | branch, shared resumed rows |
| --- | ---: | ---: | ---: |
| Admission | 2 | 2 | 2 |
| Schema | 13 | 13 | 13 |
| Reconciliation | 40 | 62 | 44 |
| Setup | 53 | 54 | 57 |
| Capabilities | 31 | 31 | 31 |
| CommentActivity | 17 | 17 | 16 |
| ChangeToken | 83 | 83 | 84 |
| Cleanup | 27 | 27 | 27 |
| OrphanRecovery | 3 | 3 | 3 |
| AssetSetup | 11 | 11 | 11 |
| AssetTask | 6 | 6 | 6 |
| AssetDocument | 6 | 6 | 6 |
| **Total** | **292** | **315** | **300** |

The first two columns are CI sessions (the second, run 43001415572); the third is a credentialed
local session of both entry points over the template's 60 items.

## People looked up for an assignee write, 2026-11-11

A source opted in to assignees (`config.assignees: true`) looks a person up by login with
`graphql::USER_IDS` before naming them in `assigneeIds`. The session's reconciliation of every
document's node count and point cost now covers that lookup too — bound to a login GitHub knows
in every slot — so the record moved by that one reconciliation call, to 242 requests, with the
same worst-case node count: the lookup selects no connection. The journey's own sources do not
opt in, so no other request moved.

## The board's open items, 2026-11-21

A task listing whose every status category is open reads the board through its own `is:open`
item filter, `graphql::OPEN_ITEMS`, instead of walking every page of the board and sweeping its
issue search. The session's reconciliation of every document's node count and point cost now
covers that read too, priced as the board's closed-item read is — the same selection under the
other filter — so the record moved by that one reconciliation call, to 243 requests and a node
count 10,150 higher. The journey's own listings name no status, so no other request moved.

## A text search read once for every kind, 2026-12-03

A source now reads the page of its issue search for one set of terms once per command, whatever
kind of record it is listing: a project or document listing narrowed to the same text as a task
listing before it reads the page that listing already fetched rather than sending the search
again. The journey's fixture wait lists its tasks and then its projects by the run's title
prefix, so that second search is no longer sent, and the record moved by that one search, to 242
requests and a node count 4,080 lower. `sources sanitize` sweeping projects and documents beside
tasks is what this is for: their searches cost a sweep nothing beyond the task search's pages.

## A listing narrowed by a projected field, 2026-12-03

A task listing narrowed by a projected text field (`task list --projected`) reads the board
through its own field filter, `graphql::FIELD_ITEMS` — the open-item read's selection under a
`<field>:"<value>"` filter and then a `no:<field>` one. The session's reconciliation of every
document's node count and point cost now covers that read too, priced as the open-item read is,
so the record moved by that one reconciliation call, to 243 requests and a node count 10,150
higher. The journey's own listings name no projected field, so no other request moved.

## A document's approval comment, 2026-12-09

A hosted document's approval is one comment on it, which a reader trusts only when the login the
token signs in as wrote it, so the source reads that login once with `graphql::VIEWER_LOGIN`. The
session's reconciliation of every document's node count and point cost now covers that read too —
it selects no connection, so it costs no node — and the record moved by that one reconciliation
call, to 244 requests and the same node count. The comment listing a document's approval reads is
the task comment read, now described as reading a task's or a document's comments; the journey
writes no approval, so no other request moved.

## The links this command wrote, 2026-12-09

An issue this command created is blocked by exactly the links this process has sent onto it
since — none when it was created, then each one a held-back batch or a later write sent — so a
later write of it in the same command reconciles its links against that record rather than
reading them again. Three of the journey's writes are of issues it created earlier in the
session, so the three `graphql::ISSUE_DEPENDENCIES` reads those writes sent are no longer sent,
and the record moved by them, to 241 requests and a node count 600 lower. What moved this is the plan-copy fix
that keeps a write from sending a link the issue already holds, which GitHub refuses as "Target
issue has already been taken".

## Batched document approval reads, 2026-12-15

The query-pricing reconciliation now exercises the batched document comment query,
including its viewer identity read. With all required variables bound, its two
pricing rounds have identical inputs and share one probe. This adds one request
and 10,000 nodes, bringing the session to 242 requests and 346,057 nodes. The live
journey itself sends no new reads; this records the added pricing probe rather than
changing a budget limit.

## A project read whole, 2027-01-01

Reading a plan became one request — `graphql::PLAN_LIGHT` for what may have moved, and
`graphql::PLAN_WHOLE`, `graphql::PLAN_OF_DOCUMENT` or `graphql::PLAN_MOVED` where a body is
needed — and the reconciliation of every document's node count and price now covers the four of
them: four more pricing probes, each charged nothing by its `dryRun`, taking the session from 240
requests and 350,958 nodes to 244 and 397,976. The journey itself reads no project this way, so no
other request moved. Two are priced at four points in `tests/point_cost.rs` because their page
variable can name a hundred items; what a plan is first asked for is a page of forty-five, two
points whole and one light.
