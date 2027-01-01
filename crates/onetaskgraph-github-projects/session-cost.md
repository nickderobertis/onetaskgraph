# What one session of the live journey costs

The GitHub Projects live journey reaches a rate-limited account that everything else this
repository does draws on too, and until this branch nobody had ever measured what it spends.
This is the measurement, and the before and after of the reduction taken against it.

<!-- llmlint: ignore[contracts_have_one_source_or_a_drift_gate] The golden-cost test derives these figures from the identical loopback journey and fails whenever this explanation and its checked-in fixture need to move together. -->
The terminal-status consistency journey adds two direct read-backs (20,200 worst-case
nodes), one narrow `cancelled` write, and the board-field halves of both terminal writes.
Those calls are deliberate: the shared real-GitHub and loopback journey now observes the
exact `Done`/`COMPLETED` and `Cancelled`/`NOT_PLANNED` pairs rather than inferring them from
the plugin's normalized status alone.

## What these numbers are, and what they are not

Two quantities, both taken offline:

- **Requests** — how many HTTP requests one whole session sends. Exact: the source makes the
  same calls against the fixture board as against GitHub.
- **Node count** — the sum, over every GraphQL request, of the **worst-case number of nodes
  the document it sent may return** under the bindings that request really used. That is
  `nodeCount`, which GitHub limits **per query** and refuses a query above before executing
  it. It is arithmetic over the document's own text, computed by
  `github-graphql-node-count`.

**Neither of them is rate-limit points.** `cost` is metered by GitHub per call across
everything one credential does in an hour, and a document well under the node limit says
nothing about what GitHub charged for it — two numbers against two limits. What observes
what a **session** spends in points is the accounting in `src/accounting.rs`, which fills its
per-budget figures from the `x-ratelimit-*` headers a credentialed session's own responses
carry and prints them at the end of every run. That report comes from the live journey in
`tests/live.rs`, which runs in this repository's required check; it is not something this
file's figures can stand in for. **No figure in this file is a measurement of points**, and
that does not change below.

**What is computed offline in points is a per-document price, and it lives elsewhere.**
`worst_case_point_cost` prices one document from its own text under the largest page sizes
this source can be driven with, and `tests/point_cost.rs` pins every document in
`graphql::DOCUMENTS` at what it costs, so a shared fragment that gives a reduction back moves
a number somebody has to change. GitHub is the authority on its own pricing, and the
credentialed lane asks it: the `rateLimit(dryRun: true)` probe it already sends per read
document reports GitHub's own `cost`, and the reconciliation fails naming both figures when
they disagree. **None of that is what a session costs.** It is one document at a time, a
worst case rather than a bill, and the two quantities this file measures over a whole session
are still requests and worst-case nodes; what a whole session consumes of the hourly
allowance is still reported only by a credentialed run's own `x-ratelimit-*` headers.

One of the reductions recorded here **is** about points, and says so: *The board's own
`Labels` field* below argues from GitHub's published pricing rule — the one
`tests/journey/budget.rs` states in full — rather than from anything this file measured. Read
that section as arithmetic over a rule GitHub publishes, which is a different kind of claim
from the two quantities above and a weaker one than the accounting's observation; the
reductions recorded before it claim nothing about points at all. What that section argued by
hand is now a pinned figure: `tests/point_cost.rs` records the board read at **2 points**,
which is that argument's own "about 2" as the released `github-graphql-node-count` computes
it.

## How they are taken

`a_whole_session_of_the_live_journey_costs_what_the_record_beside_it_says`, in
`tests/plugin.rs`, drives the whole of `tests/journey` — the same code the credentialed
target drives — against this crate's loopback fixture board, with no credential and no
third-party API. The session it measures is the **whole** one: the schema verification, the
reconciliation of every read document's node count and price against GitHub's own, the board
and field lookups, every declared capability, this run's own cleanup and the end-of-run
orphan sweep, beside every request the source itself sends.
`tests/fixtures/session-cost.txt` is the checked-in record of the figures below, and that
test fails when a session stops costing them.

Two things differ between the two drives, and neither changes what is sent. One is where
the calls go — the fixture board rather than `api.github.com`, which is what makes the
measurement free. The other is pacing: the fixture drive turns off the interval this source
spaces its own content-creating mutations by, which changes how long a session takes and
nothing about how many requests it makes or what each carries.

## Before and after

|                | before  | after   |
| -------------- | ------: | ------: |
| **requests**   |     120 |      98 |
| **node count** | 1757401 | 1757301 |

Per call, before:

```
    1       0  DELETE /repos/{owner}/{repo}/labels/{name}
    2       0  GET /repos/{owner}/{repo}/labels
    1       0  POST /repos/{owner}/{repo}/labels
    1       0  account allowance after the node-count reconciliation
    1       0  account allowance before the node-count reconciliation
    6       0  adding an issue to the board
    2     100  board page size probe
    6       0  creating an issue
    6       0  deleting an issue
    3       0  filing an issue under its project
    6       0  live artifact cleanup
    3     300  live artifact lookup
    1       0  live label attachment
    1       0  live origin field cleanup
    1       0  live origin field creation
    1       0  mutation contract introspection
   28       0  mutation type introspection
    1   56100  node-count reconciliation while reading a project's tasks
    1     200  node-count reconciliation while reading an issue's dependencies
    1     560  node-count reconciliation while reading one issue
    1  260150  node-count reconciliation while reading the board
    1       0  node-count reconciliation while reading the destination repository
    1   56100  node-count reconciliation while searching this board's issues
    1       0  nominated board lookup
    2  112200  reading a project's tasks
    9    1400  reading an issue's dependencies
    4    2240  reading one issue
    5  1043251  reading the board
    2       0  reading the destination repository
    2       0  recording a dependency
    4  224400  searching this board's issues
    1       0  updating an issue
    4     400  writable field discovery
   10       0  writing a board field
```

After: `tests/fixtures/session-cost.txt`, which the test above holds the session to.

## What the budget precondition added afterwards

The reduction's two figures above are a comparison of the reduction, and they stand. What
`tests/fixtures/session-cost.txt` records **now** is one request more — **99 requests, node
count 1757301** — because the budget precondition that landed after it makes one:
`GET /rate_limit`, the account's allowance, before the session does any of the work it
exists to do. That read is deliberately in the record rather than outside it, so what the
gate itself costs is measured beside everything else instead of assumed; the node count is
untouched, because a REST call sends no document.

Nothing about the reduction moved. The rows are the reduction's rows plus one, and every
figure in the table above is still what those two changes were worth.

## The board's own `Labels` field, and what dropping it moved

`graphql::BOARD` was the last document selecting
`... on ProjectV2ItemFieldLabelValue{labels(…)}` — the shared `board_issue!` fragment had
already stopped, which is what took the three issue reads under GitHub's node limit. It is
now out of the board read too, and an item's labels come from its content's own `labels`
connection on every path.

In the two quantities this file measures offline, again in the record's own frame:

|                | before  | after  |
| -------------- | ------: | -----: |
| **requests**   |      99 |     99 |
| **node count** | 1757301 | 504801 |

**Not one request either way** — the selection was a field of a document already being
sent — and **1,252,500 worst-case nodes gone, 71% of the session's whole total.** The whole
of it lands in the two rows that send that document: `reading the board` goes from 1043251
nodes over 5 requests to 40751 over the same 5, and the one-request
`node-count reconciliation while reading the board` from 260150 to 10150. Every other row of
the record is byte-for-byte what it was, and `tests/node_count.rs` pins the document itself
at **260,150 → 10,150** nodes.

**This one is about points, which nothing here measures.** The published rule
`tests/journey/budget.rs` states in full is that a call costs `max(1, round(A / 100))`,
where `A` sums, over the call's connections, the product of the page sizes strictly above
each. That label connection sat under `fieldValues(first: 50)` under `items(first: 100)`, so
GitHub resolved it **5,000 times** for one page of board items — against roughly 202 for the
whole of the rest of that document. So `A` for a board read falls from about 5,202 to about
202, and `round(A / 100)` from about **52 points to about 2**. That is arithmetic over
GitHub's own rule rather than an observation: what observes points is still the accounting,
from the `x-ratelimit-*` headers a credentialed run's own responses carry, and this file
measures requests and worst-case nodes and nothing else.

What is given up is nothing. GitHub derives that field from the item's content: for `Issue`
content it *is* the issue's own labels, which the same document selects one level up, and a
`DraftIssue` exposes no `labels` field and cannot carry a value of the board field either —
`LABELS` is absent from `ProjectV2CustomFieldType`, so no project can create such a field,
and `ProjectV2FieldValue`, the whole of what `updateProjectV2ItemFieldValue` accepts, offers
no label member, so no item type's value is writable. A draft therefore reports no labels,
which is what it reported before this change too.

## Making a missed board membership recoverable, and what that document costs

Every document that reaches an issue carries a *page* of `Issue.projectItems` — the board
half of that issue — and this board's own entry can sit past it. That used to be refused,
naming the connection, because with no way to read the rest of it an unreached entry could
not be told from an issue this board really does not hold. `graphql::ISSUE_BOARD_ITEMS` is
the read that tells them apart: one issue's memberships and nothing else, resumed from the
page's own cursor and walked to exhaustion.

In the two quantities this file measures offline, in the record's own frame:

|                | before | after  |
| -------------- | -----: | -----: |
| **requests**   |     99 |    100 |
| **node count** | 504801 | 509901 |

**One request more, and 5,100 worst-case nodes.** Both are the same one thing, and it is
not a read of the board at all: the node-count reconciliation asks GitHub about every query
document this source sends, so a seventh document is a seventh probe, and 5,100 is that
document's own worst case as `tests/node_count.rs` pins it. **The session makes no recovery
read**, and that is the finding rather than an omission — every item on the fixture board
sits on one board, so its memberships arrive exhausted and there is nothing to recover.
That is what this costs a deployment whose issues sit on one board: nothing. Every other
row of the record is byte-for-byte what it was.

## The board memberships a read carries, and what shrinking them moved

`BOARD_ITEMS_PAGE_SIZE` — the page of `Issue.projectItems` that rides along on every
document reaching an issue — was ten and is now **three**. It sits under a page of a
hundred issues, so it multiplies through `SEARCH_ISSUES`, `SUB_ISSUES` and `ISSUE`, and
every point of it is paid whether or not any issue is on a second board. What had kept it
generous was the refusal above; with a miss recoverable, a constant that had to be generous
can be small.

In the two quantities this file measures offline, again in the record's own frame:

|                | before | after  |
| -------------- | -----: | -----: |
| **requests**   |    100 |    100 |
| **node count** | 509901 | 222516 |

**Not one request either way** — a page size is a bound on what a document may return
rather than on how many are sent — and **287,385 worst-case nodes gone, 56% of the
session's whole total.** The whole of it lands in the six rows that carry the fragment or
ask about it: `searching this board's issues` goes from 224400 nodes over 4 requests to
81600 over the same 4, `reading a project's tasks` from 112200 to 40800 over 2, and
`reading one issue` from 2240 to 812 over 4; the three matching reconciliation rows move
with them, 56100 → 20400, 56100 → 20400 and 560 → 203. Every other row of the record is
byte-for-byte what it was, and `tests/node_count.rs` pins the documents themselves at
**56,100 → 20,400** for both the search and the sub-issue read and **560 → 203** for the
issue read.

**Three is chosen against the recovery read's cost, which is a property of the product
rather than of this instrument.** At one, a deployment whose issues commonly sit on two or
more boards would pay that further request *per issue* — order N, against the one page read
per hundred issues a board-scoped read costs today. At three it is reached only by an issue
on four or more boards at once, which keeps the recovery path exceptional rather than
routine for a plausible deployment.

**One observation that is deliberately not a reason.** The estimate in
`tests/journey/budget.rs` divides by the smallest page size this source binds, which was ten
and is now three, so shrinking this constant loosens that bound: the estimate rises from 702
points to 934 even as the session's worst-case nodes fall by more than half. That is real,
and it is recorded here as an observation. It is **not** what chose the value — an estimate
deliberately sized high, whose job is to refuse a run rather than to describe one, must not
be what picks a production constant.

## Comments on a task, and what the five documents behind them moved

A task's comments are its issue's comments, so this source now sends five documents it did
not: `graphql::ISSUE_COMMENTS` and `graphql::COMMENT_ISSUE`, which are queries, and
`ADD_COMMENT`, `UPDATE_COMMENT` and `DELETE_COMMENT`, which are mutations. The journey drives
none of them against the board — nothing it proves reaches a comment — so what moved is the
two things the journey does for **every** document this source sends.

In the two quantities this file measures offline, in the record's own frame:

|                | before | after  |
| -------------- | -----: | -----: |
| **requests**   |    100 |    103 |
| **node count** | 222516 | 222616 |

**Three requests more, and 100 worst-case nodes.** Two of the requests are the node-count and
point-cost reconciliation asking GitHub about the two new query documents —
`reading a task's comments` at 100 nodes, which is its one `comments(first:)` connection and
nothing multiplied through it, and `reading which issue a comment is on` at none. The third is
the contract schema introspection: three mutations bring three input and three payload types,
thirty-four mutation types in all, with a draft read type alongside them. At GitHub's cap
of two capped selections a document, that is
**nine** documents rather than eight. The three mutations are not reconciled, because
`rateLimit` cannot be asked about a mutation; `tests/point_cost.rs` pins each of the five at
one point. Every other row of the record is byte-for-byte what it was.

The estimate in `tests/journey/budget.rs` moves with the record, as it is built to: **934
points to 941** against the GraphQL budget, and the REST estimate unchanged at 5 requests.

## Safely reconciling configured status options

The guarded status-options operation snapshots the board's `Status` options and every
item's assignment before it writes. The credentialed journey does not invoke that
operator-only operation, but its read document is still reconciled against GitHub beside
every other query document this source can send.

In the two quantities this file measures offline, in the record's own frame:

|                | before | after  |
| -------------- | -----: | -----: |
| **requests**   |    103 |    104 |
| **node count** | 222616 | 227766 |

**One request more, and 5,150 worst-case nodes.** Both belong to the one
`node-count and point-cost reconciliation while snapshotting board Status options and
assignments` row. The session makes no status-options snapshot itself, so every other row
of the record is byte-for-byte what it was. The precondition's estimate includes every
query document this source can send even when the journey does not call it, so the
GraphQL estimate rises from **941 to 961 points**; the REST estimate stays at 5 requests.

<!-- llmlint: ignore[contracts_have_one_source_or_a_drift_gate] The golden-cost test regenerates session-cost.txt from the identical loopback journey, and these totals are read off that record: the test fails whenever this explanation and its checked-in fixture need to move together. -->
That change and the terminal-status consistency journey above landed independently of one
another, each measured against the same 103-request record, and the record now carries
both: **110 requests and 248,169 worst-case nodes** — the snapshot document's one request
and 5,150 nodes beside the consistency journey's six requests and 20,403 nodes, with no row
that the two changes both moved.

## The estimate the gate is sized from, and what it is not

`tests/journey/budget.rs` derives what this session will cost each of GitHub's two budgets
from the record above and a cost model it states in one place: **702 points** against the
GraphQL budget and **5 requests** against the REST one — 1955 points before the board read
stopped selecting the board `Labels` field. That is an *estimate*, deliberately
high — it is what refuses a run rather than what a run spends, and an estimate that is too
low is the thing that exhausts a shared budget.

**It is still not a measurement of points, and neither is anything else in this file.** What
observes points is the accounting, from the `x-ratelimit-*` headers a credentialed
session's own responses carry. What the gate adds is that the session report now prints the
estimate beside those figures, so a run says how far the model was from GitHub's own numbers
rather than asking anybody to trust it.

## What was kept, and what each change measured

Both changes landed in one commit, so read each summary's arithmetic off the per-call rows
rather than off the totals: subtracting the two totals gives their sum, not either one. The
intermediate figures below are measured rather than derived — the same session, driven with
only the first change applied, costs 100 requests and 1757401 nodes, which is 99 in the
table's frame. Every request figure in this section is in that frame, the reduction's own:
it sets the budget precondition's one `GET /rate_limit` aside, because that read landed
after the reduction and is no part of what either change was worth. The node counts need no
such reading — a REST call sends no document.

**Eight introspections instead of twenty-nine.** The schema verification asked GitHub for
the `Mutation` type and then for each of twenty-eight input and payload types, one request
each — the `mutation contract introspection` (1) and `mutation type introspection` (28) rows
of the before record, twenty-nine requests in all. GitHub allows any number of aliased root
fields on one query and `__type` is not a connection, so the contract folds into documents
that add nothing to the node count. What bounds the fold is a separate limit: **GitHub caps
how many times one document may select a given introspection field, at two.** A first
version of this change put all twenty-nine roots in one document and GitHub refused it
outright — `INTROSPECTION_LIMIT_EXCEEDED`, *"__Type.fields (14), __Type.inputFields (15)"* —
which cost the whole request rather than part of the answer, and which only a credentialed
run meets, because the loopback board answers whatever it is asked. So the fold is batched
to that cap: fifteen `inputFields` selections and fourteen `fields` ones, two of each per
document, is **eight** documents. Every name, input, payload, member and type signature the
checks held GitHub to is still asked for, from the same two tables. Those twenty-nine
requests become the eight `mutation schema introspection` rows of the after record: **29
replaced by 8, a net reduction of 21.**
**120 → 99 requests; node count unchanged at 1757401.**

`no_introspection_document_selects_a_capped_field_more_often_than_github_allows`, in
`tests/plugin.rs`, holds the batch to GitHub's own stated number and to asking about every
type exactly once, so a later fold cannot buy requests back by re-tripping that cap or by
dropping a type.

**One walk of the board's field connection instead of two.** `ensure_origin_field` and
`live_write_status` each read the project's fields for themselves, and one read answers
both — nothing the first creates can change what the second reads, because the `Status`
field was on the board before either ran. It is the `writable field discovery` row, which
falls from 4 requests and 400 nodes to 3 and 300: the last of the 22 requests the two
changes remove between them, and the whole of the node-count move.
**99 → 98 requests; 1757401 → 1757301 nodes.**

## The three places this step was told to look

Every figure in this section was measured **before** the board read stopped selecting the
board's own `Labels` field, so its node counts are in the frame of the 1757301-node session
above rather than the 504801-node one. None of the three findings turns on the size of that
number — each is a comparison between two sessions measured the same way, and all three came
out *no change kept* — so they are left as they were recorded rather than re-run.

**The lane's own setup, residue sweep and cleanup.** This is where both kept changes came
from, above. What is left there is not slack: the two allowance reads either side of the
node-count reconciliation are the observation that asking is free, the two board page-size
probes are the assertion that `max_page_size` is GitHub's own connection maximum and not a
guess, and each artifact-lookup and label-listing request is either a sweep or the
confirming re-read that says the sweep worked. The six documents of the node-count
reconciliation cannot be folded into one: `rateLimit(dryRun: true)` reports the count for the
whole operation it sits in, so merging six documents would answer their sum and reconcile
none of them.

One further candidate was examined and **rejected**: the cleanup deletes each artifact's
board item and then its issue, and on GitHub deleting an issue is understood to remove the
project items whose content it was, which would make the first of those two redundant and
save six requests a session. It is not kept, because this instrument cannot settle it — a
fixture board modelling that behaviour would only be answering back the assumption that was
put into it, and the property is GitHub's to demonstrate.

**The source resolving the same board and repository repeatedly.** Measured directly, as a
pair. Adding one more source instance to the journey and listing tasks through it costs
**one more request and 260150 more worst-case nodes**, and the whole of that lands in one
row, `reading the board`, which goes from 5 requests and 1043251 nodes to 6 and 1303401.
Making that same extra read through a source the journey already has costs **nothing at
all** — not one request and not one node — because a source holds its board and its
destination repository for its own lifetime and shares neither with the next one. So what this session pays really does scale
with the number of commands the journey stands in for rather than with how much it reads.
**No change is kept.** Every source this journey builds is load-bearing: the read-configured
one proves that a source configured with no `status_mapping` reads the board, each rebuild
inside `await_on_board` is what makes GitHub's own view visible rather than the writing
source's record of itself, and the rebuild the fixture settling loop makes per attempt is
what makes a change nothing here wrote visible at all — the label attached out of band, and
each further item GitHub has not reported yet. That loop settles on the first attempt
against this fixture and so builds exactly one source here, which is why the row above is
what it is; against GitHub it builds one more per attempt it has to make, because a source
answers every board question from one read and asking the same one twice asks GitHub once.
Collapsing any of them would buy one request by deleting a proof.

**The page sizes the source asks for.** Measured by driving the journey with its page limit
at 100 and at 5, against 50 as it stands. All three are whole sessions as this branch now
sends them, so each includes the budget precondition's one request:

| journey page limit | requests | node count |
| ------------------ | -------: | ---------: |
| 100                |       99 |    1757701 |
| **50 (kept)**      |   **99** | **1757301** |
| 5                  |       99 |    1756941 |

The finding is that **a caller's limit reaches the wire in exactly one document** — the
dependency read — and nowhere else: this source filters before it pages, so every other read
binds `MAX_PAGE_SIZE` whatever the caller asked for, and the other two sessions above differ
from the kept one in that row alone. `reading an issue's dependencies` carries 1800 nodes at
100, 1400 at 50 and 1040 at 5, over 9 requests in all three, which is both the whole 760-node
spread in the table — 400 nodes above the kept limit and 360 below it — and why every row of
it reads the same request count. **No change is kept.** Raising the limit costs nodes for nothing, and
lowering it looks free here only because this fixture board holds fewer rows than a page:
the round trip a smaller page buys appears on a board with more rows than the limit, which
is the half of the trade this instrument cannot see. `MAX_PAGE_SIZE` itself is out of
scope — making the source read less is a different decision from making it affordable.

## What a project copy costs, and what moved it

The live journey above is one kind of session. The one that spends this account's GraphQL
allowance day to day is different: an engine projecting a run onto a board copies the
project again on every node's status change, and until this change every such copy read
the whole project to find out what had changed. What a copy costs now has a record of its
own, `tests/fixtures/copy-cost.txt`, in the same two quantities and the same per-call shape
as this file's — requests, and each GraphQL request's worst-case node count under the
variables it really sent — **and no figure in it is points either.**

It is taken by `a_project_copy_into_a_board_costs_what_the_record_beside_the_session_record_says`
in `crates/onetaskgraph-github-projects-e2e/tests/e2e/copy_cost.rs`, which drives the compiled binary against
the loopback fixture board the copy journeys use, with pacing off. It lives in the binary's
crate rather than beside its record because a copy is the engine's and no plugin crate may
depend on the engine; every request the board served is named and counted through this
crate's own `accounting`, so the two records cannot count one document two ways. The four
copies it measures are:

- **(a)** a whole copy of a project of 10 tasks the board does not hold yet;
- **(b)** the same whole copy again, unchanged, with every item recording the destination
  item it landed on at `onetaskgraph.origin` — the shape a write-back's shadow project has;
- **(c)** a member copy of that project naming one task whose status changed;
- **(d)** the same one-member copy of a project of 3 tasks.

|                         | before (a) | after (a) | before (b) | after (b) | (c)  | (d)  |
| ----------------------- | ---------: | --------: | ---------: | --------: | ---: | ---: |
| **requests**            |         69 |        68 |         47 |        23 |    9 |    9 |
| **node count**          |      53150 |     32750 |      19452 |     14583 | 1209 | 1209 |

The **after** columns are this reduction's own after, and (b) has moved once since: reading a
board through both of GitHub's enumerations of it, below, adds a search to it.
`tests/fixtures/copy-cost.txt` is what a copy costs now and the record the test holds a copy
to; the columns here are a comparison of one change and stay as they were taken.

Per call, before, measured on the same harness against the engine as it stood at 0.2.28:

```
(a)
   11       0  adding an issue to the board
   11       0  creating an issue
   10       0  filing an issue under its project
   11    2200  reading an issue's dependencies
    1   10150  reading the board
    1       0  reading the destination repository
    2   40800  searching this board's issues
   22       0  writing a board field

(b)
   12    2400  reading an issue's dependencies
   34    6902  reading one issue
    1   10150  reading the board
```

After: `tests/fixtures/copy-cost.txt`, which the test above holds every copy to.

**(a) 69 → 68, and (b) 47 → 23: each item's target resolved once.** A project copy planned
the project and every member to learn their destination ids, then planned each of them again
to land it, and compared each against a third read of the same destination item — and read
the project a fourth time to decide whether it had settled. Now every item is read and its
target decided once, before anything is written, and the read that found the target is the
read the comparison uses. In (b) that is the whole move: `reading one issue` falls from 34
to 11, one per item, and `reading an issue's dependencies` from 12 to 11. In (a), where no
item has a target yet, it is the second board-scoped search for the project's counterpart.
The one `reading the board` left in (b) is the walk for items the source no longer holds,
which a whole copy keeps because it was not told which members it carries.

**(c) and (d): 9 requests each, and the same 9.** A member copy reads, compares and writes
the project and the members it names and nothing else, runs no walk for orphans, and so does
not grow with the members it leaves alone. Its 9 are all reads and writes of one issue:
the project's issue and the member's issue, each read once for its target and its edges;
the member's issue read once more by the write, which takes the board's id and the
definitions of the `Status` and origin fields from that issue's own board entry instead of
from every page of the board; the member's blockers read before they are reconciled; the
update; and its two field writes. The test holds that by the documents sent — none is the
board read, the board-scoped search or a project's sub-issue walk — and by the node ids its
issue reads carry.

Two changes in this crate are what took the board out of (c) and (d), and both cost nothing
in the quantities above: neither adds a request or a node to any document.

- **`graphql::ISSUE_DEPENDENCIES` selects the issue's own `body`.** An issue's edges into
  other sources are recorded in its body, and reading them used to walk the board for that
  one field of one item. They now come out of the dependency read already made. A draft,
  whose body that read cannot carry, still reads the board.
- **The board entry every issue read carries names the board's `id`.** With it and the
  field definitions each value names, an update of an item this board holds reads that item
  rather than the board. An item that cannot say enough — one with no board entry naming
  the board, no value of the origin field, or no `Status` value when the write carries a
  status — is not guessed at: the write reads the board exactly as before. **That fallback
  costs one request more than it did** when the command has not already read the board —
  the item read that could not describe it — and nothing more once it has, because a board
  this command read is used as it is. A copy whose items were written by a copy, as a
  projection's are, does not take it.

What stays as it was: a member the copy names that records no origin is still looked for
by origin before it is created — that is correctness, not slack — and creating an item
still reads the board, which a create needs for the repository it files the issue in.

## Reading a board through both of GitHub's enumerations of it, and what that costs

A whole-board read now sends the board-scoped issue search beside `graphql::BOARD`, because
neither of GitHub's two enumerations of one board is complete on its own. `ProjectV2.items`
is a projection GitHub rebuilds behind the write, and an item added with
`addProjectV2ItemById` can be missing from it for minutes; the search reports the same item
within seconds. The reasoning and the measurements behind that are in the crate
documentation, at `GitHubProjectsSource::board`. This section is only what it costs.

<!-- llmlint: ignore[contracts_have_one_source_or_a_drift_gate] What this states is a
difference between two committed states of `tests/fixtures/session-cost.txt`, which is not a
value any source holds and so is not a second spelling of one. The fixture itself cannot move
in silence: `a_whole_session_of_the_live_journey_costs_what_the_record_beside_it_says` fails
on any change to it and its message names this file as the place to say what moved — which is
the same reconciliation the directive at the head of this file records, for the same reason. A
section of this file that may state no figure could not record what a change cost, which is
the whole of what this file is. -->
What it moves, in the two quantities this file measures offline: **one request more over the
whole session, and 20,400 worst-case nodes more.** One row moves, `searching this board's
issues`, by one request. Every other row of the record is byte-for-byte what it was, `reading
the board` included. The totals are `tests/fixtures/session-cost.txt`, which is the one place
they are written down and the one the test holds a session to.

One request rather than one per board read is the whole point of
`GitHubProjectsSource::search_cache`. A board read and a project listing are two questions
about the same board, and both of them now want that search: reading it once per source is
what keeps a session that reads the board several times from buying a search each time.
`tests/fixtures/copy-cost.txt` is where that shows most plainly — a whole project copy already
searched once and searches once still, and what moves there is the **repeat** copy, which read
the board without ever listing a project and so had no search to share.

The estimate in `tests/journey/budget.rs` moves with the record, as it is built to: one more
`SEARCH_ISSUES` at its worst-case price against the GraphQL budget, and the REST estimate
unchanged. It is not restated here, because it is not a figure anybody writes down — it is
computed from the record above on every run and printed beside what the session was really
attributed.

What this does not buy is a reduction anywhere: it is a request spent to make a read correct,
and it is spent on every command that asks a question about the whole board. A command that
asks about one project still asks that project — `graphql::SUB_ISSUES`, no board read and no
search — so nothing about the cost of the reads this source was shaped to make instead of a
board read has changed.

## Answering a question about one known item without listing the board, and what that moved

Every question this source asks about **one item it already names by id** now reads that
item: the destination of an update, the project a new item is filed under, a same-source
far end a dependency names, a status write, a draft's dependency slot, the delete that takes
back an item a copy made, and a draft read by its id. Whether the item is on the board is
decided by its own `Issue.projectItems`, or a draft's own board item, and never by looking
for it in `ProjectV2.items` — which lags, and which on this host's 842-item `plans` board
refused two items GitHub itself placed on it. What a write needs of the board that the item
does not carry comes from `graphql::BOARD_FIELDS`, the board's `id` and `fields` with no
`items`. The crate documentation states the rule and the evidence; this section is what it
costs.

That **supersedes two statements above**, in *What a project copy costs*: an update whose
item cannot say enough no longer "reads the board exactly as before", and creating an item
no longer reads the board. Both read the board's fields instead, and only when no listing
this command already holds can supply them.

<!-- llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] Every figure in this
block is a difference between two committed states of `tests/fixtures/session-cost.txt`, which
is not a value any source holds. The record itself cannot move in silence:
`a_whole_session_of_the_live_journey_costs_what_the_record_beside_it_says` fails on any change
to it and names this file as where to say what moved. A section that could state no figure
could not record what the change cost, which is the whole of what this file is. -->
In the two quantities this file measures offline:

|                | before | after  |
| -------------- | -----: | -----: |
| **requests**   |    111 |    113 |
| **node count** | 268569 | 238475 |

Six rows move, and nothing else does:

- **Two reconciliation probes are new**, one per new document: `reading one draft` (153
  worst-case nodes) and `reading the board's fields` (50). The credentialed lane asks GitHub
  about every read document, so a document added is a probe added.
- **One whole-board read became two small reads.** A write in the journey that used to list
  the board to find an item it already named — one `reading the board` page (10,150 nodes)
  and the search beside it (20,400) — now reads that item (`reading one issue`, one more
  request, 203 nodes) and the board's fields (`reading the board's fields`, one request, 50
  nodes).

So the session sends two requests more and 30,094 worst-case nodes fewer. The request count
rises only because the lane probes each new document; on the board itself one read of an
item and one of its fields replace a paged listing whose cost grows with the board, which on
an 842-item board is nine `ProjectV2.items` pages plus every page of the search.
<!-- llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate] -->

`tests/fixtures/copy-cost.txt` does not move. A copy's engine lists the destination's items
to match what it writes, and a board listing this command already holds supplies the board's
fields, so no copy in that record makes a fields-only read. What changes is that the listing
is no longer asked whether an item is there: every item the copy names is read by its own id.

The estimate in `tests/journey/budget.rs` moves with the record, as it is built to, and is
not restated here.

## The targeted update of one task, and what it costs beside a member copy

A projection's every settlement was a member copy, (c) above: the project item and the
member, each read for its target and its edges, then the member rewritten whole — title,
body and state, the origin field, the status field and a `blockedBy` reconciliation —
whichever field had changed. `task update` (`TaskSource::update_task`) writes one existing
task's named fields and nothing else, and `tests/fixtures/copy-cost.txt` now records two
more rows of it, taken by the same test on the same loopback board and in the same two
quantities — requests and worst-case node count, **not points**:

- **(e)** a targeted update of one of the 10 tasks (a) landed, naming what a settlement
  names: its status, three metadata keys set and one removed;
- **(f)** that same update again, when the task already holds every value it names.

|                    | (c) member copy, before | (e) targeted update, after | (f) nothing differs |
| ------------------ | ----------------------: | -------------------------: | ------------------: |
| **requests**       |                       9 |                          3 |                   1 |
| **mutations**      |                       3 |                          2 |                   0 |
| **node count**     |                    1209 |                        456 |                 456 |

(e) is one read of the issue, one write of the `Status` field, and one `updateIssue` carrying
the body — its visible content and its metadata slot together — last. It reads no project item,
no dependency connection and no board, and it never writes the origin field, because an
update is of an item whose origin already is what it is. (f) is the read alone: nothing
differs, so nothing is sent. The test holds both to the record, and asserts on its own that
(e) sends fewer requests than (c) and no more mutations, that (f) sends no mutation, and that
each reads the one issue exactly once.

That is the whole engine call, not only the source's half: `Engine::update_task` reads
nothing of its own — the source answers with the task as its writes left it, the fields it
wrote and the `delivers` it held before, which is everything the engine reports — so the
three requests are all the command sends for a task that delivers nothing. A task that does
deliver something adds the reads and writes of keeping each delivered task in step, exactly
as `task status set` does. A terminal status adds its close to the same `updateIssue`, and an
open status crossing from closed reopens in it; a priority that changes rides in the same field
request as the status option; edges that differ cost the `blockedBy` difference, and a far end
not already blocking the item is read by its own id.

## A task copy that follows the link its last copy recorded, and what that moved

A copy now records where each item landed on the item it copied, at `onetaskgraph.copies`,
and the next copy of that item reads its counterpart by id instead of searching the board
for an item whose origin names it. Filing a task under its project follows the project's own
link the same way. `tests/fixtures/copy-cost.txt` records two more rows, taken by the same
test on the same loopback board and in the same two quantities — requests and worst-case
node count, **not points**:

- **(g)** `task copy` of one of the 10 tasks (a) landed, its status changed, after (a)
  recorded every item's link;
- **(h)** the same `task copy` with every link removed, which is how every re-copy of a task
  on its own was found before a copy recorded one.

<!-- llmlint: ignore[contracts_have_one_source_or_a_drift_gate] Held by a drift gate: the copy-cost test in `crates/onetaskgraph-github-projects-e2e/tests/e2e/copy_cost.rs` measures (g) and (h), holds `tests/fixtures/copy-cost.txt` to them, and fails unless this table's two rows state the same figures. -->
|                    | (h) found by searching | (g) found by the link |
| ------------------ | ---------------------: | --------------------: |
| **requests**       |                      4 |                     3 |
| **node count**     |                   4471 |                   912 |

(h) asks the board once for the item whose origin is the task and once for the item whose
origin is the project the task is filed under (`looking up the items copied from one origin`,
the lookup described under *Asking GitHub the narrower question* below), and neither grows
with the board. (g) sends neither: it reads the task's issue and its project's issue by their
node ids — one `reading one issue` more than (h) — and writes exactly what (h) writes. The test asserts on its own that (g)
sends no board read and no board-scoped search, that (h) sends the two origin lookups and no
board read or board-scoped search, and that both copies update the one item.

Rows (a) to (f) do not move. The link a whole copy records is written to the Markdown
folder the plan lives in, which sends the board nothing, and every copy in (b) to (f) is of
items whose own origin already names the board item, which records nothing.

## Re-taking the fact comment activity rests on, and what that costs

`filter_by_comment_activity` is answered with the board-scoped issue search's `updated:`
qualifier, which is exact only while GitHub moves an issue's `updatedAt` when one of its
comments is edited. That is GitHub's behaviour rather than this repository's, so the journey
re-takes it on every run: `an_edited_comment_moves_its_issue_and_is_selected_since` writes a
comment, reads the issue's `updatedAt`, edits the comment, reads it again, comments on a
second issue, and asks for the tasks commented on since an instant between the two.

<!-- llmlint: ignore[contracts_have_one_source_or_a_drift_gate] As the section above: a difference between two committed states of `tests/fixtures/session-cost.txt`, held by the session-cost test, which fails on any change to that record and names this file as the place to say what moved. -->
What it moves: **thirteen requests more over the whole session, and 42,015 worst-case nodes
more.** Two `adding a comment`, one `editing a comment` and the `reading which issue a comment
is on` that edit makes first; five `reading one issue` — the two `updatedAt` reads and the
task read each comment write makes; two `searching this board's issues`, the comment-activity
read before the edit and after it; and two `reading a task's comments`, the confirmation of
the two candidates the second search named. Every other row is what it was.

GitHub reports `updatedAt` to the whole second, so on the credentialed lane that leg may
spend a little more than the record says, and only to keep its assertion about GitHub's
behaviour rather than its clock: an edit GitHub stamps before the instant is made again, and
the issue's `updatedAt` is read again, each a bounded number of times a second apart, until it
reaches the instant; the bounds are in
`an_edited_comment_moves_its_issue_and_is_selected_since`. The loopback board stamps each
write a second after the last and answers the first read current, so the recorded session
makes neither retry and the record is unchanged.

## Asking GitHub the narrower question, and what that moves

A task read carrying a text, metadata or origin predicate no longer reads the board: text and
metadata are one board-scoped issue search carrying the phrases, and an origin is
`graphql::ORIGIN_LOOKUP` — the board's own field filter and the body-mirror search in one
request. A copy's second rule asks the destination that origin lookup instead of walking it.
Two writes stopped reading what they already knew: an issue this write created is blocked by
nothing, so its `blockedBy` is not read before it is reconciled, and a project this copy
created holds nothing it did not file, so the copy does not walk the destination for orphans
under it.

<!-- llmlint: ignore[contracts_have_one_source_or_a_drift_gate] As the sections above: a difference between two committed states of `tests/fixtures/copy-cost.txt` and `tests/fixtures/session-cost.txt`, each held by its own test, which fails on any change to that record and names this file as the place to say what moved. -->
**`copy-cost.txt`.** (a), the first whole copy of a project of ten tasks, goes from 68
requests and 32,750 worst-case nodes to **67 and 29,600**: ten origin lookups at 915 nodes
each replace the board read, the eleven dependency reads of issues the copy had just created,
and the orphan walk under a project it had just created, and one read of the board's fields
replaces what the board read used to answer for the writes. (b) to (g) do not move. (h), the
task copy found without a link, keeps its 9 requests and goes from 31,356 worst-case nodes to
**22,121**: the one origin lookup, at 915, replaces the whole-board read at 10,150. Two rows
are new: (i), a `task copy` finding its counterpart written the way the release before this
one wrote it — its origin in the board field and not in the body, and no link on the task it
came from — in 4 requests, and (j), a `task copy` finding none and creating, in 7. Neither
reads the board.

**`session-cost.txt`.** The session goes from 126 requests and 280,490 worst-case nodes to
**128 and 352,105**, and this is the one record that grows. The journey lists its own
artifacts by title and searches for a body marker many times over from one long-lived
source, and every one of those listings used to be answered from one whole-board read the
source kept; each distinct question is now one search of its own. The loopback board is one
page, so a whole-board read costs it one request and the per-question search looks dear
beside it; on a board of hundreds of items a whole read is a page of `ProjectV2.items` and a
page of search per hundred items, paid again by every fresh source, and the narrowed search
stays one page. `a_text_metadata_or_origin_query_costs_the_same_on_a_board_of_several_pages`
in `tests/plugin.rs` holds that: each of the three questions sends the same requests to a
board of four pages as to a board of one, while the unnarrowed read beside them does not.

Every line of the record that moved, and nothing else moved:

| Line | Requests | Nodes | Why |
|---|---|---|---|
| `searching this board's issues` | 6 → 10 (+4) | 122,400 → 204,000 (+81,600) | each distinct title or marker listing is its own narrowed search rather than a share of one kept board read |
| `reading the board` | 4 → 3 (−1) | 30,601 → 20,451 (−10,150) | the listings those searches answer no longer read the board |
| `reading the board's fields` | 1 → 2 (+1) | 50 → 100 (+50) | a write that used to take the fields from the kept board read now reads them on their own |
| `reading an issue's dependencies` | 9 → 4 (−5) | 1,400 → 400 (−1,000) | an issue this write just created is blocked by nothing, so its `blockedBy` is not read |
| `reading a task's comments` | 2 → 4 (+2) | 200 → 400 (+200) | the comment-activity read now also considers the existing items this source wrote; the loopback board reports no `updatedAt` for an issue nobody commented on, so neither is ruled out without reading its comments. GitHub always reports one, and an item written before the instant is ruled out without a read |
| `node-count and point-cost reconciliation while looking up the items copied from one origin` | 0 → 1 (+1) | 0 → 915 (+915) | a new line: the one reconciliation of the new `graphql::ORIGIN_LOOKUP` document, as every other document has one |
| **total** | **126 → 128 (+2)** | **280,490 → 352,105 (+71,615)** | |

## Bounded narrowing searches

The paging contract is stated in the plugin's cost table and
[plugin protocol](../../docs/plugin-protocol.md#github-projects-narrowing-search-paging),
reconciled by `the_published_paging_contract_matches_its_constants_and_both_documents`.
The opaque cursor's golden is `tests/fixtures/search-cursor-v4.json`. Version 3 replaced
the initial draft's independent nullable position and exhaustion flag with a tagged
connection state and carries pending own-write ids for a new process to resolve by
node id only when its page needs them. Version 4 adds how many rows of the page at that
position were already handed out, because pages are now sent at one fixed size and a smaller
limit is sliced from one. A zero offset and empty own-write ids are omitted.

The loopback live-journey session golden moves only these lines:

| Line | Requests | Nodes | Why |
|---|---|---|---|
| `searching this board's issues` | 10 → 16 | 204,000 → 90,984 | bounded searches use smaller pages; differently sized asks have distinct cache entries, and exact-sized pages can require a resume to complete own writes absent from the index |
| **total** | **128 → 134** | **352,105 → 239,089** | six additional small reads, 113,016 fewer declared nodes |

**Fixed page sizes.** The credentialed lane then caught GitHub ordering one search
differently at different page sizes: three issues came back in one order at a page of
twenty and in another a row at a time, so a walk in pages of one disagreed with one whole
page. A page is therefore no longer sized to the rows still needed: every page of a
narrowing search is twenty rows (`SEARCH_PAGE_SIZE`), at the same one point any smaller
page costs, and a limit is sliced from the pages it needs, so a paged walk and a whole
read send the same requests. Twenty rather than a hundred for the later pages too, because
GitHub prices this document by rows — five pages of twenty cost what one of a hundred
does — while a fixed hundred-row later page would cost every `--limit 20` resumed in a new
process five points instead of one. What it costs instead is requests: an answer of 130
matches is seven requests rather than two, at the same points. `a_paged_walk_reaches_one_whole_page_when_github_orders_by_page_size` drives that
against a loopback board that orders its search by page size. The session golden moves
again, only on these lines:

| Line | Requests | Nodes | Why |
|---|---|---|---|
| `searching this board's issues` | 16 → 10 | 90,984 → 89,760 | the journey's walk in pages of one is now sliced from one page of twenty held for the process, rather than one request per row |
| **total** | **123 → 117** | **238,074 → 236,850** | six fewer search requests |

The document maximum-price and maximum-node records remain unchanged: later search
pages could reach one hundred, and the document's declared maximum is unchanged. The paging change alone leaves the copy-cost record
unchanged (the write changes below move it), because its origin
lookup remains three rows and its whole-board reads retain their sizing.

`metadata_accounting_names_only_search_and_needed_membership_recovery` records a metadata
query through the plugin's own accounting and checks its session report against the
loopback board's actual documents and bindings. A matching issue whose initial membership
page contains this board costs only one search request, at one declared point for twenty
requested rows. There is no fixed extra metadata-list request. When this board's entry
is beyond the three memberships the search carries, it additionally sends
`ISSUE_BOARD_ITEMS`, at one declared point even with `first: 100`; the issue's board item
id and fields are needed to answer. Two matching issues requiring recovery explain two
extra points. The shared-counter measurement alone cannot establish whether those
recoveries or other traffic produced its extra two points. Recovery was already skipped
when the search's own memberships answered, and no unnecessary request was found.

## Reusing resolved items and combining copy field writes

The real CLI and both SDKs are driven against the HTTP board in
`detail_and_record_only_reads_reuse_one_issue_resolution_through_cli_and_sdks`.
A detail read sends one `ISSUE` and one `ISSUE_COMMENTS`, two declared points;
`--no-comments` sends just `ISSUE`, one. The existing optional comments member
is omitted, so this adds no serialized member or schema change.

`follow_up_writes_resolve_each_item_once_and_batch_the_copy_fields` pins the
requests and declared points for a standalone ticket, with status, priority,
content and namespaced metadata changed on its bound re-copy. Each issue id is
resolved at most once per invocation. The before column below was obtained by
running that same fixture journey with the preserved pre-optimization plugin;
it is offline declared cost, not a measurement against GitHub's account.

| Verb | Before declared points | After declared points |
|---|---:|---:|
| New ticket copy | 8 | 6 |
| Bound re-copy | 8 | 5 |
| Comment addition | 2 | 2 |
| Detail recount | 3 | 2 |
| Comment plus recount | 5 | 4 |
| Status set | 3 | 2 |
| Priority set | 3 | 2 |
| Content set | 2 | 2 |
| Metadata set | 2 | 2 |

The manager's 0.2.52 account measurements were 8 for a new ticket, 9 for a
bound re-copy and 8 for comment plus recount. The create measurement agrees with this fixture. The bound fixture previously
resolved its issue twice, while the manager recorded three resolutions, and its
comment measurement exceeds this fixture's five declared points. Board
membership recovery or concurrent traffic can add to an account observation;
this loopback record cannot identify which caused that difference.

The copy field mutation accepts one value per field, as GitHub requires, and
uses aliases to send those field mutations together. The three-field create
and two-field re-copy each send one field request. A bound record is reused
rather than read again by the write. Priority's mutation response supplies the
stored priority, preserving the existing dropped-write test without an extra
issue read. Malformed alias answers and retry after a refused field request
are covered by `every_batched_field_answer_is_validated_and_a_failed_write_can_retry`.

The session golden moves from 134 requests and 239,089 nodes to 123 requests
and 238,074 nodes: five issue reads (1,015 nodes) are removed, and six empty
origin writes are removed. This journey does not set copy origins, so its field
writes remain individual requests. The new alias mutation adds no read-document
probe and reuses the existing mutation input and payload types.

The copy golden moves only (a), (c), (d), (g), (h) and (j). Whole creation (a)
combines 22 field requests into 11, reducing 67 requests to 56 without changing
nodes. Member copies (c)/(d) remove one issue read and one unchanged origin write,
9 requests/1,209 nodes to 7/1,006. Linked and origin-found task re-copies (g)/(h)
remove the same two requests, 8/1,009 to 6/806 and 9/22,121 to 7/21,918.
New task creation (j) combines two field writes, 7 requests to 6, with nodes
unchanged. Other copy rows are unchanged. The (g)/(h) comparison table above is
updated to these figures, as its existing drift test requires.

## Batched reads, folded creation and body-last writes, and what they moved

This change cuts what a follow-up run's reads and writes cost, measured on the same loopback
board in the same two quantities — requests and worst-case node count, **not points** — and
pinned row by row, as requests equal to declared points equal to the cost table, by
`follow_up_writes_resolve_each_item_once_and_batch_the_copy_fields` and
`a_batched_detail_read_costs_one_request_and_one_point_per_detail_batch`, and the two
additions to a bound copy by
`a_bound_recopy_adds_one_project_read_and_batches_the_dependencies_it_newly_names`:

| Verb | Before | After |
| --- | ---: | ---: |
| new copy | 6 | 5 |
| copy --create | — | 4 |
| bound copy | 5 | 3 |
| bound copy, filed under a project | 6 | 4 |
| bound copy, newly naming `n` dependencies | + n | + ceil(n / 24) reads, + n `addBlockedBy` either way |
| task show / task comment list (detail) | 2 | 1 |
| task show-many of `n` items (batched detail) | 2n | ceil(n / 24) |
| task update naming title, body, metadata, status and priority | 4, or 5 with no `Status` or `Priority` value held | 3 |
| comment | 2 | 2 |

What moved each:

- **Detail.** `task show` and `task comment list` read the item and its first page of comments
  in one `ISSUE_DETAIL` request, and `task show-many` reads 24 of them per `ISSUE_DETAILS`
  request — fixed-size aliased `node(id:)` fields, each priced as the one-item read is, so the
  batch is one point. The comment connection is selected on those two documents and not on the
  shared fragment, which the hundred-issue search and sub-issue pages carry.
- **A new copy.** The board's fields and the repository's id are read together in one
  `CREATION_CONTEXT` request at the point the repository is known, so `REPOSITORY` is not
  sent. `--create` drops the origin lookup as well. `addProjectV2ItemById` still files the
  issue: filing it at creation through `CreateIssueInput.projectV2Ids` was tried and put to a
  real board by the credentialed journey on 2026-10-01, where all four creates answered with no
  board item and the filing that then had to follow was refused "Content already exists in
  this project", which failed that journey. A create sends no `projectV2Ids`.
- **A bound copy and an update.** The read of an item by its own id now carries the field
  definitions of the boards it sits on and the far ends of its `blockedBy`, which takes that
  read from 203 worst-case nodes to 456 at the same one point and removes the `BOARD_FIELDS`
  and `ISSUE_DEPENDENCIES` reads that followed it. The `Status` option and the `Priority` go in
  one field request, and the content goes last in one `updateIssue`.
  A task filed under a project adds the one read the engine makes of the destination project
  its link names, and the far ends a re-copy newly names — the ones its own read did not carry
  as blockers — are read together in `ISSUE_DETAILS` batches of 24 rather than one `ISSUE`
  each.
- **A comment** stays two requests: GitHub accepts a comment on any issue or pull request, so
  only reading the target first refuses one that is not a task of this board.

The copy golden moves (a) from 56 requests and 29,600 nodes to 55 and 29,600 — the separate
repository read gone — and (b) from 24/34,983 to 13/35,566, its eleven dependency reads
answered by the richer issue reads. The member copies (c)/(d) go from 7/1,006 to 4/912, the
targeted updates (e)/(f) keep their requests at 456 nodes a read, the linked re-copy (g) goes
from 6/806 to 4/912, the origin-found one (h) from 7/21,918 to 6/21,971, (i) from 4/21,718 to
3/21,771, and the new task copy (j) from 6/965 to 5/965. The (g)/(h) table above is updated to
these figures, as its drift test requires.

The session golden moves from 117 requests and 236,850 nodes to 118 and 246,246: both
repository reads are folded into the board-field reads beside them, the richer issue reads add 1,518
nodes over the six of them, and the reconciliation probes three more read documents —
`ISSUE_DETAIL`, `ISSUE_DETAILS` and `CREATION_CONTEXT` — at 303, 7,272 and 50 nodes.


## Project and document text searches ask GitHub too, and what that moved

A project query carrying a text, and a document query carrying one and scoped to no project,
no longer read every issue of the board before matching it: each is the board-scoped issue
search for the text as a phrase — the very search a task text query sends — walked to its end
in pages of twenty, and every candidate confirmed by its kind and by the substring rule. A
document query scoped to one project keeps its sub-issue read.
`project_and_document_text_searches_ask_a_narrower_question_than_the_board` and
`project_and_document_text_searches_cost_the_same_on_a_board_of_several_pages` in
`tests/plugin.rs` hold both halves.

**`session-cost.txt`** goes from 118 requests and 246,246 worst-case nodes to **119 and
234,006**, and only its `searching this board's issues` line moves: 10 → 11 requests and
89,760 → 77,520 nodes. The journey lists its own projects by title from two fresh sources,
and each of those listings used to walk the unqualified board search at a hundred a page —
the second walk then also answering a later whole-board read from the same source, which
kept it. Each listing now sends the board-scoped search narrowed to the run's title prefix
at twenty a page, and that later board read walks the unqualified search itself: two
unqualified pages at 20,400 nodes each give way to two narrowed ones at 4,080 and one
unqualified one, so one request more and 12,240 nodes fewer. On the one-page loopback board
the narrowed search shows as a request more; on a board of hundreds of items each walk it
replaces was one page per hundred items, paid again by every fresh source.

## A comment this source wrote makes its issue a candidate, and what that moved

A comment-activity read used to depend on GitHub's issue search alone to report an issue whose
`updatedAt` a comment had moved. That index lags. The credentialed journey watched it leave
out a newly commented issue for thirty seconds, while the record this source kept of its own
write still held the `updatedAt` from before the comment. So an issue this source commented on
in the same command is now a candidate whatever the search says. It is read by its own node
when the search did not name it, and its comments are read rather than ruled out by that
older `updatedAt`.
`an_issue_this_source_commented_on_is_selected_before_the_search_index_catches_up` in
`tests/plugin.rs` holds it.

**`session-cost.txt`** moves only on its `reading one issue` and `reading a task's comments`
lines, and both come from one poll. Its figures are not restated here: the checked-in fixture
is their one source, and
`a_whole_session_of_the_live_journey_costs_what_the_record_beside_it_says` in
`tests/plugin.rs` fails whenever it and the loopback journey disagree. The journey's
first comment-activity read, taken before any activity after the instant, now reads the
issue it commented on before the instant by its node and walks that issue's comments. That
walk is what confirms the comment is older than the instant, and the poll still selects
nothing. The estimate in `tests/journey/budget.rs` moves with the record, as it is built to.

## A project's tasks carry what blocks them, and what that moved

`project graph` reads a project's tasks and then each task's forward edges. Against a board
that was one `ISSUE_DEPENDENCIES` per task, so the requests a graph cost grew with its tasks
and its edges rather than with the pages they were listed on. `SUB_ISSUES` now selects a page
of `$nestedFirst` blockers beside each issue, and a task blocked by no more than that answers
its forward edges from the listing that reached it, exactly as a read of it by its own node
already did; only a task blocked by more is asked on its own. The same change keeps each
project's sub-issues for the rest of the command, because a caller pages through a project's
tasks one engine page at a time and every engine page used to walk every listing page again —
a project of `n` listing pages cost `n²` requests to read once.
`a_plans_requests_grow_with_its_listing_pages_and_not_with_its_tasks_or_edges` in
`crates/onetaskgraph-github-projects-e2e/tests/e2e/graph.rs` holds both: one read of the
project and one request per listing page, at three listing pages and at four.

**`SUB_ISSUES`** goes from 20,400 worst-case nodes to **25,400** — a hundred issues times fifty
blockers — and from 5 points to **6**, one more nested connection per page. `SEARCH_ISSUES`
does not move: its pages answer questions that never read an edge.

**`session-cost.txt`** moves only on its two `reading a project's tasks` lines, by those 5,000
nodes per request — 20,400 → 25,400 for the reconciliation and 40,800 → 50,800 for the
journey's two reads — and its total with them, 234,562 → 249,562. Its request count does not
move: the journey reads each project's tasks once per source.

## Reading whether the board is private, and what that moved

A source a configuration declares private is held, at every write, to its board's own answer:
its Project's `public` field and the visibility of the repository the issue lives in, read
together and never remembered. `graphql::PROJECT_VISIBILITY` is the first of those two, and a
new entry of `graphql::DOCUMENTS`. A source declaring nothing never sends it, so the live
journey — which declares nothing — writes exactly what it wrote before.

**`session-cost.txt`** moves only on its request total, 121 → 122, by one line of its own:
the reconciliation step sends its `rateLimit(dryRun: true)` probe for every read document of
`graphql::DOCUMENTS`, so the new document is priced against GitHub's own `cost` like every
other, at 0 worst-case nodes. Nothing the journey writes or reads besides that probe moved.
What the reads cost a private board's copy is the `visibility-reads-per-destination` budget's, in
`crates/onetaskgraph-github-projects-e2e/budgets.yaml`.

## The type of a board field, held to GitHub

A `github-projects` source's `metadata_fields` writes a projected value to a board text field,
and a text field, a number field and a date field are all GraphQL's one `ProjectV2Field`. So the
board-field reads — `BOARD`, `BOARD_FIELDS`, `CREATION_CONTEXT` and `ISSUE`'s board half — now
select `ProjectV2Field.dataType`, a scalar that adds no node to any of them, and the contract
schema introspection holds GitHub to that member, which is what keeps the pinned copy of it in
`tests/fixtures/schema.graphql` from drifting in silence.

**One request more, and no node.** The introspection now asks about thirty-five types, which at
GitHub's cap of two capped selections a document is **ten** documents rather than nine; each is
a `__type` read with no connection. `session-cost.txt` moves on that line and its total alone,
122 → 123 requests. The projection's own writes ride `UPDATE_FIELDS`, which the journey already
sends, so no write row moves.

## A copy's batched read carries what each task is blocked by, and what that moved

A `--comments` copy reads every task it carries with the first page of its comments and then
reads that task's forward edges. `graphql::ISSUE_DETAILS` carries no `blockedBy`, so that second
read was one `ISSUE_DEPENDENCIES` per task: a copy of five changed tasks cost one batched read
and five more. `graphql::ISSUE_COPY_DETAILS` is the batched read a copy makes instead — the same
aliases with each item's `blockedBy` beside its comments, `COPY_DETAIL_BATCH` (21) to a request
at one point — and the read of it is kept for the command, so each task's dependency read is
answered from it. It is a document of its own rather than a widening of `ISSUE_DETAILS`, whose
batch of 24 is what `task show-many` is priced by and which reads no edge.
`a_recopy_by_query_reads_only_the_listing_and_then_only_what_changed` in
`crates/onetaskgraph-github-projects-e2e/tests/e2e/copy_recopy.rs` holds a copy of five changed
tasks to that one request.

**`session-cost.txt`** moves only by the reconciliation step's line for the new entry of
`graphql::DOCUMENTS`: its request total 123 → 124, and its node count by the document's
worst case, 7,413 nodes, 249,562 → 256,975. Nothing the journey writes or reads besides that
probe moved, because the journey makes no copy with `--comments`.

## Every change kind moves a task's change token, re-taken on every run

`docs/plugin-protocol.md` §4.13d states that a GitHub task's change token moves for every kind
of change a copy has to see — a comment added, edited or deleted; a body, title, label,
metadata or dependency change; a priority or status change — because a copy skips a task whose
token has not moved. That is GitHub's behaviour as much as this plugin's, so the live journey
re-takes it: `every_change_kind_moves_a_tasks_token` makes each change to one of the run's own
tasks in turn, a second apart, and holds the token a fresh read gives to moving to a later one
by the plugin's own ordering after each. It renames the task to another of the run's own titles,
so the artifact cleanup still finds it, and closes it last.

Because the plugin gives a token only once its task has settled — its later time more than
`change_token::SETTLED`, 60 seconds, before the response's `Date` (§4.13d) — the leg waits that
margin and six seconds more before each read of the token, the first included. That costs the
credentialed lane about thirteen minutes of waiting and no request: each read is the one it always
made, made later. The six seconds were two until 2026-12-03, when GitHub stamped changes a few
seconds after their writes returned and the reads inside that slack were withheld and asked again,
each a point of `github-live-session-points`; a token still withheld, or one that has not moved,
is asked again after two seconds and then less often (`journey::TOKEN_POLL`,
`journey::MOVED_POLL`), and the journey says each such read. The stand-in this record is replayed
against answers with a `Date` an hour past its last change, so it waits for nothing.

**`session-cost.txt`** moves by that leg alone: 124 → 150 requests, every one of them a read or
a write of the run's own second task — a comment added, edited and deleted with the read of
which issue the comment is on before each edit, a content, a title, a metadata and two
dependency writes, a label attachment, the status write that closes it, and a fresh read of the
task after each change — and its node count 256,975 → 269,919 with those reads. Nothing the
journey did before the leg moved.

## A replaced dependency, which GitHub moves no time for

The credentialed lane added a dependency to a real issue and read the issue's `updatedAt`, its
board item's and its comment count all where they were, so a token of those three alone read
an edge change as no change. The token now counts the issue's dependency events as its fourth
part (§4.13d), and the change-kind leg adds the one case only that count can tell apart: one
dependency removed and another added in a single write, which leaves the number of edges where
it was.

**`session-cost.txt`** moves by that write alone: 150 → 155 requests — the dependency read and
the one `addBlockedBy` and one `removeBlockedBy` the write sends, and two reads of one issue,
the write's own and the fresh read of the token after it — and its node count 269,919 →
271,031 with those reads. The dependency-event count is selected for its `totalCount` alone, so
no document's node count or price moved for it.

## Project membership and a board text field, each made alone

Every member a copy writes either moves a GitHub task's token or keeps the copy from skipping
it (§4.13d), and the change-kind leg re-takes the members it had not: a project membership —
the task taken out of its project and filed under another, by the one `removeSubIssue` and
one `addSubIssue` a person's move sends, which the token's relationship count moves for — and
a board text field, the origin field rewritten by one `updateProjectV2ItemFieldValue`, which
moves the board item's time. Each is sent alone, so no other part of the issue moves with it.

**`session-cost.txt`** moves by those three legs alone: 155 → 163 requests — the two sub-issue
mutations, the field discovery and the board item lookup the text-field write needs, that
write, and one fresh read of the task after each leg — and its node count 271,031 → 272,519
with those reads.

## Reading a board's closed items, and a landing's issues by reference

`task status reconcile` reads a board through its own `is:closed` item filter,
`graphql::CLOSED_ITEMS` — the board read's shape narrowed by `items(query:)`, at the two points
the whole board read costs — and `task status complete` reads the issues a landing closed by
their references, `graphql::ISSUES_BY_REFERENCE`, fifty to a request at one point: each alias
asks for one connection, its page of board memberships with each membership's `Status` read by
name through `fieldValueByName`, rather than the five the issue fragment asks for. Neither verb
is driven by the live journey, so nothing it writes or reads moved for them.

**`session-cost.txt`** moves only by the reconciliation step's lines for the two new entries of
`graphql::DOCUMENTS`: its request total 190 → 192, and its node count by the two documents' worst
cases, 10,150 and 150 nodes, 278,469 → 288,769.

## A status filter naming only open categories searches open issues alone

A task read filtered to statuses none of which is `done` or `cancelled` — what `task copy
--status backlog` and `task list --status todo` ask — narrows every issue search it sends with
`is:open`: a closed issue reads as one of those two, so none it leaves out could have been kept.
A read with no other narrowing still reads the board's own items, which are what list a draft,
and narrows only the search half that completes them; a narrowed search never answers a draft
in the first place. The narrowed search is not the whole-board search a command may already
hold, so it is sent afresh.

**`session-cost.txt`** moves by that one search: the live journey's read of the tasks in its
board's first column is such a read, so its searches 11 → 12, its request total 192 → 193 and
its node count by that page's 4,080 nodes, 288,769 → 292,849.

## A copy reads what its plan holds, never the whole board

A copy used to walk its destination twice over: a project copy's orphan check listed every task
the board holds to find those filed under the copied project, and a project's or a document's
counterpart was found by the board-scoped issue search (`SEARCH_ISSUES`) or the whole-board read
(`BOARD`), each growing with everything the board has accumulated. The orphan check now asks the
destination project for its own members — one `reading a project's tasks` (`SUB_ISSUES`) — and a
project or a document is found by `TaskSource::query_projects_by_origin` and
`TaskSource::query_documents_by_origin`, which this source answers with the same
`ORIGIN_LOOKUP` a task's origin is asked with. A document's references are mapped from each
referent's own `onetaskgraph.copies` link, the record it names read by id, and only a referent
with no confirmed link is asked for by origin.

**A copy reads its counterparts together.** Every item of a copy is read at its source before
any is aimed, so the destination is read for all of their counterparts at once, by
`TaskSource::read_ahead_for_copy`: this source answers it with `ISSUE_COPY_DETAILS`,
`COPY_DETAIL_BATCH` (21) items to a request, each held for that item's next read by id in the
command and dropped by any mutation naming it. A destination with one counterpart to read is
read by its own `ISSUE` as before, and so is a copy expecting a version of its one target.

**`copy-cost.txt`** moves (a) to (d), (h) and (i). (a), a whole copy of 10 tasks, keeps its 55
requests and goes from 29,600 worst-case nodes to **10,115**: the project's own origin lookup
(915) replaces the board-scoped search (20,400). (b), the unchanged repeat, goes from 13
requests and 35,566 nodes to **2 and 30,734**: one read of the project's sub-issues (25,400)
replaces the board read (10,150) and the search (20,400), and one batched read of the project
and its ten tasks (5,334) replaces eleven reads of one issue (5,016) — its node count is the
project's worst case and one batch's, neither of which grows with the board, where the two
walks did. (c) and (d), a member copy naming one task, go from 4 requests and 912 nodes to
**3 and 5,334**: the project and the member are read in one batch instead of two reads of one
issue, one request and one point fewer, at the batch document's worst case. (h) goes from 6
requests and 21,971 nodes to **5 and 2,286**, and (i) keeps its 3 requests and goes from 21,771
to **2,286**: each finds the task's project by the project's origin lookup instead of the
search, and (h)'s one read of an issue's dependencies is no longer sent beside it. (e) to (g)
and (j) do not move.

## The live lane pauses under 40% of a budget, on the least of three readings

A live session no longer decides on `GET /rate_limit` alone. Every decision — admission and
each recheck — reads that endpoint, GraphQL's own `rateLimit` object and the object's answer's
`x-ratelimit-*` headers, beside the headers of the session's own last real answer, and decides
on the least of them (`onetaskgraph_live::pace`): a budget under 40% of its limit is waited for
until its reset, unless the burn rate since its window began says it resets before the session
would exhaust it, and is read again after the wait; only then is the retained buffer applied.

**`session-cost.txt`** moves by those reads alone: the admission and the eight rechecks of the
reduced session each read `GET /rate_limit` and `the GraphQL rateLimit object` once, so the
endpoint's row goes 1 → 9, a row of 9 rateLimit reads is added, and the request total goes
193 → 210. The rateLimit document has no connection, so the node count does not move; the
session's estimate, derived from this record, grows by those rows' charge.

## A project's members listing carries the project, and holds what it carried

`SUB_ISSUES` now selects the project issue itself — its `BoardIssue` fields and a page of
`$nestedFirst` blockers — beside its sub-issues, and once the walk has ended this source keeps
the project and every sub-issue it carried for `read_ahead_for_copy`, which holds each one it is
asked for as its own batch would have — for the copy's read of it by id and, where the whole of
what blocks it came with it, the dependency read after that — instead of reading it again. A
copy writing a plan reads the project and its tasks before it writes them, and the project's
own edges are a part no GitHub change token vouches for, so before this the project was read
again on every cached re-copy, by one `ISSUE_COPY_DETAILS` batch naming it, whatever the cache
held. Each item is answered at the state GitHub returned in this command, a mutation naming one
drops what was kept for it, and no read outside a copy's read-before-write is answered from a
listing: the boundary's re-reads of a project still see it as it is.

**`SUB_ISSUES`** goes from 25,400 worst-case nodes to **25,653**: the project issue's labels,
board memberships and their field values, and its fifty blockers — one issue rather than a
page of them. Its price stays **6** points.

**`session-cost.txt`** moves on two lines and its node total: the two `reading a project's
tasks` requests grow by 253 nodes each (50,800 → 51,306), and the reconciliation of that
document grows by the same 253 nodes. Nodes go 292,849 → **293,608**. Requests stay **210**,
including 37 `reading one issue` requests: this journey reads through the ordinary interface,
which still reaches GitHub even after a project listing. Only a copy's `read_ahead_for_copy`
takes the records that listing carried; the plan-copy journey proves that reuse.

**`copy-cost.txt`** moves only (b), the uncached unchanged repeat, whose one `reading a
project's tasks` grows by the same 253 nodes (30,734 → **30,987**) and whose two requests do
not move: with no cache there is no listing before the read-ahead, so the batch still reads the
project and its tasks.

## A copy writes only what changed, creates its items together, and paces by GitHub's windows

<!-- llmlint: ignore[contracts_have_one_source_or_a_drift_gate] As the sections above: the request and node figures are differences between two committed states of `tests/fixtures/copy-cost.txt` and `tests/fixtures/session-cost.txt`, each held by its own test, which fails on any change to that record and names this file as the place to say what moved; the batch sizes and limits are named here by the constants and the `tests/fixtures/rate-limits.json` entries that hold them, not restated. -->
`updateIssue` is sent only with the title, body and state that differ from what the board
holds, and not at all when none does; a priority the board already holds is not written. A
copy's items with no counterpart are created together: one `ORIGIN_LOOKUPS` asks for up to
`ORIGIN_BATCH` origins with the board's fields and the destination repository, a
`CREATE_ISSUES` request creates up to `MUTATION_BATCH` issues already filed under their parent
and on the board (`parentIssueId`, `projectV2Ids`), one `CREATED_BOARD_ITEMS` reads their board
item ids, and their field values, closures and blockers follow in aliased requests of at most
`MUTATION_BATCH` mutations. Mutations are no longer spaced by a fixed interval: they are held
only when GitHub's documented secondary windows — the content-creation and point limits
`tests/fixtures/rate-limits.json` pins — would otherwise be crossed.
`pacing.min_mutation_interval_ms`, when set, still spaces them.

**`copy-cost.txt`** moves (a) to (d) and (g) to (j). (a), a whole copy of 10 tasks, goes from
55 requests to **7**: two origin lookups (18,400 worst-case nodes, 2 points each) replace eleven
of one origin and the fields read, one `CREATE_ISSUES` and one `CREATE_ISSUE` replace eleven
creations, eleven board adds and ten filings, and one `CREATED_BOARD_ITEMS` and two aliased
field writes replace eleven field writes; its node count goes 10,115 → **18,463**. (b), the
unchanged repeat, goes from 2 requests to **1**: the orphan check is answered from the batched
read, whose document grows by the project's sub-issue page (5,334 → **5,384**), so the 25,653
nodes of `reading a project's tasks` are no longer sent. (c), (d) and (g) each lose their
`updateIssue`, which only re-sent what the issue held. (h) and (i) ask for the task's origin by
the batched `ORIGIN_LOOKUPS` (9,200 nodes, 2 points) rather than a second single lookup (915),
so their node counts grow to **10,571** and (h) loses its `updateIssue`; (j) goes from 5
requests to **4**, its creation filed on the board in the same request.

**`session-cost.txt`** gains the reconciliation of the two documents the live journey now
prices — `ORIGIN_LOOKUPS` (9,200 nodes) and `CREATED_BOARD_ITEMS` (63) — and the copy batch's
sub-issue page (7,413 → **7,463**): requests go 210 → **212** and nodes 293,608 → **302,921**.

## A project's members listing is paged at what one point buys

`SUB_ISSUES` pages a project's sub-issues at `$memberFirst`, bound to `MEMBER_PAGE_SIZE` (23),
rather than at `$first` (100). GitHub charges a page once per row for each connection under it:
six per sub-issue — its labels, its board memberships, their three field-value pages and its
`blockedBy` — and seven for the project issue beside them. A hundred rows came to 607, six
points, which listing a plan's project of a handful of tasks and its design document paid in
full; twenty-three come to 145, **one** point, and twenty-four would be two. A project of more
than twenty-three members costs one request and one point per page, never more per row than the
hundred-row page did. Nothing selected moves, so every record and its order are as before.

**`SUB_ISSUES`** goes from 25,653 worst-case nodes to **6,095** and from 6 points to **1**.

**`session-cost.txt`** moves on two lines and its node total: the reconciliation of that
document goes 25,653 → **6,095** and the two `reading a project's tasks` requests 51,306 →
**12,190**. Nodes go 302,921 → **244,247**. Requests stay **212**: the live journey's projects
hold fewer than twenty-three members, so each is still listed in one page.

## A dependency read asks for the one direction it answers

A task's dependency read sends `ISSUE_DEPENDS_ON` — `blockedBy` and the body its recorded far
ends live in, and for a board draft its body, its one board item and this board's id — or
`ISSUE_DEPENDED_ON_BY`, `blocking` alone, where it sent `ISSUE_DEPENDENCIES` with both
connections. The recorded far ends ride on the last page of `blockedBy` as far as the page has
room, so an item recording edges no longer pays a second request for them, and a draft's are
read off that same answer rather than off a draft read and a board read after it.

**`session-cost.txt`** moves on six lines: four of the seven `reading an issue's dependencies`
requests are now two of each new document (1,000 → **600** nodes on the old one, **106** and
**100** on the new), and the live journey reconciles each newly sent document's node count
once (**103** and **100**). Requests go 212 → **214** — the two reconciliations, which the
session pays once per document; the dependency reads themselves stay seven — and nodes go
244,247 → **244,256**.

## A copy's field values and edges share requests of nineteen

A copy's held-back field values and blocked-by edges are one ordered list, sent nineteen aliases
to a request — the most the board-copy feasibility spike
(`board-copy-gaps-2026-10-24-spike-feasibility-report`) saw GitHub price at the one point every
mutation request costs — so a request holding both kinds is `WRITE_FIELDS_AND_EDGES`, one holding
only field values `WRITE_FIELD_VALUES` and one holding only edges `ADD_BLOCKED_BYS`, each now of
nineteen slots where they were eleven. Closes follow, in requests of eleven as before.

**`copy-cost.txt`** moves on (a): the whole copy of a project of ten tasks writes its twenty field
values in one request where it took two, so requests go 7 → **6**; its nodes stay **18,463**,
since a mutation counts none.

## A document is read with its project and the project's members

A document read by its id sends `DOCUMENT_IN_PROJECT`: the document as `ISSUE` reads it, with the
project issue it is filed under and a page of that project's members, each without a page of
what blocks it. A write the public boundary screens is held to who may read the document — its
project's and every member's classification as much as its own — so the one read a guarded
metadata write already makes, to hold the version, answers the project and its members too,
rather than a read of each after it. It is priced at one point, as `ISSUE` is.

**`session-cost.txt`** moves on three lines and its totals: four of the live journey's
`reading one issue` requests are document reads, now `DOCUMENT_IN_PROJECT` (37 → **33**, and
**4** of the new document at 21,404 nodes), and the session reconciles the new document's node
count once (**5,351**). Requests go 214 → **215**, the reconciliation; nodes go 244,256 →
**269,187**.

## A batched origin lookup asks one carrier of each origin

`ORIGIN_LOOKUPS` asks each origin's two connections for a page of one carrier (`$lookupFirst`,
`ORIGIN_LOOKUPS_PAGE_SIZE`) where it asked for three. An origin names one item, and a second
still shows: that page then says there is more, and the origin is left to its own
`ORIGIN_LOOKUP`, which walks every page of three as before — so a duplicate is found exactly as
it was. The board-copy feasibility spike priced ten origins at two points with a page of three
and at one with a page of one, and the plugin's own model now agrees: one point.

**`copy-cost.txt`** moves on (a), (h), (i) and (j): each `looking up the items copied from
several origins` request goes from 9,200 nodes to **3,100**, so (a) goes 18,463 → **6,263**,
(h) and (i) 10,571 → **4,471**, and (j) 9,263 → **3,163**; no request count moves.
**`session-cost.txt`** moves on that document's reconciliation, 9,200 → **3,100**, and its node
total, 269,187 → **263,087**.

## A screened document copy's lookup carries its project's members

Where the public boundary screens a document's first copy onto a board, the document is held to
who may read its project — the project's members' classification as much as its own — and the
batched origin lookup is sent as `ORIGIN_LOOKUPS_WITH_MEMBERS`: the same lookup, with a page of
that project's members trimmed to their id, parent, body and repository. GitHub's own dry run
prices it at the one point the lookup costs alone
(`docs/measurements/board-copy-gaps-2026-10-24/coalesced-members-dry-run`), and the plugin's
model agrees, so the separate listing of the members the screened copy sent is gone. A page that
says there is more, or any member it cannot read, is no answer, and the members are listed whole
as before.

**`session-cost.txt`** moves on one line and its totals: the live journey reconciles the new
document's node count once (**3,123**), so requests go 215 → **216** and nodes 263,087 →
**266,210**.

## The board pre-flight reads the board's field names

The live lane's measurement of the nominated board, `BOARD_WORKLOAD_DOCUMENT` in
`onetaskgraph-github-live`, now selects every field's id and name beside its count, so a field a
finished CI run left — a cancelled run's scratch field held every branch red on 2026-10-25 —
is removed by the janitor's ownership rule before the board is judged against the registered
workload rather than counted as the board's. On a board holding no such field it sends nothing
more; one holding some adds one run read per run and one removal per field, which no record
here measures.

**`session-cost.txt`** moves on one line and its node total: the `nominated board lookup` goes
2 → **101** worst-case nodes, its `fields(first:100)` page. Requests stay **216**, and nodes go
266,210 → **266,309**.

The comment-carrying board listing adds one document to the live contract reconciliation.
The recorded session therefore adds one reconciliation request and 20,150 worst-case
nodes (100 board items, each with up to 100 comments); its ordinary listing requests
are unchanged. This is a measured session record, not a change to any request budget.

The commented board listing also carries each task's first `blockedBy` page, so a
complete sanitization sweep can screen fixed dependency IDs without a separate read
per task. Its worst-case price is now 4 points (previously 3); task and comment
page sizes are unchanged.
The session record includes those dependency connections: 5,000 additional worst-case
nodes in that reconciliation call (100 tasks with 50 dependency nodes each), raising
the document from 20,150 to 25,150 nodes and the session total from 295,892 to 300,892.
The session still sends 241 requests; this updates its measured record, not a budget.

## Batched searches, comments and updates, and what they moved

`task find`, `task comment add-many` and `task update-many` send three new documents —
`SEARCH_BATCH`, twenty board-scoped searches and five origin lookups' board halves as aliased
fields of one request; `ADD_COMMENTS`; and `WRITE_TASKS`, many tasks' field writes and issue
updates. The live reconciliation probes `SEARCH_BATCH` like every other read document, at its
largest page in every slot: one more reconciliation request in place of nothing, **91,700**
worst-case nodes, priced at **22** points (`tests/point_cost.rs`). A first round of a find sends
three rows a slot, which GitHub prices at three points; the twenty-two is what the probe spends,
once a session. The two mutations are not probed, as no mutation is.

A comment-activity read now confirms its candidates by one batched detail read of their first
comment pages rather than one comment read each, and that page answers the comment listing that
follows. The journey's one comment-activity read had three candidates: two `reading a task's
comments` requests (200 nodes) become one more `reading a batch of issues with their comments`
(7,272 nodes).

**`session-cost.txt`**: requests stay **239**, and nodes go 300,990 → **399,762**.

## A written update answers the version it left, and what that moved

A targeted update (`task update`, and each update of `task update-many` written on its own)
now reports the change token the task holds after its writes, never the one it was read at.
Each of its mutations is sent as a twin selecting, inline, what a read of the issue selects —
every part of its change token and no comment (`graphql::token_twin`: `UPDATE_ISSUE_TOKEN`,
`UPDATE_FIELD_TOKEN`, `CLEAR_FIELD_TOKEN`) — with the plain document's root fields, at its one
point (`tests/point_cost.rs`), and the last one's answer spells the token. Where no answer shows
the issue (several board fields written in one `UPDATE_FIELDS`, or a `blockedBy` difference
alone), one read of the issue right after the writes does. A batch of updates sent in
`WRITE_TASKS` has each `update<n>` select the issue it updated the same way, through the
`BoardIssue` fragment, and that document still costs one point; only a task whose update wrote
its board fields alone is read once more, in one batched detail read after every write.

**`copy-cost.txt`**: (e) still sends 3 requests and 2 mutations, at one point each; its
worst-case node count goes 456 → **862**, the `Status` field write and the `updateIssue` each
selecting the issue's token parts (203 nodes apiece). (f) sends no mutation and does not move.

**`session-cost.txt`**: requests stay **239**; the live journey's one targeted update sends its
`updateIssue` as the token twin, so nodes go 399,762 → **399,965**, at the same one point.

## Parents and typed links, and what they moved

`task relations`, `task parent set-many` and `task link add-many`/`remove-many` send five new
documents: `ISSUE_RELATIONS`, the batched detail read with each issue's sub-issue ids in place of
its comments; `SET_PARENTS`, `ADD_RELATES_TO` and `REMOVE_RELATES_TO`, up to 30 aliased
`addSubIssue`/`removeSubIssue`, `addRelatesTo` and `removeRelatesTo` each; and `RELATES_TO_READS`,
what 24 issues relate to, read only after a relation write whose answer never arrived. The live
reconciliation probes the two query documents like every other, at their largest pages: two more
reconciliation requests, **7,272** and **2,400** worst-case nodes, at one point each
(`tests/point_cost.rs`). The three mutations are not probed, as no mutation is. The live journey
sends none of the five.

**`session-cost.txt`**: requests go 239 → **241**, and nodes 325,488 → **335,160**.

## The batched search reads which issues match, and what that moved

`graphql::SEARCH_BATCH` — the twenty search slots and five origin slots `task find` sends in one
request — selected the whole issue fragment under every row, so GitHub priced each slot's labels
and board field values once per row asked: a first round of twenty slots at three rows cost 3
points, and each search then walked on a row or two a round, sharing one page of resumed rows. A
search slot now selects each hit's scalar fields alone (`id number title state updatedAt
repository{nameWithOwner}`) and an origin slot each item's content id, so GitHub prices a slot as
the one connection it is whatever its page size; every page asks all the rows its search still
lacks, up to `MAX_PAGE_SIZE`, and the distinct hits of the whole call are then read once each,
`DETAIL_BATCH` to an `ISSUE_DETAILS` request, which every field a find answers comes from. A
search asked twice in one call is asked once. `SEARCH_BATCH_FIRST_PAGE` and
`search_batch_resumed_page` are deprecated rather than removed; `search_batch_largest_round` is
now every slot at a whole page, which is `largest_page_sizes`.

The worst case of the document is **1** point (`tests/point_cost.rs`, from 22) and **2,500**
worst-case nodes (`tests/node_count.rs`, from 91,700), and its largest round is the worst case.
What one batched find spends is `github-batched-find-points`, recorded by
`onetaskgraph-github-projects-e2e`'s `batched_find_cost.rs` and judged by onebudgetspec.

Every read this source sends now also selects `actualCost:rateLimit(dryRun:false){cost}`, a
`rateLimit` object of scalars that adds nothing to a document's node count or price, and reports
that figure to the caller's request gate (`RequestGate::cost_reported`) and to its metering as
reported rather than modelled.

**`session-cost.txt`**: requests stay **243**; the reconciliation of `SEARCH_BATCH` at its largest
round goes 17,223 → **2,500** nodes, so the session goes 345,310 → **330,587**.

## A listing naming no project finds its rows first, and what that moved

A `project list` or `document list` naming no project read the whole board-scoped issue search, and
a document list every page of the board beside it. A project list now finds its rows by their light
fields — `graphql::LISTED_ITEMS`, then `LISTED_FORWARD`, `LISTED_BACKWARD` and `LISTED_SEARCH` where
there is more, and `LISTED_BODIES` for what only a body tells — and a document list finds its own by
what their bodies record, by `LISTED_NEWEST`, `LISTED_DOCUMENTS` and `LISTED_DOCUMENTS_PAGE`. Each
reads only what its page holds, by `LISTED_DETAILS`; `listing.rs` says what each is for. `LISTED_BODIES` and `LISTED_DETAILS` read a fixed number of `node(id:)` slots rather than
`nodes(ids:)`, whose every id GitHub counts as a node: a dry run on 2027-01-01 priced one id of it at
1 and 101 nodes where this workspace's model says 0 and 100. A copy's repositories are read together
by `REPOSITORIES`.

**`session-cost.txt`**: requests go 242 → **253** and worst-case nodes 346,057 → **350,958**: the one
listing the session makes, and the reconciliation of each of the ten documents.

## One introspection for the whole schema, and the room it made

The ten documents above each bring the reconciliation a probe, and a probe is a point: the
credentialed session of 2027-01-01 billed 305 points against `github-live-session-points`' 304. Two
of its parts asked for more requests than their answers need.

- **The contract schema is one introspection rather than twelve.** GitHub's cap is on how often a
  document selects `__Type.fields` and `__Type.inputFields`, and `__schema{types{…}}` selects each
  once and reads every type. Asked on 2027-01-01, GitHub answered it at 1 point and 0 nodes, in
  1.2 MB and about three seconds. Every name, input, payload, member and type signature is still
  checked, from the same tables.
- **The reconciliation reads the allowance off its own first and last answers**, which carried it
  already, rather than by a request either side.

**`session-cost.txt`**: requests go 253 → **240**, and no node moves.
