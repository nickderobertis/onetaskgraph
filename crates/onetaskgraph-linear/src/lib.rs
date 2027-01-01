//! A read/write source over Linear's published GraphQL API.
//!
//! **A write held to a version** (`--if-version`) is checked immediately before its first
//! mutation and not as one step with it: Linear takes no conditional write, so the engine reads
//! the issue through this source just before writing it, and a change landing between that read
//! and the mutation — the time one request takes — is Linear's residual race. The version is
//! the `lin1` token its `updatedAt` and facets give.
//!
//! Linear `Issue` maps to [`Task`], `Project` to [`Project`], `Document` to [`Document`],
//! `IssueLabel` and `ProjectLabel` to [`Label`], and an issue's `WorkflowState.name` and a
//! project's `ProjectStatus.name` are preserved as the status's name while the source's
//! `status_mapping` — the one grammar every source that names its statuses is configured with,
//! [`StatusMapping`] — decides its category. Issue `relations`/`inverseRelations` and
//! project relations provide native dependency traversal in both directions.
//!
//! Label, workflow-state, project, and orphan filters are sent in the
//! `issues(filter:)`/`projects(filter:)` variables. Pagination uses Relay `first` and
//! `after`.
//!
//! Every issue, project and document reports its own Linear web address as its
//! [`Location`], as a link rather than a path — the counterpart of a folder of Markdown
//! reporting the path of the file behind an item. It does not replace the `url` field
//! those types already carry; it is the same address said in the shape a reader can act on.
//!
//! # What this source declares, field by field
//!
//! One verdict per field of [`Capabilities`]. A field is *supported and proven* when this
//! source applies it and a shared journey drives it against the real binary; the shared
//! table is `crates/onetaskgraph-e2e-support/src/fixtures.rs`, the journeys are beside it, and
//! `every_row_declares_exactly_what_its_plugin_reports` is what keeps this list and
//! [`capabilities`](TaskSource::capabilities) from parting.
//!
//! | Field | Verdict |
//! | --- | --- |
//! | `projects` | **Supported and proven.** `issues(filter:{project:{id:{eq:…}}})`. |
//! | `documents` | **Supported and proven.** Linear's own first-class `Document`, read through `documents(first:,after:,filter:)` and `document(id:)`, written through `documentCreate`/`documentUpdate` and taken back by `documentDelete`. See the ruling below on what a Linear document cannot hold. |
//! | `comments` | **Supported and proven,** as the issue's own comments: read oldest first through `issue(id:){comments(last:,before:)}`, added with `commentCreate`, edited with `commentUpdate` and removed with `commentDelete` — each of the last two only once `comment(id:)` has placed the comment on that very issue. See the ruling below on the order and on the author. |
//! | `assets` | **Supported and proven.** Native asset support: Images are uploaded through Linear's `fileUpload` flow, verified by an authenticated GET, and their Markdown references rewritten before content is written. Matching recorded SHA-256 values reuse their URLs. Images are visible to authenticated members of the workspace; see [`assets`] for the mechanism and bounded retries. |
//! | `priority` | **Supported,** as Linear's own `Issue.priority`: read on every issue, written by `issueCreate`/`issueUpdate` through `IssueCreateInput.priority`/`IssueUpdateInput.priority`, and set on its own by an `issueUpdate` carrying nothing else. See the ruling below on the scale. |
//! | `filter_by_priority` | **Supported and proven.** `issues(filter:{priority:{in:[…]}})` over Linear's own `0`–`4` scale, confirmed against each issue read. |
//! | `filter_by_comment_activity` | **Supported and proven.** `comments:{some:{or:[{createdAt:{gte:…}},{updatedAt:{gte:…}}]}}` — the issues with a comment created or last edited at or after the instant, over the same two fields a comment read reports. |
//! | `filter_by_metadata` | **Supported and proven.** `description:{contains:"\"<value>\""}` for each match — the value as every JSON encoder writes it, which a slot holding it contains however it spaces or spells its keys — and every candidate confirmed over the parsed slot, so prose carrying the phrase and a slot holding another value are both kept out. A value with a character an encoder may escape is not sent, and the confirmation decides alone. |
//! | `filter_by_origin` | **Supported and proven,** on the same terms, for the slot's `onetaskgraph.origin` — and a lookup that lists nothing reads the record its origin's create key names by id; see the ruling below on how a copy finds what it wrote. |
//! | `reconcile_status` | **Unsupported — unsupportable.** A Linear issue's workflow state *is* its closure: there is no card beside it to contradict it, so nothing could need reconciling and the source is sent nothing. |
//! | `complete_by_issue` | **Unsupported — unsupportable** here: a Linear issue is not a GitHub issue a landing's `closes` names, and its state is its closure, so a completion lists this source unsupported and sends it nothing. |
//! | `orphan_tasks` | **Supported and proven.** `issues(filter:{project:{null:true}})`. |
//! | `filter_by_label` | **Supported and proven.** `labels:{some:{name:{eqIgnoreCase:…}}}` for what an item must carry — one per label, gathered under `or:` where any one of them will do — and `labels:{every:{name:{neqIgnoreCase:…}}}` for what it must not. Linear's `StringComparator` has no case-insensitive list operator; see the note beside `filter`. |
//! | `filter_by_status` | **Supported and proven,** and spelled twice. An issue narrows by its workflow state's name, `state:{name:{eqIgnoreCase:…}}`; a project by its project status's name, `status:{name:{eqIgnoreCase:…}}` — a different member of a different filter over a different vocabulary — each by the names its kind's half of `status_mapping` gives, and `unknown` by every name that half does not give. See the ruling below. |
//! | `search_title` | **Supported and proven.** A task query's text is `title:{containsIgnoreCase:…}`, every candidate confirmed by the contract's case-insensitive substring rule; a project or document query's text is applied by that same rule over the page Linear answered. |
//! | `search_content` | **Supported and proven,** on the same terms, `description:{containsIgnoreCase:…}`, confirmed over the visible content — the trailing metadata slot Linear's comparator also reads is not part of what the rule confirms. A `title-or-content` search sends the two under one `or`. |
//! | `task_dependencies` | **Supported and proven,** in both directions: `relations` and `inverseRelations`. |
//! | `project_dependencies` | **Supported and proven,** in both directions, by the project relations of the same shape. Linear types every one of them `dependency`; see the ruling below on the edge that has no spelling here. |
//! | `assignees` | **Supported and proven when `config.assignees: true`,** unsupported otherwise: an issue's `assignee{displayName}`, read on every issue an opted-in source reads, and written as one person or none through `assigneeId` in the `issueCreate`/`issueUpdate` input the write already sends. See [`assignees`] for how a person is resolved and what a write's answer is held to. |
//! | `max_page_size` | **Supported and proven.** 100; every read pages with Relay `first`/`after`. Linear's connection maximum is 250 and its complexity budget is the tighter bound — see [`MAX_PAGE_SIZE`]. |
//!
//! ## Ruling: the follow-up searches are native, and what each rests on
//!
//! Six predicates a follow-up search sends — metadata, origin, comment activity, priority,
//! and the two text searches — are each sent to Linear as a narrowing of `issues(filter:)`
//! and confirmed in process before a row is returned. Each narrowing is a candidate set that
//! cannot miss a row the contract's predicate keeps, which is what makes sending it sound;
//! the confirmation is what makes the answer exact. Every member below is pinned in
//! `tests/fixtures/schema.graphql`, and each rests on one observation of the real API,
//! against the scratch team `TES` on 2026-10-02, which `drive_follow_ups` in `tests/live.rs`
//! asserts again — the comparators by name, and every narrowing through this source with a
//! decoy whose prose carries the searched phrases:
//!
//! - **`IssueFilter.description.contains` reads the whole stored description, the metadata
//!   slot included, and is case-sensitive.** An issue whose slot held
//!   `"caller.key":"needle-…"` was returned for `contains` of that exact phrase, and of the
//!   `"onetaskgraph.origin":"…"` pair beside it; the same description's prose, upper-cased,
//!   was returned for `containsIgnoreCase` and *not* for `contains`. So a metadata match or an
//!   origin is sent as its value in quotes, `"<value>"` — the bytes any JSON encoder writes a
//!   string as, which a slot holding it contains whether it is the collapsed block this source
//!   writes, either comment slot it wrote before, or one a person spaced by hand — and
//!   confirmed over the parsed slot. A value holding a character an encoder may escape is not
//!   sent, and the confirmation decides alone.
//! - **`IssueFilter.title.containsIgnoreCase` and `description.containsIgnoreCase` match
//!   regardless of case** — the title `… Alpha Title` was returned for `alpha TITLE`, and not
//!   for `contains` of it. They are the two text searches; the content search is confirmed
//!   over the visible content, because the comparator also reads the slot.
//! - **`IssueFilter.priority.in` narrows by Linear's own number** — an issue at `2` was
//!   returned for `in:[2]` and not for `in:[3]`.
//! - **`IssueFilter.comments.some` with `createdAt`/`updatedAt` `gte` narrows by a comment's
//!   own times** — an issue whose comment had been edited a moment earlier was returned for an
//!   instant before the edit and not for one a day later, and editing the comment moved its
//!   `updatedAt` while leaving `createdAt`. The comment read reports those same two fields,
//!   so the filter and the contract's rule read one value.
//!
//! ## Ruling: what Linear does to an HTML comment, settled
//!
//! A follow-up tool marks what it writes with HTML comments, and this source once kept its own
//! metadata in one, so what survives is a fact this crate records rather than assumes.
//! Observed on 2026-10-02 against the scratch team `TES`, each written and read back by id,
//! and asserted again — the probe text and its stored form exactly — by `drive_follow_ups` in
//! `tests/live.rs`, a leg of its `real_linear_applies_every_declared_capability_and_leaves_no_residue`:
//!
//! - **A comment's `body` keeps every HTML comment byte for byte** — on one line or across
//!   several, a bare `-->` closing line, domain-like text and JSON included.
//! - **An issue's `description` and a document's `content` do not.** Linear stores both as
//!   Markdown and normalizes the text *inside* an HTML comment exactly as it normalizes prose:
//!   a domain-like token or a URL is autolinked — `example.com` comes back
//!   `[example.com](<http://example.com>)`, and a key such as `caller.live` likewise — `[` and
//!   `]` come back `\[` and `\]`, `~` comes back `\~`, `_y_` comes back `*y*`, the backslash
//!   of `\"` is dropped, a backslash before a letter is doubled, and a line opening `-->` comes
//!   back `\-->`. Text with none of those in it — `{"k":"v"}`, `caller.key`, `sha256:…`,
//!   `gh:I_kwDO…` — comes back as written. An autolink can run on past the token, swallowing
//!   what follows it up to the next delimiter.
//! - **One thing in those two fields comes back byte for byte: a code span.** An HTML comment
//!   on one line whose payload is inside backticks — ``<!-- probe `{…}` -->`` — came back
//!   identical with every one of the payloads above inside it, and re-writing what Linear
//!   handed back changed nothing more. So a payload meant to survive an issue's description or
//!   a document's content belongs in a code span.
//! - **But Linear renders an HTML comment in those fields as text.** Its editor stores one as a
//!   visible paragraph of its literal characters — `<!-- onetaskgraph.metadata ` unmarked, the
//!   payload marked as code, ` -->` unmarked (spike `spike-linear-collapsed-slot`) — so a slot
//!   kept in a comment showed every item's machine JSON under its own text. This source
//!   therefore keeps its metadata in one collapsed block at the end of the long form, the
//!   payload a code span inside it, and still reads both comment spellings it wrote before:
//!   see the `slot` module for the bytes, how the block is told from a caller's own, and
//!   `sources migrate`, which rewrites every item a source still holds in a comment.
//!
//! ## Ruling: what Linear stores is read off each write's own answer
//!
//! **Document-content contract:** writes send the caller's Markdown plus this source's
//! collapsed metadata block. Reads return Linear's stored Markdown with that block and its
//! separator removed; they do not promise the caller's original bytes. `stored_content`
//! reports the write answer in that same form. Code-span payloads survive unchanged;
//! prose and HTML-comment payloads may be normalized. The captured response in
//! `tests/fixtures/document-content-40721997875.json` records autolinking, bracket escaping
//! and a comment terminator escape. What that run read after the Markdown probe's update
//! matches, byte for byte, the stored form of the HTML-comment probe written before it. The
//! working hypothesis — not yet confirmed against real Linear — is a by-id read lagging the
//! write rather than a new rewrite rule, so the live journey waits within its replica bound
//! for the exact recorded content, refusing a different value when that bound expires; the
//! required live capability journey comparing both exact probes is what confirms or refutes
//! it. Hosted run
//! 40734970799 also missed freshly created projects in the unfiltered listing. That listing
//! is retried within the existing index bound (21 reads, one second apart), still requiring
//! both created projects; the journey's test timeout is unchanged.
//!
//! Linear stores an issue's `description`, a project's `content` and a document's `content` as
//! Markdown it normalizes on write — `- ` bullets come back `* `, a table's delimiter row `| -- |`,
//! a blank line is set before a list after a heading or a paragraph line and between two images
//! on adjacent lines, an ordered item on a lazy-continuation line inside a list item is escaped,
//! an inline code span wrapped across two lines is joined, `**bold**` spanning a line break is
//! split into one run per line, an indented code block becomes a fenced one, and more — so the
//! bytes a read hands back are not the bytes a write sent. That serializer is a whole-document
//! one, and a table of its rules never converges: spike `spike-linear-stored-content` found
//! Linear rewrote 11 of 14 probes, both realistic bodies — a rendered plan task and a design
//! document — among them. So this source predicts nothing. Each of the eight writes that carry
//! the long form — [`graphql::ISSUE_CREATE`], [`graphql::ISSUE_UPDATE`],
//! [`graphql::ISSUE_REWRITE`], [`graphql::PROJECT_CREATE`], [`graphql::PROJECT_UPDATE`],
//! [`graphql::PROJECT_REWRITE`], [`graphql::DOCUMENT_CREATE`] and [`graphql::DOCUMENT_UPDATE`] —
//! selects what Linear stored in its own answer, with no request of its own, and
//! [`TaskSource::stored_content`] hands the content in it — the metadata slot and its separator
//! removed, as a read reports content — to the engine, once. The same spike found every create's
//! and every update's answer byte-identical to a read of the item by id a few seconds later, for
//! all 14 probes on issues, documents and a project, two adjacent uploaded images included: the
//! answer *is* the read, so no read of an item follows a write of it here.
//!
//! The engine sends the content as it composed it. Where Linear's answer reports exactly that,
//! the write is done: one request. Where it reports other content S, the engine recomputes every
//! fingerprint it records over S — a rendering's `body_digest`, a copy's
//! `onetaskgraph.copied_destination_version` — and sends one follow-up write, as its own
//! request, of S verbatim with the metadata slot carrying them. That follow-up's own answer has
//! to report S again, and an item it does not is refused as `stored-content-diverged`: Linear
//! not holding its own stored content stable, which the spike measured as never happening. What
//! moved was only the separator: where S ends in a table row and its line break, `S + "\n\n" +
//! slot` is stored as `S + "\n" + slot`, which is no change to S — so the follow-up is judged by
//! the content its answer reports, never by whether its whole long form is what was sent, and
//! [`metadata_description`] recovers S exactly without cutting into it. A copy's follow-up that
//! finishes a link also holds text of the store's own Linear has not seen, so an answer differing
//! only as Linear autolinks or escapes that text is written back once more rather than refused:
//! the engine's `stored::normalized` tells it from a change a person made.
//! Both halves hold whichever way the store loads this source: served over the stdio plugin
//! protocol, the stored content crosses as a write result's `stored_content`
//! (`docs/plugin-protocol.md` §3.16, §4.9).
//!
//! **What this means for a caller:** Linear may normalize the spelling of a content write while
//! keeping its rendered meaning, and `task content set` reports the content Linear stored, read
//! off that write's own answer. The local check [`TaskSource::set_task_content`] still makes —
//! that the content cannot be mistaken for the metadata slot — is the one thing checked before
//! a content write.
//!
//! ## Ruling: the requests a copy into Linear sends, each justified
//!
//! A first copy of a realistic plan — one project, five tasks and one design document with two
//! new images — sends 20 requests where an earlier release sent 22, and an unchanged re-copy
//! writes nothing. `linear-requests-per-plan-copy` in `crates/onetaskgraph-linear-e2e/budgets.yaml`
//! holds the figure. Each request that stays:
//!
//! - **One origin lookup for the whole project copy.** [`TaskSource::read_ahead_origins_for_copy`]
//!   asks, in one request per 50 origins, for every Linear item an earlier copy made of the
//!   project and of each task, and for the workspace's `organization{id}`
//!   [`TaskSource::designator`] answers from; see the ruling on that read below.
//! - **A document copy's own `documents` origin lookup**, because a first copy of a document
//!   whose local record names no Linear item has to find one an earlier copy made rather than
//!   make a second, and it is a command of its own. Its destination project is not read: a
//!   document is filed under the project its project's copy link names, on that link alone.
//! - **One content write per item**, and **one follow-up write per item Linear rewrites** —
//!   every item of a first copy of a real plan, since Linear rewrote both realistic bodies, and
//!   none of an unchanged re-copy, which the copy record recognises without a write.
//! - **Per new image, one `fileUpload` and one PUT** of its bytes ([`assets`]); an unchanged
//!   image costs nothing.
//!
//! The reads a metadata, content or rendering write makes *before* it writes stay, because they
//! keep the metadata slot byte for byte; no read of an item follows a write of it.

//! ## Ruling: a Linear document carries no label, and that is Linear's
//!
//! Unlike the two searches above, this one *is* a property of the remote service. The
//! types of Linear's published schema carrying a `labels` field are `Issue`, `Project`,
//! `Team`, `Initiative` and `Organization`; `Document` is not among them, re-observed
//! 2026-09-01 and pinned in `tests/fixtures/schema.graphql`. So this source reports a
//! document's labels as none and **refuses by name** a document write carrying one, rather
//! than dropping it or standing a slot up beside a first-class type. The shared journey
//! table's row says so, and the shared document journeys drive that claim.
//!
//! Two predicates therefore reach a fetched page rather than the `documents(filter:)`
//! variables, and both are still *applied* — which is what `Native` means here, and why
//! the declaration stays honest. Labels, for the reason above. And orphans, because
//! `DocumentFilter.project` is a `ProjectFilter` where `IssueFilter.project` is a
//! `NullableProjectFilter`: only the nullable one carries `null:`, so Linear cannot be
//! asked for the documents belonging to no project. The page-by-page walk asks for only
//! what is still owed, so neither predicate can make a read return more than the caller
//! asked for, and neither can drop a document the walk already fetched.
//!
//! ## Ruling: a comment is read backwards, and its author is Linear's to record
//!
//! **The order.** The contract owes a task's comments oldest first, across pages, and Linear's
//! `Issue.comments` takes no sort direction — only `orderBy`, whose members are `createdAt`
//! (the default) and `updatedAt`. Linear's pagination documentation says results are "ordered
//! by `createdAt`" and that "to get most recently updated resources, you can alternatively
//! order by `updatedAt`", which reads that ordering as newest first. So this source walks the
//! connection from its far end: `last` with `before`, each page reversed, the next page's
//! cursor being `startCursor` while `hasPreviousPage` holds. Reversing within a page and
//! walking backwards across them is what makes the whole walk oldest first rather than each
//! page alone. **That direction is inferred from the documentation's wording rather than
//! observed against the real API,** which is the one reading here a live run has not yet
//! confirmed; if Linear is found to list oldest first, the correction is this walk's
//! direction and nothing else.
//!
//! **The author.** Linear records the user whose credential made the request as a comment's
//! author, and this source authenticates with an API key. `CommentCreateInput.createAsUser`
//! exists but is, in Linear's own words, "only available to OAuth applications creating
//! comments in `actor=app` mode", which a key is not. So a comment carrying an author is
//! **refused before any request is sent**, naming why and what to do instead, rather than
//! posted under a name other than the one it was given. An author read back is the user's
//! `displayName`, which Linear keeps unique within a workspace, and is absent when Linear
//! names no user — a comment an integration or a bot wrote.
//!
//! **What "no such comment" means.** An edit or a removal first asks `comment(id:)` which
//! issue the comment is on, and answers "no such comment" — no mutation sent — unless it is
//! the task's own issue: a comment on another issue, on no issue at all, or trashed, is not a
//! comment this task has. The body is Linear's `body`, which its schema describes as markdown
//! derived from a rich-text document, so what an add or an edit answers with is what Linear
//! now holds rather than an echo of what was sent.
//!
//! ## Ruling: a document's comment is kept on the document's project
//!
//! Linear refuses every new comment thread on a document through its API, so a document's
//! comment is written on the project it is filed in, opening with a line that names and links
//! the document, and one for a document filed in no project is refused before any write. See
//! the `document_comments` module for how it is found again.
//!
//! ## Ruling: a project's filter is not an issue's, and neither is its status
//!
//! Linear's `IssueFilter` and `ProjectFilter` read as one filter over two kinds of row.
//! They are two input types, and this source built one object for both until 2026-09-04,
//! which put two members into `projects(filter:)` that Linear does not have there. It
//! refused the first outright — `Field "team" is not defined by type "ProjectFilter". Did
//! you mean "lead"?` — and would have refused the second next.
//!
//! A project has no team; it has the teams it is accessible from, so the configured team
//! reaches `accessibleTeams:{some:{key:{eqIgnoreCase:…}}}`. And a project's status is not
//! an issue's state: the counterpart of `IssueFilter.state` is `ProjectFilter.status`,
//! while `ProjectFilter.state` exists and is a bare `StringComparator` over something else.
//! The two do not even share a vocabulary — a project's statuses are the workspace's,
//! `Idea`, `Proposal`, `Planned`, `Completed` among them, where an issue's states are
//! the team's — which is why `status_mapping` names each kind's statuses separately, and why a
//! filter spelled in the other level's names matches nothing while being refused by nothing.
//!
//! **Neither of those could be caught by reading a document, and that is the general
//! lesson.** A filter is built at runtime and handed over as `$filter`, so it appears in no
//! operation this crate declares, and the two pinned-schema checks that parse those
//! operations could not see it — Linear was the only reader, one refusal per round trip.
//! `every_variables_object_this_source_sends_conforms_to_the_pinned_schema` closes that:
//! it drives this source's whole surface, records what really went out, and walks every
//! variables object against the pinned type of the argument it stands at.
//!
//! ## Ruling: a Linear project relation is always an ordering
//!
//! This one is Linear's too, and the validator says so in as many words. Asked on
//! 2026-09-04 for a project relation typed `related` — and separately `blocks` and
//! `dependsOn` — the real API refused each with `Argument Validation Error` and
//! `constraints: {"isEnum": "type must be one of the following values: dependency"}`. That
//! enumeration has one member and it is a timeline dependency, which is why the input
//! carries an anchor at each end at all.
//!
//! So a project edge carrying no ordering has nowhere here to land, and this source
//! **refuses it by name** before the write rather than sending a value Linear will reject
//! or quietly promoting it to a dependency it does not mean. `DependencyKind::Related`
//! keeps its issue-level spelling, `related`, because `IssueRelationCreateInput` really
//! does take it: the two relations are different relations with different vocabularies,
//! and each level's read accepts only its own.
//!
//! Which end of a project relation waits is carried by the two anchors and not by the two
//! id slots — measured, not reasoned, from Linear's own `ProjectFilter.hasBlockedByRelations`
//! against relations written both ways round. `tests/fixtures/README.md` records the whole
//! probe, and `write_relations` records why the pair this source sends is the oriented one.
//!
//! Caller metadata is canonical JSON in a trailing
//! ``<!-- onetaskgraph.metadata `…` -->`` Markdown comment in the item's long form — an
//! issue's `description`, a project's or a document's `content` — on one
//! line with the JSON in a code span — the one spelling Linear keeps byte for byte, see the
//! ruling above; the multi-line spelling this source wrote before is still read. The visible
//! description is returned unchanged without that slot. Writes put the same canonical
//! encoding back beside the visible description, and use Linear issue/project relations for
//! same-source dependencies. Only cross-source far ends use the reserved
//! `onetaskgraph.depends_on` metadata key.
//!
//! ## Ruling: a status is the name `status_mapping` gives the item's kind, and nothing else
//!
//! Linear has no built-in names: a team's workflow states and a workspace's project statuses
//! are whatever the people who own them called them, and a type says nothing about which of
//! several states of it a category means — `Todo` and `Queued` are both `unstarted`. So the
//! source's `status_mapping` ([`StatusMapping`]) is the whole of what a status is written as
//! and read by: a task's names are the configured team's workflow states, a project's the
//! workspace's project statuses.
//!
//! **A write** of a category is the name the mapping gives the kind of the item being written —
//! `set_task_status`, the targeted update and `write_task` for a task, so `task create` and every
//! copy; `write_project` for a project, whose own status name plays no part. A write the mapping
//! gives that kind no name for — a category it does not mention, one set to `null`, one a
//! per-kind object leaves out — is refused before any request, naming the source, the kind, the
//! category and the key to set; one whose name that kind's vocabulary does not hold is refused
//! naming the name, after the resolution and before any mutation. Nothing falls back by type, or
//! by the name a status was called where it came from, and a source with no mapping refuses
//! every status write.
//!
//! So what a write leaves an item at is the mapped name, whatever the name it was given, and
//! [`TaskSource::stored_status`] says so: a copy compares an item already in Linear with the
//! status at that name, and an item whose category Linear already holds reads as unchanged.
//!
//! **A read** of an item at a name its kind's mapping gives is that category, under the name;
//! every other name reads as `unknown`, under its own name, whatever its type — the review
//! states only people write, `Triage` among them. `filter_by_status` returns exactly the items
//! that read as each category asked for: those at the name the kind's mapping gives it, and for
//! `unknown` every item at a name that mapping does not give at all. Each is confirmed in process
//! as well, so a row reading as another category is never returned.
//!
//! ## Ruling: the resolution is read once per source instance, and a status write reads nothing
//!
//! A Linear key is shared by every manager of a host, so what a status write costs is counted at
//! Linear's endpoint, and `crates/onetaskgraph-linear-e2e/budgets.yaml` holds it. A source resolves
//! the configured team's id, its workflow states and the workspace's project statuses in one
//! request — [`graphql::RESOLUTION`] — the first time a write or `sources fields` needs them, and
//! holds the answer for its own lifetime: per instance, never per process, never shared between
//! sources. Building a source sends nothing. A mapped name the held answer lacks is looked for
//! once more in a fresh read, so one added in Linear since is found; nothing a failed call
//! answered is held, and a write that fails while carrying a held id drops the answer, so the
//! next reads afresh rather than sending that id again. A name `sources fields --apply` creates is
//! added to what is held.
//!
//! `set_task_status`, and a targeted update naming a status and nothing else, are one
//! `issueUpdate` and no read: [`graphql::ISSUE_UPDATE_READ`] selects the whole issue, which is
//! what the answered status — and the engine keeping a delivered task in step — need. So writing
//! the category an issue already reads as sends the same state again, setting `unknown` on an
//! issue at a name the mapping does not give moves it to the mapped `unknown` name, and an issue
//! Linear does not hold is no such task from the mutation's own refusal — `Entity not found` —
//! rather than from a read. That spelling is the one Linear documents for its own input
//! validation; a live run has not yet re-observed it here. A source scoped to one project is no
//! exception: its status write goes to the issue it names wherever that issue is filed — see
//! the scope's ruling below. A targeted update naming anything else
//! keeps its one read of the issue: the metadata slot is merged into the description Linear
//! holds, and writing it without that read would overwrite whatever a person wrote there since.
//! A whole rewrite of an issue or a project reads its existing relations in its own answer
//! ([`graphql::ISSUE_REWRITE`], [`graphql::PROJECT_REWRITE`]) rather than in a read of its own.
//! Matching issue relations are retained, so a body edit or stored-content follow-up does not
//! delete and recreate an unchanged dependency.
//!
//! ## Ruling: `sources fields --apply` creates every name the mapping needs
//!
//! For parity with a GitHub Projects board, whose `--apply` adds the `Status` options it lacks:
//! `--apply` creates each name the mapping gives a task that the team lacks, as a workflow state
//! (`workflowStateCreate`), and each name it gives a project that the workspace lacks, as a
//! project status (`projectStatusCreate`) — a bare name in both. The type of what it creates is
//! its category's, by this fixed table:
//!
//! | Category | Workflow state | Project status |
//! | --- | --- | --- |
//! | `backlog`, `draft` | `backlog` | `backlog` |
//! | `todo`, `queued` | `unstarted` | `planned` |
//! | `in-progress`, `in-review`, `unknown` | `started` | `started` |
//! | `done` | `completed` | `completed` |
//! | `cancelled` | `canceled` | `canceled` |
//!
//! Both create inputs also require a colour, and a project status a place in the workspace's
//! flow, and nothing in a mapping says either: every name is created in Linear's neutral grey,
//! `#95a2b3`, and a project status after the workspace's last. Nothing that exists is renamed, retyped or deleted, and a name present
//! under another type is reported with its type and left as it is. A create Linear refuses stops
//! the run, and the report names what it created before it. Whether to run it against a
//! workspace is the operator's decision.
//!
//! ## Ruling: a copy asks for every origin's counterpart in one request
//!
//! A copy into Linear looks for the item an earlier copy made of each thing it writes, by the
//! `onetaskgraph.origin` each item records in its metadata slot: an issue by the task query by
//! origin, a project by [`TaskSource::query_projects_by_origin`]. Asked one at a time, a project
//! copy of `n` tasks sent one `projects` listing, `n` `issues` queries and an `organization`
//! read for the designator its edges are written under — every one priced against the key's
//! hourly allowance. So [`TaskSource::read_ahead_origins_for_copy`] sends
//! [`graphql::COUNTERPART_LOOKUPS`] first, one request per [`ORIGIN_BATCH`] origins:
//!
//! - **`originIssues`**, the `issues` connection narrowed to the team and project scope exactly
//!   as one origin's own query is, and to the `or` of every origin's slot phrase — the same
//!   phrase that query sends, so it is the union of their candidate sets. Its page is one row an
//!   origin, at most [`MAX_PAGE_SIZE`].
//! - **`originProjects`**, the `projects` connection narrowed to the scope alone, as the single
//!   lookup's listing is: `ProjectFilter` has no member a slot phrase could be sent in, so every
//!   project in scope is a candidate. Its page is the rest of one projects listing page, so the
//!   request asks for no more rows than that page does — about 7,000 of Linear's 10,000
//!   complexity points; see [`ORIGIN_BATCH`].
//! - **`organization{id}`**, which [`TaskSource::designator`] then answers from for the rest of
//!   the command, with no request of its own, and the team's workflow states and the workspace's
//!   project statuses — the rest of [`graphql::RESOLUTION`], which the copy's first write would
//!   read otherwise, since a copy finding nothing creates. It is held as a resolution read on
//!   its own is, only when it read whole, and costs the projects page [`RESOLUTION_ROWS`] rows.
//!
//! Nothing is sent when the copy asks: the origins are held until its first lookup by origin
//! needs one, so a copy that looks no issue or project up by its origin — a document copy among
//! them — sends no such request, and one that does sends it as the first request before its
//! first write. A source with no `team` holds none, as no resolution names one.
//!
//! Each origin's next lookup is answered from it once, every row confirmed in process exactly as
//! that origin's own query confirms it, so the answer is the one that query would have given —
//! every match, however many items record the origin. **An origin is never taken as having no
//! counterpart from an incomplete answer:** a connection whose page has a next page holds no
//! origin's answer at all, found in it or not, and each of them is sent on its own as before,
//! paging to its end; so is an origin whose phrase cannot be sent, and one this read did not
//! carry. What is held lives until the next mutation or [`TaskSource::end_command`], and the
//! organization id until the end of the command. With the store's cache in front of this source
//! it is [`graphql::COUNTERPART_LOOKUPS_CACHED`], each row carrying the token parts its listing would,
//! so a row it answers reads exactly as that listing's row does. A document copy keeps its own
//! `documents` lookup.
//!
//! ## Ruling: a copy finds what it wrote by id when no listing shows it
//!
//! Linear's filtered and searched reads — the `issues` search of a description a lookup by
//! origin sends, and the `projects` and `documents` listings — were observed on `TES2` to miss
//! records written moments before, and records a repeat a minute earlier had found. A copy whose
//! source records no link found its counterparts only through them, so it created a plan a
//! second time. So no lookup by origin answers "none" from a listing alone:
//!
//! - **A create carrying an origin and no create key is sent under that origin's key's ids**
//!   ([`LinearSource::create_id`]): the store's own create key for a create replacing no link,
//!   `<origin>|<this source's name>|` under its published namespace, so a create that recorded
//!   an intent and one that could not land under the same id.
//! - **A lookup by origin that lists nothing reads that id** — and each later generation past one
//!   holding another origin's record — by id, which Linear answers the moment a record is
//!   written. A task's lookup, a project's and a document's alike, a document copy's reference
//!   resolution among them.
//! - **A create refused because a record holds its id reads that record**, and one recording the
//!   create's origin refuses the create naming it, creating nothing: the counterpart the lookup
//!   did not reach, behind a trashed record. Any other refusal is the create's answer, as it was.
//!
//! The cost is one read by id per record a copy creates, before its create; a lookup that lists
//! its counterpart sends nothing more. Linear refuses operation batching, an id naming nothing
//! fails a whole aliased query, and an `id:{in:…}` filter is a filtered read, so none of them
//! can stand in for it.
//!
//! ## Ruling: `project` scopes a source to one project, unless `new_projects` is `create`
//!
//! `new_projects` says what a write needing a new project does: `reuse`, the default beside a
//! `project`, keeps the scope below; `create`, the default without one, creates new projects in
//! the team. Under `create` a `project` is only where a task or a document written with no
//! project is filed: reads span the team, as with no `project`, so what the source creates reads
//! back through it, and a write naming another project of the team is accepted. `reuse` with no
//! `project` has nothing to reuse and is refused when the configuration is read.
//! [`TaskSource::creates_projects`] answers `false` exactly under `reuse`, so a routed copy
//! writes no project to such a source and files each task it routes there in the scope.
//!
//! Under `reuse`, every issue read carries `project:{id:{eq:…}}` beside the team, a
//! project read carries `id:{eq:…}` and a document read the same project, and a read by id
//! of anything filed elsewhere answers as no such item — so a content, a metadata or a comment
//! write to it, each of which reads the item first, is answered the same way.
//!
//! **A status-only write is the exception, and goes to the item it names wherever that item is
//! filed.** `task status set`, and a targeted update naming a status and nothing else, are one
//! `issueUpdate` to the issue named, with no read before it — so a scoped source meets the same
//! request budgets as an unscoped one — and answer the issue as it now reads, even when it is
//! filed in another project of the team. Linear has no update conditional on where an issue is
//! filed, so holding a status write to the scope would cost the read the budget refuses; the
//! item was named outright, and the scope is what this source reads, lists and creates rather
//! than where a status it is asked to set may land. Reads, listings and creation stay scoped: a
//! task or a document written with no project is placed in that one, and one naming another is
//! refused naming both. A project write other than to that project itself is refused before any
//! request: a project this source created would be one none of its reads could find.
//!
//! ## Ruling: a narrow metadata write moves the slot and the `Fields` section, and a task carries delivery
//!
//! `set_task_metadata`, `set_project_metadata` and `set_document_metadata` read the item and
//! send one update of its long-form field — `description`, `description` and `content` —
//! that differs from what Linear holds only inside the trailing metadata slot and, for a source
//! configured with `metadata_fields`, the `Fields` section before it, which every write
//! regenerates from the slot (see the `fields` module): every byte of the caller's content
//! above them is kept as it was. A key already holding the value sends nothing. The answer is
//! the item read back. `set_task_rendering` and `set_document_rendering` replace the content
//! and the slot's `onetaskgraph.template` entry together in one such update, every other slot
//! entry kept; this source keeps no template answers. So a copy's `onetaskgraph.copies` link
//! is recorded on a Linear item rather than reported unrecorded.
//!
//! A task's `delivers` and `delivered_by` live in that same slot under
//! `onetaskgraph.delivers` and `onetaskgraph.delivered_by`, each a list of qualified ids,
//! with the shape and the rules the GitHub Projects plugin keeps: neither may name the task
//! itself or name one task twice, which is refused by name before anything is sent; a write
//! lands the typed lists in place of any caller metadata of those names; and
//! `set_delivered_by` is one update of the slot. A project or a document naming either key is
//! refused, because only a task delivers or is delivered.
//!
//! ## Ruling: a priority is Linear's own, and content shares a field with the slot
//!
//! A task's priority is `Issue.priority`, on Linear's scale: `0` none, `1` urgent, `2` high,
//! `3` normal — this contract's `medium` — and `4` low. Linear declares the field `Float!`
//! while `IssueCreateInput.priority` and `IssueUpdateInput.priority` are `Int`, so a read
//! accepts `2` and `2.0` alike and refuses anything that is not one of the five as a
//! malformed response naming the field. A copy sends it on a create and on an update, `0`
//! included, so a task moved back to no priority is not left holding its old one.
//! `set_task_priority` reads the issue first — no such issue, or a trashed one, is `None`
//! with nothing written — then sends `issueUpdate` with `priority` alone and answers with
//! the priority the mutation's own payload reports.
//!
//! `set_task_content` sends `issueUpdate` with `description` alone, and that description is
//! the given content followed by the issue's metadata slot exactly as it was stored, so the
//! slot, and every key in it, is untouched. What a later read reports as the content is the
//! given bytes, trailing whitespace included: a read of an issue carrying a slot takes off only
//! the one blank line that sets the slot off, and a write whose content would not read back as
//! itself is refused before it is sent.
//!
//! Fixture provenance is recorded in `tests/fixtures/README.md`. The live journey in
//! `tests/live.rs` drives every field of the table above against Linear itself: it builds its own fixture
//! on the scratch team `LINEAR_WRITE_TEAM` names — two projects, one issue filed under
//! each, one filed under neither, two labels and two workflow states — because that shape
//! is what tells an honoured predicate from an ignored one, and a workspace where every
//! issue carries the label answers a filter the same way either way. Everything the lane
//! creates it deletes whether its assertions passed or failed, and it clears residue named
//! the way it names its own before it starts. A failed live cleanup is reported as a test
//! failure and may require manual deletion from that scratch team.
#![deny(missing_docs)]

/// The image upload mechanism: one `fileUpload` and one storage PUT per new image.
pub mod assets;
use chrono::{DateTime, Utc};
use onetaskgraph_plugin_api::{
    Capabilities, Classification, Comment, CommentBody, CommentOrigin, Cursor, DependencyEdge,
    DependencyEndpoint, DependencyKind, DependencySupport, Designator, Direction, Document,
    DocumentComment, DocumentQuery, Health, ItemKind, ItemWrite, Label, LabelFilter, Location,
    MetadataKey, MetadataRecord, NativeId, NewComment, Page, PageRequest, Priority, Project,
    ProjectFilter, ProjectQuery, Repository, SecretResolver, SourceError, SourceName, SourcePlugin,
    Status, StatusCategory, StatusMapping, StatusName, Support, Task, TaskDetailRead, TaskQuery,
    TaskRef, TaskSource, TaskUpdate, TaskUpdateOutcome, TextFields, TextQuery, TitleTemplate,
    UpdatedField, WriteSupport, WrittenBy,
};
use schemars::{Schema, schema_for};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::{Value, json};

/// A transport error with every cause beneath it: reqwest's own message stops at "error sending
/// request", and what the connection actually met — refused, reset, a local port it could not
/// take — is only in its sources.
pub(crate) fn with_causes(error: &(dyn std::error::Error + 'static)) -> String {
    let mut message = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        let said = next.to_string();
        if !message.ends_with(&said) {
            message.push_str(": ");
            message.push_str(&said);
        }
        cause = next.source();
    }
    message
}

pub mod change_token;
pub mod headings;
/// Ownership prefix for Linear live-test artifacts and scheduled orphan recovery.
pub const LIVE_ARTIFACT_TITLE_PREFIX: &str = "onetaskgraph live cleanup ";

/// Exact ownership grammar shared by live lanes and their cleanup.
pub mod live_artifact;

mod assignees;
mod batch;
mod document_comments;
mod fields;
mod migrate;
mod origins;
mod plans;
mod quota;
mod relations;
mod shared;
mod slot;
mod teams;
mod write_scope;
pub use plans::{ADOPTED_KEY, Plans};
pub use teams::StatusTeam;
pub use write_scope::WriteItems;

/// The plugin kind a `linear` source's `plugin:` field names.
pub const KIND: &str = "linear";

/// The largest page this source will ask Linear for, and the capability it declares.
///
/// **Not Linear's connection maximum, which is 250, because a connection maximum is not
/// the only thing bounding a page.** Linear also scores each document for complexity and
/// refuses one over 10000 with HTTP 400 and `The query is too complex.` — and the
/// `projects` document this source sends scores 17475 at `first: 250`, because its nested
/// `labels` connection, which names no `first` of its own, is charged Linear's default of
/// 50 per node. Measured against the real API on 2026-09-04: the largest `first` that
/// document is accepted at is **143**, exactly, and the filter it carries adds nothing.
/// The `issues` document is accepted at 250, so this is the tighter of the two and a
/// single declared maximum has to be the tighter one.
///
/// 100 rather than 143 because 143 is the cliff. A field added to either selection moves
/// it, and a page size chosen at the edge of a budget nobody here controls fails in the
/// live lane rather than in a check. This leaves 30% of the budget spare.
///
/// Nothing offline can hold this: complexity is scored by Linear's own runtime and appears
/// in no schema, so `every_variables_object_this_source_sends_conforms_to_the_pinned_schema`
/// cannot see it. What guards it is the live journey, which walks a real `projects` page at
/// exactly this size.
pub const MAX_PAGE_SIZE: u32 = 100;

/// The rows a projects listing asks for at most while the store's cache stands in front of this
/// source.
///
/// Linear prices `projects` by the rows a request asks for: 70 a row plain, 95 with the relations
/// page a project's token is read from (`spike-linear-coverage`, about 9,491 at 100 rows), and,
/// taking the inverse relations page at the relations page's 25, 120 with both. Seventy-four rows
/// price at 8,880, under the `linear-cache-largest-query-complexity` guard of 9,000; a listing of
/// more than seventy-four projects takes another request a page, which the hour budgets count.
pub const PROJECTS_CACHED_PAGE: u32 = 74;

/// The most origins one [`graphql::COUNTERPART_LOOKUPS`] request asks for: a copy naming more sends
/// one such request per this many.
///
/// The issues page that request asks for is one row an origin, and the projects page the rest
/// of one projects listing page — [`MAX_PAGE_SIZE`], or [`PROJECTS_CACHED_PAGE`] while the
/// store's cache stands in front of this source — so the request asks for no more rows than one
/// listing page does, and a projects row is the dearer: about 7,000 of Linear's 10,000
/// complexity points at the 70 a row a projects listing is priced at, and under 8,880 with the
/// cache's pages at 120, however many origins it carries.
pub const ORIGIN_BATCH: usize = 50;

/// The projects rows [`graphql::COUNTERPART_LOOKUPS`] gives up to the vocabulary resolution it carries
/// beside its listings — [`graphql::RESOLUTION`]'s `teams` and `projectStatuses`, priced at
/// about 2,053 of Linear's complexity points, or some thirty projects rows at 70 each — so the
/// request still asks for no more than one listing page does.
pub const RESOLUTION_ROWS: u32 = 30;
const DEFAULT_ENDPOINT: &str = "https://api.linear.app/graphql";

/// Exact GraphQL query documents issued by this plugin.
///
/// Fixture servers consume these constants so their recognized contract cannot drift
/// from the production requests.
pub mod graphql {
    /// Request Linear's signed upload URL, private asset URL, and required PUT headers.
    pub const FILE_UPLOAD: &str = "mutation AssetUpload($contentType:String!,$filename:String!,$size:Int!){fileUpload(contentType:$contentType,filename:$filename,size:$size){success uploadFile{uploadUrl assetUrl headers{key value}}}}";

    /// Linear's missing-issue error, reconciled with the service by the live status journey.
    pub const ISSUE_NOT_FOUND_MESSAGE: &str = "Entity not found: Issue";
    /// Its user-facing alternative; the loopback fixture shares this contract.
    pub const ISSUE_NOT_FOUND_PRESENTABLE: &str = "Could not find referenced Issue.";
    /// The same error for a project a mutation addresses: Linear spells every missing entity
    /// `Entity not found: <type>`. Reconciled with the service by the live capability journey,
    /// which sends a project status write to a nonexistent project and requires `None`; the
    /// loopback fixture shares this contract.
    pub const PROJECT_NOT_FOUND_MESSAGE: &str = "Entity not found: Project";
    /// Its user-facing alternative, on the terms of [`ISSUE_NOT_FOUND_PRESENTABLE`].
    pub const PROJECT_NOT_FOUND_PRESENTABLE: &str = "Could not find referenced Project.";
    /// The same error for a document a read addresses, on the terms of
    /// [`PROJECT_NOT_FOUND_MESSAGE`]. Reconciled with the service by the live project-create
    /// journey of `onetaskgraph-linear-e2e`, which reads a document id Linear does not hold and
    /// requires it absent; the loopback fixture shares this contract.
    pub const DOCUMENT_NOT_FOUND_MESSAGE: &str = "Entity not found: Document";
    /// Its user-facing alternative, on the terms of [`ISSUE_NOT_FOUND_PRESENTABLE`].
    pub const DOCUMENT_NOT_FOUND_PRESENTABLE: &str = "Could not find referenced Document.";
    /// The same error for a comment a read addresses, on the terms of
    /// [`PROJECT_NOT_FOUND_MESSAGE`]: what `comment(id:)` answers once the comment is deleted,
    /// which the live capability journey reads in its `fresh` document mode.
    pub const COMMENT_NOT_FOUND_MESSAGE: &str = "Entity not found: Comment";
    /// Its user-facing alternative, on the terms of [`ISSUE_NOT_FOUND_PRESENTABLE`].
    pub const COMMENT_NOT_FOUND_PRESENTABLE: &str = "Could not find referenced Comment.";
    /// Linear's refusal of a page asked for `after` (or `before`) a cursor it cannot find, as the
    /// live capability journey met it on 2026-11-11 (run 43027479734) — `cursor not found`, whose
    /// `userPresentableMessage` reads `Could not find cursor '<cursor>'.` — partway through a walk
    /// in pages of one over issues that run had just created, the cursor being the last of them.
    /// A cursor is the id of the row it follows, so a replica that does not hold that row yet
    /// cannot place it. The loopback of `tests/absent_and_refused.rs` answers with these two.
    pub const CURSOR_NOT_FOUND_MESSAGE: &str = "cursor not found";
    /// Its user-facing alternative, up to the cursor it names.
    pub const CURSOR_NOT_FOUND_PRESENTABLE: &str = "Could not find cursor";
    /// Linear's refusal of a `projectCreate` under an id a record already holds — a deleted
    /// one's included — answered under HTTP 200, as the live project-create journey of
    /// `onetaskgraph-linear-e2e` observed it on 2026-11-03 and checks, for each of the three
    /// kinds, on every credentialed run. The loopback fixtures share this contract; nothing in
    /// this source reads it, because a keyed create tries its next id on any refusal.
    pub const PROJECT_ID_CONFLICT_MESSAGE: &str = "conflict on insert of Project";
    /// [`PROJECT_ID_CONFLICT_MESSAGE`] for an `issueCreate`.
    pub const ISSUE_ID_CONFLICT_MESSAGE: &str = "conflict on insert of Issue";
    /// [`PROJECT_ID_CONFLICT_MESSAGE`] for a `documentCreate`.
    pub const DOCUMENT_ID_CONFLICT_MESSAGE: &str = "conflict on insert of Document";

    /// [`PROJECT_ID_CONFLICT_MESSAGE`] or its counterpart for `record`'s create.
    #[must_use]
    pub fn id_conflict_message(record: super::MetadataRecord) -> &'static str {
        match record {
            super::MetadataRecord::Task => ISSUE_ID_CONFLICT_MESSAGE,
            super::MetadataRecord::Project => PROJECT_ID_CONFLICT_MESSAGE,
            super::MetadataRecord::Document => DOCUMENT_ID_CONFLICT_MESSAGE,
        }
    }

    /// The `userPresentableMessage` beside [`id_conflict_message`], for `record`'s create sent
    /// under `id`.
    #[must_use]
    pub fn id_conflict_presentable(record: super::MetadataRecord, id: &str) -> String {
        let kind = match record {
            super::MetadataRecord::Task => "Issue",
            super::MetadataRecord::Project => "Project",
            super::MetadataRecord::Document => "Document",
        };
        format!("Entity {kind} with id {id} already exists.")
    }

    /// Check the authenticated viewer.
    pub const VIEWER: &str = "query { viewer { id } }";
    /// The workspace's own id, which this source's designator digests.
    pub const ORGANIZATION: &str = "query { organization { id } }";
    /// What a copy asks before it looks for the items copied from each of up to
    /// [`super::ORIGIN_BATCH`] origins: [`ISSUES`]'s connection narrowed to every origin's slot
    /// phrase under one `or`, aliased `originIssues`, [`PROJECTS`]'s connection narrowed to the
    /// source's scope, aliased `originProjects`, and [`ORGANIZATION`]'s `organization{id}` — in
    /// one request. See the module documentation's ruling on the requests a copy sends.
    pub const COUNTERPART_LOOKUPS: &str = "query($issuesFirst:Int!,$issuesFilter:IssueFilter,$projectsFirst:Int!,$projectsFilter:ProjectFilter,$key:String!){ originIssues: issues(first:$issuesFirst,filter:$issuesFilter){ nodes{id identifier title description descriptionState url createdAt updatedAt state{name type} priority labels{nodes{id name color}} project{id}} pageInfo{hasNextPage endCursor} } originProjects: projects(first:$projectsFirst,filter:$projectsFilter){ nodes{id name content url createdAt updatedAt status{name type} labels{nodes{id name color}}} pageInfo{hasNextPage endCursor} } organization{ id } teams(first:2,filter:{key:{eqIgnoreCase:$key}}){nodes{id states(first:250){nodes{id name type} pageInfo{hasNextPage}}}} projectStatuses(first:250){nodes{id name type position} pageInfo{hasNextPage}} }";
    /// [`COUNTERPART_LOOKUPS`], sent in its place while the store's cache stands in front of this
    /// source: each connection's rows carry what [`ISSUES_CACHED`]'s and [`PROJECTS_CACHED`]'s
    /// carry, so a row it answers is pinned to the token a listing of it spells.
    pub const COUNTERPART_LOOKUPS_CACHED: &str = "query($issuesFirst:Int!,$issuesFilter:IssueFilter,$projectsFirst:Int!,$projectsFilter:ProjectFilter,$key:String!){ originIssues: issues(first:$issuesFirst,filter:$issuesFilter){ nodes{id identifier title description descriptionState url createdAt updatedAt state{name type} priority labels{nodes{id name color}} project{id} comments(first:10){nodes{id updatedAt} pageInfo{hasNextPage}} relations(first:10){nodes{id type relatedIssue{id}} pageInfo{hasNextPage}} inverseRelations(first:10){nodes{id type issue{id}} pageInfo{hasNextPage}}} pageInfo{hasNextPage endCursor} } originProjects: projects(first:$projectsFirst,filter:$projectsFilter){ nodes{id name content url createdAt updatedAt status{name type} labels{nodes{id name color}} relations(first:10){nodes{id type relatedProject{id}} pageInfo{hasNextPage}} inverseRelations(first:10){nodes{id type project{id}} pageInfo{hasNextPage}}} pageInfo{hasNextPage endCursor} } organization{ id } teams(first:2,filter:{key:{eqIgnoreCase:$key}}){nodes{id states(first:250){nodes{id name type} pageInfo{hasNextPage}}}} projectStatuses(first:250){nodes{id name type position} pageInfo{hasNextPage}} }";
    /// Fetch one issue.
    pub const ISSUE: &str = "query($id:String!){ issue(id:$id){ id identifier title description descriptionState url createdAt updatedAt archivedAt state{name type} priority labels{nodes{id name color}} project{id} } }";
    /// Fetch one project.
    pub const PROJECT: &str = "query($id:String!){ project(id:$id){ id name content contentState url createdAt updatedAt archivedAt status{name type} labels{nodes{id name color}} } }";
    /// List issues.
    pub const ISSUES: &str = "query($first:Int!,$after:String,$filter:IssueFilter){ issues(first:$first,after:$after,filter:$filter){ nodes{id identifier title description descriptionState url createdAt updatedAt state{name type} priority labels{nodes{id name color}} project{id}} pageInfo{hasNextPage endCursor} } }";
    /// List projects.
    pub const PROJECTS: &str = "query($first:Int!,$after:String,$filter:ProjectFilter){ projects(first:$first,after:$after,filter:$filter){ nodes{id name content url createdAt updatedAt status{name type} labels{nodes{id name color}}} pageInfo{hasNextPage endCursor} } }";
    /// List issue labels.
    pub const LABELS: &str = "query($first:Int,$after:String){ issueLabels(first:$first,after:$after){ nodes{id name color} pageInfo{hasNextPage endCursor} } }";
    /// Fetch issue dependency relations.
    pub const ISSUE_RELATIONS: &str = "query($id:String!,$first:Int!,$after:String){ issue(id:$id){ description relations(first:$first,after:$after){nodes{id type relatedIssue{id}} pageInfo{hasNextPage endCursor}} inverseRelations(first:$first,after:$after){nodes{id type issue{id}} pageInfo{hasNextPage endCursor}} } }";
    /// Fetch project dependency relations.
    pub const PROJECT_RELATIONS: &str = "query($id:String!,$first:Int!,$after:String){ project(id:$id){ content relations(first:$first,after:$after){nodes{id type relatedProject{id}} pageInfo{hasNextPage endCursor}} inverseRelations(first:$first,after:$after){nodes{id type project{id}} pageInfo{hasNextPage endCursor}} } }";
    /// What one issue depends on: [`ISSUE_RELATIONS`] without its `inverseRelations`, so a
    /// dependency read asks Linear for the one direction it answers. The `description` rides
    /// along because its metadata slot is where an edge to another source is recorded, so
    /// those edges cost no second request.
    pub const ISSUE_DEPENDS_ON: &str = "query($id:String!,$first:Int!,$after:String){ issue(id:$id){ description relations(first:$first,after:$after){nodes{id type relatedIssue{id}} pageInfo{hasNextPage endCursor}} } }";
    /// What depends on one issue: [`ISSUE_RELATIONS`] with its `inverseRelations` alone. The
    /// `description` is read for its links alone — never for a recorded edge, whose reverse is
    /// derived from the far end — so a `related` relation mirroring a link is told from a
    /// `related` dependency at no request of its own.
    pub const ISSUE_DEPENDED_ON_BY: &str = "query($id:String!,$first:Int!,$after:String){ issue(id:$id){ description inverseRelations(first:$first,after:$after){nodes{id type issue{id}} pageInfo{hasNextPage endCursor}} } }";
    /// What one project depends on, on the terms of [`ISSUE_DEPENDS_ON`].
    pub const PROJECT_DEPENDS_ON: &str = "query($id:String!,$first:Int!,$after:String){ project(id:$id){ content relations(first:$first,after:$after){nodes{id type relatedProject{id}} pageInfo{hasNextPage endCursor}} } }";
    /// What depends on one project, on the terms of [`ISSUE_DEPENDED_ON_BY`].
    pub const PROJECT_DEPENDED_ON_BY: &str = "query($id:String!,$first:Int!,$after:String){ project(id:$id){ inverseRelations(first:$first,after:$after){nodes{id type project{id}} pageInfo{hasNextPage endCursor}} } }";
    /// Everything a status write resolves, in one request: the configured team's id, that
    /// team's workflow states, and the workspace's project statuses, each with its type.
    ///
    /// One document rather than three lookups, because a status write's cost is counted at
    /// Linear's endpoint on a key every manager of a workspace shares: a source sends this once
    /// and holds the answer for its own lifetime (see the ruling on the resolution cache in this
    /// crate's module documentation). `Team.states` and `Query.projectStatuses` are each read
    /// as one page of Linear's connection maximum, 250, and refused rather than read short when
    /// either says it has more — a team holds a few dozen states at most, and a workspace a
    /// few dozen project statuses, so a resolution that does not fit one page is not one this
    /// source guesses at — and `projectStatuses` takes no `filter`: Linear refuses one outright with `Unknown argument "filter" on field
    /// "Query.projectStatuses"`, which is why a project status is matched by name here, locally.
    /// `position` is read for one reason: a project status `sources fields --apply` creates is
    /// placed after the workspace's last.
    ///
    /// `teams` is read at `first:2` and never at Linear's default page of 50, because Linear
    /// scores a connection's selection once per node its page may hold: at the default, the 250
    /// states asked of each of fifty possible teams scored this document 30905 against Linear's
    /// limit of 10000, and the live journey's first status write was refused `Query too complex`.
    /// Two rather than one so a key matching more than one team is still seen, and refused, by
    /// the exactly-one rule that reads this answer. `states` and `projectStatuses` stay at 250,
    /// whole or refused, as above: a name a page cut off would read as missing.
    ///
    /// Under Linear's documented model — a property 0.1, an object 1, and a connection's
    /// children multiplied by its `first`, or 50 without one — the refused document scores
    /// 50 × (1 + 0.1 + 250 × (1.3 + 1.1)) + 250 × (1.4 + 1.1) = 30680, and this one
    /// 2 × 601.1 + 625 = 1827.2. Linear's own figures run 225 above the model on both
    /// documents it has reported here (30905 for the refused one, 17475 for [`PROJECTS`] at
    /// 250), and one point more for every node of every connection at every depth — 752 here —
    /// still leaves this under 2580, about a quarter of the limit. Like [`super::MAX_PAGE_SIZE`],
    /// nothing offline can hold this — complexity appears in no schema — and the live journey
    /// is what guards it.
    ///
    /// `organization{id}` is the workspace this credential belongs to, read in the same request
    /// rather than in one of its own: it is what a source declared private is verified
    /// against, once per instance, and a cold write already sends this. It adds one object
    /// and one property — 1.1 points by the model above — to the document's score.
    pub const RESOLUTION: &str = "query($key:String!){ organization{id} teams(first:2,filter:{key:{eqIgnoreCase:$key}}){nodes{id states(first:250){nodes{id name type} pageInfo{hasNextPage}}}} projectStatuses(first:250){nodes{id name type position} pageInfo{hasNextPage}} }";
    /// [`ISSUE`] and [`RESOLUTION`] in one request: what an update naming a status reads its
    /// issue with while this instance holds no resolution yet, so a fresh source's settlement
    /// costs its read and its mutation and no lookup between them.
    pub const ISSUE_RESOLVED: &str = "query($id:String!,$key:String!){ issue(id:$id){ id identifier title description descriptionState url createdAt updatedAt archivedAt state{name type} priority labels{nodes{id name color}} project{id} } organization{id} teams(first:2,filter:{key:{eqIgnoreCase:$key}}){nodes{id states(first:250){nodes{id name type} pageInfo{hasNextPage}}}} projectStatuses(first:250){nodes{id name type position} pageInfo{hasNextPage}} }";
    /// The configured team's key and name, and the team its workflow states are taken from: its
    /// parent's, up to three levels, while each inherits them (`Team.inheritWorkflowStatuses`).
    /// Sent by `sources fields` alone, so no other verb's requests move; see [`crate::teams`].
    pub const TEAM_STATUS_OWNER: &str = "query($key:String!){ teams(first:2,filter:{key:{eqIgnoreCase:$key}}){nodes{id key name inheritWorkflowStatuses parent{id key name inheritWorkflowStatuses parent{id key name inheritWorkflowStatuses parent{id key name}}}}} }";
    /// Every team the credential can see, by key and name: sent only on the path of a refusal of
    /// a team, project or issue it cannot read, so the refusal names what it can.
    pub const VISIBLE_TEAMS: &str = "query{ teams(first:250){nodes{key name}} }";
    /// Whether the credential can read one Linear project, and the teams it is shared with: what
    /// `sources fields` checks a configured `project` with.
    pub const PROJECT_VISIBLE: &str =
        "query($id:String!){ project(id:$id){ id teams{nodes{key}} } }";
    /// The team an issue is in now and its description, which `write_teams` and `write_items`
    /// hold a write to it to; see [`crate::write_scope`]. Sent only by a source setting either.
    pub const SCOPE_ISSUE: &str =
        "query($id:String!){ issue(id:$id){ id identifier team{id key} description } }";
    /// The teams a project is shared with now and its content, on the terms of [`SCOPE_ISSUE`].
    pub const SCOPE_PROJECT: &str =
        "query($id:String!){ project(id:$id){ id teams(first:250){nodes{id key}} content } }";
    /// The team a document is in, the teams its project is shared with, and its content, on the
    /// terms of [`SCOPE_ISSUE`].
    pub const SCOPE_DOCUMENT: &str = "query($id:String!){ document(id:$id){ id team{id key} project{id teams(first:250){nodes{id key}}} content } }";
    /// What a comment is on, on the terms of [`SCOPE_ISSUE`]. `$id` is nullable as `Query.comment`
    /// declares it (see [`COMMENT`]).
    pub const SCOPE_COMMENT: &str =
        "query($id:String){ comment(id:$id){ id issue{id} projectId } }";
    /// The two issues an issue relation joins, on the terms of [`SCOPE_ISSUE`].
    pub const SCOPE_ISSUE_RELATION: &str =
        "query($id:String!){ issueRelation(id:$id){ id issue{id} relatedIssue{id} } }";
    /// The two projects a project relation joins, on the terms of [`SCOPE_ISSUE`].
    pub const SCOPE_PROJECT_RELATION: &str =
        "query($id:String!){ projectRelation(id:$id){ id project{id} relatedProject{id} } }";
    /// One team's key by its id, on the terms of [`SCOPE_ISSUE`].
    pub const SCOPE_TEAM: &str = "query($id:String!){ team(id:$id){ id key } }";
    /// Create a workflow state on the configured team, for `sources fields --apply`.
    pub const WORKFLOW_STATE_CREATE: &str = "mutation($input:WorkflowStateCreateInput!){ workflowStateCreate(input:$input){success workflowState{id name type}} }";
    /// Create a workspace project status, for `sources fields --apply`.
    pub const PROJECT_STATUS_CREATE: &str = "mutation($input:ProjectStatusCreateInput!){ projectStatusCreate(input:$input){success status{id name type position}} }";
    /// Resolve an issue-label display name.
    pub const ISSUE_LABEL: &str =
        "query($name:String!){ issueLabels(filter:{name:{eqIgnoreCase:$name}}){nodes{id}} }";
    /// Resolve a project-label display name.
    pub const PROJECT_LABEL: &str =
        "query($name:String!){ projectLabels(filter:{name:{eqIgnoreCase:$name}}){nodes{id}} }";
    /// Create an issue.
    pub const ISSUE_CREATE: &str = "mutation($input:IssueCreateInput!){ issueCreate(input:$input){success issue{ id identifier title description descriptionState url createdAt updatedAt archivedAt state{name type} priority labels{nodes{id name color}} project{id} }} }";
    /// Update an issue and read back, in the same request, everything a task is read as: the
    /// selection is [`ISSUE`]'s, so what a write of the description alone answers is what a read
    /// of the issue a moment later answers, and nothing is read after it.
    pub const ISSUE_UPDATE: &str = "mutation($id:String!,$input:IssueUpdateInput!){ issueUpdate(id:$id,input:$input){success issue{ id identifier title description descriptionState url createdAt updatedAt archivedAt state{name type} priority labels{nodes{id name color}} project{id} }} }";
    /// [`ISSUE_UPDATE`], by the name a status write and a targeted update send it under.
    ///
    /// What they answer with: the selection is [`ISSUE`]'s, so the task they report — its
    /// status, and the `delivers` the engine keeps in step with it — is what Linear holds after
    /// the write, with no read before it and none after.
    pub const ISSUE_UPDATE_READ: &str = ISSUE_UPDATE;
    /// Set an issue's priority on its own, and read back the issue as Linear now holds it.
    ///
    /// The same `issueUpdate` as [`ISSUE_UPDATE`], selecting what a read of the issue selects
    /// and `priority` once more, as 0.6.0's priority write did, because a narrow priority write answers with what the source reads back rather
    /// than an echo of what it sent — and with the issue's token, so the write answers what the
    /// task holds after it without a read. A document of its own, spelled apart from
    /// [`ISSUE_UPDATE`], so a request log tells a priority write from every other update.
    pub const ISSUE_PRIORITY_UPDATE: &str = "mutation($id:String!,$input:IssueUpdateInput!){ issueUpdate(id:$id,input:$input){success issue{ id identifier title description descriptionState url createdAt updatedAt archivedAt state{name type} priority labels{nodes{id name color}} project{id} priority}} }";
    /// Rewrite an issue whole, and read back in the same request the first page of the
    /// relations it holds — the ones a whole write reconciles.
    ///
    /// A whole write of an existing item reconciles its relations with the ones it was
    /// given, so it has to know which it holds; selected here, that is the update's own answer
    /// rather than a read of its own, and a re-write with no relations to replace is the one
    /// request. The relations are read after the update, which moves none of them.
    pub const ISSUE_REWRITE: &str = "mutation($id:String!,$input:IssueUpdateInput!,$first:Int!){ issueUpdate(id:$id,input:$input){success issue{ id identifier title description descriptionState url createdAt updatedAt archivedAt state{name type} priority labels{nodes{id name color}} project{id} relations(first:$first){nodes{id type relatedIssue{id}} pageInfo{hasNextPage endCursor}}}} }";
    /// Rewrite a project whole, and read back the first page of its relations, on the terms of
    /// [`ISSUE_REWRITE`].
    pub const PROJECT_REWRITE: &str = "mutation($id:String!,$input:ProjectUpdateInput!,$first:Int!){ projectUpdate(id:$id,input:$input){success project{ id name content contentState url createdAt updatedAt archivedAt status{name type} labels{nodes{id name color}} relations(first:$first){nodes{id type relatedProject{id}} pageInfo{hasNextPage endCursor}}}} }";
    /// Create a project.
    pub const PROJECT_CREATE: &str = "mutation($input:ProjectCreateInput!){ projectCreate(input:$input){success project{ id name content contentState url createdAt updatedAt archivedAt status{name type} labels{nodes{id name color}} }} }";
    /// Update a project — its long form alone, by a metadata or rendering write — reading back in
    /// the same request everything a project is read as, so a metadata write answers the project
    /// its own answer selected and a follow-up write reads nothing after the write before it.
    pub const PROJECT_UPDATE: &str = "mutation($id:String!,$input:ProjectUpdateInput!){ projectUpdate(id:$id,input:$input){success project{ id name content contentState url createdAt updatedAt archivedAt status{name type} labels{nodes{id name color}} }} }";
    /// Set one project's status alone — its input carries `statusId` and nothing else — and
    /// read back the status it then holds.
    pub const PROJECT_STATUS_UPDATE: &str = "mutation($id:String!,$input:ProjectUpdateInput!){ projectUpdate(id:$id,input:$input){success project{id status{name type}}} }";
    /// Create a native issue dependency.
    pub const ISSUE_RELATION_CREATE: &str = "mutation($input:IssueRelationCreateInput!){ issueRelationCreate(input:$input){success issueRelation{id}} }";
    /// Create a native project dependency.
    pub const PROJECT_RELATION_CREATE: &str = "mutation($input:ProjectRelationCreateInput!){ projectRelationCreate(input:$input){success projectRelation{id}} }";
    /// Delete a native issue dependency before replacing its full edge set.
    pub const ISSUE_RELATION_DELETE: &str =
        "mutation($id:String!){ issueRelationDelete(id:$id){success} }";
    /// Delete a native project dependency before replacing its full edge set.
    pub const PROJECT_RELATION_DELETE: &str =
        "mutation($id:String!){ projectRelationDelete(id:$id){success} }";
    /// Delete an issue, so a copy that could not finish can take back what it created.
    pub const ISSUE_DELETE: &str = "mutation($id:String!){ issueDelete(id:$id){success} }";
    /// Delete a project, for the same reason and on the same terms.
    pub const PROJECT_DELETE: &str = "mutation($id:String!){ projectDelete(id:$id){success} }";
    /// The records a public copy's text names, for the screen that keeps a private record's
    /// address out of it: issues by identifier or id, projects and documents by slug id or id,
    /// each narrowed to what this source holds, in one request of three filtered connections.
    ///
    /// **Filtered connections, never aliased `issue(id:)`, `project(id:)` or `document(id:)`.**
    /// In live Linear those three are non-null, so one record missing or out of reach would fail
    /// the whole answer — and the screen refuses a copy whose lookup failed, so one link to a
    /// deleted private issue would refuse every public copy of its body. A connection answers a
    /// record it does not hold by leaving it out.
    ///
    /// **It selects `id`, `url` and the long form that carries the metadata slot, and nothing
    /// else**: an issue's `description`, and a project's or a document's `content` — a project's
    /// `description` is Linear's short summary. Never `descriptionState` or `contentState`. Linear
    /// has no field answering the slot alone, so each record named costs its whole body.
    pub const ADDRESSED: &str = "query($issues:IssueFilter,$projects:ProjectFilter,$documents:DocumentFilter){ issues(first:250,filter:$issues){nodes{id url description}} projects(first:250,filter:$projects){nodes{id url content}} documents(first:250,filter:$documents){nodes{id url content}} }";
    /// Fetch one document.
    pub const DOCUMENT: &str = "query($id:String!){ document(id:$id){ id title content contentState url createdAt updatedAt archivedAt project{id} } }";
    /// List documents.
    ///
    /// `first` is an `Int` rather than an `Int!` because that is what Linear's `documents`
    /// connection declares, unlike its `issues` one.
    pub const DOCUMENTS: &str = "query($first:Int,$after:String,$filter:DocumentFilter){ documents(first:$first,after:$after,filter:$filter){ nodes{id title content contentState url createdAt updatedAt project{id}} pageInfo{hasNextPage endCursor} } }";
    /// Create a document.
    pub const DOCUMENT_CREATE: &str = "mutation($input:DocumentCreateInput!){ documentCreate(input:$input){success document{ id title content contentState url createdAt updatedAt archivedAt project{id} }} }";
    /// Update a document, reading back in the same request everything a document is read as, on
    /// the terms of [`PROJECT_UPDATE`].
    pub const DOCUMENT_UPDATE: &str = "mutation($id:String!,$input:DocumentUpdateInput!){ documentUpdate(id:$id,input:$input){success document{ id title content contentState url createdAt updatedAt archivedAt project{id} }} }";
    /// Delete a document, so a copy that could not finish can take back what it created.
    pub const DOCUMENT_DELETE: &str = "mutation($id:String!){ documentDelete(id:$id){success} }";
    /// One page of an issue's comments, walked backwards.
    ///
    /// `last`/`before` rather than `first`/`after`, and `pageInfo{hasPreviousPage
    /// startCursor}` rather than its forward pair, because Linear lists a connection newest
    /// first and the contract owes the oldest first — see the ruling on comments in this
    /// crate's module documentation. `archivedAt` is selected for the reason every by-id read
    /// here selects it: a trashed issue is not an issue this source holds.
    pub const ISSUE_COMMENTS: &str = "query($id:String!,$last:Int,$before:String){ issue(id:$id){ archivedAt comments(last:$last,before:$before){ nodes{id body url createdAt updatedAt user{displayName}} pageInfo{hasPreviousPage startCursor} } } }";
    /// One issue and one page of its comments, in one request: [`ISSUE`]'s selection and
    /// [`ISSUE_COMMENTS`]'s connection on one `issue(id:)` field.
    ///
    /// What a copy reads a task with when it carries its comments: one request answers both
    /// where the comments fit one page, and every further page through this same read carries
    /// the issue beside it, so the copy can tell the issue changed between two of them.
    pub const ISSUE_DETAIL: &str = "query($id:String!,$last:Int,$before:String){ issue(id:$id){ id identifier title description descriptionState url createdAt updatedAt archivedAt state{name type} priority labels{nodes{id name color}} project{id} comments(last:$last,before:$before){ nodes{id body url createdAt updatedAt user{displayName}} pageInfo{hasPreviousPage startCursor} } } }";
    /// The first page of an issue's relations a `lin1` token's relations part is spelled from:
    /// one of what [`ISSUES_CACHED`], [`ISSUE_CACHED`] and [`ISSUE_DETAIL_CACHED`] add to the
    /// documents they stand in for.
    pub const RELATIONS_PAGE: &str =
        "relations(first:10){nodes{id type relatedIssue{id}} pageInfo{hasNextPage}}";
    /// The first page of an issue's inverse relations — what depends on it — a `lin1` token's
    /// inverse part is spelled from, added beside [`RELATIONS_PAGE`].
    pub const INVERSE_RELATIONS_PAGE: &str =
        "inverseRelations(first:10){nodes{id type issue{id}} pageInfo{hasNextPage}}";
    /// The first page of an issue's comments, each its id and when it last changed, a `lin1`
    /// token's comments part is spelled from: what [`ISSUES_CACHED`], [`ISSUE_CACHED`] and
    /// [`ISSUE_RELATIONS_CACHED`] add for it. [`ISSUE_DETAIL_CACHED`] spells it from the comments
    /// page it already reads.
    pub const COMMENTS_PAGE: &str = "comments(first:10){nodes{id updatedAt} pageInfo{hasNextPage}}";
    /// The first page of a project's relations a project's `lin1` token's relations part is
    /// spelled from: one of what [`PROJECTS_CACHED`] and [`PROJECT_CACHED`] add.
    pub const PROJECT_RELATIONS_PAGE: &str =
        "relations(first:10){nodes{id type relatedProject{id}} pageInfo{hasNextPage}}";
    /// The first page of a project's inverse relations — what depends on it — a project's
    /// `lin1` token's inverse part is spelled from, added beside [`PROJECT_RELATIONS_PAGE`].
    pub const PROJECT_INVERSE_RELATIONS_PAGE: &str =
        "inverseRelations(first:10){nodes{id type project{id}} pageInfo{hasNextPage}}";
    /// What [`ISSUE_RELATIONS_CACHED`] adds to [`ISSUE_RELATIONS`]: every part of a task's
    /// `lin1` token beside the two relations pages that document already reads, and nothing
    /// else.
    pub const TOKEN_PARTS: &str = "updatedAt identifier url state{name type} labels{nodes{id name color}} project{id} comments(first:10){nodes{id updatedAt} pageInfo{hasNextPage}}";
    /// What [`PROJECT_RELATIONS_CACHED`] adds to [`PROJECT_RELATIONS`]: every part of a
    /// project's `lin1` token beside the relations page that document already reads.
    pub const PROJECT_TOKEN_PARTS: &str =
        "updatedAt status{name type} labels{nodes{id name color}}";
    /// [`ISSUES`], sent in its place while the store's cache stands in front of this source:
    /// with [`COMMENTS_PAGE`], [`RELATIONS_PAGE`] and [`INVERSE_RELATIONS_PAGE`], so a listing
    /// pins each task to the token a read of it fills.
    pub const ISSUES_CACHED: &str = "query($first:Int!,$after:String,$filter:IssueFilter){ issues(first:$first,after:$after,filter:$filter){ nodes{id identifier title description descriptionState url createdAt updatedAt state{name type} priority labels{nodes{id name color}} project{id} comments(first:10){nodes{id updatedAt} pageInfo{hasNextPage}} relations(first:10){nodes{id type relatedIssue{id}} pageInfo{hasNextPage}} inverseRelations(first:10){nodes{id type issue{id}} pageInfo{hasNextPage}}} pageInfo{hasNextPage endCursor} } }";
    /// [`ISSUE`], sent in its place while the store's cache stands in front of this source.
    pub const ISSUE_CACHED: &str = "query($id:String!){ issue(id:$id){ id identifier title description descriptionState url createdAt updatedAt archivedAt state{name type} priority labels{nodes{id name color}} project{id} comments(first:10){nodes{id updatedAt} pageInfo{hasNextPage}} relations(first:10){nodes{id type relatedIssue{id}} pageInfo{hasNextPage}} inverseRelations(first:10){nodes{id type issue{id}} pageInfo{hasNextPage}} } }";
    /// [`ISSUE_DETAIL`], sent in its place while the store's cache stands in front of this
    /// source: its comments part is spelled from the comments page it already reads.
    pub const ISSUE_DETAIL_CACHED: &str = "query($id:String!,$last:Int,$before:String){ issue(id:$id){ id identifier title description descriptionState url createdAt updatedAt archivedAt state{name type} priority labels{nodes{id name color}} project{id} relations(first:10){nodes{id type relatedIssue{id}} pageInfo{hasNextPage}} inverseRelations(first:10){nodes{id type issue{id}} pageInfo{hasNextPage}} comments(last:$last,before:$before){ nodes{id body url createdAt updatedAt user{displayName}} pageInfo{hasPreviousPage startCursor} } } }";
    /// [`ISSUE_RELATIONS`], sent in its place while the store's cache stands in front of this
    /// source: with [`TOKEN_PARTS`], so a dependency read in either direction spells the token
    /// its edges are kept at.
    pub const ISSUE_RELATIONS_CACHED: &str = "query($id:String!,$first:Int!,$after:String){ issue(id:$id){ updatedAt identifier url state{name type} labels{nodes{id name color}} project{id} comments(first:10){nodes{id updatedAt} pageInfo{hasNextPage}} description relations(first:$first,after:$after){nodes{id type relatedIssue{id}} pageInfo{hasNextPage endCursor}} inverseRelations(first:$first,after:$after){nodes{id type issue{id}} pageInfo{hasNextPage endCursor}} } }";
    /// [`PROJECTS`], sent in its place while the store's cache stands in front of this source:
    /// with [`PROJECT_RELATIONS_PAGE`] and [`PROJECT_INVERSE_RELATIONS_PAGE`], so a listing pins
    /// each project to the token its edges are kept at. Sent at most
    /// [`super::PROJECTS_CACHED_PAGE`] rows a page.
    pub const PROJECTS_CACHED: &str = "query($first:Int!,$after:String,$filter:ProjectFilter){ projects(first:$first,after:$after,filter:$filter){ nodes{id name content url createdAt updatedAt status{name type} labels{nodes{id name color}} relations(first:10){nodes{id type relatedProject{id}} pageInfo{hasNextPage}} inverseRelations(first:10){nodes{id type project{id}} pageInfo{hasNextPage}}} pageInfo{hasNextPage endCursor} } }";
    /// [`PROJECT`], sent in its place while the store's cache stands in front of this source.
    pub const PROJECT_CACHED: &str = "query($id:String!){ project(id:$id){ id name content contentState url createdAt updatedAt archivedAt status{name type} labels{nodes{id name color}} relations(first:10){nodes{id type relatedProject{id}} pageInfo{hasNextPage}} inverseRelations(first:10){nodes{id type project{id}} pageInfo{hasNextPage}} } }";
    /// [`PROJECT_RELATIONS`], sent in its place while the store's cache stands in front of this
    /// source: with [`PROJECT_TOKEN_PARTS`], so a dependency read in either direction spells the
    /// token its edges are kept at.
    pub const PROJECT_RELATIONS_CACHED: &str = "query($id:String!,$first:Int!,$after:String){ project(id:$id){ updatedAt status{name type} labels{nodes{id name color}} content relations(first:$first,after:$after){nodes{id type relatedProject{id}} pageInfo{hasNextPage endCursor}} inverseRelations(first:$first,after:$after){nodes{id type project{id}} pageInfo{hasNextPage endCursor}} } }";
    /// Place one comment: which issue it is on, if any.
    ///
    /// `$id` is a nullable `String` because that is what `Query.comment` declares — it also
    /// takes a `hash` instead — and a variable has to be exactly its argument's type.
    pub const COMMENT: &str =
        "query($id:String){ comment(id:$id){ id body archivedAt issue{id} } }";
    /// Whether `document` creates content — an issue, a project, a document or a comment —
    /// which is what a caller's request gate is told of each request.
    /// `every_mutation_root_sent_is_classified_and_creates_content_agrees` classifies every
    /// mutation root this crate's source sends, so one added later fails there until it is said
    /// whether it creates content.
    #[must_use]
    pub fn creates_content(document: &str) -> bool {
        document.trim_start().starts_with("mutation")
            && [
                "issueCreate(",
                "projectCreate(",
                "documentCreate(",
                "commentCreate(",
            ]
            .iter()
            .any(|root| document.contains(root))
    }

    /// Add a comment to an issue.
    pub const COMMENT_CREATE: &str = "mutation($input:CommentCreateInput!){ commentCreate(input:$input){success comment{id body url createdAt updatedAt user{displayName}}} }";
    /// Replace a comment's body.
    pub const COMMENT_UPDATE: &str = "mutation($id:String!,$input:CommentUpdateInput!){ commentUpdate(id:$id,input:$input){success comment{id body url createdAt updatedAt user{displayName}}} }";
    /// Remove a comment.
    pub const COMMENT_DELETE: &str = "mutation($id:String!){ commentDelete(id:$id){success} }";

    /// One page of the comments on a document itself, with the id of the content record they hang
    /// off and each comment's author by id, so a reader can tell the comments this source's own
    /// key wrote. Linear's `Document.comments` takes `first` and
    /// `after` as every other connection does.
    pub const DOCUMENT_COMMENTS: &str = "query($id:String!,$first:Int,$after:String){ document(id:$id){ id title url archivedAt project{id} documentContentId comments(first:$first,after:$after){nodes{id body url createdAt updatedAt user{id displayName}} pageInfo{hasNextPage endCursor}} } }";
    /// One page of the comments on a project, each author by id. The root query rather than
    /// `Project.comments`, which leaves out a comment created on the project; see the note on
    /// `Project` in `tests/fixtures/schema.graphql`.
    pub const PROJECT_COMMENTS: &str = "query($projectId:ID!,$first:Int,$after:String){ comments(filter:{project:{id:{eq:$projectId}}},first:$first,after:$after){nodes{id body url createdAt updatedAt user{id displayName}} pageInfo{hasNextPage endCursor}} }";
    /// One page of the comments on an issue, each author by id: under `plans: issue` a document
    /// is a sub-issue, and its comments are that issue's own. The root query, as
    /// [`PROJECT_COMMENTS`] is, filtered by `CommentFilter.issue`.
    pub const ISSUE_AUTHORED_COMMENTS: &str = "query($issueId:ID!,$first:Int,$after:String){ comments(filter:{issue:{id:{eq:$issueId}}},first:$first,after:$after){nodes{id body url createdAt updatedAt user{id displayName}} pageInfo{hasNextPage endCursor}} }";
    /// Place one comment against one document — which document content record or project it is
    /// on, if either, beside the document's own — and read it.
    pub const DOCUMENT_COMMENT: &str = "query($document:String!,$id:String){ document(id:$document){ id title url archivedAt project{id} documentContentId } comment(id:$id){ id body url createdAt updatedAt archivedAt documentContentId projectId user{id displayName} } }";
    /// Add a document's comment, answering its author by id.
    pub const DOCUMENT_COMMENT_CREATE: &str = "mutation($input:CommentCreateInput!){ commentCreate(input:$input){success comment{id body url createdAt updatedAt user{id displayName}}} }";
    /// Replace a document comment's body, answering its author by id.
    pub const DOCUMENT_COMMENT_UPDATE: &str = "mutation($id:String!,$input:CommentUpdateInput!){ commentUpdate(id:$id,input:$input){success comment{id body url createdAt updatedAt user{id displayName}}} }";

    /// [`ISSUE_RELATIONS`] with the issue's own `id`, as a mirrored link's removal reads the
    /// relations of its `from`: every alias's answer is held to the issue it asked for, so an
    /// answer about another issue never names a relation to delete.
    pub const ISSUE_LINK_RELATIONS: &str = "query($id:String!,$first:Int!,$after:String){ issue(id:$id){ id relations(first:$first,after:$after){nodes{id type relatedIssue{id}} pageInfo{hasNextPage endCursor}} inverseRelations(first:$first,after:$after){nodes{id type issue{id}} pageInfo{hasNextPage endCursor}} } }";

    /// One issue as a relation read reads it: the task, its parent and a first page of its
    /// children — and nothing else, because the selection is what moves a read's complexity.
    pub const ISSUE_PARENT_READ: &str = "query($id:String!){ issue(id:$id){ id identifier title description url createdAt updatedAt archivedAt state{name type} priority labels{nodes{id name color}} project{id} parent{id} children(first:50){nodes{id} pageInfo{hasNextPage}} } }";
    /// Set or remove one issue's parent — `parentId: null` removes it — reading the issue back.
    pub const ISSUE_PARENT_UPDATE: &str = "mutation($id:String!,$input:IssueUpdateInput!){ issueUpdate(id:$id,input:$input){success issue{ id identifier title description descriptionState url createdAt updatedAt archivedAt state{name type} priority labels{nodes{id name color}} project{id} parent{id} }} }";

    /// Resolve Linear users by their display names — `User.displayName`, which Linear's published
    /// schema documents as "Must be unique within the workspace" — for an assignee write: every
    /// name one call needs and this process has not resolved, in one request. `in` is Linear's
    /// case-sensitive list operator, so a name matches only as the user spells it. Sent by a
    /// source with `config.assignees: true` alone.
    pub const USERS: &str = "query($names:[String!]!,$first:Int){ users(first:$first,filter:{displayName:{in:$names}}){nodes{id displayName}} }";

    /// What every issue selection a task is read from ends with, and so what [`with_assignees`]
    /// widens.
    pub const ISSUE_SELECTION_TAIL: &str = "priority labels{nodes{id name color}} project{id}";

    /// What a source with `config.assignees: true` selects beside [`ISSUE_SELECTION_TAIL`] on every
    /// issue it reads or writes: the assignee's display name, `null` for an unassigned issue.
    pub const ASSIGNEE_SELECTION: &str = " assignee{displayName}";

    /// `document` as a source with `config.assignees: true` sends it: every issue selection a task
    /// is read from — each ends in [`ISSUE_SELECTION_TAIL`], which no project, document or comment
    /// selection does — selecting [`ASSIGNEE_SELECTION`] too. A document with no such selection
    /// comes back as it was, and a source that has not opted in sends every document unchanged.
    #[must_use]
    pub fn with_assignees(document: &str) -> std::borrow::Cow<'_, str> {
        if document.contains(ISSUE_SELECTION_TAIL) {
            std::borrow::Cow::Owned(document.replace(
                ISSUE_SELECTION_TAIL,
                &format!("{ISSUE_SELECTION_TAIL}{ASSIGNEE_SELECTION}"),
            ))
        } else {
            std::borrow::Cow::Borrowed(document)
        }
    }

    /// What a source with `config.plans: issue` selects in place of [`ISSUE_SELECTION_TAIL`]'s
    /// `project{id}`: the issue's parent under the alias `project`, so every reader of an
    /// issue's project reads the plan it is a sub-issue of; and its Linear project and its team
    /// beside it, under the aliases `linearProject` and `team`.
    pub const PLAN_SELECTION_TAIL: &str = "priority labels{nodes{id name color}} project: parent{id} linearProject: project{id} team{id key}";

    /// `document` as a source with `config.plans: issue` sends it: every issue selection ending
    /// in [`ISSUE_SELECTION_TAIL`] selecting [`PLAN_SELECTION_TAIL`] in its place. A document
    /// with no such selection comes back as it was, and a source on `plans: project` sends every
    /// document unchanged.
    #[must_use]
    pub fn with_plans(document: &str) -> std::borrow::Cow<'_, str> {
        if document.contains(ISSUE_SELECTION_TAIL) {
            std::borrow::Cow::Owned(document.replace(ISSUE_SELECTION_TAIL, PLAN_SELECTION_TAIL))
        } else {
            std::borrow::Cow::Borrowed(document)
        }
    }

    /// The document [`with_plans`] widened `document` from, when it widened one — what a server
    /// answering the plain document answers it as.
    #[must_use]
    pub fn without_plans(document: &str) -> Option<String> {
        document
            .contains(PLAN_SELECTION_TAIL)
            .then(|| document.replace(PLAN_SELECTION_TAIL, ISSUE_SELECTION_TAIL))
    }

    /// The document [`with_assignees`] widened `document` from, when it widened one — what a
    /// server answering the plain document answers it as.
    #[must_use]
    pub fn without_assignees(document: &str) -> Option<String> {
        let widened = format!("{ISSUE_SELECTION_TAIL}{ASSIGNEE_SELECTION}");
        document
            .contains(&widened)
            .then(|| document.replace(&widened, ISSUE_SELECTION_TAIL))
    }

    /// The documents this source sends batched by [`composed`], each the single-root document it
    /// batches.
    pub const BATCHED: [&str; 17] = [
        ISSUE_CREATE,
        ISSUE_LABEL,
        PROJECT_LABEL,
        ISSUE_RELATION_CREATE,
        ISSUE,
        ISSUES,
        ISSUE_UPDATE_READ,
        COMMENT_CREATE,
        ISSUE_DETAIL,
        ISSUE_DEPENDS_ON,
        PROJECT,
        PROJECT_DEPENDS_ON,
        DOCUMENT,
        ISSUE_PARENT_READ,
        ISSUE_PARENT_UPDATE,
        ISSUE_LINK_RELATIONS,
        ISSUE_RELATION_DELETE,
    ];

    /// `single` — a document of one root field, as this source sends it alone — `count` times
    /// in one document, as [`composed`] composes it.
    #[must_use]
    pub fn aliased(single: &str, count: usize) -> String {
        composed(&vec![single; count])
    }

    /// The documents `singles` — each of one root field, as this source sends it alone, all
    /// queries or all mutations — in one document: the `i`th aliased `a<i>`, each of its
    /// variables `$<name>` renamed `$<name>_<i>`.
    ///
    /// What batches many reads, or many writes, into one request. Linear executes each aliased
    /// field as it would the document alone, and answers it under its alias; a field it refuses
    /// is answered with an error whose `path` starts at that alias, and — every root this source
    /// batches being non-null — with no `data` at all. A document of mutations is applied whole
    /// or not at all: one refused alias leaves every other unapplied, as measured against a
    /// sandbox team on 2026-11-11.
    #[must_use]
    pub fn composed(singles: &[&str]) -> String {
        let mut kind = "query";
        let mut declared = Vec::with_capacity(singles.len());
        let mut fields = Vec::with_capacity(singles.len());
        for (at, single) in singles.iter().enumerate() {
            let (head, body) = parts(single);
            let (operation, variables) = head
                .split_once('(')
                .map_or((head.trim(), ""), |(operation, rest)| {
                    (operation.trim(), rest.trim_end().trim_end_matches(')'))
                });
            kind = operation;
            if !variables.is_empty() {
                declared.push(suffixed(variables, at));
            }
            fields.push(format!("a{at}: {}", suffixed(body, at)));
        }
        if declared.is_empty() {
            format!("{kind}{{ {} }}", fields.join(" "))
        } else {
            format!("{kind}({}){{ {} }}", declared.join(","), fields.join(" "))
        }
    }

    /// A single-root document split into what comes before its selection and the selection's
    /// one root field.
    fn parts(single: &str) -> (&str, &str) {
        let (head, body) = single.split_once('{').unwrap_or((single, ""));
        (
            head,
            body.trim_end().strip_suffix('}').unwrap_or(body).trim(),
        )
    }

    /// The documents of [`BATCHED`] `document` composes, in order, when it is one [`composed`]
    /// spells — what a server answering it answers each alias as.
    #[must_use]
    pub fn decomposed(document: &str) -> Option<Vec<&'static str>> {
        let count = (0..)
            .take_while(|at| document.contains(&format!(" a{at}: ")))
            .count();
        if count == 0 {
            return None;
        }
        let mut singles = Vec::with_capacity(count);
        for at in 0..count {
            let single = BATCHED.into_iter().find(|single| {
                document.contains(&format!("a{at}: {}", suffixed(parts(single).1, at)))
            })?;
            singles.push(single);
        }
        (composed(&singles) == document).then_some(singles)
    }

    /// Every `$name` in `text` renamed `$name_<at>`.
    fn suffixed(text: &str, at: usize) -> String {
        let mut renamed = String::with_capacity(text.len() + 8);
        let mut chars = text.chars().peekable();
        while let Some(character) = chars.next() {
            renamed.push(character);
            if character != '$' {
                continue;
            }
            while let Some(next) = chars.peek().copied() {
                if next.is_ascii_alphanumeric() || next == '_' {
                    renamed.push(next);
                    chars.next();
                } else {
                    break;
                }
            }
            renamed.push_str(&format!("_{at}"));
        }
        renamed
    }

    /// The variables of an [`aliased`] document: each item's own, each name suffixed `_<i>`.
    #[must_use]
    pub fn aliased_variables(each: &[serde_json::Value]) -> serde_json::Value {
        let mut merged = serde_json::Map::new();
        for (at, variables) in each.iter().enumerate() {
            for (name, value) in variables.as_object().into_iter().flatten() {
                merged.insert(format!("{name}_{at}"), value.clone());
            }
        }
        serde_json::Value::Object(merged)
    }

    /// The single document [`aliased`] batched `document` repeats and how many times, when it is
    /// one.
    #[must_use]
    pub fn unaliased(document: &str) -> Option<(&'static str, usize)> {
        let singles = decomposed(document)?;
        let first = *singles.first()?;
        singles
            .iter()
            .all(|single| *single == first)
            .then_some((first, singles.len()))
    }

    /// The variables of the `at`th item of an [`aliased`] document, as its single document
    /// takes them.
    #[must_use]
    pub fn alias_variables(variables: &serde_json::Value, at: usize) -> serde_json::Value {
        let suffix = format!("_{at}");
        serde_json::Value::Object(
            variables
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(name, value)| {
                    name.strip_suffix(&suffix)
                        .map(|plain| (plain.to_owned(), value.clone()))
                })
                .collect(),
        )
    }
}

use graphql::{
    DOCUMENT, DOCUMENTS, ISSUE, ISSUE_RELATIONS, ISSUES, LABELS, PROJECT, PROJECT_RELATIONS,
    PROJECTS, VIEWER,
};

/// One `linear` source's configuration.
///
/// It names the credential's environment variable, never its value. Serializable so the
/// schema it is published under carries each member's default, which is what a configuration
/// that leaves the member out means.
#[derive(Debug, Clone, Deserialize, serde::Serialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LinearConfig {
    /// Environment variable resolved by the host.
    #[schemars(with = "String")]
    api_key_env: EnvName,
    /// Linear team key/id used to narrow reads and required for item writes.
    team: Option<Team>,
    /// GraphQL endpoint override, primarily for fixture servers.
    #[schemars(with = "String")]
    endpoint: Endpoint,
    /// Which workflow state of the configured team a task's status category is, and which of
    /// the workspace's project statuses a project's is — the shared `status_mapping` grammar.
    ///
    /// Linear has no built-in names, so this is the whole of what a status is written as and
    /// read by: a category is written as exactly the name its kind maps it to, and a status
    /// write it gives no name for is refused before any mutation, naming the key to set; an
    /// item at a name its kind maps reads as that category under the name, and every other
    /// name reads as `unknown`. A source without it reads every item as `unknown` and refuses
    /// every status write. Two categories mapped to one name of one kind are refused when this
    /// configuration is read.
    status_mapping: StatusMapping,
    /// The id of one Linear project of the configured team: where a task or a document
    /// written with no project is filed, and — under `new_projects: reuse`, its default — the
    /// one project this source reads and writes.
    ///
    /// Under `reuse`, every task read is narrowed to that project's issues, project and
    /// document reads return only that project and its documents, and a write naming another
    /// project is refused. Under `new_projects: create` it is only where an item written with
    /// no project is filed. Absent, the source reads and writes team-wide.
    project: Option<ProjectScope>,
    /// What a write needing a new project does: `reuse` or `create`.
    ///
    /// - Absent: `reuse` when `project` is set, and `create` when it is not.
    /// - `reuse` needs `project`. Reads are narrowed to `project`; every project write, a new
    ///   one or one naming another project, is refused; a task or a document written with no
    ///   project is filed in `project`; and a routed copy writes no project here, so each task
    ///   it routes here with no counterpart project already here is filed in `project`.
    ///   Configured with no `project`, it is refused when the configuration is read, before
    ///   any request.
    /// - `create` with `project`: new projects are created in the configured team, a task or a
    ///   document written with no project is still filed in `project`, a write naming another
    ///   project of the team is accepted, and reads of tasks, projects and documents span the
    ///   team, so what this source creates reads back through it.
    /// - `create` with no `project`: the team-wide source.
    new_projects: Option<NewProjects>,
    /// The link types this source mirrors as Linear's own `related` issue relation, each as
    /// `<type>: {"native": "related"}` — the one word a Linear source mirrors a link as. A type
    /// not named here is kept in the store's metadata alone.
    link_types: std::collections::BTreeMap<String, onetaskgraph_plugin_api::LinkTypeConfig>,
    /// Whether this source's tasks carry their assignee: `false`, the default, reads every task
    /// without an `assignees` member, refuses every write naming one and sends Linear exactly
    /// the documents it sent before assignees existed; `true` reads each issue's
    /// `assignee{displayName}` — a Linear user's display name, unique within its workspace —
    /// and writes one person, or none, as the issue's `assigneeId`.
    assignees: bool,
    /// Caller metadata values this source shows in one collapsed `Fields` section at the end
    /// of each task's, project's and document's description, directly before the collapsed
    /// block the metadata is kept in, since Linear has no custom fields and shows that block's
    /// JSON only to a reader who opens it.
    ///
    /// Absent or empty, no section is written. Each entry names the `field` a value is shown
    /// under, a top-level metadata `key` and an optional `path` of object keys walked inside
    /// that key's value — the entries a `github-projects` source takes, refused at read for the
    /// same reasons but for that source's own board field names. A string, an array of strings
    /// and an object of string values are shown, an empty one or nothing not at all; any other
    /// JSON type is refused before any mutation. The section is display only: the slot stays
    /// the metadata's one home, every read gives back the caller's content without it, and
    /// every write regenerates it. `docs/metadata.md` states its shape.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    // Kept in the schema as `"default": []` although a serialized configuration leaves an empty
    // list out, so both SDKs model an absent list as an empty one rather than as `null`.
    #[schemars(!skip_serializing_if)]
    metadata_fields: Vec<fields::MetadataFieldConfig>,
    /// How this source holds a plan: `project`, the default — a plan is a Linear project, its
    /// tasks the project's issues and a document a Linear document — or `issue` — a plan is a
    /// Linear issue, its tasks that issue's sub-issues, and a document a sub-issue recording
    /// the title template its title is made from.
    ///
    /// Under `issue`, a new plan issue is created in `team` and, where set, `project`; a
    /// sub-issue is always created in its plan issue's own team and Linear project, whatever
    /// this configuration says; and every status is a workflow state of the issue's own team,
    /// through the names `status_mapping` gives a task — so a reader or a writer of an existing
    /// plan needs no team or project setting. Any issue named by id reads as a plan; a listing
    /// of projects answers only the issues this store marked as plans. `project copy --into`
    /// adopts an existing issue as a plan's counterpart: it keeps its title and its own text,
    /// and the plan's content is one collapsed block after that text.
    plans: Plans,
    /// The keys of the only teams this source writes to. Absent, the default, writes wherever
    /// the credential can.
    ///
    /// Every write is checked against the team its target is in now, read afresh for that write:
    /// creating or changing an issue, project, document, comment, relation or attachment, and
    /// creating a workflow state. A target in a team not named — an issue a person has since moved
    /// to another team included — and a project shared with any team not named are refused before
    /// anything is sent, naming the target, its team and this setting. A relation is checked at
    /// both ends. A project status belongs to the whole workspace, so creating one is refused
    /// while this is set. Reads are unaffected. An empty list is refused when the configuration
    /// is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    write_teams: Option<Vec<Team>>,
    /// Which items this source writes: `any`, the default — every item the credential can — or
    /// `own` — only items this source created, and issues adopted with `project copy --into`.
    ///
    /// Under `own` a write to any other item — its fields, status, comments, attachments, parent,
    /// or a relation at either end — is refused before anything is sent, naming the item and this
    /// setting. Creating a new issue in an existing project, or under an existing plan issue, is
    /// allowed. What this source created is told by the item's id, which no write changes: one
    /// its create key or origin derives, or, under `own`, one this source chose — so writing to
    /// a person's item never makes it this source's. An item Linear chose the id of, created by
    /// hand while this was `any` among them, is refused under `own`; `project copy --into` adopts
    /// an issue as a plan.
    write_items: WriteItems,
}

/// What a `linear` source does with a write needing a new project; see
/// [`LinearConfig`]'s `new_projects`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "LinearNewProjects")]
pub enum NewProjects {
    /// File every task written with no project in the configured `project`, and write no
    /// project: reads are narrowed to `project`, and every project write is refused.
    Reuse,
    /// Create new projects in the configured team, and read the whole team.
    Create,
}

/// The id of one Linear project, which a scoped source holds alone.
#[derive(Debug, Clone, Deserialize, serde::Serialize, schemars::JsonSchema)]
#[serde(try_from = "String", into = "String")]
#[schemars(rename = "LinearProjectId", extend("minLength" = 1))]
struct ProjectScope(String);
impl From<ProjectScope> for String {
    fn from(value: ProjectScope) -> Self {
        value.0
    }
}
impl TryFrom<String> for ProjectScope {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.trim().is_empty() {
            Err("a project id cannot be blank".into())
        } else {
            Ok(Self(value))
        }
    }
}

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[serde(try_from = "String", into = "String")]
struct EnvName(String);
impl From<EnvName> for String {
    fn from(value: EnvName) -> Self {
        value.0
    }
}
impl TryFrom<String> for EnvName {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        let mut bytes = value.bytes();
        if bytes
            .next()
            .is_some_and(|byte| byte == b'_' || byte.is_ascii_uppercase())
            && bytes.all(|byte| byte == b'_' || byte.is_ascii_uppercase() || byte.is_ascii_digit())
        {
            Ok(Self(value))
        } else {
            Err("must be an uppercase environment-variable name".into())
        }
    }
}
/// A Linear team's key or id.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, serde::Serialize, schemars::JsonSchema)]
#[serde(try_from = "String", into = "String")]
#[schemars(rename = "LinearTeam", extend("minLength" = 1))]
struct Team(String);
impl From<Team> for String {
    fn from(value: Team) -> Self {
        value.0
    }
}
impl TryFrom<String> for Team {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.trim().is_empty() {
            Err("must not be empty".into())
        } else {
            Ok(Self(value))
        }
    }
}
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[serde(try_from = "String", into = "String")]
struct Endpoint(String);
impl From<Endpoint> for String {
    fn from(value: Endpoint) -> Self {
        value.0
    }
}
impl TryFrom<String> for Endpoint {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        let url = reqwest::Url::parse(&value).map_err(|e| e.to_string())?;
        if matches!(url.scheme(), "http" | "https") {
            Ok(Self(value))
        } else {
            Err("must use http or https".into())
        }
    }
}

impl Default for LinearConfig {
    fn default() -> Self {
        Self {
            api_key_env: EnvName("LINEAR_API_KEY".into()),
            team: None,
            endpoint: Endpoint(DEFAULT_ENDPOINT.into()),
            status_mapping: StatusMapping::default(),
            project: None,
            new_projects: None,
            link_types: std::collections::BTreeMap::new(),
            assignees: false,
            metadata_fields: Vec::new(),
            plans: Plans::Project,
            write_teams: None,
            write_items: WriteItems::Any,
        }
    }
}

/// An item kind as this source's configuration and reports spell it.
const fn kind_word(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Task => "task",
        ItemKind::Project => "project",
    }
}

/// What a name of `kind` is called in Linear, for a message.
const fn vocabulary_word(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Task => "workflow state",
        ItemKind::Project => "project status",
    }
}

/// A `WorkflowState.type` a workflow state `sources fields --apply` creates is given — the five
/// Linear's `WorkflowStateCreateInput.type` documents taking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CreatedStateType {
    Backlog,
    Unstarted,
    Started,
    Completed,
    Canceled,
}

impl CreatedStateType {
    /// The type as Linear spells it.
    const fn as_str(self) -> &'static str {
        match self {
            Self::Backlog => "backlog",
            Self::Unstarted => "unstarted",
            Self::Started => "started",
            Self::Completed => "completed",
            Self::Canceled => "canceled",
        }
    }
}

/// A `ProjectStatusType` a project status `sources fields --apply` creates is given — a member
/// of that enum, which `paused` is too and which nothing here creates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CreatedStatusType {
    Backlog,
    Planned,
    Started,
    Completed,
    Canceled,
}

impl CreatedStatusType {
    /// The type as Linear spells it.
    const fn as_str(self) -> &'static str {
        match self {
            Self::Backlog => "backlog",
            Self::Planned => "planned",
            Self::Started => "started",
            Self::Completed => "completed",
            Self::Canceled => "canceled",
        }
    }
}

/// The `WorkflowState.type` a workflow state `sources fields --apply` creates for `category`
/// is given, and the `ProjectStatusType` a project status it creates is given.
///
/// One row per category, fixed: a category is created as the type whose meaning is nearest
/// it, and `draft`, `queued`, `in-review` and `unknown` — which no type of either vocabulary
/// means — as the nearest neighbour's: `in-review` is work started and not yet completed, so
/// `started`, beside `in-progress`. An exhaustive match, so a category the contract adds fails
/// to compile here rather than being created as something unstated.
const fn created_types(category: StatusCategory) -> (CreatedStateType, CreatedStatusType) {
    match category {
        StatusCategory::Backlog | StatusCategory::Draft => {
            (CreatedStateType::Backlog, CreatedStatusType::Backlog)
        }
        StatusCategory::Todo | StatusCategory::Queued => {
            (CreatedStateType::Unstarted, CreatedStatusType::Planned)
        }
        StatusCategory::InProgress | StatusCategory::InReview | StatusCategory::Unknown => {
            (CreatedStateType::Started, CreatedStatusType::Started)
        }
        StatusCategory::Done => (CreatedStateType::Completed, CreatedStatusType::Completed),
        StatusCategory::Cancelled => (CreatedStateType::Canceled, CreatedStatusType::Canceled),
    }
}

/// The type, as Linear spells it, a name of `kind` that `sources fields --apply` creates for
/// `category` is given.
const fn created_type(category: StatusCategory, kind: ItemKind) -> &'static str {
    let (state, status) = created_types(category);
    match kind {
        ItemKind::Task => state.as_str(),
        ItemKind::Project => status.as_str(),
    }
}

/// The colour every workflow state and project status `sources fields --apply` creates is
/// given: Linear's own neutral grey, because both create inputs require one and nothing in a
/// status mapping says which colour a name should be. A person recolours it in Linear.
const CREATED_COLOR: &str = "#95a2b3";

/// One workflow state of the configured team, or one project status of the workspace.
#[derive(Debug, Clone)]
struct Held {
    id: NativeId,
    name: StatusName,
    /// Its `WorkflowState.type` or `ProjectStatusType`, verbatim: Linear adds types this
    /// source must not refuse (`duplicate` among them).
    // llmlint: ignore[invalid_states_unrepresentable] Linear's own open `String!` vocabulary, held verbatim for a report; an enum here would refuse a type Linear adds.
    kind: String,
}

impl Held {
    /// One workflow state or project status, as Linear answered it.
    fn read(node: &Value) -> Result<Self, SourceError> {
        Ok(Self {
            id: NativeId(backend_id(node, "id")?.into()),
            name: held_name(node)?,
            kind: str_at(node, "type")?.to_owned(),
        })
    }
}

/// A project status's place in the workspace's project flow, as Linear answered it.
fn position_of(node: &Value) -> Result<f64, SourceError> {
    node.get("position")
        .and_then(Value::as_f64)
        .ok_or_else(|| SourceError::Malformed {
            message: "missing number field position".into(),
        })
}

/// One name `sources fields --apply` created, as Linear answered its create.
#[derive(Debug, Clone)]
enum Created {
    /// A workflow state of the team.
    State(Held),
    /// A project status of the workspace, at its place in the workspace's project flow.
    Status { held: Held, position: f64 },
}

impl Created {
    fn held(&self) -> &Held {
        match self {
            Self::State(held) | Self::Status { held, .. } => held,
        }
    }
}

/// The name of one workflow state or project status Linear answered with, which no name in
/// Linear is blank.
fn held_name(node: &Value) -> Result<StatusName, SourceError> {
    StatusName::try_from(str_at(node, "name")?.to_owned()).map_err(|refused| {
        SourceError::Malformed {
            message: format!("Linear answered a status name this source cannot hold: {refused}"),
        }
    })
}

/// What a status write resolves: the configured team's id, its workflow states and the
/// workspace's project statuses.
///
/// Read in one request and held by one source instance for its own lifetime — never by the
/// process, never shared between sources, and kept across [`TaskSource::end_command`] — so
/// every status write after the first sends its mutation alone. A name not found in it is
/// looked for once more in a fresh read, so a name added in Linear after it was read is found;
/// nothing a failed call answered is held.
#[derive(Debug, Clone)]
struct Vocabulary {
    /// The workspace the credential reached, which is what makes a declaration of this
    /// source as private one that has been verified rather than taken on trust — `None` when
    /// the answer named none, which verifies nothing and resolves everything else as before.
    workspace: Option<NativeId>,
    team: NativeId,
    states: Vec<Held>,
    statuses: Vec<Held>,
    /// Where the workspace's project flow ends: the greatest `position` among its project
    /// statuses, zero when it holds none. A project status `sources fields --apply` creates is
    /// placed after it.
    last_position: f64,
}

impl Vocabulary {
    fn read(data: &Value, source: &SourceName, team: &str) -> Result<Self, SourceError> {
        let teams = data
            .pointer("/teams/nodes")
            .and_then(Value::as_array)
            .ok_or_else(|| SourceError::Malformed {
                message: "missing teams.nodes".into(),
            })?;
        let found = match teams.as_slice() {
            [found] => found,
            other => {
                return Err(SourceError::Refused {
                    message: format!(
                        "source {source} cannot resolve the configured team {team:?}: found {} \
                         matches; next: set team to the key of exactly one team this \
                         credential can see",
                        other.len()
                    ),
                });
            }
        };
        let nodes = |pointer: &str| {
            data.pointer(pointer)
                .and_then(Value::as_array)
                .ok_or_else(|| SourceError::Malformed {
                    message: format!(
                        "missing {}",
                        pointer.trim_start_matches('/').replace('/', ".")
                    ),
                })
        };
        let team = NativeId(backend_id(found, "id")?.into());
        let workspace = data
            .get("organization")
            .filter(|organization| !organization.is_null())
            .map(|organization| backend_id(organization, "id").map(|id| NativeId(id.into())))
            .transpose()?;
        // Read whole or not at all: a name on a page this did not read would be refused as
        // missing, or a second name of that spelling would go unseen.
        for (more, held) in [
            (
                "/teams/nodes/0/states/pageInfo/hasNextPage",
                "workflow states of its team",
            ),
            (
                "/projectStatuses/pageInfo/hasNextPage",
                "project statuses of its workspace",
            ),
        ] {
            let more = data.pointer(more).and_then(Value::as_bool).ok_or_else(|| {
                SourceError::Malformed {
                    message: format!(
                        "missing boolean {}",
                        more.trim_start_matches('/').replace('/', ".")
                    ),
                }
            })?;
            if more {
                return Err(SourceError::Refused {
                    message: format!(
                        "source {source} reads the {held} in one page of 250, and Linear holds \
                         more; next: archive the ones no longer used, so the rest fit one page"
                    ),
                });
            }
        }
        let statuses = nodes("/projectStatuses/nodes")?;
        Ok(Self {
            workspace,
            team,
            states: nodes("/teams/nodes/0/states/nodes")?
                .iter()
                .map(Held::read)
                .collect::<Result<_, _>>()?,
            statuses: statuses.iter().map(Held::read).collect::<Result<_, _>>()?,
            last_position: statuses
                .iter()
                .map(position_of)
                .try_fold(0.0_f64, |last, position| Ok(last.max(position?)))?,
        })
    }

    /// Hold one name `sources fields --apply` created beside the ones read.
    fn add(&mut self, created: Created) {
        match created {
            Created::State(held) => self.states.push(held),
            Created::Status { held, position } => {
                self.statuses.push(held);
                self.last_position = self.last_position.max(position);
            }
        }
    }

    fn of(&self, kind: ItemKind) -> &[Held] {
        match kind {
            ItemKind::Task => &self.states,
            ItemKind::Project => &self.statuses,
        }
    }

    /// The one name of `kind` matching `name` ignoring case, `None` when there is none, and a
    /// refusal naming every id when there are several: a write must not guess between them.
    fn find(
        &self,
        kind: ItemKind,
        name: &str,
        source: &SourceName,
    ) -> Result<Option<&Held>, SourceError> {
        let matched = self
            .of(kind)
            .iter()
            .filter(|held| held.name.matches(name))
            .collect::<Vec<_>>();
        match matched.as_slice() {
            [] => Ok(None),
            [held] => Ok(Some(held)),
            several => Err(SourceError::Refused {
                message: format!(
                    "source {source} cannot resolve {} {name:?}: found {} matches with ids {:?}",
                    vocabulary_word(kind),
                    several.len(),
                    several
                        .iter()
                        .map(|held| held.id.0.as_str())
                        .collect::<Vec<_>>()
                ),
            }),
        }
    }
}

/// The Linear plugin factory.
#[derive(Debug, Clone, Copy, Default)]
pub struct Plugin;

impl SourcePlugin for Plugin {
    fn kind(&self) -> &'static str {
        KIND
    }
    /// The endpoint and the team: what names the Linear work a source reads.
    fn remote_identity(&self, config: &serde_json::Value) -> Option<String> {
        let config: LinearConfig = serde_json::from_value(config.clone()).ok()?;
        Some(format!(
            "{}\n{}",
            config.endpoint.0,
            config.team.map(|team| team.0).unwrap_or_default()
        ))
    }
    fn config_schema(&self) -> Schema {
        schema_for!(LinearConfig)
    }
    fn build(
        &self,
        name: &SourceName,
        config: &Value,
        secrets: &dyn SecretResolver,
    ) -> Result<Box<dyn TaskSource>, SourceError> {
        self.build_with_clock(
            name,
            config,
            secrets,
            onetaskgraph_plugin_api::system_clock(),
        )
    }
    fn build_with_clock(
        &self,
        name: &SourceName,
        config: &Value,
        secrets: &dyn SecretResolver,
        clock: onetaskgraph_plugin_api::SharedClock,
    ) -> Result<Box<dyn TaskSource>, SourceError> {
        let config: LinearConfig =
            serde_json::from_value(config.clone()).map_err(|e| SourceError::Config {
                message: format!("source {name}: {e}"),
            })?;
        let mut source = LinearSource::new(name, config, secrets)?;
        source.clock = clock;
        Ok(Box::new(source))
    }
}

/// What `onetaskgraph sources fields` reports for a `linear` source: every name its
/// `status_mapping` gives a task, checked against the configured team's workflow states, and
/// every name it gives a project, checked against the workspace's project statuses.
///
/// With `--apply`, each name a kind's vocabulary lacks is created first — a workflow state on
/// the team, a project status in the workspace — of the type its category derives (see the
/// crate's ruling on `sources fields --apply`), and the report names what it created. Nothing that exists is renamed,
/// retyped or deleted. A create Linear refuses stops the run: [`Self::refused`] names it, and
/// every name created before it is reported created.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct StatusNamesReport {
    /// The configured source name.
    pub source: SourceName,
    /// The configured team, as `team` names it.
    team: Team,
    /// The team that owns the configured team's workflow states: the configured team itself,
    /// unless it is a sub-team inheriting them (`Team.inheritWorkflowStatuses`), when it is the
    /// team they are taken from — the only team a missing workflow state can be added to, which
    /// then appears for every team inheriting it.
    pub status_team: StatusTeam,
    /// Every name `status_mapping` gives a task, then every name it gives a project, each in
    /// category order. A bare name is reported once for each kind. Empty when it names none.
    pub names: Vec<MappedStatusName>,
    /// The create Linear refused, which stopped an `--apply`; absent when nothing was refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<RefusedCreate>,
    /// Each `metadata_fields` entry, in configuration order: each is shown in an item's
    /// `Fields` section rather than in a field Linear holds, so none is ever missing and
    /// `--apply` creates nothing for it. Absent when the source configures none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    // Kept in the schema as `"default": []`, for the reason the configuration's list is.
    #[schemars(!skip_serializing_if)]
    pub metadata_fields: Vec<SectionFieldReport>,
}

/// One `metadata_fields` entry of a `linear` source, as `sources fields` reports it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct SectionFieldReport {
    /// The name the value is shown under.
    pub field: String, // llmlint: ignore[invalid_states_unrepresentable] Copied from a configuration entry `MetadataField::resolve` already validated; the serialized string is the report's simple public contract, as GitHub's `MetadataFieldReport::field` is.
    /// The top-level metadata key the value is read from.
    pub key: String, // llmlint: ignore[invalid_states_unrepresentable] Copied from a validated configuration entry, as `field` is.
    /// Object keys walked inside that key's value; absent when the key's own value is shown.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<String>,
    /// Where the value is carried: always `section`, the item's `Fields` section.
    pub carried: SectionCarried,
}

/// Where a `linear` source carries a `metadata_fields` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SectionCarried {
    /// In the collapsed `Fields` section at the end of the item's description.
    Section,
}

impl StatusNamesReport {
    /// The configured team, as `team` names it.
    #[must_use]
    pub fn team(&self) -> &str {
        &self.team.0
    }
}

/// A name `sources fields --apply` could not create, and why.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct RefusedCreate {
    /// Whether it was a workflow state (`task`) or a project status (`project`).
    pub kind: ItemKind,
    /// The name it would have created.
    pub name: StatusName,
    /// What Linear said.
    pub message: String,
}

/// One name a `status_mapping` gives one kind, and whether that kind's vocabulary has it.
#[derive(Debug, Clone, PartialEq)]
pub struct MappedStatusName {
    kind: ItemKind,
    category: StatusCategory,
    name: StatusName,
    found: Found,
}

/// Whether a kind's vocabulary has a name of the one the mapping gives, and whether this run
/// put it there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// It has it, of this type — a `WorkflowState.type` (`backlog`, `unstarted`, `started`,
    /// `completed`, `canceled`, `triage`, …) or a `ProjectStatusType` (`backlog`, `planned`,
    /// `started`, `paused`, `completed`, `canceled`) — reported verbatim because Linear adds
    /// types this report must not refuse.
    // llmlint: ignore[invalid_states_unrepresentable] Linear's own open `String!` vocabulary, reported verbatim; an enum here would refuse a type Linear adds, which a report must not.
    Present(String),
    /// It has no name of that spelling.
    Missing,
    /// It had none, and `sources fields --apply` created it, of this type.
    // llmlint: ignore[invalid_states_unrepresentable] As `Present`: Linear's own open `String!` vocabulary, reported verbatim as Linear answered the create.
    Created(String),
}

impl MappedStatusName {
    /// Whether the name is a task's workflow state or a project's project status.
    #[must_use]
    pub fn kind(&self) -> ItemKind {
        self.kind
    }

    /// The category the mapping sends to the name.
    #[must_use]
    pub fn category(&self) -> StatusCategory {
        self.category
    }

    /// The name, as the mapping spells it.
    #[must_use]
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Whether the vocabulary has it, and of which type.
    #[must_use]
    pub fn found(&self) -> &Found {
        &self.found
    }

    /// Whether this run created it.
    #[must_use]
    pub fn created(&self) -> bool {
        matches!(self.found, Found::Created(_))
    }

    /// The type a name of this category is created as — what a present name of another type
    /// differs from.
    #[must_use]
    pub fn expected_type(&self) -> &'static str {
        created_type(self.category, self.kind)
    }
}

/// [`MappedStatusName`] as it is written: `present`, and the name's `type` where it is.
///
/// The wire shape of the report, spelled once for its serialization and its schema, so the
/// public type can hold only the combinations [`Found`] allows.
#[derive(serde::Serialize, schemars::JsonSchema)]
#[schemars(rename = "MappedStatusName")]
struct MappedStatusNameWire<'a> {
    /// `task` for a workflow state of the team, `project` for a project status of the workspace.
    kind: ItemKind,
    /// The category the mapping sends to the name.
    category: StatusCategory,
    /// The name, as the mapping spells it.
    name: &'a StatusName,
    /// Whether that kind's vocabulary has a name of that spelling, ignoring case.
    present: bool,
    /// The name's type in Linear — a `WorkflowState.type` for a task, a `ProjectStatusType`
    /// for a project — absent when it is missing.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    found_type: Option<&'a str>,
    /// The type `--apply` creates a missing name of this category and kind as; a present name
    /// of another type is reported and left as it is.
    expected_type: &'static str,
    /// Whether this run created the name; absent when it did not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    // Kept in the schema as `"default": false` although the JSON leaves `false` out, so both
    // SDKs model an absent `created` as `false` rather than as a member that must be there.
    #[schemars(!skip_serializing_if)]
    created: bool,
}

impl<'a> From<&'a MappedStatusName> for MappedStatusNameWire<'a> {
    fn from(mapped: &'a MappedStatusName) -> Self {
        let found_type = match &mapped.found {
            Found::Present(kind) | Found::Created(kind) => Some(kind.as_str()),
            Found::Missing => None,
        };
        Self {
            kind: mapped.kind,
            category: mapped.category,
            name: &mapped.name,
            present: found_type.is_some(),
            found_type,
            expected_type: mapped.expected_type(),
            created: mapped.created(),
        }
    }
}

impl serde::Serialize for MappedStatusName {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        MappedStatusNameWire::from(self).serialize(serializer)
    }
}

impl schemars::JsonSchema for MappedStatusName {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        MappedStatusNameWire::schema_name()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> Schema {
        MappedStatusNameWire::json_schema(generator)
    }
}

/// Report every name one `linear` source's `status_mapping` gives each kind, as present in
/// that kind's vocabulary with its type or missing from it — and, with `apply`, create every
/// missing one first.
///
/// # Errors
///
/// [`SourceError::Config`] or [`SourceError::Auth`] for a source that cannot be built, a
/// refusal for one with no `team`, and whatever else Linear could not answer. A create Linear
/// refuses is not an error here: it is [`StatusNamesReport::refused`], beside what was created.
pub async fn status_names(
    name: &SourceName,
    config: LinearConfig,
    secrets: &dyn SecretResolver,
    apply: bool,
) -> Result<StatusNamesReport, SourceError> {
    LinearSource::new(name, config, secrets)?
        .status_names(apply)
        .await
}

/// How many times a page Linear refused for a cursor it cannot find is read again before the
/// refusal is the caller's, and the pause before the first of them, doubling before each after:
/// 0.5, 1, 2 and 4 seconds, 7.5 in all. Only a page that names a cursor and is refused for it
/// waits, so no other read's requests or time change.
const STALE_CURSOR_REREADS: u32 = 4;
const STALE_CURSOR_PAUSE: std::time::Duration = std::time::Duration::from_millis(500);
const STALE_CURSOR_WAIT: onetaskgraph_plugin_api::WaitCause =
    onetaskgraph_plugin_api::WaitCause::new("linear-cursor-lag");

/// Whether a request's variables ask for a page after (or before) a cursor, rather than a
/// connection's first page.
fn resumes_a_page(variables: &Value) -> bool {
    ["after", "before"]
        .iter()
        .any(|key| variables.get(key).is_some_and(Value::is_string))
}

/// How long Linear's filtered reads may go on missing a comment after it was made or edited,
/// which a read of the comments made since an instant sets its watermark back by and
/// [`document_comments`] remembers its own writes for.
const COMMENT_FILTER_LAG: std::time::Duration = std::time::Duration::from_secs(60);

struct LinearSource {
    clock: onetaskgraph_plugin_api::SharedClock,
    /// Built on the first request rather than with the source: building one loads the
    /// system's certificate store, tens of milliseconds a source that a command never sends to
    /// should not cost its process.
    client: std::sync::OnceLock<reqwest::Client>,
    endpoint: Endpoint,
    key: SecretString,
    team: Option<Team>,
    /// This source's configured name, kept for one comparison: a far end recorded as
    /// `<this name>:<native>` is a Linear item Linear itself relates, so the reserved key
    /// is refused for it exactly as a bare id of the same kind is.
    name: SourceName,
    /// Which name each status category is, for a task and for a project.
    statuses: StatusMapping,
    /// The one Linear project this source is scoped to — every read narrowed to it and every
    /// project write refused — when its `new_projects` is `reuse`.
    scope: Option<ProjectScope>,
    /// The Linear project a task or a document written with no project is filed in, when the
    /// configuration names one: [`Self::scope`] under `reuse`, and under `create` the project
    /// it names while reads span the team.
    home: Option<ProjectScope>,
    /// What a status write resolves, once it has been read; see [`Vocabulary`].
    vocabulary: std::sync::Mutex<Option<std::sync::Arc<Vocabulary>>>,
    /// Whether the store's cache stands in front of this source — [`TaskSource::attach_cache`]
    /// — so its issue reads carry the relations page a `lin1` token's third part is read from.
    attached: std::sync::atomic::AtomicBool,
    /// The token the response answering the last dependency read of each item in each
    /// direction spelled, while that walk's pages agree on it; see
    /// [`TaskSource::edges_version`].
    edges_versions: std::sync::Mutex<std::collections::HashMap<EdgesRead, String>>,
    /// What the answer to this instance's latest long-form write of each item said Linear now
    /// stores as its content, until [`TaskSource::stored_content`] takes it; see the ruling on
    /// what Linear does to Markdown on write.
    stored: std::sync::Mutex<std::collections::HashMap<(MetadataRecord, NativeId), String>>,
    /// The whole item the answer to this instance's latest long-form write of it selected — the
    /// fields a read of it maps, which every such write selects — until a later write's own
    /// read of that item takes it in place of a request, another write of it lets it go, or
    /// [`TaskSource::end_command`]. What Linear answered a write with is what a read by id a
    /// moment later answers (spike `spike-linear-stored-content`), so a follow-up write that
    /// keeps the metadata slot byte for byte reads nothing after the write before it.
    written: std::sync::Mutex<std::collections::HashMap<(MetadataRecord, NativeId), Value>>,
    /// Each issue as the last read or write of it in this process answered it, whole: what
    /// `write_context` hands the store's cache to keep beside its entry, so a write it expects at
    /// that version takes it back instead of reading the issue again.
    contexts: std::sync::Mutex<std::collections::HashMap<NativeId, Value>>,
    /// Whether `write_tasks` is gathering the creates it sends together: each `write_task` it
    /// makes is queued rather than sent.
    deferring_creates: std::sync::atomic::AtomicBool,
    /// The creates `write_tasks` gathered, in order.
    queued_creates: std::sync::Mutex<Vec<batch::QueuedCreate>>,
    /// What each issue `write_tasks` created was sent, by its id, until the write a copy then
    /// makes of it — see `just_created_as`.
    created_inputs: std::sync::Mutex<std::collections::HashMap<NativeId, Value>>,
    /// Whether a copy asked, through `begin_deferred_writes`, for the relations of the issues it
    /// creates to wait for its `finish_writes`.
    deferring: std::sync::atomic::AtomicBool,
    /// The relation creates waiting for `finish_writes`: each near issue and its variables.
    deferred_relations: std::sync::Mutex<Vec<(NativeId, Value)>>,
    /// What a copy's read ahead read of each item it named — its raw fields, and for a task or
    /// a project the first page of its forward relations — each answering the next read of it
    /// once, and none outliving the command or any write; see
    /// [`TaskSource::read_ahead_records_for_copy`].
    ahead: std::sync::Mutex<std::collections::HashMap<(MetadataRecord, NativeId), Value>>,
    /// The forward relations page [`Self::ahead`] read beside each task and project.
    edges_ahead: std::sync::Mutex<std::collections::HashMap<(MetadataRecord, NativeId), Value>>,
    /// Where each item this instance wrote is, as its latest write's own answer said — what
    /// [`TaskSource::written_location`] answers, so a copy records where it landed an item it
    /// created without reading it.
    locations: std::sync::Mutex<std::collections::HashMap<(MetadataRecord, NativeId), String>>,
    /// What the last response this source received said about each rate-limit window, as
    /// [`quota::header_readings`] reads it; empty before its first. See [`quota`].
    quota: std::sync::Mutex<Vec<onetaskgraph_plugin_api::QuotaReading>>,
    /// The ids Linear's editor gave each record's headings, as the latest answer this instance
    /// read or wrote it with carried them — what [`TaskSource::stored_headings`] answers.
    headings: std::sync::Mutex<
        std::collections::HashMap<
            (MetadataRecord, NativeId),
            Vec<onetaskgraph_plugin_api::StoredHeading>,
        >,
    >,
    /// The markup the engine handed this source for its bodies — Linear's collapsible sections —
    /// applied to every long form and comment body this source sends and receives; see
    /// [`TaskSource::attach_body_markup`] and [`marked`].
    body_markup: std::sync::OnceLock<onetaskgraph_plugin_api::SharedBodyMarkup>,
    /// Each item's body as Linear last answered storing it — an issue's, project's or document's
    /// long form above its slot, a comment's body — by the item's id and the body's member: read through the markup
    /// again immediately before that item is written, so what the markup last read is that item's
    /// own (see [`Self::sent`]).
    stored_bodies: std::sync::Mutex<std::collections::HashMap<(String, String), String>>,
    /// What each item this instance wrote holds, as its latest write's own answer said — what
    /// [`TaskSource::written_task`] and [`TaskSource::written_version`] answer.
    answered: std::sync::Mutex<std::collections::HashMap<(MetadataRecord, NativeId), Answered>>,
    /// What [`TaskSource::read_ahead_origins_for_copy`] read, until the next write or
    /// [`TaskSource::end_command`]; see [`origins::OriginsAhead`].
    origins_ahead: std::sync::Mutex<origins::OriginsAhead>,
    /// The link types this source mirrors as Linear's `related` relation.
    link_types: onetaskgraph_plugin_api::LinkTypes,
    /// Whether this source's configuration opted in to assignees; see [`assignees`].
    assignees: bool,
    /// The display names this instance asked Linear for and Linear holds no user under, until
    /// [`TaskSource::end_command`]: each is refused again without another request.
    unknown_people: std::sync::Mutex<std::collections::BTreeSet<String>>,
    /// The metadata values each long form's `Fields` section shows; see [`fields`].
    metadata_fields: Vec<fields::MetadataField>,
    /// How this source holds a plan.
    plans: Plans,
    /// The keys of the only teams this source writes to; see [`write_scope`].
    write_teams: Option<Vec<String>>,
    /// Which items this source writes; see [`write_scope`].
    write_items: WriteItems,
    /// Where each plan issue's sub-issues land, read once per plan issue per instance.
    plan_placements: std::sync::Mutex<std::collections::HashMap<String, plans::Placement>>,
    /// Whether a failed or mismatched assignee write of this call asked for every resolved person
    /// to be let go of when the call ends.
    forget_at_end: std::sync::Mutex<bool>,
    /// The id of the user this source's key acts as, read once, on the first document comment
    /// call that needs it: who Linear records as the author of every comment this source writes.
    viewer: std::sync::OnceLock<String>,
    /// The project comments this source lately wrote; see [`document_comments`].
    recent_comments: std::sync::Mutex<document_comments::Recent>,
}

/// One item's dependency read in one direction, as [`LinearSource::edges_versions`] keys it.
type EdgesRead = (DependencyRoot, Direction, NativeId);

impl LinearSource {
    fn new(
        name: &SourceName,
        config: LinearConfig,
        secrets: &dyn SecretResolver,
    ) -> Result<Self, SourceError> {
        for kind in [ItemKind::Task, ItemKind::Project] {
            StatusMapping::distinct(
                name,
                kind,
                config
                    .status_mapping
                    .names(kind)
                    .map(|(category, mapped)| (category, mapped.as_str())),
            )?;
        }
        let link_types = onetaskgraph_plugin_api::LinkTypes::checked(
            KIND,
            &config.link_types,
            &[relations::MIRRORED],
            relations::REFUSED_WORDS,
        )
        .map_err(|error| match error {
            SourceError::Config { message } => SourceError::Config {
                message: format!("source {name}: {message}"),
            },
            other => other,
        })?;
        if config.plans == Plans::Issue && config.new_projects == Some(NewProjects::Reuse) {
            return Err(SourceError::Config {
                message: format!(
                    "source {name}: `new_projects: reuse` narrows reads to one Linear project, \
                     and under `plans: issue` a plan is an issue; next: leave `new_projects` out"
                ),
            });
        }
        let new_projects = match (config.new_projects, &config.project) {
            (Some(NewProjects::Reuse), None) => {
                return Err(SourceError::Config {
                    message: format!(
                        "source {name}: `new_projects: reuse` needs `project`, the Linear \
                         project to reuse; next: set `project` to the id of the Linear project \
                         to file new work in, or set `new_projects: create`"
                    ),
                });
            }
            (Some(chosen), _) => chosen,
            (None, Some(_)) => NewProjects::Reuse,
            (None, None) => NewProjects::Create,
        };
        let metadata_fields = fields::MetadataField::resolve(config.metadata_fields, name)?;
        let write_teams = match config.write_teams {
            Some(teams) if teams.is_empty() => {
                return Err(SourceError::Config {
                    message: format!(
                        "source {name}: `write_teams` is empty, which allows no write; next: name \
                         the keys of the teams this source may write to, or remove the setting"
                    ),
                });
            }
            Some(teams) => Some(teams.into_iter().map(|team| team.0).collect()),
            None => None,
        };
        let key = secrets
            .get(&config.api_key_env.0)
            .filter(|v| !v.expose_secret().trim().is_empty())
            .ok_or_else(|| SourceError::Auth {
                message: format!("set environment variable {}", config.api_key_env.0),
            })?;
        Ok(Self {
            clock: onetaskgraph_plugin_api::system_clock(),
            client: std::sync::OnceLock::new(),
            endpoint: config.endpoint,
            key,
            team: config.team,
            name: name.clone(),
            statuses: config.status_mapping,
            // Under `plans: issue` the configured project is where a new plan issue is filed, and
            // narrows nothing.
            scope: (new_projects == NewProjects::Reuse && config.plans == Plans::Project)
                .then(|| config.project.clone())
                .flatten(),
            home: config.project,
            vocabulary: std::sync::Mutex::new(None),
            attached: std::sync::atomic::AtomicBool::new(false),
            viewer: std::sync::OnceLock::new(),
            recent_comments: std::sync::Mutex::new(document_comments::Recent::default()),
            edges_versions: std::sync::Mutex::new(std::collections::HashMap::new()),
            stored: std::sync::Mutex::new(std::collections::HashMap::new()),
            written: std::sync::Mutex::new(std::collections::HashMap::new()),
            contexts: std::sync::Mutex::new(std::collections::HashMap::new()),
            deferring_creates: std::sync::atomic::AtomicBool::new(false),
            queued_creates: std::sync::Mutex::new(Vec::new()),
            created_inputs: std::sync::Mutex::new(std::collections::HashMap::new()),
            deferring: std::sync::atomic::AtomicBool::new(false),
            deferred_relations: std::sync::Mutex::new(Vec::new()),
            ahead: std::sync::Mutex::new(std::collections::HashMap::new()),
            edges_ahead: std::sync::Mutex::new(std::collections::HashMap::new()),
            locations: std::sync::Mutex::new(std::collections::HashMap::new()),
            quota: std::sync::Mutex::new(Vec::new()),
            headings: std::sync::Mutex::new(std::collections::HashMap::new()),
            body_markup: std::sync::OnceLock::new(),
            stored_bodies: std::sync::Mutex::new(std::collections::HashMap::new()),
            answered: std::sync::Mutex::new(std::collections::HashMap::new()),
            origins_ahead: std::sync::Mutex::new(origins::OriginsAhead::default()),
            link_types,
            assignees: config.assignees,
            unknown_people: std::sync::Mutex::new(std::collections::BTreeSet::new()),
            forget_at_end: std::sync::Mutex::new(false),
            metadata_fields,
            plans: config.plans,
            write_teams,
            write_items: config.write_items,
            plan_placements: std::sync::Mutex::new(std::collections::HashMap::new()),
        })
    }
}
/// Which kind of item a write is of — and so, for a label, which of Linear's two label sets
/// it names.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum WriteKind {
    Task,
    Project,
}
/// Linear's native relation type for a task edge.
fn issue_relation_type(kind: DependencyKind) -> &'static str {
    match kind {
        DependencyKind::Blocks => "blocks",
        DependencyKind::Related => "related",
    }
}

/// What a whole write already knows of the relations its item holds.
enum HeldRelations<'a> {
    /// None: the item was just created.
    None,
    /// The item as the rewrite's own answer reported it, the first page of its relations and
    /// its long form among its members.
    Page(&'a Value),
    /// Nothing yet, so they are read.
    Unread,
}
enum Lookup {
    IssueLabel(String),
    ProjectLabel(String),
}
impl Lookup {
    fn query(&self) -> &'static str {
        match self {
            Self::IssueLabel(_) => graphql::ISSUE_LABEL,
            Self::ProjectLabel(_) => graphql::PROJECT_LABEL,
        }
    }
    fn connection(&self) -> &'static str {
        match self {
            Self::IssueLabel(_) => "issueLabels",
            Self::ProjectLabel(_) => "projectLabels",
        }
    }
    fn diagnostic(&self) -> String {
        match self {
            Self::IssueLabel(name) | Self::ProjectLabel(name) => format!("label {name:?}"),
        }
    }
    fn variables(&self) -> Value {
        match self {
            Self::IssueLabel(name) | Self::ProjectLabel(name) => json!({"name":name}),
        }
    }
}
#[derive(Clone, Copy)]
enum MutationRoot {
    IssueCreate,
    IssueUpdate,
    ProjectCreate,
    ProjectUpdate,
    IssueRelationCreate,
    ProjectRelationCreate,
    IssueRelationDelete,
    ProjectRelationDelete,
    IssueDelete,
    ProjectDelete,
    DocumentCreate,
    DocumentUpdate,
    DocumentDelete,
    CommentCreate,
    CommentUpdate,
    CommentDelete,
    WorkflowStateCreate,
    ProjectStatusCreate,
}
impl MutationRoot {
    fn as_str(self) -> &'static str {
        match self {
            Self::IssueCreate => "issueCreate",
            Self::IssueUpdate => "issueUpdate",
            Self::ProjectCreate => "projectCreate",
            Self::ProjectUpdate => "projectUpdate",
            Self::IssueRelationCreate => "issueRelationCreate",
            Self::ProjectRelationCreate => "projectRelationCreate",
            Self::IssueRelationDelete => "issueRelationDelete",
            Self::ProjectRelationDelete => "projectRelationDelete",
            Self::IssueDelete => "issueDelete",
            Self::ProjectDelete => "projectDelete",
            Self::DocumentCreate => "documentCreate",
            Self::DocumentUpdate => "documentUpdate",
            Self::DocumentDelete => "documentDelete",
            Self::CommentCreate => "commentCreate",
            Self::CommentUpdate => "commentUpdate",
            Self::CommentDelete => "commentDelete",
            Self::WorkflowStateCreate => "workflowStateCreate",
            Self::ProjectStatusCreate => "projectStatusCreate",
        }
    }
}

#[derive(Deserialize)]
struct Envelope {
    // llmlint: ignore[invalid_states_unrepresentable] One transport envelope carries eight distinct GraphQL data shapes; each operation immediately validates its own complete mapper into typed plugin-api values, so malformed external data cannot cross the plugin boundary and a union here would duplicate every query response solely inside transport code.
    data: Option<Value>,
    #[serde(default)]
    errors: Vec<GqlError>,
}
#[derive(Deserialize)]
struct GqlError {
    message: String,
    // Held raw rather than typed, for two reasons. Linear puts the whole of *why* it
    // refused in here — `message` is a category name like `Argument Validation Error`,
    // which named neither the field nor the value when the live project-relation write
    // was refused by it — so a refusal carries this verbatim and a reader diagnoses from
    // it. And a typed shape with a required `code` fails the whole envelope's
    // deserialization when Linear sends extensions without one, turning a refusal this
    // source could explain into an unexplained malformed response.
    extensions: Option<Value>,
    /// Where in the answer the error is, its first member the root field — or the alias — it
    /// is about; absent for an error about the whole request.
    #[serde(default)]
    path: Option<Vec<Value>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GqlExtensions {
    code: GqlErrorCode,
    retry_after: Option<u64>,
}
impl GqlError {
    fn rate_limited(&self, retry: Option<u64>, status: reqwest::StatusCode) -> Option<SourceError> {
        let extensions = self
            .coded()
            .filter(|extensions| matches!(extensions.code, GqlErrorCode::RateLimited))?;
        Some(SourceError::RateLimited {
            retry_after_seconds: retry.or(extensions.retry_after),
            message: Some(format!("Linear returned HTTP {status}")),
        })
    }

    /// The rate-limit shape of [`Self::extensions`], when it has one.
    fn coded(&self) -> Option<GqlExtensions> {
        self.extensions
            .as_ref()
            .and_then(|value| serde_json::from_value(value.clone()).ok())
    }
    /// Everything Linear said about this refusal, on one line and cut to [`SAID_LIMIT`].
    ///
    /// Linear's own sentence comes first, then the raw envelope, because only the first
    /// of those two is short enough to survive [`SAID_LIMIT`] on its merits. `message` is
    /// a category name — `Argument Validation Error` — and the sentence naming the field
    /// and the values it would have taken is `extensions.userPresentableMessage`, one of
    /// several keys in an envelope whose `validationErrors` echoes the whole rejected
    /// input back. Observed against the real API on 2026-09-04, a `projectRelationCreate`
    /// refusal rendered past the cut, and the echo is what got cut.
    ///
    /// That the sentence itself did not was luck: this build of `serde_json` renders an
    /// object's keys sorted, and `userPresentableMessage` happens to sort ahead of
    /// `validationErrors`. Nobody chose that — Linear sends the echo first — and any key
    /// Linear adds sorting between the two would move the sentence behind an echo longer
    /// than the whole limit, as would turning `preserve_order` on. Leading with it makes
    /// what a reader diagnoses from independent of both.
    fn said(&self) -> String {
        let Some(extensions) = &self.extensions else {
            return elided(&self.message);
        };
        match extensions
            .get("userPresentableMessage")
            .and_then(Value::as_str)
            .filter(|sentence| !sentence.is_empty())
        {
            Some(sentence) => elided(&format!("{}: {sentence} {extensions}", self.message)),
            None => elided(&format!("{}: {extensions}", self.message)),
        }
    }
}
#[derive(Deserialize)]
enum GqlErrorCode {
    #[serde(rename = "RATELIMITED", alias = "RATE_LIMITED")]
    RateLimited,
    #[serde(other)]
    Other,
}

/// One GraphQL error Linear answered a request with, before it is made a [`SourceError`].
struct Refusal(GqlError);

impl Refusal {
    /// The index of the alias of an [`graphql::aliased`] document this refusal is about, when
    /// its path names one.
    fn alias(&self) -> Option<usize> {
        self.0
            .path
            .as_ref()?
            .first()?
            .as_str()?
            .strip_prefix('a')?
            .parse()
            .ok()
    }

    /// Whether Linear refused because the issue the request addressed is not there.
    ///
    /// Linear answers a mutation addressing an id it does not hold with an errored response —
    /// `Entity not found: Issue`, whose `userPresentableMessage` reads `Could not find
    /// referenced Issue.` — rather than a null payload. Both spellings are recognised, so a
    /// rewording of either one alone still reads as what it is; an entity of any other kind,
    /// and anything else, is a refusal. The live capability journey sends this mutation
    /// to a nonexistent issue and requires `None`, so changed service wording fails the lane.
    fn entity_missing(&self) -> bool {
        self.missing(
            graphql::ISSUE_NOT_FOUND_MESSAGE,
            graphql::ISSUE_NOT_FOUND_PRESENTABLE,
        )
    }

    /// Whether Linear refused because the project the request addressed is not there, on the
    /// terms of [`Self::entity_missing`].
    fn project_missing(&self) -> bool {
        self.missing(
            graphql::PROJECT_NOT_FOUND_MESSAGE,
            graphql::PROJECT_NOT_FOUND_PRESENTABLE,
        )
    }

    /// Whether Linear refused because the document the request addressed is not there, on the
    /// terms of [`Self::entity_missing`].
    fn document_missing(&self) -> bool {
        self.missing(
            graphql::DOCUMENT_NOT_FOUND_MESSAGE,
            graphql::DOCUMENT_NOT_FOUND_PRESENTABLE,
        )
    }

    /// Whether Linear refused because the comment the request addressed is not there, on the
    /// terms of [`Self::entity_missing`].
    fn comment_missing(&self) -> bool {
        self.missing(
            graphql::COMMENT_NOT_FOUND_MESSAGE,
            graphql::COMMENT_NOT_FOUND_PRESENTABLE,
        )
    }

    /// Whether Linear refused a page because it cannot find the cursor the page was asked to
    /// follow, in either of its spellings.
    fn cursor_missing(&self) -> bool {
        self.missing(
            graphql::CURSOR_NOT_FOUND_MESSAGE,
            graphql::CURSOR_NOT_FOUND_PRESENTABLE,
        )
    }

    /// Whether this refusal is Linear's `message` — or its `presentable` alternative — for the
    /// one entity the request addressed.
    fn missing(&self, message: &str, presentable: &str) -> bool {
        let lowered = self.0.message.to_ascii_lowercase();
        // The entity the mutation addressed, and nothing it merely refers to: a state the input
        // names that Linear does not hold is a refusal of the write, never no such item.
        lowered.trim_end() == message.to_ascii_lowercase()
            || lowered.starts_with(&format!("{} ", message.to_ascii_lowercase()))
            || self
                .0
                .extensions
                .as_ref()
                .and_then(|extensions| extensions.get("userPresentableMessage"))
                .and_then(Value::as_str)
                .is_some_and(|said| {
                    said.to_ascii_lowercase()
                        .starts_with(&presentable.trim_end_matches('.').to_ascii_lowercase())
                })
    }

    fn into_error(self) -> SourceError {
        SourceError::Refused {
            message: self.0.said(),
        }
    }
}

/// One targeted update composed for sending — see `LinearSource::compose_update`.
struct Composed {
    /// The issue as it was read before the update.
    before: Task,
    /// What `issueUpdate` is sent; empty when nothing differs.
    input: serde_json::Map<String, Value>,
    /// The relations to write after it, when the update names dependencies that differ.
    relations: Option<Vec<DependencyEdge>>,
}

/// What [`LinearSource::answer_keeping`] answers with beside the data read above the transport.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keep {
    /// Nothing more: every request but `sources migrate`'s listing.
    Read,
    /// The data exactly as Linear stored it, before any slot or markup was read out of it.
    Stored,
}

/// How [`LinearSource::answer_with`] reads a GraphQL error Linear sends under HTTP 400 that is no
/// rate limit and no missing item.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Under400 {
    /// As the call failing, [`SourceError::Unavailable`] naming the status — what every read and
    /// every write but a keyed create reports.
    Unavailable,
    /// As Linear's refusal of the request, which it did not apply.
    Refusal,
}

/// How [`LinearSource::send_write`] settled a write.
enum Written {
    /// Linear answered it, with `data`; `sent` is the id a keyed create was sent under.
    Answered { data: Value, sent: Option<NativeId> },
    /// A keyed create's item an earlier or concurrent attempt made, under that id.
    Held(NativeId),
}

/// How many ids a create key derives: see [`linear_ids_of_key`].
pub const CREATE_ID_GENERATIONS: u8 = 8;

/// How much of a failed response's body a refusal carries.
///
/// Enough for Linear's own error envelope, which is one or two sentences naming the field
/// or argument it would not accept, and short enough that a proxy's HTML error page does
/// not become the whole message.
const SAID_LIMIT: usize = 400;

/// `said` made safe to put in a message: one line of printable text, cut to [`SAID_LIMIT`].
///
/// A failed response's body is whatever answered — Linear's error envelope, or an HTML
/// page from a proxy in front of it — and this message is written to a terminal. So every
/// control character goes, escape sequences with them, and each run of whitespace becomes
/// one space: a body cannot move the cursor, repaint the line or hide the rest of the
/// diagnostic behind itself. Cut by characters rather than bytes, because slicing UTF-8
/// mid-codepoint would panic inside the path that exists to explain a failure.
fn elided(said: &str) -> String {
    let mut printable = String::new();
    let mut spaced = true;
    for character in said.chars() {
        if character.is_control() || character.is_whitespace() {
            if !spaced {
                printable.push(' ');
                spaced = true;
            }
            continue;
        }
        printable.push(character);
        spaced = false;
    }
    let printable = printable.trim_end();
    if printable.chars().count() <= SAID_LIMIT {
        return printable.to_owned();
    }
    let kept: String = printable.chars().take(SAID_LIMIT).collect();
    format!("{kept}…")
}

impl LinearSource {
    async fn send(&self, query: &str, variables: Value) -> Result<Value, SourceError> {
        if !resumes_a_page(&variables) {
            return self
                .answer(query, variables)
                .await?
                .map_err(|refusal| refusal.into_error());
        }
        // The same page after the same cursor is read again (see
        // [`graphql::CURSOR_NOT_FOUND_MESSAGE`]) rather than the walk restarted from its first
        // page, which would hand the caller rows it already has.
        let mut pause = STALE_CURSOR_PAUSE;
        let mut reread = 0;
        loop {
            match self.answer(query, variables.clone()).await? {
                Ok(data) => return Ok(data),
                Err(refusal) if refusal.cursor_missing() && reread < STALE_CURSOR_REREADS => {
                    reread += 1;
                    self.clock.sleep_because(pause, STALE_CURSOR_WAIT).await;
                    pause = pause.saturating_mul(2);
                }
                Err(refusal) if refusal.cursor_missing() => {
                    return Err(SourceError::Refused {
                        message: format!(
                            "Linear did not recognise the page's cursor on {} reads of it: {}; \
                             start the walk again from its first page",
                            reread + 1,
                            refusal.0.said()
                        ),
                    });
                }
                Err(refusal) => return Err(refusal.into_error()),
            }
        }
    }

    /// Send a mutation addressing one item by id, answering `None` when Linear refuses it
    /// because there is no such item.
    ///
    /// What lets a status write answer "no such task" without reading the issue first: Linear
    /// reports an id naming nothing as an errored response rather than a null payload, and
    /// [`Refusal::entity_missing`] is how that refusal is told apart from every other.
    async fn send_to_held(
        &self,
        query: &str,
        variables: Value,
    ) -> Result<Option<Value>, SourceError> {
        match self.answer(query, variables).await? {
            Ok(data) => Ok(Some(data)),
            Err(refusal) if refusal.entity_missing() => Ok(None),
            Err(refusal) => Err(refusal.into_error()),
        }
    }

    /// Send a read of one item by id, answering `None` when Linear refuses it because the item
    /// of the kind `missing` recognises is not there.
    ///
    /// Linear answers `issue(id:)`, `project(id:)` and `document(id:)` naming nothing with an
    /// errored response — `Entity not found: <type>` — rather than a null, whatever HTTP status
    /// it sends it under, so a read by an id this workspace does not hold is told apart here
    /// from every other refusal. A not-found naming an entity of another kind is a refusal: it
    /// is about something the read did not address.
    async fn send_to_read(
        &self,
        query: &str,
        variables: Value,
        missing: fn(&Refusal) -> bool,
    ) -> Result<Option<Value>, SourceError> {
        match self.answer(query, variables).await? {
            Ok(data) => Ok(Some(data)),
            Err(refusal) if missing(&refusal) => Ok(None),
            Err(refusal) => Err(refusal.into_error()),
        }
    }

    /// Send a long-form write: an update, or a create with no key, as it is; a create carrying a
    /// key under each generation of the id its key derives — [`linear_ids_of_key`] — in turn.
    ///
    /// A keyed create Linear refuses is followed by a read of the id it was sent under, for the
    /// item an earlier or a concurrent attempt made there, answered [`Written::Held`] when there
    /// is one. Otherwise the id is held by something this source cannot read — a record deleted
    /// since, a copy's undo of an earlier attempt among them, or one of another workspace, and
    /// Linear lets one id name one record ever — so the create is sent under the next
    /// generation. An answer that did not arrive is never followed by another create, because
    /// Linear may have applied it: it is read for, and otherwise its own failure is the answer.
    /// When every generation is refused, the last refusal is.
    ///
    /// A create sent under its origin's key — [`CreateId::Origin`] — is held to more: it tries
    /// the next generation only when Linear refused the last because a record holds that id, and
    /// a record there copied from the same origin is the counterpart an earlier copy made, which
    /// the copy's lookup did not list. That create is refused naming it, and nothing is created:
    /// see the crate documentation's ruling on how a copy finds what it wrote.
    async fn send_write(
        &self,
        record: MetadataRecord,
        query: &str,
        mut variables: Value,
        create: &CreateId,
    ) -> Result<Written, SourceError> {
        let (key, origin) = match create {
            CreateId::Unchosen => {
                return Ok(Written::Answered {
                    data: self.send(query, variables).await?,
                    sent: None,
                });
            }
            CreateId::Keyed(key) => (key.hyphenated().to_string(), None),
            CreateId::Origin { key, origin } => {
                (key.hyphenated().to_string(), Some(origin.as_str()))
            }
        };
        let key = key.as_str();
        let mut refused = None;
        for (generation, id) in linear_ids_of_key(key)?.into_iter().enumerate() {
            // A create after a refused one is asked for as every other write is: the hold that
            // admitted the first may since have passed to another attempt.
            if generation > 0 {
                <dyn onetaskgraph_plugin_api::WriteGuard>::check().await?;
            }
            variables["input"]["id"] = Value::String(id.clone());
            let error = match self
                .answer_with(query, variables.clone(), Under400::Refusal)
                .await
            {
                Ok(Ok(data)) => {
                    return Ok(Written::Answered {
                        data,
                        sent: Some(NativeId(id)),
                    });
                }
                Ok(Err(refusal)) => {
                    // A create under its origin's key moves to the next id only for a record
                    // holding this one; any other refusal is the create's answer, as it is for a
                    // create Linear chooses the id of.
                    if origin.is_some()
                        && !refusal
                            .0
                            .message
                            .trim()
                            .eq_ignore_ascii_case(graphql::id_conflict_message(record))
                    {
                        self.forget_vocabulary();
                        return Err(refusal.into_error());
                    }
                    Ok(refusal.into_error())
                }
                Err(error) => Err(error),
            };
            self.forget_vocabulary();
            if let Some(origin) = origin {
                // Whatever holds the id is read, and a read that fails is the answer: an id
                // this create cannot see past may hold its counterpart, so no other is tried.
                if error.is_ok()
                    && let Some(held) = self
                        .copied_at(record, &NativeId(id.clone()), origin)
                        .await?
                {
                    // An issue an earlier copy made of this origin is this create's counterpart,
                    // which a copy finds by its create's own conflict rather than by a read
                    // before it: it is brought in step by a compared update — see `write_task`.
                    if record == MetadataRecord::Task {
                        return Ok(Written::Held(held));
                    }
                    return Err(SourceError::Refused {
                        message: format!(
                            "Linear already holds {} {}, which an earlier copy made of {origin}, \
                             though this copy's lookup by origin did not list it; nothing was \
                             created; next: copy again, which finds it by that id",
                            record_noun(record),
                            held.0
                        ),
                    });
                }
            } else if let Ok(Some(held)) = self.held_at(record, &NativeId(id)).await {
                // The read's own failure says nothing of the create, so it is never the answer.
                return Ok(Written::Held(held));
            }
            match error {
                Ok(refusal) => refused = Some(refusal),
                Err(unanswered) => return Err(unanswered),
            }
        }
        Err(refused.unwrap_or_else(|| SourceError::Malformed {
            message: format!("create key {key:?} derives no id"),
        }))
    }

    /// The id of the `record` this source holds under `id`, if it holds one.
    async fn held_at(
        &self,
        record: MetadataRecord,
        id: &NativeId,
    ) -> Result<Option<NativeId>, SourceError> {
        Ok(match record {
            MetadataRecord::Task => self.get_task(id).await?.map(|task| task.id),
            MetadataRecord::Project => self.get_project(id).await?.map(|project| project.id),
            MetadataRecord::Document => self.get_document(id).await?.map(|document| document.id),
        })
    }

    // llmlint: ignore[invalid_states_unrepresentable] This private generic transport accepts only variables constructed immediately at typed TaskSource call sites, never untrusted input; per-operation response mappers validate every external field before returning public values.
    async fn answer(
        &self,
        query: &str,
        variables: Value,
    ) -> Result<Result<Value, Refusal>, SourceError> {
        self.answer_with(query, variables, Under400::Unavailable)
            .await
    }

    /// [`Self::answer`], reading a GraphQL error Linear sends under HTTP 400 as `under_400` says.
    // llmlint: ignore[invalid_states_unrepresentable] As `answer` above: a private transport taking only variables its typed call sites construct.
    async fn answer_with(
        &self,
        query: &str,
        variables: Value,
        under_400: Under400,
    ) -> Result<Result<Value, Refusal>, SourceError> {
        Ok(self
            .answer_keeping(query, variables, under_400, Keep::Read)
            .await?
            .map(|(data, _)| data))
    }

    /// [`Self::answer_with`], answering beside what is read the data exactly as Linear stored it
    /// when `keep` asks for it — which `sources migrate` reads each item's stored spelling off.
    // llmlint: ignore[invalid_states_unrepresentable] As `answer` above: a private transport taking only variables its typed call sites construct.
    async fn answer_keeping(
        &self,
        query: &str,
        variables: Value,
        under_400: Under400,
        keep: Keep,
    ) -> Result<Result<(Value, Option<Value>), Refusal>, SourceError> {
        let mutation = query.trim_start().starts_with("mutation");
        // Held to `write_teams` and `write_items` before anything else of it is done, so a write
        // they refuse sends nothing and forgets nothing.
        if mutation {
            self.hold_to_scope(query, &variables).await?;
        }
        // Under `write_items: own` every create is sent under an id this source chose, which is
        // how it later tells what it created; see `write_scope`.
        let variables = match mutation && self.write_items == WriteItems::Own {
            true => write_scope::with_chosen_ids(query, variables),
            false => variables,
        };
        // A write may change which items record an origin, so nothing read ahead outlives it.
        if mutation {
            self.forget_origins_ahead(false);
            self.forget_ahead();
        }
        // Every body crosses here, so this is the one place the engine's markup is applied and
        // the one place an item's metadata block is set and taken off: each body sent is written
        // in it, each long form sent ends in the block this source writes now — composed, or
        // refused, before anything is sent — and each one answered is read back out of both.
        let assigning = assignees::carried(&variables);
        let variables = self.sent(variables)?;
        let answered = self
            .answer_using(
                self.client.get_or_init(reqwest::Client::new),
                query,
                variables,
                under_400,
            )
            .await;
        let answered = match answered {
            Ok(Ok(data)) => {
                let stored = (keep == Keep::Stored).then(|| data.clone());
                Ok(Ok((self.received(data), stored)))
            }
            Ok(Err(refusal)) => Ok(Err(refusal)),
            Err(error) => Err(error),
        };
        // A write naming an assignee's id that failed may have failed for that id, so the next
        // one resolves the person afresh rather than sending it again.
        if assigning && !matches!(answered, Ok(Ok(_))) {
            self.forget_people();
        }
        match answered {
            Err(SourceError::RateLimited {
                retry_after_seconds,
                ..
            }) => Err(SourceError::RateLimited {
                retry_after_seconds,
                message: None,
            }),
            Ok(Ok((data, stored))) => {
                // Every read and every write that selects a record's editor state says where
                // its headings are stored, and is the only thing that does.
                let carried = headings::carried(&data);
                if !carried.is_empty() {
                    let mut held = self
                        .headings
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    for (record, headings) in carried {
                        match headings {
                            Some(headings) => {
                                held.insert(record, headings);
                            }
                            None => {
                                held.remove(&record);
                            }
                        }
                    }
                }
                Ok(Ok((data, stored)))
            }
            result => result,
        }
    }

    /// Hold what one response said about each rate-limit window as the source's answer to
    /// [`TaskSource::quota`], and tell the gate of the call in progress.
    pub(crate) fn received_quota(&self, headers: &reqwest::header::HeaderMap) {
        let readings = quota::header_readings(headers);
        <dyn onetaskgraph_plugin_api::RequestGate>::after(&readings);
        *self
            .quota
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = readings;
    }

    async fn answer_using(
        &self,
        client: &reqwest::Client,
        query: &str,
        variables: Value,
        under_400: Under400,
    ) -> Result<Result<Value, Refusal>, SourceError> {
        // Every mutation but a create is asked for immediately before it is sent — a create's
        // relations, the whole write that finishes a create answered as an id already held, an
        // upload, a comment — so a copy that owns the create renews its hold first, and one that
        // has lost it sends nothing more. A write retried later is asked for again here.
        if query.trim_start().starts_with("mutation")
            && ![
                graphql::ISSUE_CREATE,
                graphql::PROJECT_CREATE,
                graphql::DOCUMENT_CREATE,
            ]
            .contains(&query)
        {
            <dyn onetaskgraph_plugin_api::WriteGuard>::check().await?;
        }
        // A source that opted in to assignees reads each issue's with it; one that has not sends
        // every document exactly as it was.
        let query = if self.assignees {
            graphql::with_assignees(query)
        } else {
            std::borrow::Cow::Borrowed(query)
        };
        // A source holding plans as issues reads each issue's parent as its project.
        let query = if self.plans == Plans::Issue {
            std::borrow::Cow::Owned(graphql::with_plans(&query).into_owned())
        } else {
            query
        };
        // Asked immediately before the request leaves, whatever it is: a caller pacing its
        // own floor inside one call waits or stops here. Held until the answer is read, and
        // ended on every way out of this function — a transport failure and a drop included.
        let _admitted = <dyn onetaskgraph_plugin_api::RequestGate>::before(
            &onetaskgraph_plugin_api::GatedRequest {
                resource: "requests".to_owned(),
                content_creating: graphql::creates_content(&query),
                cost_hint: None,
            },
        )
        .await?;
        let response = client
            .post(&self.endpoint.0)
            .header("Authorization", self.key.expose_secret())
            .json(&json!({"query": query, "variables": variables}))
            .send()
            .await
            .map_err(|e| SourceError::Unavailable {
                message: with_causes(&e),
            })?;
        self.received_quota(response.headers());
        let status = response.status();
        let retry = reset_wait(response.headers()).map(|wait| {
            wait.as_secs()
                .saturating_add(u64::from(wait.subsec_nanos() > 0))
        });
        if status.as_u16() == 429 {
            return Err(SourceError::RateLimited {
                retry_after_seconds: retry,
                message: Some(format!("Linear returned HTTP {status}")),
            });
        }
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(SourceError::Auth {
                message: format!("Linear rejected the configured credential: HTTP {status}"),
            });
        }
        if !status.is_success() {
            // Linear puts its GraphQL error envelope in the *body* of a 400, so the status
            // alone names the whole call and nothing about what Linear objected to. The
            // body is Linear's answer to this request and holds no credential; it is cut
            // because a proxy in front of Linear can answer with a page.
            let text = response.text().await.unwrap_or_default();
            if let Some(limited) = serde_json::from_str::<Envelope>(&text)
                .ok()
                .and_then(|body| body.errors.into_iter().next())
                .and_then(|error| error.rate_limited(retry, status))
            {
                return Err(limited);
            }
            // An id naming nothing, and a cursor Linear cannot place, are the refusals a caller
            // acts on rather than reports, so each reads the same whichever status Linear sends
            // it under.
            if let Some(missing) = serde_json::from_str::<Envelope>(&text)
                .ok()
                .and_then(|body| body.errors.into_iter().next())
                .map(Refusal)
                .filter(|refusal| {
                    refusal.entity_missing()
                        || refusal.project_missing()
                        || refusal.document_missing()
                        || refusal.comment_missing()
                        || refusal.cursor_missing()
                })
            {
                return Ok(Err(missing));
            }
            // Linear's own refusal of the request, which it did not apply, for the one caller
            // that has to tell that from an answer that never arrived: a create, which tries the
            // next generation of its id only when Linear refused the last.
            if under_400 == Under400::Refusal
                && status.as_u16() == 400
                && let Some(error) = serde_json::from_str::<Envelope>(&text)
                    .ok()
                    .and_then(|body| body.errors.into_iter().next())
            {
                return Ok(Err(Refusal(error)));
            }
            let said = elided(&text);
            return Err(SourceError::Unavailable {
                message: if said.is_empty() {
                    format!("Linear returned HTTP {status}")
                } else {
                    format!("Linear returned HTTP {status}: {said}")
                },
            });
        }
        let body: Envelope = response.json().await.map_err(|e| SourceError::Malformed {
            message: format!("HTTP {status}: {e}"),
        })?;
        if let Some(error) = body.errors.into_iter().next() {
            if let Some(limited) = error.rate_limited(retry, status) {
                return Err(limited);
            }
            return Ok(Err(Refusal(error)));
        }
        body.data.map(Ok).ok_or_else(|| SourceError::Malformed {
            message: "GraphQL response has no data".into(),
        })
    }

    // llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] These operators follow the accepted 2026-08-24 Linear contract, but Linear exposes their authoritative definitions only through an authenticated unversioned explorer; the real-HTTP tests assert every serialized operator and the shared CLI journeys assert resulting rows without making credentials required.
    /// The label predicates, which really are spelled the same at both levels.
    ///
    /// `IssueFilter.labels` is an `IssueLabelCollectionFilter` and `ProjectFilter.labels`
    /// is a `ProjectLabelCollectionFilter` — two types — but `some`, `every` and a `name`
    /// of `StringComparator` are members of both, so one spelling satisfies each. That is
    /// the whole of what the two filters have in common, and everything else about them is
    /// built separately for the reason recorded on the two builders below.
    ///
    /// "At least one of these" is a disjunction of `eqIgnoreCase` rather than one
    /// case-insensitive list operator, because Linear has no such operator. This source
    /// sent `labels:{some:{name:{inIgnoreCase:[…]}}}` until Linear refused it outright,
    /// HTTP 400, on the first read of the live lane that ever reached a label filter:
    ///
    /// ```text
    /// Variable "$filter" got invalid value { inIgnoreCase: […] } at
    /// "filter.and[1].labels.some.name"; Field "inIgnoreCase" is not defined by
    /// type "StringComparator". Did you mean "eqIgnoreCase" or "neqIgnoreCase"?
    /// ```
    ///
    /// That refusal is also the evidence for the replacement: Linear named the two members
    /// of `StringComparator` closest to what it was sent, and `eqIgnoreCase` is one of
    /// them — the same operator `all_of` below has always sent and the live lane has always
    /// exercised. `in` exists there too and would need no `or`, but it is case-sensitive,
    /// so `any_of` would stop agreeing with `all_of` and `none_of` and with what the table
    /// at the top of this file says this source does.
    fn label_parts(labels: &onetaskgraph_plugin_api::LabelFilter) -> Vec<Value> {
        let mut parts = Vec::new();
        if !labels.any_of.is_empty() {
            parts.push(json!({"or": labels
                .any_of
                .iter()
                .map(|name| json!({"labels": {"some": {"name": {"eqIgnoreCase": name}}}}))
                .collect::<Vec<_>>()}));
        }
        for name in &labels.all_of {
            parts.push(json!({"labels": {"some": {"name": {"eqIgnoreCase": name}}}}));
        }
        for name in &labels.none_of {
            parts.push(json!({"labels": {"every": {"name": {"neqIgnoreCase": name}}}}));
        }
        parts
    }
    fn narrowed(mut parts: Vec<Value>) -> Value {
        if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            json!({"and": parts})
        }
    }
    /// The filter this source sends to `issues(filter:)`.
    ///
    /// **`IssueFilter` and `ProjectFilter` are different input types, and one builder for
    /// both is what put two wrong fields on the wire.** They read as though they were the
    /// same filter over different rows — the label member really is spelled alike, and the
    /// `and`/`or` are identical — and a single builder producing one object for both
    /// connections had shipped `team` and the issue's `state` shape into `projects(filter:)`
    /// since long before this branch. Linear refused the first outright:
    ///
    /// ```text
    /// Variable "$filter" got invalid value { team: { key: [Object] } };
    /// Field "team" is not defined by type "ProjectFilter". Did you mean "lead"?
    /// ```
    ///
    /// So there are two builders, and each names its own type's members. Adding a predicate
    /// means deciding twice, on purpose, rather than once by accident.
    fn issue_filter(&self, query: &TaskQuery) -> Result<Value, SourceError> {
        let mut parts = self.issue_scope();
        parts.extend(Self::label_parts(&query.labels));
        if !query.statuses.is_empty() {
            parts.extend(self.status_narrowing(ItemKind::Task, &query.statuses));
        }
        match &query.project {
            ProjectFilter::Orphans => parts.push(json!({"project": {"null": true}})),
            ProjectFilter::Is(id) => parts.push(json!({"project": {"id": {"eq": id.0}}})),
            ProjectFilter::Any => {}
        }
        // The narrowings below are each confirmed in process by `confirms` before a row is
        // returned: Linear's comparators are a candidate set, and the contract's predicate is
        // what decides. None of them can drop a row the predicate keeps — see the module
        // documentation's ruling on the follow-up searches for what each one rests on.
        if !query.priorities.is_empty() {
            parts.push(json!({"priority": {"in": query
                .priorities
                .iter()
                .map(|priority| linear_priority(*priority))
                .collect::<Vec<_>>()}}));
        }
        if let Some(since) = query.commented_since {
            let since = since.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
            parts.push(json!({"comments": {"some": {"or": [
                {"createdAt": {"gte": since}},
                {"updatedAt": {"gte": since}},
            ]}}}));
        }
        for wanted in &query.metadata {
            parts.extend(slot_phrase(wanted.value()));
        }
        if let Some(origin) = &query.origin {
            parts.extend(slot_phrase(origin));
        }
        if let Some(text) = &query.text {
            let title = json!({"title": {"containsIgnoreCase": text.terms}});
            let content = json!({"description": {"containsIgnoreCase": text.terms}});
            parts.push(match text.fields {
                TextFields::Title => title,
                TextFields::Content => content,
                TextFields::TitleOrContent => json!({"or": [title, content]}),
            });
        }
        Ok(Self::narrowed(parts))
    }

    /// What every issue read of this source is narrowed to before any predicate: the
    /// configured team, and the project this source is scoped to, when it is.
    fn issue_scope(&self) -> Vec<Value> {
        let mut parts = Vec::new();
        if let Some(team) = &self.team {
            parts.push(json!({"team": {"key": {"eqIgnoreCase": team.0}}}));
        }
        if let Some(project) = &self.scope {
            parts.push(json!({"project": {"id": {"eq": project.0}}}));
        }
        parts
    }

    /// The status narrowing for `statuses` over one kind's items, through this instance's
    /// mapping — `state` on an issue, `status` on a project, each compared by name.
    ///
    /// Each category asks for exactly what reads as it: the items at the name its kind maps it
    /// to, and — for `unknown` — every item at a name that kind's mapping does not name at
    /// all. A category the kind has no name for asks for nothing, because nothing reads as it.
    /// `None` is the one narrowing that is everything: `unknown` over a kind whose mapping
    /// names nothing, where every item reads as `unknown`.
    ///
    /// Compared ignoring case, as a read matches a name: `eqIgnoreCase` for a mapped name and
    /// `neqIgnoreCase` for every name an `unknown` excludes, because `in` and `nin` are the
    /// case-sensitive list operators and a state spelled `TODO` reads as a mapping's `Todo`.
    fn status_narrowing(&self, kind: ItemKind, statuses: &[StatusCategory]) -> Option<Value> {
        let member = match kind {
            ItemKind::Task => "state",
            ItemKind::Project => "status",
        };
        let named = |name: &str, operator: &str| json!({ (member): {"name": {(operator): name}}});
        let mut alternatives = Vec::new();
        for category in statuses {
            if let Ok(name) = self.statuses.name_for(*category, kind) {
                alternatives.push(named(name.as_str(), "eqIgnoreCase"));
            }
            if *category == StatusCategory::Unknown {
                let unmapped: Vec<Value> = self
                    .statuses
                    .names(kind)
                    .map(|(_, name)| named(name.as_str(), "neqIgnoreCase"))
                    .collect();
                if unmapped.is_empty() {
                    return None;
                }
                alternatives.push(Self::narrowed(unmapped));
            }
        }
        Some(match alternatives.len() {
            // Nothing asked for has a name of this kind: a name no item is at, which matches
            // nothing and is refused by nothing.
            0 => json!({ (member): {"name": {"in": Vec::<&str>::new()}}}),
            1 => alternatives.pop().expect("one alternative"),
            _ => json!({ "or": alternatives }),
        })
    }

    /// Whether one task this source read satisfies every predicate of `query` that a
    /// narrowing above only approximates — the metadata matches, the origin, the text and the
    /// priorities — by the contract's own statement of each.
    fn confirms(query: &TaskQuery, task: &Task) -> bool {
        (query.statuses.is_empty() || query.statuses.contains(&task.status.category))
            && query.metadata_matches(&task.metadata)
            && query.origin_matches(&task.metadata)
            && (query.priorities.is_empty() || query.priorities.contains(&task.priority))
            && query
                .text
                .as_ref()
                .is_none_or(|text| text_holds(&task.title, task.content.as_deref(), text))
    }

    /// The filter this source sends to `projects(filter:)`.
    ///
    /// Two members differ from [`Self::issue_filter`] and both are Linear's doing; see that
    /// builder for why they are written out twice rather than shared.
    ///
    /// **A project has no `team`.** It has the teams it is accessible from, and
    /// `ProjectFilter.accessibleTeams` is a `TeamCollectionFilter`, so the same team key
    /// reaches it under `some:`. `leadTeam` is the other team-shaped member and is a
    /// different set — one designated team rather than every team the project is in — so
    /// narrowing by it would drop projects the configured team really does hold.
    ///
    /// **A project's status is not an issue's state.** An issue's is a `WorkflowState` of the
    /// team, reached through `IssueFilter.state`; a project's is a `ProjectStatus` of the
    /// workspace, reached through `ProjectFilter.status` — `ProjectFilter.state` exists and is
    /// *not* it: that member is a bare `StringComparator` over a different thing. The two are
    /// different vocabularies of names, which is why `status_mapping` names each kind's
    /// separately, and why each is narrowed by its own kind's names
    /// ([`Self::status_narrowing`]).
    fn project_filter(
        &self,
        labels: &onetaskgraph_plugin_api::LabelFilter,
        statuses: &[StatusCategory],
    ) -> Value {
        let mut parts = self.project_scope();
        parts.extend(Self::label_parts(labels));
        if !statuses.is_empty() {
            parts.extend(self.status_narrowing(ItemKind::Project, statuses));
        }
        Self::narrowed(parts)
    }

    /// What every project read of this source is narrowed to: the projects the configured
    /// team can reach, and the one project this source is scoped to, when it is.
    fn project_scope(&self) -> Vec<Value> {
        let mut parts = Vec::new();
        if let Some(team) = &self.team {
            parts.push(json!({"accessibleTeams": {"some": {"key": {"eqIgnoreCase": team.0}}}}));
        }
        if let Some(project) = &self.scope {
            parts.push(json!({"id": {"eq": project.0}}));
        }
        parts
    }

    /// The `issues(filter:)` of a [`graphql::ADDRESSED`] lookup: the issues `named` names — by
    /// identifier or backend id, which `IssueFilter.id` matches alike — of what this source holds.
    fn addressed_issues(&self, named: &[String]) -> Value {
        let mut parts = vec![json!({"id": {"in": named}})];
        parts.extend(self.issue_scope());
        Self::narrowed(parts)
    }

    /// The `projects(filter:)` of a [`graphql::ADDRESSED`] lookup: the projects one of `slugs`
    /// or `ids` names, of what this source holds.
    fn addressed_projects(&self, slugs: &[String], ids: &[String]) -> Value {
        let mut parts = vec![json!({"or": [{"slugId": {"in": slugs}}, {"id": {"in": ids}}]})];
        parts.extend(self.project_scope());
        Self::narrowed(parts)
    }

    /// The `documents(filter:)` of a [`graphql::ADDRESSED`] lookup: the documents one of `slugs`
    /// or `ids` names, filed under this source's project where it is scoped to one, and otherwise
    /// hanging off its team or off a project that team reaches — a document hangs off either.
    fn addressed_documents(&self, slugs: &[String], ids: &[String]) -> Value {
        let mut parts = vec![json!({"or": [{"slugId": {"in": slugs}}, {"id": {"in": ids}}]})];
        parts.extend(self.document_scope());
        Self::narrowed(parts)
    }

    fn document_scope(&self) -> Vec<Value> {
        let mut parts = Vec::new();
        if let Some(project) = &self.scope {
            parts.push(json!({"project": {"id": {"eq": project.0}}}));
        } else if let Some(team) = &self.team {
            let key = json!({"key": {"eqIgnoreCase": team.0}});
            parts.push(json!({"or": [
                {"team": key},
                {"project": {"accessibleTeams": {"some": key}}},
            ]}));
        }
        parts
    }

    /// Whether an item filed under `project` is one this source holds: always, unless it is
    /// scoped to one project and this is not filed under it.
    fn in_scope(&self, project: Option<&NativeId>) -> bool {
        self.scope
            .as_ref()
            .is_none_or(|scope| project.is_some_and(|project| project.0 == scope.0))
    }

    /// The project a task or a document written with `project` is filed under: that one, or
    /// the configured `project` when it names none — and, under `new_projects: reuse`, a
    /// refusal naming both when it names another.
    fn filed_in(
        &self,
        project: Option<&NativeId>,
        what: &str,
    ) -> Result<Option<String>, SourceError> {
        // A plan's sub-issue is filed in its plan issue's own Linear project.
        if let Some(placed) = plans::placed() {
            return Ok(placed.project);
        }
        match (&self.scope, project) {
            (None, project) => Ok(project
                .map(|id| id.0.clone())
                .or_else(|| self.home.as_ref().map(|home| home.0.clone()))),
            (Some(scope), None) => Ok(Some(scope.0.clone())),
            (Some(scope), Some(project)) if project.0 == scope.0 => Ok(Some(scope.0.clone())),
            (Some(scope), Some(project)) => Err(SourceError::Refused {
                message: format!(
                    "source {} is scoped to the Linear project {} and cannot hold a {what} in                      the project {}; next: write it with no project, or with {}, or to a                      source scoped to {}",
                    self.name, scope.0, project.0, scope.0, project.0
                ),
            }),
        }
    }
    // llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate]

    /// The refusal of a project write to `target` — `None` for a new project — when this
    /// source is scoped to another: it holds that project and no other, so it writes no other,
    /// because a project it created would be one none of its reads could find. Asked before
    /// any request is sent.
    fn project_out_of_scope(&self, target: Option<&NativeId>) -> Option<SourceError> {
        let scope = self.scope.as_ref()?;
        if target.is_some_and(|target| target.0 == scope.0) {
            return None;
        }
        Some(SourceError::Refused {
            message: format!(
                "source {} is scoped to the Linear project {} and holds no other project, so it \
                 cannot write {}; next: copy the project to a source with no `project`, or copy \
                 its tasks here",
                self.name,
                scope.0,
                target.map_or_else(
                    || "a new one".to_owned(),
                    |target| format!("the project {}", target.0)
                ),
            ),
        })
    }

    async fn one_id(&self, lookup: Lookup) -> Result<NativeId, SourceError> {
        let data = self.send(lookup.query(), lookup.variables()).await?;
        self.only_id(&lookup, &data)
    }

    /// The one id `data`, a lookup's answer, names — refused naming the lookup when it names
    /// none or several.
    fn only_id(&self, lookup: &Lookup, data: &Value) -> Result<NativeId, SourceError> {
        let connection = lookup.connection();
        let nodes = data
            .get(connection)
            .and_then(|v| v.get("nodes"))
            .and_then(Value::as_array)
            .ok_or_else(|| SourceError::Malformed {
                message: format!("missing {connection}.nodes"),
            })?;
        match nodes.as_slice() {
            [] => Err(SourceError::Refused {
                message: format!(
                    "source {} cannot resolve {}: found 0 matches",
                    self.name,
                    lookup.diagnostic()
                ),
            }),
            [node] => Ok(NativeId(backend_id(node, "id")?.to_owned())),
            nodes => {
                let ids = nodes
                    .iter()
                    .map(|node| backend_id(node, "id"))
                    .collect::<Result<Vec<_>, _>>()?;
                Err(SourceError::Refused {
                    message: format!(
                        "source {} cannot resolve {}: found {} matches with ids {ids:?}",
                        self.name,
                        lookup.diagnostic(),
                        nodes.len()
                    ),
                })
            }
        }
    }

    /// What a status write resolves, as this instance holds it — read in one request the first
    /// time anything needs it, or again when `fresh` asks — and whether this call read it.
    ///
    /// Only an answer that read completely is held, so a failed or malformed read leaves the
    /// next call reading again rather than resolving against nothing.
    async fn vocabulary(
        &self,
        fresh: bool,
    ) -> Result<(std::sync::Arc<Vocabulary>, bool), SourceError> {
        if !fresh && let Some(held) = self.held_vocabulary() {
            return Ok((held, false));
        }
        let team = self.vocabulary_team().ok_or_else(|| SourceError::Refused {
            message: format!(
                "source {} needs config.team before it can write a Linear item or a status",
                self.name
            ),
        })?;
        let data = self
            .send(graphql::RESOLUTION, json!({"key": team.0}))
            .await?;
        let read = std::sync::Arc::new(self.read_vocabulary(&data, &team.0).await?);
        if !self.placed_elsewhere() {
            *self
                .vocabulary
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(read.clone());
        }
        if let Some(key) = self.shared_key() {
            shared::vocabularies().insert(key, read.clone());
        }
        Ok((read, true))
    }

    /// [`Vocabulary::read`] of `data`, refusing a configured team the credential cannot see by
    /// [`Self::unseen`], which names every team it can.
    async fn read_vocabulary(&self, data: &Value, team: &str) -> Result<Vocabulary, SourceError> {
        if data
            .pointer("/teams/nodes")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
        {
            return Err(self.unseen(teams::Unseen::Team, "config.team", team).await);
        }
        Vocabulary::read(data, &self.name, team)
    }

    /// The team whose workflow states the running write resolves: the one its placement names
    /// under `plans: issue`, and otherwise the configured team.
    fn vocabulary_team(&self) -> Option<Team> {
        plans::placed()
            .map(|placed| Team(placed.team))
            .or_else(|| self.team.clone())
    }

    /// Whether the running write is placed in another team than the configured one, so what it
    /// resolves is held for that team alone and never in this instance's own slot.
    fn placed_elsewhere(&self) -> bool {
        plans::placed().is_some_and(|placed| {
            self.team
                .as_ref()
                .is_none_or(|team| !team.0.eq_ignore_ascii_case(&placed.team))
        })
    }

    fn held_vocabulary(&self) -> Option<std::sync::Arc<Vocabulary>> {
        if self.placed_elsewhere() {
            return self
                .shared_key()
                .and_then(|key| shared::vocabularies().get(&key).cloned());
        }
        let mut held = self
            .vocabulary
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if held.is_none() {
            // What another instance of this tracker in this process already read.
            *held = self
                .shared_key()
                .and_then(|key| shared::vocabularies().get(&key).cloned());
        }
        held.clone()
    }

    /// The tracker this source reads: its endpoint and the workspace its API key belongs to,
    /// told apart by a digest of the key that never leaves this process — every hosted source
    /// shares one endpoint, and two workspaces may each have a team spelled the same.
    fn tracker(&self) -> String {
        use std::hash::{Hash as _, Hasher as _};
        let mut digest = std::collections::hash_map::DefaultHasher::new();
        self.key.expose_secret().hash(&mut digest);
        format!("{} {:016x}", self.endpoint.0, digest.finish())
    }

    /// The key every instance of this source's tracker in this process shares what it reads of
    /// the team under: the tracker and the team — `None` for a source with no team, which
    /// resolves nothing.
    fn shared_key(&self) -> Option<(String, String)> {
        self.vocabulary_team()
            .map(|team| (self.tracker(), team.0.clone()))
    }

    /// Drop what this instance holds, after a write carrying one of its ids failed: the id may
    /// be what Linear refused, and the next write reads afresh rather than sending it again.
    fn forget_vocabulary(&self) {
        if !self.placed_elsewhere() {
            *self
                .vocabulary
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        }
        if let Some(key) = self.shared_key() {
            shared::vocabularies().remove(&key);
            shared::labels().retain(|(tracker, _, _), _| *tracker != key.0);
        }
    }

    /// Hold one name `sources fields --apply` created beside the ones read, so the writes after
    /// it resolve it without another read.
    fn remember(&self, created: &Created) {
        let mut guard = self
            .vocabulary
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(vocabulary) = guard.as_mut() {
            std::sync::Arc::make_mut(vocabulary).add(created.clone());
            if let Some(key) = self.shared_key() {
                shared::vocabularies().insert(key, vocabulary.clone());
            }
        }
    }

    async fn team_id(&self) -> Result<NativeId, SourceError> {
        Ok(self.vocabulary(false).await?.0.team.clone())
    }

    /// The id and the name Linear holds of the name `category` is for `kind` — refused before
    /// any request when the mapping gives that kind no name for it, and refused naming the name
    /// when the kind's vocabulary lacks it even after one fresh read.
    async fn status_id(
        &self,
        category: StatusCategory,
        kind: ItemKind,
    ) -> Result<(NativeId, String), SourceError> {
        let name = self
            .statuses
            .name_for(category, kind)
            .map_err(|why| why.refusal(&self.name, category, kind))?;
        let (vocabulary, fresh) = self.vocabulary(false).await?;
        if let Some(held) = vocabulary.find(kind, name.as_str(), &self.name)? {
            return Ok((held.id.clone(), held.name.as_str().to_owned()));
        }
        if !fresh {
            let (vocabulary, _) = self.vocabulary(true).await?;
            if let Some(held) = vocabulary.find(kind, name.as_str(), &self.name)? {
                return Ok((held.id.clone(), held.name.as_str().to_owned()));
            }
        }
        let category_key = category_word(category);
        let kind_key = kind_word(kind);
        let held_by = match kind {
            ItemKind::Task => format!(
                "team {}",
                self.vocabulary_team()
                    .map_or_else(|| "(none)".to_owned(), |team| team.0)
            ),
            ItemKind::Project => "this workspace".to_owned(),
        };
        Err(SourceError::Refused {
            message: format!(
                "source {} maps the {kind_key} status {category_key} to the {} {:?}, which {held_by} \
                 does not have; next: run `onetaskgraph sources fields {} --apply` to create it, \
                 or point status_mapping.{category_key}.{kind_key} of this source at a {} \
                 {held_by} has",
                self.name,
                vocabulary_word(kind),
                name.as_str(),
                self.name,
                vocabulary_word(kind),
            ),
        })
    }

    /// The ids of `labels`, each held for every instance of this tracker in this process once
    /// read, and every one not yet held read in one aliased request.
    async fn label_ids(
        &self,
        labels: &[Label],
        kind: WriteKind,
    ) -> Result<Vec<NativeId>, SourceError> {
        let tracker = self.tracker();
        let key = |name: &str| (tracker.clone(), kind, name.to_owned());
        let lookup = |name: &'_ str| match kind {
            WriteKind::Project => Lookup::ProjectLabel(name.to_owned()),
            WriteKind::Task => Lookup::IssueLabel(name.to_owned()),
        };
        let missing: Vec<&str> = {
            let held = shared::labels();
            let mut missing: Vec<&str> = Vec::new();
            for label in labels {
                if !held.contains_key(&key(&label.name)) && !missing.contains(&label.name.as_str())
                {
                    missing.push(label.name.as_str());
                }
            }
            missing
        };
        match missing.as_slice() {
            [] => {}
            [name] => {
                let id = self.one_id(lookup(name)).await?;
                shared::labels().insert(key(name), id);
            }
            names => {
                let lookups: Vec<Lookup> = names.iter().map(|name| lookup(name)).collect();
                let each: Vec<Value> = lookups.iter().map(Lookup::variables).collect();
                let single = lookups[0].query();
                let values = match self.send_aliased(single, &each).await? {
                    batch::Aliased::Answered(values) => values,
                    batch::Aliased::Refused(_, refusal) => return Err(refusal.into_error()),
                };
                for ((name, lookup), value) in names.iter().zip(&lookups).zip(values) {
                    let id = self.only_id(lookup, &json!({ lookup.connection(): value }))?;
                    shared::labels().insert(key(name), id);
                }
            }
        }
        let held = shared::labels();
        Ok(labels
            .iter()
            .filter_map(|label| held.get(&key(&label.name)).cloned())
            .collect())
    }
    fn write_description(
        &self,
        content: Option<&str>,
        metadata: &std::collections::BTreeMap<String, Value>,
        repositories: &[Repository],
        classification: Classification,
        edges: &[DependencyEdge],
        kind: WriteKind,
    ) -> Result<Option<String>, SourceError> {
        Self::long_form(
            content,
            metadata,
            repositories,
            classification,
            self.recorded_ends(edges, kind),
        )
    }

    /// The far ends of `edges` no relation of this workspace can name — another level, or
    /// another source — as the reserved key records them.
    fn recorded_ends(&self, edges: &[DependencyEdge], kind: WriteKind) -> Vec<Value> {
        edges
            .iter()
            .filter(|edge| {
                edge.to.kind
                    != match kind {
                        WriteKind::Task => ItemKind::Task,
                        WriteKind::Project => ItemKind::Project,
                    }
                    || edge.to.designator().is_some()
                    || edge
                        .to
                        .id()
                        .split_once(':')
                        .is_some_and(|(source, _)| source != self.name.as_str())
            })
            .map(|edge| serde_json::to_value(&edge.to).expect("an endpoint renders as JSON"))
            .collect()
    }

    /// Every forward edge `id` holds, relations and recorded far ends alike, walked to
    /// exhaustion.
    async fn forward_edges(&self, id: &NativeId) -> Result<Vec<DependencyEdge>, SourceError> {
        let mut edges = Vec::new();
        let mut cursor = None;
        loop {
            // The plain document even with the cache attached: a write's own read of the edges
            // it replaces fills no entry.
            let page = self
                .dependencies(
                    graphql::ISSUE_DEPENDS_ON,
                    DependencyRoot::Issue,
                    id,
                    Direction::DependsOn,
                    &PageRequest {
                        cursor,
                        limit: MAX_PAGE_SIZE,
                    },
                )
                .await?;
            edges.extend(page.items);
            match page.next {
                Some(next) => cursor = Some(next),
                None => return Ok(edges),
            }
        }
    }

    /// Apply one targeted update to one issue; see [`TaskSource::update_task`].
    ///
    /// **An update naming a status and nothing else reads nothing first:** it is one
    /// `issueUpdate` carrying the `stateId` its category's task name resolves to, whose own
    /// selection answers the task — see [`Self::status_written`]. Writing a category the issue
    /// already reads as therefore sends the same state again, and an issue at a name the
    /// mapping does not name, which reads as `unknown`, moves to the mapped `unknown` name.
    ///
    /// **Any other update reads the issue once**, then sends one `issueUpdate` carrying only
    /// the members that differ from it — `title`, `description` (content and metadata slot
    /// together), `stateId`, `priority` — and, when the named edges differ from the ones the
    /// issue holds, its relations replaced. The read is what the description is merged from:
    /// Linear has no conditional update, so writing the metadata slot without it would
    /// overwrite whatever a person wrote there since. Nothing is sent for a field already
    /// holding the requested value, and nothing at all when nothing differs. `delivers` lands
    /// in the metadata slot under its reserved key, as a copy writes it.
    ///
    /// Either way the task answered is the one the mutation's own selection reports, so its
    /// status is Linear's, and nothing is read after the write.
    /// The `issueUpdate` input that applies `update` to the issue `before` holds, whose raw
    /// description is `description` — empty when nothing differs — and the relations it is to
    /// write after, when it names dependencies that differ. Nothing is sent but the reads of
    /// its forward edges such an update needs.
    async fn compose_update(
        &self,
        update: &TaskUpdate,
        before: Task,
        description: Option<String>,
    ) -> Result<Composed, SourceError> {
        // An issue whose metadata is held in a spelling this source no longer writes has its
        // description sent, as the block, by any update that reads it.
        let superseded = superseded(description.as_deref())?;
        let (visible, held) = metadata_description(description)?;
        let mut slot = held.clone();
        for (key, value) in &update.metadata_set {
            slot.insert(key.as_str().to_owned(), value.clone());
        }
        for key in &update.metadata_remove {
            slot.remove(key.as_str());
        }
        if let Some(delivers) = &update.delivers {
            set_task_list(&mut slot, TaskRef::DELIVERS_KEY, delivers);
        }
        // Recorded exactly as a whole write records it: none for an empty list.
        if let Some(repositories) = &update.repositories {
            if repositories.is_empty() {
                slot.remove(Repository::METADATA_KEY);
            } else {
                slot.insert(Repository::METADATA_KEY.into(), json!(repositories));
            }
        }
        let mut relations = None;
        if let Some(wanted) = &update.depends_on {
            let current = self.forward_edges(&before.id).await?;
            let ends = |edges: &[DependencyEdge]| {
                let mut ends: Vec<(String, String)> = edges
                    .iter()
                    .map(|edge| {
                        (
                            edge.to.id().to_owned(),
                            format!("{:?}{:?}", edge.to.kind, edge.kind),
                        )
                    })
                    .collect();
                ends.sort();
                ends
            };
            if ends(&current) != ends(wanted) {
                let prepared = self.prepare_edges(wanted, WriteKind::Task).await?;
                let recorded = self.recorded_ends(&prepared, WriteKind::Task);
                if recorded.is_empty() {
                    slot.remove(DependencyEdge::RECORDED_KEY);
                } else {
                    slot.insert(DependencyEdge::RECORDED_KEY.into(), Value::Array(recorded));
                }
                relations = Some(prepared);
            }
        }
        let mut input = serde_json::Map::new();
        if let Some(title) = update
            .title
            .as_ref()
            .filter(|title| **title != before.title)
        {
            input.insert("title".into(), json!(title));
        }
        // A content write keeps the task's `## Links` section, re-rendered from the links the
        // slot holds once written.
        let relinked = update
            .content
            .as_deref()
            .map(|content| onetaskgraph_plugin_api::relinked(content, visible.as_deref(), &slot));
        let content = relinked.as_deref().or(visible.as_deref());
        if content != visible.as_deref() || slot != held || superseded {
            let written = Self::described(content, &slot)?;
            // Checked before anything is sent: content ending in what this source reads as
            // its own slot would read back as metadata rather than as the content it was.
            let (reads, read) = metadata_description(written.clone())?;
            if reads.as_deref().unwrap_or_default() != content.unwrap_or_default() || read != slot {
                return Err(SourceError::Refused {
                    message: format!(
                        "this content would read back from source {} as something other than \
                         itself, or ends in what it reads as its own metadata slot; next: change \
                         how the content ends",
                        self.name
                    ),
                });
            }
            input.insert("description".into(), json!(written));
        }
        if let Some(status) = update
            .status
            .as_ref()
            .filter(|status| status.category != before.status.category)
        {
            let (state, _) = self.status_id(status.category, ItemKind::Task).await?;
            input.insert("stateId".into(), json!(state.0));
        }
        if let Some(priority) = update
            .priority
            .filter(|priority| *priority != before.priority)
        {
            input.insert("priority".into(), json!(linear_priority(priority)));
        }
        // Nothing for people the issue already holds; otherwise the one person, or `null`.
        if let Some(people) = update
            .assignees
            .as_deref()
            .filter(|people| *people != before.assignees.as_deref().unwrap_or_default())
        {
            input.insert("assigneeId".into(), self.assignee_id(people).await?);
        }
        Ok(Composed {
            before,
            input,
            relations,
        })
    }

    async fn targeted_update(
        &self,
        id: &NativeId,
        update: &TaskUpdate,
    ) -> Result<Option<TaskUpdateOutcome>, SourceError> {
        if let Some(survivor) = &update.duplicate_of {
            return Box::pin(self.closed_as_duplicate(id, update, survivor)).await;
        }
        self.update_checked(id, update)?;
        if let Some(status) = update.status.as_ref().filter(|_| {
            TaskUpdate {
                status: None,
                ..update.clone()
            }
            .is_empty()
        }) {
            let Some(task) = self.status_written(id, status.category).await? else {
                return Ok(None);
            };
            return Ok(Some(TaskUpdateOutcome {
                delivers_before: task.delivers.clone(),
                written: std::iter::once(UpdatedField::Status).collect(),
                task,
            }));
        }
        let held = if update.status.is_some() && self.held_vocabulary().is_none() {
            self.issue_resolving(id).await?
        } else {
            self.issue_held(id, Read::ForWrite).await?
        };
        let Some((before, description)) = held else {
            return Ok(None);
        };
        let composed = self.compose_update(update, before, description).await?;
        self.send_composed(id, update, composed).await
    }

    /// A duplicate close: Linear's own duplicate relation from `id` to `survivor`, an issue of
    /// this source, then the rest of the update with the `cancelled` it implies — written after
    /// the relation, because Linear moves an issue it marks a duplicate to `Duplicate`, and the
    /// status written after it is what a read then reports. Refused naming both, before any
    /// request, for a survivor of another source or the issue itself.
    async fn closed_as_duplicate(
        &self,
        id: &NativeId,
        update: &TaskUpdate,
        survivor: &TaskRef,
    ) -> Result<Option<TaskUpdateOutcome>, SourceError> {
        let closing = TaskUpdate {
            status: update.effective_status(),
            duplicate_of: None,
            ..update.clone()
        };
        self.update_checked(id, &closing)?;
        update.consistent()?;
        let (source, native) = survivor.parts(self.name.as_str());
        let refused = |why: &str| SourceError::Refused {
            message: format!(
                "{} cannot be closed as a duplicate of {survivor}: {why}; next: name an issue of \
                 source {} as the survivor",
                TaskRef::qualified(&self.name, id),
                self.name
            ),
        };
        if source != self.name.as_str() {
            return Err(refused("it is not an issue of this Linear source"));
        }
        if native == id.0 {
            return Err(refused("an issue cannot be a duplicate of itself"));
        }
        let created = self
            .send(
                graphql::ISSUE_RELATION_CREATE,
                json!({"input":{"issueId":id.0,"relatedIssueId":native,"type":"duplicate"}}),
            )
            .await
            .and_then(|data| {
                mutation_payload(&data, MutationRoot::IssueRelationCreate).map(|_| ())
            });
        // A create Linear refuses or answers unsuccessful is accepted only when the relation it
        // asked for is the one the issue holds — a repeated close — read back rather than
        // inferred from the refusal's words.
        if let Err(error) = created
            && !self.holds_duplicate_relation(id, native).await?
        {
            return Err(error);
        }
        let Some(mut outcome) = Box::pin(self.targeted_update(id, &closing)).await? else {
            return Ok(None);
        };
        outcome.written.insert(UpdatedField::DuplicateOf);
        Ok(Some(outcome))
    }

    /// Whether issue `id` holds Linear's duplicate relation to `survivor`, read across every
    /// page of its own relations.
    async fn holds_duplicate_relation(
        &self,
        id: &NativeId,
        survivor: &str,
    ) -> Result<bool, SourceError> {
        let mut cursor: Option<String> = None;
        loop {
            let data = self
                .send(
                    graphql::ISSUE_DEPENDS_ON,
                    json!({"id":id.0,"first":MAX_PAGE_SIZE,"after":cursor}),
                )
                .await?;
            let relations = data
                .get("issue")
                .and_then(|issue| issue.get("relations"))
                .ok_or_else(|| SourceError::Malformed {
                    message: format!("issue {id} answered no relations"),
                })?;
            let nodes = relations
                .get("nodes")
                .and_then(Value::as_array)
                .ok_or_else(|| SourceError::Malformed {
                    message: "missing relation nodes".into(),
                })?;
            if nodes.iter().any(|node| {
                node.get("type").and_then(Value::as_str) == Some("duplicate")
                    && node.pointer("/relatedIssue/id").and_then(Value::as_str) == Some(survivor)
            }) {
                return Ok(true);
            }
            match page_next(relations)? {
                Some(next) => cursor = Some(next.0),
                None => return Ok(false),
            }
        }
    }

    /// Refuse, before any request, an update that contradicts itself, a `delivers` list naming
    /// what a task cannot deliver, and a category the mapping gives a task no name for — none of
    /// which Linear could answer differently for another issue.
    fn update_checked(&self, id: &NativeId, update: &TaskUpdate) -> Result<(), SourceError> {
        update.consistent()?;
        self.assignees_writable(update.assignees.as_deref())?;
        if let Some(delivers) = &update.delivers {
            TaskRef::listed(
                TaskRef::DELIVERS_KEY,
                id,
                Some(&self.name),
                delivers.clone(),
            )
            .map_err(|message| SourceError::Refused { message })?;
        }
        if let Some(status) = &update.status {
            self.statuses
                .name_for(status.category, ItemKind::Task)
                .map_err(|why| why.refusal(&self.name, status.category, ItemKind::Task))?;
        }
        Ok(())
    }

    /// Send one composed update alone — its `issueUpdate` when anything differs, then the
    /// relations it writes — and answer what `update_task` answers.
    async fn send_composed(
        &self,
        id: &NativeId,
        update: &TaskUpdate,
        composed: Composed,
    ) -> Result<Option<TaskUpdateOutcome>, SourceError> {
        let Composed {
            before,
            input,
            relations,
        } = composed;
        let carries_state = input.contains_key("stateId");
        let task = if input.is_empty() {
            before.clone()
        } else {
            let answered = self
                .send(
                    graphql::ISSUE_UPDATE_READ,
                    json!({"id":before.id.0,"input":Value::Object(input)}),
                )
                .await
                .and_then(|data| self.updated_issue(&data, &before.id));
            match answered {
                Ok(Some(task)) => {
                    self.assigned_as(id, update.assignees.as_deref(), &task)?;
                    task
                }
                Ok(None) => {
                    return Err(SourceError::Malformed {
                        message: format!("task {id} was updated and then answered as no issue"),
                    });
                }
                Err(error) => {
                    if carries_state {
                        self.forget_vocabulary();
                    }
                    return Err(error);
                }
            }
        };
        if let Some(prepared) = &relations {
            self.write_relations(&before.id, prepared, WriteKind::Task, HeldRelations::Unread)
                .await?;
        }
        let mut written = update.changed(&before, &task);
        if relations.is_some() {
            written.insert(UpdatedField::DependsOn);
        }
        Ok(Some(TaskUpdateOutcome {
            task,
            written,
            delivers_before: before.delivers,
        }))
    }

    /// Set one issue's state to the one `category`'s task name resolves to, in one
    /// `issueUpdate` whose selection answers the task as Linear now holds it — or `None` when
    /// Linear holds no such issue, which it says by refusing the mutation as naming nothing.
    ///
    /// No read before it, so this is the whole of a status write's cost once the resolution is
    /// held: one request — for a source scoped to one project as well. A status write goes to
    /// the issue it names wherever that issue is filed, because the item is named outright and
    /// the scope governs what this source reads, lists and creates, not where a status it is
    /// asked to set may land.
    async fn status_written(
        &self,
        id: &NativeId,
        category: StatusCategory,
    ) -> Result<Option<Task>, SourceError> {
        let (state, _) = self.status_id(category, ItemKind::Task).await?;
        let target = id.clone();
        // `stateId` alone, so nothing else about the issue can move: Linear's
        // `IssueUpdateInput` makes every member optional and leaves an absent one as it was.
        let answered = self
            .send_to_held(
                graphql::ISSUE_UPDATE_READ,
                json!({"id":target.0,"input":{"stateId":state.0}}),
            )
            .await;
        match answered {
            Ok(Some(data)) => self.updated_issue(&data, &target),
            Ok(None) => Ok(None),
            Err(error) => {
                self.forget_vocabulary();
                Err(error)
            }
        }
    }

    /// The task an `issueUpdate` sent as [`graphql::ISSUE_UPDATE_READ`] answered with — `None`
    /// for an issue in the trash, on the terms a read by id answers — refusing an answer about
    /// another issue than the one asked for.
    ///
    /// Not narrowed to this source's scope: the issue was named outright and has been written,
    /// so it is answered wherever it is filed.
    ///
    /// `asked` may be the backend id or the identifier (`ENG-1`), because Linear takes either.
    fn updated_issue(&self, data: &Value, asked: &NativeId) -> Result<Option<Task>, SourceError> {
        // A write of the issue lets go of what an earlier one answered.
        self.take_written(MetadataRecord::Task, asked);
        let issue = mutation_payload(data, MutationRoot::IssueUpdate)?
            .get("issue")
            .filter(|issue| !issue.is_null())
            .ok_or_else(|| SourceError::Malformed {
                message: "missing issueUpdate.issue".into(),
            })?;
        if optional_str(issue, "identifier")? != Some(asked.0.as_str()) {
            written_is(issue, asked)?;
        }
        self.remember_context(asked, issue);
        let task = optional(&json!({ "issue": issue }), "issue", |v| {
            map_task(
                v,
                &self.name,
                &self.statuses,
                self.spelling(),
                self.assignees,
            )
        })?;
        if let Some(task) = &task {
            self.answered().insert(
                (MetadataRecord::Task, asked.clone()),
                Answered {
                    version: task.version.clone(),
                    task: Some(task.clone()),
                },
            );
        }
        Ok(task)
    }

    /// The one long-form field a Linear item has, with this source's own slot at the end.
    ///
    /// Shared by every kind this source writes rather than reimplemented per kind: a
    /// document keeps caller metadata in exactly the slot an issue and a project do, which
    /// is what lets the same read side take it back out.
    fn long_form(
        content: Option<&str>,
        metadata: &std::collections::BTreeMap<String, Value>,
        repositories: &[Repository],
        classification: Classification,
        recorded: Vec<Value>,
    ) -> Result<Option<String>, SourceError> {
        let mut metadata = metadata.clone();
        classification.record(&mut metadata);
        if repositories.is_empty() {
            metadata.remove(Repository::METADATA_KEY);
        } else {
            metadata.insert(Repository::METADATA_KEY.into(), json!(repositories));
        }
        if recorded.is_empty() {
            metadata.remove(DependencyEdge::RECORDED_KEY);
        } else {
            metadata.insert(DependencyEdge::RECORDED_KEY.into(), Value::Array(recorded));
        }
        Self::described(content, &metadata)
    }

    /// The long-form field holding `content` and a slot of exactly `metadata`, in the one
    /// encoding [`long_form`](Self::long_form) writes: the content alone when there is no
    /// metadata, and otherwise the slot after one blank line.
    fn described(
        content: Option<&str>,
        metadata: &std::collections::BTreeMap<String, Value>,
    ) -> Result<Option<String>, SourceError> {
        let visible = content.unwrap_or_default();
        if metadata.is_empty() {
            return Ok((!visible.is_empty()).then(|| visible.to_owned()));
        }
        // Content leaving a code fence open would hold the block as its code: the item would read
        // back with no metadata and show the JSON to every reader, so nothing is sent.
        if slot::leaves_fence_open(visible) {
            return Err(open_fence_refusal());
        }
        let slot = slot::slot_text(metadata)?;
        Ok(Some(if visible.is_empty() {
            slot
        } else {
            format!("{visible}\n\n{slot}")
        }))
    }
    /// What this source says when asked for a project edge carrying no ordering.
    ///
    /// Linear's project relations have exactly one type and it is an ordering. Asked on
    /// 2026-09-04 to create one typed `related` — and separately `blocks` and `dependsOn`
    /// — the real API refused each with `Argument Validation Error` and
    /// `constraints: {"isEnum": "type must be one of the following values: dependency"}`.
    /// That is Linear's own enumeration of the field, from the validator behind GraphQL
    /// where introspection cannot reach it, and it has one member. An issue relation is a
    /// different relation with a different set, which does include `related`, so this
    /// reaches projects alone.
    fn unordered_project_relation(&self, near: &NativeId, far: &str) -> SourceError {
        SourceError::Refused {
            message: format!(
                "source {} cannot carry an unordered dependency between projects, because \
                 Linear types every project relation `dependency` and that is an ordering; \
                 record {near} to {far} as a dependency, or between tasks",
                self.name,
                near = near.0,
            ),
        }
    }
    /// The one edge [`Self::unordered_project_relation`] refuses, if there is one here.
    fn unordered_project_edge(edges: &[DependencyEdge]) -> Option<&DependencyEdge> {
        edges
            .iter()
            .find(|edge| edge.to.kind == ItemKind::Project && edge.kind == DependencyKind::Related)
    }
    /// Set the relations `near` holds of `kind` to exactly `edges`. Matching issue relations
    /// are retained; obsolete relations are deleted and missing ones created.
    ///
    /// `held` is what is already known of the ones it holds: none, for an item the write this
    /// follows created; the first page of them, for one a rewrite's own answer reported; and
    /// otherwise nothing, so they are read. Only a page that says there are more is followed.
    async fn write_relations(
        &self,
        near: &NativeId,
        edges: &[DependencyEdge],
        kind: WriteKind,
        held: HeldRelations<'_>,
    ) -> Result<(), SourceError> {
        let wanted: std::collections::BTreeSet<_> = edges
            .iter()
            .filter(|_| matches!(kind, WriteKind::Task))
            .filter_map(|edge| {
                self.relation_target(edge, kind)
                    .map(|far| (far.to_owned(), issue_relation_type(edge.kind).to_owned()))
            })
            .collect();
        let mut kept = std::collections::BTreeSet::new();
        let mut cursor: Option<Cursor> = None;
        // Held to `write_teams` and `write_items`, the deletes wait until every page is read, so
        // the whole difference is held before any of it is sent: a write the scope refuses part
        // of sends none of it. With neither set, each is sent as it is found, as it always was.
        let scoped = self.scoped();
        let mut held_deletes: Vec<(&str, MutationRoot, String)> = Vec::new();
        // A created issue holds no relation to reconcile, so its creates may wait for the
        // copy's `finish_writes` and go with every other's in one request.
        let deferred = matches!(held, HeldRelations::None)
            && matches!(kind, WriteKind::Task)
            && self.deferring.load(std::sync::atomic::Ordering::SeqCst);
        // The `related` relations mirroring a link the item holds, which no dependency write
        // takes away: read off the long form beside the relations wherever it was read.
        let mut mirrors = std::collections::BTreeSet::new();
        let mut answered = match held {
            HeldRelations::None => None,
            HeldRelations::Page(issue) => {
                mirrors = self.mirrored_in(issue.get("description").and_then(Value::as_str))?;
                Some(issue["relations"].clone())
            }
            HeldRelations::Unread => Some(Value::Null),
        };
        while let Some(page) = answered.take() {
            let relations = if page.is_null() {
                let data = self
                    .send(
                        // The plain documents even with the cache attached: this read neither fills
                        // an entry nor pins a read, so the token's parts would only add complexity.
                        if matches!(kind, WriteKind::Project) {
                            PROJECT_RELATIONS
                        } else {
                            ISSUE_RELATIONS
                        },
                        json!({"id":near.0,"first":MAX_PAGE_SIZE,"after":cursor.as_ref().map(|cursor|&cursor.0)}),
                    )
                    .await?;
                let root = data
                    .get(if matches!(kind, WriteKind::Project) {
                        "project"
                    } else {
                        "issue"
                    })
                    .ok_or_else(|| SourceError::Malformed {
                        message: "missing relation item".into(),
                    })?;
                if matches!(kind, WriteKind::Task) {
                    mirrors
                        .extend(self.mirrored_in(root.get("description").and_then(Value::as_str))?);
                }
                root.get("relations")
                    .cloned()
                    .ok_or_else(|| SourceError::Malformed {
                        message: "missing relations".into(),
                    })?
            } else {
                page
            };
            for relation in relations
                .get("nodes")
                .and_then(Value::as_array)
                .ok_or_else(|| SourceError::Malformed {
                    message: "missing relations.nodes".into(),
                })?
            {
                let id = backend_id(relation, "id")?;
                if !mirrors.is_empty()
                    && str_at(relation, "type")? == relations::MIRRORED
                    && backend_id(&relation["relatedIssue"], "id")
                        .is_ok_and(|far| mirrors.contains(far))
                {
                    continue;
                }
                if !wanted.is_empty() {
                    let far = backend_id(&relation["relatedIssue"], "id")?;
                    let relation_type = str_at(relation, "type")?;
                    let key = (far.to_owned(), relation_type.to_owned());
                    if wanted.contains(&key) {
                        kept.insert(key);
                        continue;
                    }
                }
                let (query, mutation) = if matches!(kind, WriteKind::Project) {
                    (
                        graphql::PROJECT_RELATION_DELETE,
                        MutationRoot::ProjectRelationDelete,
                    )
                } else {
                    (
                        graphql::ISSUE_RELATION_DELETE,
                        MutationRoot::IssueRelationDelete,
                    )
                };
                if scoped {
                    held_deletes.push((query, mutation, id.to_owned()));
                    continue;
                }
                let deleted = self.send(query, json!({"id":id})).await?;
                mutation_payload(&deleted, mutation)?;
                self.unknown_version(near);
            }
            if let Some(next) = page_next(&relations)? {
                cursor = Some(next);
                answered = Some(Value::Null);
            }
        }
        if scoped {
            let created: Vec<&str> = edges
                .iter()
                .filter_map(|edge| {
                    let far = self.relation_target(edge, kind)?;
                    let key = (far.to_owned(), issue_relation_type(edge.kind).to_owned());
                    (!(matches!(kind, WriteKind::Task) && kept.contains(&key))).then_some(far)
                })
                .collect();
            let deleted: Vec<&str> = held_deletes.iter().map(|(_, _, id)| id.as_str()).collect();
            self.hold_relation_writes(
                matches!(kind, WriteKind::Project),
                &near.0,
                &deleted,
                &created,
            )
            .await?;
            for (query, mutation, id) in held_deletes {
                let deleted = self.send(query, json!({"id":id})).await?;
                mutation_payload(&deleted, mutation)?;
                self.unknown_version(near);
            }
        }
        // Linear requires an anchor at each end of a project relation and validates both
        // against an enum GraphQL cannot see: `ProjectRelationCreateInput` declares them
        // `String!` and enumerates nothing, and the field descriptions read as a choice
        // between the project and a milestone, which is not what they are. Linear's own
        // refusal enumerates them — sent `project` in both, it answered `anchorType must
        // be one of the following values: start, end, milestone` — and `milestone` needs
        // an id this source never sends, so the two whole-project anchors are the whole of
        // what it can send.
        //
        // **Which of them goes where carries the direction, and the two id slots do not.**
        // Linear stores whatever pair it is given and reads a backwards dependency as
        // readily as the right one, so acceptance settles nothing; what does is Linear's
        // own reading of a stored relation, published as the computed `ProjectFilter`
        // members `hasBlockingRelations` ("projects which are blocking") and
        // `hasBlockedByRelations` ("projects which are blocked"). Three relations between
        // two scratch projects, read back through them on 2026-09-04:
        //
        // | `projectId` | `anchorType` | `relatedProjectId` | `relatedAnchorType` | blocked | blocking |
        // | ----------- | ------------ | ------------------ | ------------------- | ------- | -------- |
        // | A           | `start`      | B                  | `end`               | A       | B        |
        // | A           | `end`        | B                  | `start`             | B       | A        |
        // | B           | `end`        | A                  | `start`             | A       | B        |
        //
        // Rows one and three exchange the ids and the anchors together and read alike;
        // rows one and two exchange only the anchors and the reading flips. So the project
        // anchored `start` is the one that waits, whichever slot it sits in, and row one is
        // what this source sends — `near`, the item that depends, in `projectId`. Linear's
        // own callers put the blocker there instead, so copying their `end`/`start` pair
        // across by position would state every dependency backwards in the workspace, and
        // nothing would refuse it.
        const NEAR_ANCHOR: &str = "start";
        const FAR_ANCHOR: &str = "end";
        for edge in edges {
            let Some(far) = self.relation_target(edge, kind) else {
                continue;
            };
            if matches!(kind, WriteKind::Task)
                && kept.contains(&(far.to_owned(), issue_relation_type(edge.kind).to_owned()))
            {
                continue;
            }
            // A project relation is not spelled the way an issue relation is, and this is
            // the whole of what a project's `type` may say.
            //
            // `blocks` there is what the live journey's project write was refused for
            // once the two anchors above stopped being missing: Linear answered HTTP 200
            // with `Argument Validation Error`, the message class its input validator
            // raises for a value outside an accepted set, having already accepted every
            // field of the same input by name — which is what tells that refusal apart
            // from the missing-field one before it, and what says the anchors were not the
            // cause.
            //
            // Which field, and what it takes, was measured against the real API on
            // 2026-09-04 rather than inferred. Each of `blocks`, `dependsOn`, `related`
            // and `DEPENDENCY` was refused with `property: "type"` and
            // `constraints: {"isEnum": "type must be one of the following values:
            // dependency"}`; `dependency` was accepted. That enumeration, like the
            // anchors' above, reaches this source through the validator's `extensions`;
            // see `GqlError::said`.
            //
            // A `Related` project edge is refused at the top of this function by that same
            // enumeration: it has one member and it is an ordering. An issue relation is a
            // different relation with a different set, which does include `related`.
            let relation_type = match (kind, edge.kind) {
                (WriteKind::Project, DependencyKind::Blocks) => "dependency",
                (WriteKind::Task, dependency) => issue_relation_type(dependency),
                // Unreachable past `write_project`'s guard, and an error rather than a
                // skip so it stays that way: an edge dropped here would be a copy
                // reporting success for a dependency the destination does not hold.
                (WriteKind::Project, DependencyKind::Related) => {
                    return Err(self.unordered_project_relation(near, edge.to.id()));
                }
            };
            let (query, input) = if matches!(kind, WriteKind::Project) {
                (
                    graphql::PROJECT_RELATION_CREATE,
                    json!({"projectId":near.0,"relatedProjectId":far,"type":relation_type,"anchorType":NEAR_ANCHOR,"relatedAnchorType":FAR_ANCHOR}),
                )
            } else {
                (
                    graphql::ISSUE_RELATION_CREATE,
                    json!({"issueId":near.0,"relatedIssueId":far,"type":relation_type}),
                )
            };
            if deferred {
                self.deferred_relations
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push((near.clone(), json!({"input": input})));
                continue;
            }
            let data = self.send(query, json!({"input":input})).await?;
            self.unknown_version(near);
            let mutation = if matches!(kind, WriteKind::Project) {
                MutationRoot::ProjectRelationCreate
            } else {
                MutationRoot::IssueRelationCreate
            };
            let payload = mutation_payload(&data, mutation)?;
            let relation = payload
                .get(if matches!(kind, WriteKind::Project) {
                    "projectRelation"
                } else {
                    "issueRelation"
                })
                .ok_or_else(|| SourceError::Malformed {
                    message: format!("missing {} relation", mutation.as_str()),
                })?;
            backend_id(relation, "id")?;
        }
        Ok(())
    }

    /// A native endpoint a Linear relation can hold, with this source's qualifier removed.
    fn relation_target<'a>(&self, edge: &'a DependencyEdge, kind: WriteKind) -> Option<&'a str> {
        let expected = match kind {
            WriteKind::Task => ItemKind::Task,
            WriteKind::Project => ItemKind::Project,
        };
        if edge.to.kind != expected || edge.to.designator().is_some() {
            return None;
        }
        match edge.to.id().split_once(':') {
            Some((source, native)) if source == self.name.as_str() => Some(native),
            Some(_) => None,
            None => Some(edge.to.id()),
        }
    }

    async fn prepare_edges(
        &self,
        edges: &[DependencyEdge],
        kind: WriteKind,
    ) -> Result<Vec<DependencyEdge>, SourceError> {
        let mut prepared = Vec::with_capacity(edges.len());
        for edge in edges {
            let mut edge = edge.clone();
            if edge.to.kind
                == match kind {
                    WriteKind::Task => ItemKind::Task,
                    WriteKind::Project => ItemKind::Project,
                }
                && edge
                    .to
                    .id()
                    .split_once(':')
                    .is_some_and(|(source, _)| source != self.name.as_str())
            {
                // Narrowed to what this source holds — its team, and its project when it is
                // scoped to one — and, for an issue, to the ones whose description carries
                // the far end as its origin: a copy of the far end is an item of this source,
                // and an item of another team or project carrying the same origin is not one
                // this source could relate. The origin is confirmed over the parsed slot below.
                let filter = match kind {
                    WriteKind::Project => Self::narrowed(self.project_scope()),
                    WriteKind::Task => {
                        let mut parts = self.issue_scope();
                        parts.extend(slot_phrase(edge.to.id()));
                        Self::narrowed(parts)
                    }
                };
                let mut cursor: Option<Cursor> = None;
                loop {
                    // The plain document even with the cache attached: this scan neither fills
                    // an entry nor pins a read, so the relations page would only add complexity.
                    let data = self.send(if matches!(kind, WriteKind::Project) { PROJECTS } else { ISSUES }, json!({"first":MAX_PAGE_SIZE,"after":cursor.as_ref().map(|cursor|&cursor.0),"filter":filter})).await?;
                    let (items, next) = if matches!(kind, WriteKind::Project) {
                        let page = connection(&data, "projects", |v| {
                            map_project(v, &self.statuses, self.spelling())
                        })?;
                        (
                            page.items
                                .into_iter()
                                .map(|item| (item.id, item.metadata))
                                .collect::<Vec<_>>(),
                            page.next,
                        )
                    } else {
                        let page = connection(&data, "issues", |v| {
                            map_task(
                                v,
                                &self.name,
                                &self.statuses,
                                self.spelling(),
                                self.assignees,
                            )
                        })?;
                        (
                            page.items
                                .into_iter()
                                .map(|item| (item.id, item.metadata))
                                .collect::<Vec<_>>(),
                            page.next,
                        )
                    };
                    if let Some((id, _)) = items.into_iter().find(|(_, metadata)| {
                        metadata.get("onetaskgraph.origin").and_then(Value::as_str)
                            == Some(edge.to.id())
                    }) {
                        edge.to = DependencyEndpoint::from_native(id, edge.to.kind);
                        break;
                    }
                    let Some(next) = next else { break };
                    cursor = Some(next);
                }
            }
            prepared.push(edge);
        }
        Ok(prepared)
    }
}

/// Why a Linear task's token does not vouch for its comments while no cache is attached.
const COMMENTS_UNATTACHED: &str = "a linear issue's updatedAt moved for none of a comment added, \
     edited or deleted (0 of 3 in spike-linear-coverage), so its token vouches for its comments \
     only once the cache attaches the comments page its comments part is read from";

/// Why a Linear task's token does not vouch for its forward edges while no cache is attached.
const EDGES_UNATTACHED: &str = "a linear issue's relations moved no part of its token \
     (spike-linear-coverage) until the cache attaches the relations page its token is read from";

/// Why a Linear task's token does not vouch for its reverse edges while no cache is attached.
const REVERSE_EDGES_UNATTACHED: &str = "a relation another linear issue records with this one \
     moves no part of this issue's token until the cache attaches the inverse relations page its \
     inverse part is read from";

/// Why a Linear project's token does not vouch for its reverse edges while no cache is attached.
const PROJECT_REVERSE_EDGES_UNATTACHED: &str = "a linear project's updatedAt moved for 0 of 2 \
     relation changes another project made with it (spike-linear-coverage), so its token vouches \
     for its reverse edges only once the cache attaches the inverse relations page its inverse \
     part is read from";

/// Why a Linear project's token does not vouch for its forward edges while no cache is attached.
const PROJECT_EDGES_UNATTACHED: &str = "a linear project's updatedAt moved for 0 of 2 relation \
     changes (spike-linear-coverage), so its token vouches for its forward edges only once the \
     cache attaches the relations page its relations part is read from";

/// Why a Linear document's token does not vouch for its assets.
const DOCUMENT_ASSETS_UNCOVERED: &str =
    "linear's asset reads send no request, so there is nothing for a cache to save";

/// What `write_or_queue` did with one task write.
pub(crate) enum Landed {
    /// It was written, and the issue is held under this id.
    At(NativeId),
    /// It was composed and queued for the `write_tasks` gathering it; nothing was sent.
    Queued,
}

impl LinearSource {
    /// [`TaskSource::write_task`], or — while `write_tasks` gathers creates — the create
    /// composed and queued for it.
    pub(crate) async fn write_or_queue(
        &self,
        write: &ItemWrite<Task>,
    ) -> Result<Landed, SourceError> {
        // Before anything is read or written, because nothing Linear could answer changes
        // either: neither list may name the task itself or name one task twice, a category
        // this source has disabled is refused in the words a status write is refused with,
        // and a project other than the one this source is scoped to is refused naming both.
        let near = write.target.as_ref().unwrap_or(&write.item.id);
        for (key, entries) in [
            (TaskRef::DELIVERS_KEY, &write.item.delivers),
            (TaskRef::DELIVERED_BY_KEY, &write.item.delivered_by),
        ] {
            TaskRef::listed(key, near, Some(&self.name), entries.clone())
                .map_err(|message| SourceError::Refused { message })?;
        }
        let project = self.filed_in(write.item.project.as_ref(), "task")?;
        // An assignee on a source that has not opted in, or more than one, before any request.
        let assignees = write.item.assignees.as_deref();
        self.assignees_writable(assignees)?;
        // The status is resolved before anything else is sent: a category the mapping gives a
        // task no name for is refused before any request, and a name the team lacks before any
        // mutation. The mapping decides alone; the status's own name plays no part.
        let (state, _) = self
            .status_id(write.item.status.category, ItemKind::Task)
            .await?;
        let edges = self
            .prepare_edges(&write.depends_on, WriteKind::Task)
            .await?;
        let team = self.team_id().await?;
        let labels = self.label_ids(&write.item.labels, WriteKind::Task).await?;
        // The typed lists are what land, whatever the caller's own metadata held under their
        // keys: a key of either name travelling beside the field would be a second answer to
        // the same question, and the field is the one the contract names.
        let mut metadata = write.item.metadata.clone();
        // A create's key is the issue's own id here, and stays in its slot as every source keeps
        // it, so a later copy reads the issue as the one it wrote.
        let create_id = self.create_id(MetadataRecord::Task, &metadata, write.target.as_ref())?;
        set_task_list(&mut metadata, TaskRef::DELIVERS_KEY, &write.item.delivers);
        set_task_list(
            &mut metadata,
            TaskRef::DELIVERED_BY_KEY,
            &write.item.delivered_by,
        );
        // A linked task keeps its `## Links` section, each line rendered from its links: the
        // write holds no stored description to keep the other ends' titles from, and reading
        // one would cost every write a request.
        let content = write
            .item
            .content
            .as_deref()
            .map(|content| onetaskgraph_plugin_api::relinked(content, None, &metadata));
        let description = self.write_description(
            content.as_deref(),
            &metadata,
            &write.item.repositories,
            write.item.classification,
            &edges,
            WriteKind::Task,
        )?;
        // `priority` on a create and on an update alike, `0` included: an update that left
        // it out would keep whatever the destination held, so a copy moving an issue back to
        // no priority would report success for a priority the destination still carries.
        let mut input = json!({"title":write.item.title,"description":description,"stateId":state,"priority":linear_priority(write.item.priority),"labelIds":labels,"projectId":project});
        // The people the write names replace the issue's assignee, in this same input; a write
        // naming none leaves it as it is. A create of an unassigned task leaves the member out
        // when it is sent — see `create_input` — so Linear applies its own default.
        if let Some(people) = assignees {
            input["assigneeId"] = self.assignee_id(people).await?;
        }
        // A plan's sub-issue is created under its plan issue and stays there.
        if let Some(parent) = plans::placed().and_then(|placed| placed.parent) {
            input["parentId"] = Value::String(parent);
        }
        // The write a copy makes of an issue it has just created together with others, saying
        // exactly what that create wrote and naming no edge, writes nothing: what Linear answered
        // the create stands as this write's answer.
        if let Some(id) = &write.target
            && edges.is_empty()
            && self.just_created_as(id, &input)?
        {
            return Ok(Landed::At(id.clone()));
        }
        let sent_input = input.clone();
        if write.target.is_none()
            && self
                .deferring_creates
                .load(std::sync::atomic::Ordering::SeqCst)
        {
            self.create_queued(write, input, team, &create_id, edges)?;
            return Ok(Landed::Queued);
        }
        let (query, variables, root) = match &write.target {
            // Its relations read back in the same request, so a rewrite needs no read of them.
            Some(id) => (
                graphql::ISSUE_REWRITE,
                json!({"id":id.0,"input":input,"first":MAX_PAGE_SIZE}),
                MutationRoot::IssueUpdate,
            ),
            None => (
                graphql::ISSUE_CREATE,
                {
                    let mut input = assignees::create_input(input);
                    input["teamId"] = Value::String(team.0);
                    json!({"input":input})
                },
                MutationRoot::IssueCreate,
            ),
        };
        let (data, sent) = match self
            .send_write(MetadataRecord::Task, query, variables, &create_id)
            .await
        {
            Ok(Written::Answered { data, sent }) => (data, sent),
            // An earlier attempt's issue, or a concurrent one's: this create's, brought in step
            // with what this create would have written by a compared update of only the fields
            // that differ — so what a person did to it since, a metadata key they added among
            // them, is kept.
            Ok(Written::Held(held)) => {
                self.bring_in_step(
                    &held,
                    write,
                    &state,
                    &labels,
                    description.as_deref(),
                    &edges,
                )
                .await?;
                // The write a copy makes of it next, saying what this create did, is the one
                // this compared update already made, and writes nothing more.
                self.created_inputs
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(held.clone(), sent_input);
                return Ok(Landed::At(held));
            }
            Err(error) => {
                self.forget_vocabulary();
                return Err(error);
            }
        };
        let issue =
            mutation_payload(&data, root)?
                .get("issue")
                .ok_or_else(|| SourceError::Malformed {
                    message: format!("missing {}.issue", root.as_str()),
                })?;
        let id = created_as(
            NativeId(backend_id(issue, "id")?.into()),
            sent.as_ref(),
            "issue",
        )?;
        if self.assignees {
            self.answered_as(
                &id,
                assignees::asked(assignees, write.target.is_none()),
                &assignees::read(issue)?,
            )?;
        }
        self.hold_stored(MetadataRecord::Task, &id, issue)?;
        let held = held_relations(write.target.as_ref(), issue)?;
        self.write_relations(&id, &edges, WriteKind::Task, held)
            .await?;
        Ok(Landed::At(id))
    }
}

#[async_trait::async_trait]
impl TaskSource for LinearSource {
    /// The records of this source `candidates` name, in one [`graphql::ADDRESSED`] request per
    /// [`ADDRESSED_BATCH`] of each kind: an issue URL — the API's
    /// `https://linear.app/<org>/issue/<KEY-n>` and the app's, which adds `/<title-slug>` — by
    /// its identifier; a project's or a document's URL by the slug id that ends its name; and a
    /// native id, as an issue's, a project's and a document's backend `id` alike. Each connection
    /// is narrowed to what this source holds, so a record of another team or project answers
    /// nothing. A candidate that is none of these
    /// sends nothing, and no listing is ever walked.
    async fn addressed_records(
        &self,
        candidates: &[onetaskgraph_plugin_api::Address],
    ) -> Result<Vec<onetaskgraph_plugin_api::AddressedRecord>, SourceError> {
        let named = Addressed::of(candidates);
        let mut found = Vec::new();
        for batch in named.batches() {
            let answer = self
                .send(
                    graphql::ADDRESSED,
                    json!({
                        "issues": self.addressed_issues(&batch.issues),
                        "projects": self.addressed_projects(&batch.project_slugs, &batch.project_ids),
                        "documents": self.addressed_documents(&batch.document_slugs, &batch.document_ids),
                    }),
                )
                .await?;
            for (root, long, kind) in [
                ("issues", "description", MetadataRecord::Task),
                ("projects", "content", MetadataRecord::Project),
                ("documents", "content", MetadataRecord::Document),
            ] {
                let nodes = answer
                    .get(root)
                    .and_then(|connection| connection.get("nodes"))
                    .and_then(Value::as_array)
                    .ok_or_else(|| SourceError::Malformed {
                        message: format!("Linear answered the addressed records with no {root}"),
                    })?;
                if nodes.len() > ADDRESSED_BATCH {
                    return Err(SourceError::Malformed {
                        message: format!(
                            "Linear answered {} {root} for a lookup of at most {ADDRESSED_BATCH}",
                            nodes.len()
                        ),
                    });
                }
                for node in nodes {
                    let url = optional_string(node, "url")?;
                    let (_, metadata) = metadata_description(optional_string(node, long)?)?;
                    found.push(onetaskgraph_plugin_api::AddressedRecord::reported(
                        kind,
                        NativeId(backend_id(node, "id")?.to_owned()),
                        web_address(url.as_deref()).as_ref(),
                        url.as_deref(),
                        &metadata,
                    ));
                }
            }
        }
        Ok(found)
    }
    /// Linear names no `user` for a comment an integration or a bot made, and names one for
    /// every comment a person made: so a comment with an author is a person's, and one with
    /// none a bot's.
    fn comment_author_kind(
        &self,
        comment: &onetaskgraph_plugin_api::Comment,
    ) -> onetaskgraph_plugin_api::AuthorKind {
        if comment.author.is_some() {
            onetaskgraph_plugin_api::AuthorKind::Person
        } else {
            onetaskgraph_plugin_api::AuthorKind::Bot
        }
    }
    /// Linear's filtered reads lag its writes by seconds, so a read of the comments made since
    /// an instant sets its watermark back by [`COMMENT_FILTER_LAG`].
    fn comment_consistency_window(&self) -> std::time::Duration {
        COMMENT_FILTER_LAG
    }
    fn kind(&self) -> &'static str {
        KIND
    }
    /// A task's fields always, and its comments and forward edges once the cache is attached.
    /// §4.13d of `docs/plugin-protocol.md` states each with what `spike-linear-coverage`
    /// measured.
    fn version_coverage(&self) -> onetaskgraph_plugin_api::VersionCoverage {
        onetaskgraph_plugin_api::VersionCoverage {
            fields: onetaskgraph_plugin_api::Coverage::Covered,
            comments: self.attached_coverage(COMMENTS_UNATTACHED),
            forward_edges: self.attached_coverage(EDGES_UNATTACHED),
        }
    }
    /// A project's fields always, and its forward edges once the cache is attached.
    fn project_version_coverage(&self) -> onetaskgraph_plugin_api::ProjectVersionCoverage {
        onetaskgraph_plugin_api::ProjectVersionCoverage {
            fields: onetaskgraph_plugin_api::Coverage::Covered,
            forward_edges: self.attached_coverage(PROJECT_EDGES_UNATTACHED),
        }
    }
    /// A task's and a project's reverse edges once the cache is attached: the token then carries
    /// the digest of its first page of inverse relations, which moves for every relation another
    /// item adds or removes with it.
    fn reverse_edges_coverage(&self, kind: ItemKind) -> onetaskgraph_plugin_api::Coverage {
        self.attached_coverage(match kind {
            ItemKind::Task => REVERSE_EDGES_UNATTACHED,
            ItemKind::Project => PROJECT_REVERSE_EDGES_UNATTACHED,
        })
    }
    /// A document's fields; never its asset manifest.
    fn document_version_coverage(&self) -> onetaskgraph_plugin_api::DocumentVersionCoverage {
        onetaskgraph_plugin_api::DocumentVersionCoverage {
            fields: onetaskgraph_plugin_api::Coverage::Covered,
            assets: onetaskgraph_plugin_api::Coverage::Uncovered {
                reason: DOCUMENT_ASSETS_UNCOVERED.to_owned(),
            },
        }
    }
    fn order_versions(&self, a: &str, b: &str) -> Option<std::cmp::Ordering> {
        change_token::order(a, b)
    }
    /// From here on, every issue read carries its first page of comments, relations and inverse
    /// relations, every project read its first page of relations, and a dependency read the
    /// token's other parts — see [`graphql::ISSUES_CACHED`] and the documents beside it
    /// — so a task's token covers its comments and its edges both ways, and a project's its
    /// forward edges.
    fn attach_cache(&self) {
        if self.issue_plans() {
            return;
        }
        self.attached
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
    fn forward_edges_version(&self, id: &NativeId) -> Option<String> {
        self.edges_version(ItemKind::Task, id, Direction::DependsOn)
    }
    fn edges_version(&self, kind: ItemKind, id: &NativeId, direction: Direction) -> Option<String> {
        let root = match kind {
            ItemKind::Task => DependencyRoot::Issue,
            ItemKind::Project => DependencyRoot::Project,
        };
        self.edges_versions()
            .get(&(root, direction, id.clone()))
            .cloned()
    }
    /// `false` exactly when this source's `new_projects` is `reuse`: every task written with
    /// no project is filed in the configured `project`, and no other project is written.
    fn creates_projects(&self) -> bool {
        self.scope.is_none()
    }
    // Any file is stored as an image is: beside the record, or uploaded and linked.
    fn stores_file_assets(&self) -> bool {
        true
    }
    // Measured by the live lane's `a titled link` probe (`tests/live.rs`).
    fn drops_link_titles(&self) -> bool {
        true
    }
    /// A plan held as an issue can be any issue, so `--into` adopts one; a plan held as a
    /// Linear project cannot.
    fn adopts_into(&self) -> bool {
        self.issue_plans()
    }
    /// Under `plans: issue` a document is an issue, titled through the template it records; under
    /// the default it is a Linear document, and the entry is ordinary metadata.
    fn titles_documents(&self) -> bool {
        self.issue_plans()
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            projects: Support::Native,
            documents: Support::Native,
            comments: Support::Native,
            assets: Support::Native,
            priority: Support::Native,
            filter_by_priority: Support::Native,
            filter_by_comment_activity: Support::Native,
            filter_by_metadata: Support::Native,
            filter_by_origin: Support::Native,
            reconcile_status: Support::Unsupported,
            complete_by_issue: Support::Unsupported,
            orphan_tasks: Support::Native,
            filter_by_label: Support::Native,
            filter_by_status: Support::Native,
            search_title: Support::Native,
            search_content: Support::Native,
            task_dependencies: DependencySupport::BothDirections,
            project_dependencies: DependencySupport::BothDirections,
            max_page_size: MAX_PAGE_SIZE,
            assignees: if self.assignees {
                Support::Native
            } else {
                Support::Unsupported
            },
        }
    }
    fn writes(&self) -> WriteSupport {
        WriteSupport::Supported
    }
    /// The name `status_mapping` gives the kind and the category, which is the whole of what a
    /// write sends; see the ruling on what a status is. A category it gives no name is left as
    /// it is, for the write to refuse.
    async fn stored_status(&self, kind: ItemKind, status: &Status) -> Result<Status, SourceError> {
        Ok(
            match self
                .statuses
                .name_for(status.category, self.status_kind(kind))
            {
                Ok(name) => Status {
                    category: status.category,
                    name: name.as_str().to_owned(),
                },
                Err(_) => status.clone(),
            },
        )
    }
    /// Where the item is, as the answer to this instance's latest write of it said: every
    /// long-form write selects its `url`.
    fn written_location(&self, record: MetadataRecord, id: &NativeId) -> Option<Location> {
        let record = self.written_as(record);
        let held = self
            .locations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&(record, id.clone()))
            .cloned();
        web_address(held.as_deref())
    }
    /// The issue, project or document whose own id is one of `key`'s generations — see
    /// [`linear_ids_of_key`] — the ids a create carrying it is sent under here, in turn; Linear
    /// answers a read by id at once, so it never lags. Every generation is read, because one an
    /// earlier create was refused under reads as absent whatever holds it.
    async fn created_with_key(
        &self,
        record: MetadataRecord,
        key: &str,
        _since: Option<chrono::DateTime<chrono::Utc>>,
        _target: &onetaskgraph_plugin_api::WriteTarget<'_>,
    ) -> Result<Vec<NativeId>, SourceError> {
        let mut found = Vec::new();
        for id in linear_ids_of_key(key)? {
            found.extend(self.held_at(record, &NativeId(id)).await?);
        }
        Ok(found)
    }
    /// The task as this instance's latest write of it was answered with — never a request.
    async fn written_task(&self, id: &NativeId) -> Option<Task> {
        self.answered()
            .get(&(MetadataRecord::Task, id.clone()))
            .and_then(|answered| answered.task.clone())
    }
    /// The token the answer to this instance's latest write of the item spelled, when it
    /// carried every part a read spells one from.
    async fn written_version(&self, record: MetadataRecord, id: &NativeId) -> Option<String> {
        let record = self.written_as(record);
        self.answered()
            .get(&(record, id.clone()))
            .and_then(|answered| answered.version.clone())
    }
    /// The ids Linear's editor gave the item's headings, as the latest answer that selected its
    /// editor state carried them: every read of one item, every issue and document listing and
    /// every write of a long form selects it, and the project listings, which no section link
    /// reads ids from, do not.
    fn stored_headings(
        &self,
        record: MetadataRecord,
        id: &NativeId,
    ) -> Option<Vec<onetaskgraph_plugin_api::StoredHeading>> {
        let record = self.written_as(record);
        self.headings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&(record, id.clone()))
            .cloned()
    }
    /// Applied in [`LinearSource::answer_with`], the one place every request and answer passes.
    fn attach_body_markup(&self, markup: onetaskgraph_plugin_api::SharedBodyMarkup) {
        let _ = self.body_markup.set(markup);
    }
    /// The content the latest write of the item selected in its own answer, the metadata slot
    /// and its separator removed; see the ruling on what Linear stores.
    fn stored_content(&self, record: MetadataRecord, id: &NativeId) -> Option<String> {
        self.stored
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&(record, id.clone()))
    }
    /// Private, once this instance's credential has reached its workspace: a Linear workspace
    /// is readable by its members alone and no setting of Linear's makes it readable by
    /// anybody else, so what is verified is that the workspace is really there to write into.
    ///
    /// Read inside the resolution a cold write sends anyway and held with it for this
    /// instance's lifetime, so a source declared private spends no request on it: a cold write
    /// sends what it always sent, and a warm one sends nothing more. A source with no `team`
    /// cannot make that read, and refuses rather than answering on trust.
    async fn visibility(
        &self,
        _target: &onetaskgraph_plugin_api::WriteTarget<'_>,
    ) -> Result<onetaskgraph_plugin_api::Visibility, SourceError> {
        let (vocabulary, _) = self.vocabulary(false).await.map_err(|error| match error {
            SourceError::Refused { message } => SourceError::Refused {
                message: format!(
                    "source {} cannot verify that it is private: {message}",
                    self.name
                ),
            },
            other => other,
        })?;
        if vocabulary.workspace.is_none() {
            return Err(SourceError::Malformed {
                message: format!(
                    "source {} cannot verify that it is private: Linear named no workspace for \
                     its credential",
                    self.name
                ),
            });
        }
        Ok(onetaskgraph_plugin_api::Visibility::Private)
    }
    async fn health(&self) -> Result<Health, SourceError> {
        let data = self.send(VIEWER, json!({})).await?;
        str_at(
            data.get("viewer").ok_or_else(|| SourceError::Malformed {
                message: "missing viewer".into(),
            })?,
            "id",
        )?;
        Ok(Health {
            reachable: true,
            detail: None,
        })
    }
    /// The workspace's organization id, digested: one request. A team or a project scope
    /// narrows what this source reads, never which workspace it is, so every source of one
    /// workspace designates the same tracker.
    async fn designator(&self) -> Result<Option<Designator>, SourceError> {
        // A copy's batched origin read carries the organization id, held for the command.
        self.send_origins_ahead().await?;
        let organization = match self.held_organization()? {
            Some(organization) => organization,
            None => {
                let data = self.send(graphql::ORGANIZATION, json!({})).await?;
                str_at(
                    data.get("organization")
                        .ok_or_else(|| SourceError::Malformed {
                            message: "missing organization".into(),
                        })?,
                    "id",
                )?
                .to_owned()
            }
        };
        let organization = organization.as_str();
        // An empty id names no workspace, and its digest would name one all the same.
        if organization.trim().is_empty() {
            return Err(SourceError::Malformed {
                message: "Linear answered an organization with an empty id".into(),
            });
        }
        Designator::of_backend(KIND, organization)
            .map(Some)
            .map_err(|message| SourceError::Malformed { message })
    }
    async fn get_task(&self, id: &NativeId) -> Result<Option<Task>, SourceError> {
        let Some((task, _)) = self.issue_held(id, Read::Load).await? else {
            return Ok(None);
        };
        Ok((!self.holds_document(&task)?).then_some(task))
    }
    /// Each issue with the page of its comments `comments` names in one request,
    /// [`graphql::ISSUE_DETAIL`]; an issue alone, as [`get_task`](Self::get_task) reads it,
    /// when no page is asked for.
    async fn get_task_details(
        &self,
        ids: &[NativeId],
        comments: Option<&PageRequest>,
    ) -> Vec<Result<Option<TaskDetailRead>, SourceError>> {
        let batched = match comments {
            Some(page) => self.details_batched(ids, page).await,
            None => None,
        };
        let read = match batched {
            Some(read) => read,
            None => {
                let mut read = Vec::with_capacity(ids.len());
                for id in ids {
                    read.push(match comments {
                        Some(page) => self.issue_detail(id, page).await,
                        None => self.issue_held(id, Read::Load).await.map(|held| {
                            held.map(|(task, _)| TaskDetailRead {
                                task,
                                comments: None,
                            })
                        }),
                    });
                }
                read
            }
        };
        read.into_iter()
            .map(|held| match held? {
                Some(held) if self.holds_document(&held.task)? => Ok(None),
                held => Ok(held),
            })
            .collect()
    }
    async fn get_project(&self, id: &NativeId) -> Result<Option<Project>, SourceError> {
        if self.issue_plans() {
            return self.plan_project(id).await;
        }
        Ok(self
            .project_held(id, Read::Load)
            .await?
            .map(|(project, _)| project))
    }
    async fn query_tasks(
        &self,
        query: &TaskQuery,
        page: &PageRequest,
    ) -> Result<Page<Task>, SourceError> {
        if self.issue_plans() {
            return self.plan_tasks(query, page).await;
        }
        if query.origin.is_some() {
            self.send_origins_ahead().await?;
        }
        // A copy's lookup by origin that lists nothing reads the issue an earlier copy created
        // under that origin's key by id, which no filtered read can be behind.
        if let Some(held) = self.held_origin_tasks(query, page)? {
            return self.tasks_with_copied_by_key(query, page, held).await;
        }
        let d=self.send(self.read_document(ISSUES),json!({"first":page.limit.min(MAX_PAGE_SIZE),"after":page.cursor.as_ref().map(|c|&c.0),"filter":self.issue_filter(query)?})).await?;
        let listed = connection(&d, "issues", |v| {
            map_task(
                v,
                &self.name,
                &self.statuses,
                self.spelling(),
                self.assignees,
            )
        })?;
        let listed = Page {
            items: listed
                .items
                .into_iter()
                .filter(|task| Self::confirms(query, task))
                .collect(),
            next: listed.next,
        };
        self.tasks_with_copied_by_key(query, page, listed).await
    }
    async fn query_projects(
        &self,
        query: &ProjectQuery,
        page: &PageRequest,
    ) -> Result<Page<Project>, SourceError> {
        if self.issue_plans() {
            return self.plan_projects(query, page).await;
        }
        // llmlint: ignore[changed_behavior_has_e2e] The shared CLI journey `every_complete_dataset_source_filters_projects_by_label_status_and_text` asserts that Linear status filtering returns only P-2 and reports native pushdown; `item_reads_and_transport_error_boundaries_are_exercised` separately asserts the serialized `status:{name:{eqIgnoreCase:…}}` predicate the mapping names.
        let d=self.send(self.read_document(PROJECTS),json!({"first":page.limit.min(self.projects_page()),"after":page.cursor.as_ref().map(|c|&c.0),"filter":self.project_filter(&query.labels,&query.statuses)})).await?;
        let page = connection(&d, "projects", |v| {
            map_project(v, &self.statuses, self.spelling())
        })?;
        // A project's text is applied here, over the page Linear answered: `search_title` and
        // `search_content` are declared for every level, and `ProjectFilter` is not asked for
        // a content match — so the rule decides, over every row of the page.
        Ok(Page {
            items: page
                .items
                .into_iter()
                .filter(|project| {
                    (query.statuses.is_empty() || query.statuses.contains(&project.status.category))
                        && query.text.as_ref().is_none_or(|text| {
                            text_holds(&project.title, project.content.as_deref(), text)
                        })
                })
                .collect(),
            next: page.next,
        })
    }
    /// The scope's projects walked and narrowed to `origin`, as the trait's default walks them —
    /// or, at the first page, what [`read_ahead_origins_for_copy`](Self::read_ahead_origins_for_copy)
    /// held for it.
    async fn query_projects_by_origin(
        &self,
        origin: &str,
        page: &PageRequest,
    ) -> Result<Page<Project>, SourceError> {
        if self.issue_plans() {
            return self.plan_projects_by_origin(origin, page).await;
        }
        self.projects_by_origin(origin, page).await
    }
    /// The scope's documents walked and narrowed to `origin`, as the trait's default walks them,
    /// and the one an earlier copy created under that origin's key, read by id, when it lists
    /// none.
    async fn query_documents_by_origin(
        &self,
        origin: &str,
        page: &PageRequest,
    ) -> Result<Page<Document>, SourceError> {
        if self.issue_plans() {
            return self.plan_documents_by_origin(origin, page).await;
        }
        self.documents_by_origin(origin, page).await
    }
    /// One [`graphql::COUNTERPART_LOOKUPS`] per [`ORIGIN_BATCH`] origins; see the ruling on the
    /// requests a copy sends.
    async fn read_ahead_origins_for_copy(&self, origins: &[String]) -> Result<(), SourceError> {
        if self.issue_plans() {
            return Ok(());
        }
        self.read_origins_ahead(origins).await
    }
    async fn labels(&self, page: &PageRequest) -> Result<Page<Label>, SourceError> {
        let d = self
            .send(
                LABELS,
                json!({"first":page.limit.min(MAX_PAGE_SIZE),"after":page.cursor.as_ref().map(|c|&c.0)}),
            )
            .await?;
        connection(&d, "issueLabels", map_label)
    }
    async fn task_dependencies(
        &self,
        id: &NativeId,
        direction: Direction,
        page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        let plain = match direction {
            Direction::DependsOn => graphql::ISSUE_DEPENDS_ON,
            Direction::DependedOnBy => graphql::ISSUE_DEPENDED_ON_BY,
        };
        self.dependencies(
            self.read_document(plain),
            DependencyRoot::Issue,
            id,
            direction,
            page,
        )
        .await
    }
    async fn project_dependencies(
        &self,
        id: &NativeId,
        direction: Direction,
        page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        if self.issue_plans() {
            return self.task_dependencies(id, direction, page).await;
        }
        let plain = match direction {
            Direction::DependsOn => graphql::PROJECT_DEPENDS_ON,
            Direction::DependedOnBy => graphql::PROJECT_DEPENDED_ON_BY,
        };
        self.dependencies(
            self.read_document(plain),
            DependencyRoot::Project,
            id,
            direction,
            page,
        )
        .await
    }
    fn task_body_size(
        &self,
        write: &ItemWrite<Task>,
        assets: Option<&onetaskgraph_plugin_api::AssetWrite>,
    ) -> Option<onetaskgraph_plugin_api::BodySize> {
        let (content, mut metadata) =
            served(write.item.content.as_deref(), &write.item.metadata, assets);
        set_task_list(&mut metadata, TaskRef::DELIVERS_KEY, &write.item.delivers);
        set_task_list(
            &mut metadata,
            TaskRef::DELIVERED_BY_KEY,
            &write.item.delivered_by,
        );
        body_size(Self::long_form(
            content.as_deref(),
            &metadata,
            &write.item.repositories,
            write.item.classification,
            self.recorded_ends(&write.depends_on, WriteKind::Task),
        ))
    }

    fn project_body_size(
        &self,
        write: &ItemWrite<Project>,
    ) -> Option<onetaskgraph_plugin_api::BodySize> {
        body_size(Self::long_form(
            write.item.content.as_deref(),
            &write.item.metadata,
            &write.item.repositories,
            write.item.classification,
            self.recorded_ends(&write.depends_on, WriteKind::Project),
        ))
    }

    fn document_body_size(
        &self,
        write: &ItemWrite<Document>,
        assets: Option<&onetaskgraph_plugin_api::AssetWrite>,
    ) -> Option<onetaskgraph_plugin_api::BodySize> {
        let (content, mut metadata) =
            served(write.item.content.as_deref(), &write.item.metadata, assets);
        if self.issue_plans() && !metadata.contains_key(TitleTemplate::METADATA_KEY) {
            TitleTemplate::plain().record(&mut metadata);
        }
        body_size(Self::long_form(
            content.as_deref(),
            &metadata,
            &write.item.repositories,
            write.item.classification,
            Vec::new(),
        ))
    }

    async fn write_task(&self, write: &ItemWrite<Task>) -> Result<NativeId, SourceError> {
        if self.issue_plans() {
            return self.write_plan_task(write).await;
        }
        match self.write_or_queue(write).await? {
            Landed::At(id) => Ok(id),
            // Only `write_tasks` queues, and it never hands a queued create back as one written.
            Landed::Queued => Err(SourceError::Malformed {
                message: "a create was queued outside write_tasks".to_owned(),
            }),
        }
    }
    async fn write_project(&self, write: &ItemWrite<Project>) -> Result<NativeId, SourceError> {
        if self.issue_plans() {
            return self.write_plan(write).await;
        }
        // Before anything is read or written, and before the item's own description
        // records these edges: an edge Linear will never accept has to refuse the whole
        // write, or a copy would create the project and then fail relating it, leaving the
        // undo to clean up a write that could have been refused without a call at all.
        if let Some(edge) = Self::unordered_project_edge(&write.depends_on) {
            return Err(self.unordered_project_relation(&write.item.id, edge.to.id()));
        }
        if let Some(key) = delivery_key_in(&write.item.metadata) {
            return Err(self.undeliverable(key, "project"));
        }
        if let Some(refused) = self.project_out_of_scope(write.target.as_ref()) {
            return Err(refused);
        }
        // Through the project side of the mapping, before anything else is sent: the item's
        // own status name plays no part, because a project's statuses are a vocabulary of
        // their own that the name a status was read under elsewhere says nothing about.
        let (status, _) = self
            .status_id(write.item.status.category, ItemKind::Project)
            .await?;
        let edges = self
            .prepare_edges(&write.depends_on, WriteKind::Project)
            .await?;
        let team = self.team_id().await?;
        let labels = self
            .label_ids(&write.item.labels, WriteKind::Project)
            .await?;
        let description = self.write_description(
            write.item.content.as_deref(),
            &write.item.metadata,
            &write.item.repositories,
            write.item.classification,
            &edges,
            WriteKind::Project,
        )?;
        let create_id = self.create_id(
            MetadataRecord::Project,
            &write.item.metadata,
            write.target.as_ref(),
        )?;
        // A project's long form is its `content`, not its `description`: Linear documents the
        // second as "the short description of the project", and the first — the project's
        // Markdown body — is the one with room for a description and a metadata slot.
        let input = json!({"name":write.item.title,"content":description,"statusId":status,"labelIds":labels});
        let (query, variables, root) = match &write.target {
            // Its relations read back in the same request, as an issue's are.
            Some(id) => (
                graphql::PROJECT_REWRITE,
                json!({"id":id.0,"input":input,"first":MAX_PAGE_SIZE}),
                MutationRoot::ProjectUpdate,
            ),
            None => (
                graphql::PROJECT_CREATE,
                {
                    let mut input = input;
                    input["teamIds"] = json!([team]);
                    json!({"input":input})
                },
                MutationRoot::ProjectCreate,
            ),
        };
        let (data, sent) = match self
            .send_write(MetadataRecord::Project, query, variables, &create_id)
            .await
        {
            Ok(Written::Answered { data, sent }) => (data, sent),
            // An earlier attempt's project, or a concurrent one's, written whole as an issue's is.
            Ok(Written::Held(held)) => {
                return self
                    .write_project(&ItemWrite {
                        target: Some(held),
                        item: write.item.clone(),
                        depends_on: write.depends_on.clone(),
                    })
                    .await;
            }
            Err(error) => {
                self.forget_vocabulary();
                return Err(error);
            }
        };
        let project = mutation_payload(&data, root)?
            .get("project")
            .ok_or_else(|| SourceError::Malformed {
                message: format!("missing {}.project", root.as_str()),
            })?;
        let id = created_as(
            NativeId(backend_id(project, "id")?.into()),
            sent.as_ref(),
            "project",
        )?;
        self.hold_stored(MetadataRecord::Project, &id, project)?;
        let held = held_relations(write.target.as_ref(), project)?;
        self.write_relations(&id, &edges, WriteKind::Project, held)
            .await?;
        Ok(id)
    }
    async fn delete_task(&self, id: &NativeId) -> Result<(), SourceError> {
        // An id naming nothing is the state this asks for, not an error — Linear reports
        // an unknown issue as an errored response rather than an unsuccessful payload, and
        // the read answering `None` is what says the item is already gone. A plan and a document
        // held as issues are deleted here too, so it is the issue that is read.
        if self.issue_held(id, Read::Load).await?.is_none() {
            return Ok(());
        }
        self.take_written(MetadataRecord::Task, id);
        let data = self.send(graphql::ISSUE_DELETE, json!({"id":id.0})).await?;
        mutation_payload(&data, MutationRoot::IssueDelete)?;
        Ok(())
    }
    async fn delete_project(&self, id: &NativeId) -> Result<(), SourceError> {
        if self.issue_plans() {
            return self.delete_task(id).await;
        }
        // An id naming nothing is the state this asks for, on exactly the terms
        // `delete_task` reads it on.
        if self.get_project(id).await?.is_none() {
            return Ok(());
        }
        self.take_written(MetadataRecord::Project, id);
        let data = self
            .send(graphql::PROJECT_DELETE, json!({"id":id.0}))
            .await?;
        mutation_payload(&data, MutationRoot::ProjectDelete)?;
        Ok(())
    }
    async fn get_document(&self, id: &NativeId) -> Result<Option<Document>, SourceError> {
        if self.issue_plans() {
            return self.plan_document(id).await;
        }
        // Read as an optional although the pinned `document(id:)` returns `Document!`, for
        // the reason `delete_task` records: Linear answers an id naming nothing with an
        // errored response rather than a null, and reading the null defensively is what
        // keeps a responder that does answer one from being a malformed-response failure.
        Ok(self.document_held(id).await?.map(|(document, _)| document))
    }
    async fn query_documents(
        &self,
        query: &DocumentQuery,
        page: &PageRequest,
    ) -> Result<Page<Document>, SourceError> {
        if self.issue_plans() {
            return self.plan_documents(query, page).await;
        }
        // A document's text is applied over each fetched page with the labels and the
        // orphans, by the contract's own rule: both searches are declared for every level.
        let want = page.limit.min(MAX_PAGE_SIZE) as usize;
        let mut parts = self.document_scope();
        if let ProjectFilter::Is(id) = &query.project {
            if !self.in_scope(Some(id)) {
                return Ok(Page::last(Vec::new()));
            }
            parts.push(json!({"project": {"id": {"eq": id.0}}}));
        }
        let filter = Self::narrowed(parts);
        let mut items = Vec::new();
        let mut cursor = page.cursor.clone();
        loop {
            // Only what is still owed, so the predicates applied here can never make this
            // return more than the caller asked for, and never drop what it fetched.
            let first = want.saturating_sub(items.len()).max(1);
            let d = self
                .send(
                    DOCUMENTS,
                    json!({"first":first,"after":cursor.as_ref().map(|cursor|&cursor.0),"filter":filter}),
                )
                .await?;
            let fetched = connection(&d, "documents", map_document)?;
            items.extend(fetched.items.into_iter().filter(|document| {
                document_matches(document, &query.project, &query.labels)
                    && self.in_scope(document.project.as_ref())
                    && query.text.as_ref().is_none_or(|text| {
                        text_holds(&document.title, document.content.as_deref(), text)
                    })
            }));
            cursor = fetched.next;
            if cursor.is_none() || items.len() >= want {
                return Ok(Page {
                    items,
                    next: cursor,
                });
            }
        }
    }
    async fn write_task_with_assets(
        &self,
        write: &ItemWrite<Task>,
        _answers: Option<&std::collections::BTreeMap<String, Value>>,
        assets: &onetaskgraph_plugin_api::AssetWrite,
    ) -> Result<onetaskgraph_plugin_api::AssetsWritten, SourceError> {
        if self.issue_plans() {
            let placement = self.placement_for(write.item.project.as_ref()).await?;
            let write = plans::task_of_plan(write);
            return plans::at(placement, self.task_with_assets(&write, assets)).await;
        }
        self.hold_issue_upload(write.target.as_ref(), write.item.project.as_ref())
            .await?;
        let mut write = write.clone();
        let uploads = self.upload_assets(assets).await?;
        let content = onetaskgraph_plugin_api::serve_asset_references(
            write.item.content.as_deref().unwrap_or_default(),
            &mut write.item.metadata,
            &uploads,
        );
        write.item.content = write.item.content.as_ref().map(|_| content);
        let id = self.write_task(&write).await?;
        Ok(onetaskgraph_plugin_api::AssetsWritten {
            id,
            content: write.item.content,
        })
    }
    async fn write_document_with_assets(
        &self,
        write: &ItemWrite<Document>,
        _answers: Option<&std::collections::BTreeMap<String, Value>>,
        assets: &onetaskgraph_plugin_api::AssetWrite,
    ) -> Result<onetaskgraph_plugin_api::AssetsWritten, SourceError> {
        if self.issue_plans() {
            let (task, placement) = self.plan_document_write(write).await?;
            return plans::at(placement, self.task_with_assets(&task, assets)).await;
        }
        self.hold_document_upload(write.target.as_ref(), write.item.project.as_ref())
            .await?;
        let mut write = write.clone();
        let uploads = self.upload_assets(assets).await?;
        let content = onetaskgraph_plugin_api::serve_asset_references(
            write.item.content.as_deref().unwrap_or_default(),
            &mut write.item.metadata,
            &uploads,
        );
        write.item.content = write.item.content.as_ref().map(|_| content);
        let id = self.write_document(&write).await?;
        Ok(onetaskgraph_plugin_api::AssetsWritten {
            id,
            content: write.item.content,
        })
    }
    async fn write_document(&self, write: &ItemWrite<Document>) -> Result<NativeId, SourceError> {
        if self.issue_plans() {
            let (task, placement) = self.plan_document_write(write).await?;
            return plans::at(placement, self.write_task_plain(&task)).await;
        }
        // Two refusals by name rather than two silent drops. Linear's own document type
        // has no labels and a document is not work, so neither a label nor a dependency
        // has anywhere here to land — and a copy that dropped one would report success for
        // an item the destination does not hold.
        if !write.item.labels.is_empty() {
            let named = write
                .item
                .labels
                .iter()
                .map(|label| label.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(SourceError::Refused {
                message: format!(
                    "source {} cannot carry a document's labels, because Linear's own \
                     document type has none: {named}",
                    self.name
                ),
            });
        }
        if !write.depends_on.is_empty()
            || write
                .item
                .metadata
                .contains_key(DependencyEdge::RECORDED_KEY)
        {
            return Err(SourceError::Refused {
                message: format!(
                    "source {} cannot carry {} on a document, because a document is not \
                     work and nothing may depend on one",
                    self.name,
                    DependencyEdge::RECORDED_KEY
                ),
            });
        }
        if let Some(key) = delivery_key_in(&write.item.metadata) {
            return Err(self.undeliverable(key, "document"));
        }
        let content = Self::long_form(
            write.item.content.as_deref(),
            &write.item.metadata,
            &write.item.repositories,
            write.item.classification,
            Vec::new(),
        )?;
        let project = self.filed_in(write.item.project.as_ref(), "document")?;
        let create_id = self.create_id(
            MetadataRecord::Document,
            &write.item.metadata,
            write.target.as_ref(),
        )?;
        let (query, variables, root) = match &write.target {
            Some(id) => {
                // A target this workspace does not hold is refused rather than created:
                // the engine established that id before asking, so an absent one is a race
                // this destination must not paper over by writing a second document.
                if self.get_document(id).await?.is_none() {
                    return Err(SourceError::Refused {
                        message: format!("source {} holds no document {}", self.name, id.0),
                    });
                }
                (
                    graphql::DOCUMENT_UPDATE,
                    json!({"id":id.0,"input":{"title":write.item.title,"content":content,"projectId":project}}),
                    MutationRoot::DocumentUpdate,
                )
            }
            None => {
                let mut input = json!({"title":write.item.title,"content":content});
                // A Linear document lives in a project, an initiative, an issue or a team.
                // One filed under no project needs the configured team to be its home, and
                // one filed under a project already has one — so the team is asked for
                // only where it is the answer, rather than made a condition of every write.
                //
                // **`projectId` is left out rather than sent as null, and that is Linear's
                // rule rather than tidiness.** `documentCreate` refuses an input that names
                // more than one home — `Exactly one of initiativeId, teamId, issueId,
                // releaseId, cycleId or projectId must be defined.` — and it counts a
                // *present* key, observed on 2026-09-04: `{projectId: null, teamId: …}` is
                // refused where `{teamId: …}` is accepted. So a document filed under no
                // project must carry no `projectId` at all. `documentUpdate` is the
                // opposite and keeps its explicit null, because there the null is the
                // instruction — it is how a document is moved out of a project, and
                // omitting the key would leave it where it was.
                match &project {
                    Some(project) => input["projectId"] = Value::String(project.clone()),
                    None => input["teamId"] = Value::String(self.team_id().await?.0),
                }
                (
                    graphql::DOCUMENT_CREATE,
                    json!({ "input": input }),
                    MutationRoot::DocumentCreate,
                )
            }
        };
        let (data, sent) = match self
            .send_write(MetadataRecord::Document, query, variables, &create_id)
            .await?
        {
            Written::Answered { data, sent } => (data, sent),
            // An earlier attempt's document, or a concurrent one's, written whole as an issue's is.
            Written::Held(held) => {
                return self
                    .write_document(&ItemWrite {
                        target: Some(held),
                        item: write.item.clone(),
                        depends_on: Vec::new(),
                    })
                    .await;
            }
        };
        let document = mutation_payload(&data, root)?
            .get("document")
            .ok_or_else(|| SourceError::Malformed {
                message: format!("missing {}.document", root.as_str()),
            })?;
        let id = created_as(
            NativeId(backend_id(document, "id")?.into()),
            sent.as_ref(),
            "document",
        )?;
        self.hold_stored(MetadataRecord::Document, &id, document)?;
        Ok(id)
    }
    async fn delete_document(&self, id: &NativeId) -> Result<(), SourceError> {
        if self.issue_plans() {
            return self.delete_task(id).await;
        }
        // An id naming nothing is the state this asks for, on exactly the terms
        // `delete_task` reads it on.
        if self.get_document(id).await?.is_none() {
            return Ok(());
        }
        self.take_written(MetadataRecord::Document, id);
        let data = self
            .send(graphql::DOCUMENT_DELETE, json!({"id":id.0}))
            .await?;
        mutation_payload(&data, MutationRoot::DocumentDelete)?;
        Ok(())
    }
    async fn task_comments(
        &self,
        task: &NativeId,
        page: &PageRequest,
    ) -> Result<Option<Page<Comment>>, SourceError> {
        // A page of no rows is not a page: refused here rather than sent as `last: 0`, which
        // would answer an empty page that reads as a task with no comments.
        if page.limit == 0 {
            return Err(SourceError::Config {
                message: "a page limit of 0 is not a page; ask for at least 1 comment".to_owned(),
            });
        }
        // One request rather than a task lookup and then a read: the issue the comments
        // hang off answers "no such task" by itself, on exactly the terms `get_task` reads
        // it — null, or trashed.
        let d = self
            .send(
                graphql::ISSUE_COMMENTS,
                json!({"id":task.0,"last":page.limit.min(MAX_PAGE_SIZE),"before":page.cursor.as_ref().map(|c|&c.0)}),
            )
            .await?;
        optional(&d, "issue", comment_page)
    }
    async fn add_comment(
        &self,
        task: &NativeId,
        comment: &NewComment,
    ) -> Result<Option<Comment>, SourceError> {
        // Before anything is sent, because nothing Linear could answer changes it: see the
        // ruling on the author in this crate's module documentation.
        if let Some(author) = &comment.author {
            return Err(SourceError::Refused {
                message: format!(
                    "source {} cannot post a comment as {author:?}, because Linear records the \
                     user whose API key makes the request as the author of every comment; \
                     leave --author out to post as that user",
                    self.name
                ),
            });
        }
        let Some(issue) = self.commented_issue(task).await? else {
            return Ok(None);
        };
        let data = self
            .send(
                graphql::COMMENT_CREATE,
                json!({"input":{"issueId":issue.0,"body":comment.body.as_str()}}),
            )
            .await?;
        written_comment(&data, MutationRoot::CommentCreate).map(Some)
    }
    async fn edit_comment(
        &self,
        task: &NativeId,
        comment: &NativeId,
        body: &CommentBody,
    ) -> Result<Option<Comment>, SourceError> {
        let Some(held) = self.comment_on(task, comment).await? else {
            return Ok(None);
        };
        // A comment a copy wrote keeps its origin through an edit: its marker is carried over.
        let body = CommentOrigin::kept(&held, body)?;
        // `body` alone: the id, the author and the time it was written are the comment's
        // own, so nothing else is sent that Linear could move.
        let data = self
            .send(
                graphql::COMMENT_UPDATE,
                json!({"id":comment.0,"input":{"body":body.as_str()}}),
            )
            .await?;
        written_comment(&data, MutationRoot::CommentUpdate).map(Some)
    }
    async fn delete_comment(
        &self,
        task: &NativeId,
        comment: &NativeId,
    ) -> Result<Option<NativeId>, SourceError> {
        if !self.comment_is_on(task, comment).await? {
            return Ok(None);
        }
        let data = self
            .send(graphql::COMMENT_DELETE, json!({"id":comment.0}))
            .await?;
        mutation_payload(&data, MutationRoot::CommentDelete)?;
        Ok(Some(comment.clone()))
    }
    /// A document's comments are on its project, and on the document where an earlier release
    /// left one; see [`document_comments`].
    fn keeps_document_comments(&self) -> bool {
        true
    }
    async fn document_comments(
        &self,
        document: &NativeId,
        page: &PageRequest,
    ) -> Result<Option<Page<DocumentComment>>, SourceError> {
        if page.limit == 0 {
            return Err(SourceError::Config {
                message: "a page limit of 0 is not a page; ask for at least 1 comment".to_owned(),
            });
        }
        if self.issue_plans() {
            return self.comments_of_plan_document(document, page).await;
        }
        self.comments_of_document(document, page).await
    }
    async fn add_document_comment(
        &self,
        document: &NativeId,
        body: &CommentBody,
    ) -> Result<Option<DocumentComment>, SourceError> {
        if self.issue_plans() {
            return self.add_comment_of_plan_document(document, body).await;
        }
        self.add_comment_of_document(document, body).await
    }
    async fn edit_document_comment(
        &self,
        document: &NativeId,
        comment: &NativeId,
        body: &CommentBody,
    ) -> Result<Option<DocumentComment>, SourceError> {
        if self.issue_plans() {
            return self
                .edit_comment_of_plan_document(document, comment, body)
                .await;
        }
        self.edit_comment_of_document(document, comment, body).await
    }
    async fn delete_document_comment(
        &self,
        document: &NativeId,
        comment: &NativeId,
    ) -> Result<Option<NativeId>, SourceError> {
        if self.issue_plans() {
            return self.delete_comment(document, comment).await;
        }
        self.delete_comment_of_document(document, comment).await
    }
    /// Whether this instance's `status_mapping` names `category` for `kind`; Linear has no
    /// built-in names, so a category the mapping leaves out has none. The team's workflow
    /// states and the workspace's project statuses are not read.
    fn maps_status(&self, kind: ItemKind, category: StatusCategory) -> bool {
        self.statuses
            .name_for(category, self.status_kind(kind))
            .is_ok()
    }
    /// Resolved exactly as the write resolves it, through the instance's held vocabulary, so
    /// the write that follows sends no read this did not — and a project write the scope
    /// refuses is refused here first, before the resolution is read for it.
    async fn check_status_write(
        &self,
        kind: ItemKind,
        category: StatusCategory,
        target: Option<&NativeId>,
    ) -> Result<(), SourceError> {
        if kind == ItemKind::Project
            && let Some(refused) = self.project_out_of_scope(target)
        {
            return Err(refused);
        }
        if self.issue_plans() {
            let resolve = async {
                self.status_id(category, ItemKind::Task)
                    .await
                    .map(|_| Some(()))
            };
            return match target {
                Some(target) => self.in_team_of(target, resolve).await.map(|_| ()),
                // A new item is placed in its plan issue's team, which this check is not told:
                // with no team configured, the name is all that can be checked before the
                // write resolves it where the item lands.
                None if self.team.is_none() => self
                    .statuses
                    .name_for(category, ItemKind::Task)
                    .map(|_| ())
                    .map_err(|why| why.refusal(&self.name, category, ItemKind::Task)),
                None => resolve.await.map(|_| ()),
            };
        }
        self.status_id(category, kind).await.map(|_| ())
    }
    async fn set_task_status(
        &self,
        id: &NativeId,
        category: StatusCategory,
    ) -> Result<Option<Status>, SourceError> {
        if self.issue_plans() {
            return self
                .in_team_of(id, async {
                    Ok(self
                        .status_written(id, category)
                        .await?
                        .map(|task| task.status))
                })
                .await;
        }
        Ok(self
            .status_written(id, category)
            .await?
            .map(|task| task.status))
    }
    /// One `issueUpdate` and nothing before it — see `status_written` — answering the task
    /// its own selection reports.
    async fn set_task_status_reading(
        &self,
        id: &NativeId,
        category: StatusCategory,
    ) -> Result<Option<Task>, SourceError> {
        if self.issue_plans() {
            return self
                .in_team_of(id, async {
                    Ok(self.status_written(id, category).await?.map(plans::as_task))
                })
                .await;
        }
        self.status_written(id, category).await
    }
    /// One `projectUpdate` carrying only `statusId` — the project status this source's mapping
    /// gives the category — and nothing before it but the vocabulary it resolves that status
    /// against, answering the status the update's own selection reports.
    async fn set_project_status(
        &self,
        id: &NativeId,
        category: StatusCategory,
    ) -> Result<Option<Status>, SourceError> {
        if self.issue_plans() {
            return self
                .in_team_of(id, async {
                    Ok(self
                        .status_written(id, category)
                        .await?
                        .map(|task| task.status))
                })
                .await;
        }
        if let Some(refused) = self.project_out_of_scope(Some(id)) {
            return Err(refused);
        }
        let (status, _) = self.status_id(category, ItemKind::Project).await?;
        self.take_written(MetadataRecord::Project, id);
        let answered = self
            .answer(
                graphql::PROJECT_STATUS_UPDATE,
                json!({"id":id.0,"input":{"statusId":status.0}}),
            )
            .await;
        let data = match answered {
            Ok(Ok(data)) => data,
            // A project Linear does not hold is no such project, never a refusal of the write.
            Ok(Err(refusal)) if refusal.project_missing() => return Ok(None),
            Ok(Err(refusal)) => {
                self.forget_vocabulary();
                return Err(refusal.into_error());
            }
            Err(error) => {
                self.forget_vocabulary();
                return Err(error);
            }
        };
        let project = mutation_payload(&data, MutationRoot::ProjectUpdate)?
            .get("project")
            .filter(|project| !project.is_null())
            .ok_or_else(|| SourceError::Malformed {
                message: "missing projectUpdate.project".into(),
            })?;
        acknowledged(project, id, MutationRoot::ProjectUpdate)?;
        mapped_status(
            project
                .get("status")
                .ok_or_else(|| SourceError::Malformed {
                    message: "missing projectUpdate.project.status".into(),
                })?,
            &self.statuses,
            ItemKind::Project,
        )
        .map(Some)
    }
    async fn set_task_priority(
        &self,
        id: &NativeId,
        priority: Priority,
    ) -> Result<Option<Priority>, SourceError> {
        // Read first: a trashed issue is not one this source holds, so it is never written
        // to, and the read is what tells "no such task" from a refusal here — unlike a status
        // write, whose budget the read is not worth.
        let Some(task) = self.get_task(id).await? else {
            return Ok(None);
        };
        // `priority` alone: every member of `IssueUpdateInput` is optional and Linear leaves
        // an absent one as the issue holds it, so nothing else about the issue can move.
        self.take_written(MetadataRecord::Task, &task.id);
        let data = self
            .send(
                graphql::ISSUE_PRIORITY_UPDATE,
                json!({"id":task.id.0,"input":{"priority":linear_priority(priority)}}),
            )
            .await?;
        let issue = mutation_payload(&data, MutationRoot::IssueUpdate)?
            .get("issue")
            .filter(|issue| !issue.is_null())
            .ok_or_else(|| SourceError::Malformed {
                message: "missing issueUpdate.issue".into(),
            })?;
        written_is(issue, &task.id)?;
        let priority = issue_priority(issue)?;
        // The issue as the answer selects it, token and all — a whole issue whose fields do not
        // read refused as any read's would be — or, from an answer selecting only the priority,
        // the issue as read before with the priority it answered, at no token.
        let answered = if issue.get("title").is_some() {
            let written = map_task(
                issue,
                &self.name,
                &self.statuses,
                self.spelling(),
                self.assignees,
            )?;
            Answered {
                version: written.version.clone(),
                task: Some(written),
            }
        } else {
            Answered {
                version: None,
                task: Some(Task {
                    priority,
                    version: None,
                    ..task.clone()
                }),
            }
        };
        self.answered()
            .insert((MetadataRecord::Task, task.id.clone()), answered.clone());
        if task.id != *id {
            self.answered()
                .insert((MetadataRecord::Task, id.clone()), answered);
        }
        Ok(Some(priority))
    }
    async fn set_task_content(
        &self,
        id: &NativeId,
        content: &str,
    ) -> Result<Option<()>, SourceError> {
        // The raw description, because the metadata slot lives in that same field and has to
        // go back byte for byte: re-encoding it would be a metadata write nobody asked for.
        // The whole issue is read as `get_task` reads it first, so an issue this source could
        // not read is refused before anything is written rather than overwritten blind.
        let Some((task, description)) = self.issue_held(id, Read::ForWrite).await? else {
            return Ok(None);
        };
        let issue = task.id;
        // The task's `## Links` section, re-rendered from the links it holds, stays with it.
        let (stored, held) = metadata_description(description.clone())?;
        let content = &onetaskgraph_plugin_api::relinked(content, stored.as_deref(), &held);
        let slot = match description.as_deref() {
            Some(description) => metadata_slot(description)?.map(str::to_owned),
            None => None,
        };
        let description = match &slot {
            None => content.to_owned(),
            Some(slot) if content.is_empty() => slot.clone(),
            // The separator `long_form` writes, so a content write and a copy leave one shape.
            Some(_) if slot::leaves_fence_open(content) => return Err(open_fence_refusal()),
            Some(slot) => format!("{content}\n\n{slot}"),
        };
        // Checked before anything is sent: content ending in what this source reads as its own
        // metadata slot would read back as metadata rather than as the content it was.
        if metadata_slot(&description)? != slot.as_deref() {
            return Err(SourceError::Refused {
                message: format!(
                    "this content ends in what source {} reads as its own metadata slot, so part \
                     of it would read back as metadata rather than as content; next: remove that \
                     trailing block from the content",
                    self.name
                ),
            });
        }
        // And what a read will report is exactly what was asked for, or nothing is sent.
        let (reads, _) = metadata_description(Some(description.clone()))?;
        if reads.as_deref().unwrap_or_default() != content {
            return Err(SourceError::Refused {
                message: format!(
                    "this content would read back from source {} as {:?} rather than as itself; \
                     next: change how the content ends",
                    self.name,
                    reads.as_deref().unwrap_or_default()
                ),
            });
        }
        // `description` alone, for the reason `set_task_priority` sends `priority` alone.
        let data = self
            .send(
                graphql::ISSUE_UPDATE,
                json!({"id":issue.0,"input":{"description":description}}),
            )
            .await?;
        let written = mutation_payload(&data, MutationRoot::IssueUpdate)?
            .get("issue")
            .filter(|issue| !issue.is_null())
            .ok_or_else(|| SourceError::Malformed {
                message: "missing issueUpdate.issue".into(),
            })?;
        written_is(written, &issue)?;
        self.hold_stored(MetadataRecord::Task, &issue, written)?;
        Ok(Some(()))
    }
    async fn set_delivered_by(
        &self,
        id: &NativeId,
        delivered_by: &[TaskRef],
    ) -> Result<Option<()>, SourceError> {
        let entries = TaskRef::listed(
            TaskRef::DELIVERED_BY_KEY,
            id,
            Some(&self.name),
            delivered_by.to_vec(),
        )
        .map_err(|message| SourceError::Refused { message })?;
        let Some((task, description)) = self.issue_held(id, Read::ForWrite).await? else {
            return Ok(None);
        };
        let (_, held) = metadata_description(description.clone())?;
        let mut slot = held.clone();
        set_task_list(&mut slot, TaskRef::DELIVERED_BY_KEY, &entries);
        // Compared as JSON rather than as the field's bytes, so a slot already holding the
        // list is not rewritten for its spelling alone — but for a spelling this source no
        // longer writes, which is rewritten as the block.
        if slot != held || superseded(description.as_deref())? {
            let rewritten = reslotted(description.as_deref(), &slot)?;
            self.write_description_alone(&task.id, rewritten.as_deref())
                .await?;
        }
        Ok(Some(()))
    }
    /// One read of the issue and, unless the key already holds the value, one `issueUpdate`
    /// carrying the description alone, whose metadata slot is the only part that moved —
    /// answered with the issue that write's own answer selected, with no read after it.
    async fn set_task_metadata(
        &self,
        id: &NativeId,
        key: &MetadataKey,
        value: &Value,
    ) -> Result<Option<Task>, SourceError> {
        if let Some(refused) = self.adoption_key_refused(key) {
            return Err(refused);
        }
        let Some((task, description)) = self.issue_held(id, Read::ForWrite).await? else {
            return Ok(None);
        };
        if let Some(refused) = self.title_key_refused(key, &task) {
            return Err(refused);
        }
        let (_, mut slot) = metadata_description(description.clone())?;
        // A slot already holding the value is written nothing — unless it is held in a spelling
        // this source no longer writes, which this write rewrites as the block.
        if slot.get(key.as_str()) == Some(value) && !superseded(description.as_deref())? {
            return Ok(Some(task));
        }
        slot.insert(key.as_str().to_owned(), value.clone());
        let rewritten = reslotted(description.as_deref(), &slot)?;
        let issue = self
            .write_description_alone(&task.id, rewritten.as_deref())
            .await?;
        // The issue as the write's own answer selected it, which is what a read of it answers:
        // nothing is read after the write.
        map_task(
            &issue,
            &self.name,
            &self.statuses,
            self.spelling(),
            self.assignees,
        )
        .map(Some)
    }
    /// One metadata key of a project, on the terms of `set_task_metadata`: one read, and one
    /// `projectUpdate` carrying the content alone.
    async fn set_project_metadata(
        &self,
        id: &NativeId,
        key: &MetadataKey,
        value: &Value,
    ) -> Result<Option<Project>, SourceError> {
        if let Some(refused) = self.adoption_key_refused(key) {
            return Err(refused);
        }
        if self.issue_plans() {
            return Ok(self
                .set_task_metadata(id, key, value)
                .await?
                .map(plans::as_project));
        }
        let Some((project, description)) = self.project_held(id, Read::ForWrite).await? else {
            return Ok(None);
        };
        let (_, mut slot) = metadata_description(description.clone())?;
        // A slot already holding the value is written nothing — unless it is held in a spelling
        // this source no longer writes, which this write rewrites as the block.
        if slot.get(key.as_str()) == Some(value) && !superseded(description.as_deref())? {
            return Ok(Some(project));
        }
        slot.insert(key.as_str().to_owned(), value.clone());
        let rewritten = reslotted(description.as_deref(), &slot)?;
        let written = self
            .write_project_content(&project.id, rewritten.as_deref())
            .await?;
        map_project(&written, &self.statuses, self.spelling()).map(Some)
    }
    /// One metadata key taken off a project or a document, on the terms of its
    /// `set_*_metadata`: one read, and — only when the slot holds the key — one update carrying
    /// the content alone. A task's goes through `update_task`, its one `issueUpdate`.
    async fn remove_record_metadata(
        &self,
        record: MetadataRecord,
        id: &NativeId,
        key: &MetadataKey,
    ) -> Result<Option<Option<String>>, SourceError> {
        match record {
            MetadataRecord::Task => {
                let mut update = onetaskgraph_plugin_api::TaskUpdate::default();
                update.metadata_remove.insert(key.clone());
                Ok(self
                    .update_task(id, &update)
                    .await?
                    .map(|outcome| outcome.task.version))
            }
            MetadataRecord::Project => {
                let Some((project, description)) = self.project_held(id, Read::ForWrite).await?
                else {
                    return Ok(None);
                };
                let (_, mut slot) = metadata_description(description.clone())?;
                if slot.remove(key.as_str()).is_none() && !superseded(description.as_deref())? {
                    return Ok(Some(project.version));
                }
                let rewritten = reslotted(description.as_deref(), &slot)?;
                let written = self
                    .write_project_content(&project.id, rewritten.as_deref())
                    .await?;
                Ok(Some(
                    map_project(&written, &self.statuses, self.spelling())?.version,
                ))
            }
            MetadataRecord::Document => {
                let Some((document, content)) = self.document_held(id).await? else {
                    return Ok(None);
                };
                let (_, mut slot) = metadata_description(content.clone())?;
                if slot.remove(key.as_str()).is_none() && !superseded(content.as_deref())? {
                    return Ok(Some(document.version));
                }
                let rewritten = reslotted(content.as_deref(), &slot)?;
                let written = self
                    .write_document_content(&document.id, rewritten.as_deref())
                    .await?;
                Ok(Some(map_document(&written)?.version))
            }
        }
    }
    /// One metadata key of a document, on the terms of `set_task_metadata`: one read, and one
    /// `documentUpdate` carrying the content alone.
    async fn set_document_metadata(
        &self,
        id: &NativeId,
        key: &MetadataKey,
        value: &Value,
    ) -> Result<Option<Document>, SourceError> {
        if let Some(refused) = self.adoption_key_refused(key) {
            return Err(refused);
        }
        if self.issue_plans() {
            return self.set_plan_document_metadata(id, key, value).await;
        }
        let Some((document, content)) = self.document_held(id).await? else {
            return Ok(None);
        };
        let (_, mut slot) = metadata_description(content.clone())?;
        // As a task's: nothing to write but a superseded spelling of the slot.
        if slot.get(key.as_str()) == Some(value) && !superseded(content.as_deref())? {
            return Ok(Some(document));
        }
        slot.insert(key.as_str().to_owned(), value.clone());
        let rewritten = reslotted(content.as_deref(), &slot)?;
        let written = self
            .write_document_content(&document.id, rewritten.as_deref())
            .await?;
        map_document(&written).map(Some)
    }
    /// One read of the issue and one `issueUpdate` carrying the description alone: the new
    /// content, and a slot whose `onetaskgraph.template` entry is `provenance` and whose every
    /// other entry is as it was. This source keeps no template answers — an issue has no room
    /// beside its description that is not the description, and answers written there would
    /// repeat what the content already says — so `answers` reaches nothing here.
    async fn set_task_rendering(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &Value,
        _answers: &std::collections::BTreeMap<String, Value>,
    ) -> Result<Option<()>, SourceError> {
        let Some((task, description)) = self.issue_held(id, Read::ForWrite).await? else {
            return Ok(None);
        };
        let (stored, mut slot) = metadata_description(description.clone())?;
        slot.insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
        // A rendering keeps the task's `## Links` section, re-rendered from its links.
        let content = &onetaskgraph_plugin_api::relinked(content, stored.as_deref(), &slot);
        // No read-back check, unlike a content write: this slot is never empty, it is written
        // after the content, and a read takes the last slot off first, so the content reads
        // back as itself whatever it ends in.
        let rewritten = Self::described(Some(content), &slot)?;
        if rewritten != description {
            self.write_description_alone(&task.id, rewritten.as_deref())
                .await?;
        }
        Ok(Some(()))
    }
    /// One document's rendering, on the terms of `set_task_rendering`, through one
    /// `documentUpdate` carrying the content alone.
    async fn set_document_rendering(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &Value,
        _answers: &std::collections::BTreeMap<String, Value>,
    ) -> Result<Option<()>, SourceError> {
        if self.issue_plans() {
            return Ok(self
                .set_plan_document_rendering(id, content, provenance, None, None)
                .await?
                .map(|_| ()));
        }
        Ok(self
            .rendered_document(id, content, provenance, None, None)
            .await?
            .map(|_| ()))
    }
    async fn set_document_rendering_titled(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &Value,
        _answers: &std::collections::BTreeMap<String, Value>,
        assets: Option<&onetaskgraph_plugin_api::AssetWrite>,
        title_template: &TitleTemplate,
    ) -> Result<Option<onetaskgraph_plugin_api::AssetsWritten>, SourceError> {
        if self.issue_plans() {
            return self
                .set_plan_document_rendering(id, content, provenance, assets, Some(title_template))
                .await;
        }
        self.rendered_document(id, content, provenance, assets, Some(title_template))
            .await
    }
    async fn set_task_rendering_with_assets(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &Value,
        _answers: &std::collections::BTreeMap<String, Value>,
        assets: &onetaskgraph_plugin_api::AssetWrite,
    ) -> Result<Option<onetaskgraph_plugin_api::AssetsWritten>, SourceError> {
        let Some((item, held)) = self.issue_held(id, Read::ForWrite).await? else {
            return Ok(None);
        };
        let (stored, mut metadata) = metadata_description(held)?;
        metadata.insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
        self.hold_issue_upload(Some(&item.id), None).await?;
        let uploads = self.upload_assets(assets).await?;
        let content =
            onetaskgraph_plugin_api::serve_asset_references(content, &mut metadata, &uploads);
        // A rendering keeps the task's `## Links` section, re-rendered from its links.
        let relinked = onetaskgraph_plugin_api::relinked(&content, stored.as_deref(), &metadata);
        let written = Self::described(Some(&relinked), &metadata)?;
        self.write_description_alone(&item.id, written.as_deref())
            .await?;
        Ok(Some(onetaskgraph_plugin_api::AssetsWritten {
            id: item.id,
            content: Some(content),
        }))
    }
    async fn set_document_rendering_with_assets(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &Value,
        _answers: &std::collections::BTreeMap<String, Value>,
        assets: &onetaskgraph_plugin_api::AssetWrite,
    ) -> Result<Option<onetaskgraph_plugin_api::AssetsWritten>, SourceError> {
        if self.issue_plans() {
            return self
                .set_plan_document_rendering(id, content, provenance, Some(assets), None)
                .await;
        }
        self.rendered_document(id, content, provenance, Some(assets), None)
            .await
    }
    /// One project's rendering, on the terms of `set_task_rendering`, through one
    /// `projectUpdate` carrying the content alone.
    async fn set_project_rendering(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &Value,
        _answers: &std::collections::BTreeMap<String, Value>,
    ) -> Result<Option<()>, SourceError> {
        if self.issue_plans() {
            return self
                .set_task_rendering(id, content, provenance, _answers)
                .await;
        }
        let Some((project, description)) = self.project_held(id, Read::ForWrite).await? else {
            return Ok(None);
        };
        let (_, mut slot) = metadata_description(description.clone())?;
        slot.insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
        let rewritten = Self::described(Some(content), &slot)?;
        if rewritten != description {
            self.write_project_content(&project.id, rewritten.as_deref())
                .await?;
        }
        Ok(Some(()))
    }
    /// One read of the issue and one `issueUpdate` carrying only what differs; see
    /// `targeted_update`.
    async fn update_task(
        &self,
        id: &NativeId,
        update: &TaskUpdate,
    ) -> Result<Option<TaskUpdateOutcome>, SourceError> {
        if self.issue_plans() {
            return self.in_team_of(id, self.targeted_update(id, update)).await;
        }
        self.targeted_update(id, update).await
    }

    /// Each issue's parent, children and links, in one aliased relation read.
    async fn read_relations(
        &self,
        ids: &[NativeId],
    ) -> Vec<Result<Option<onetaskgraph_plugin_api::Relations>, SourceError>> {
        self.relations_read(ids).await
    }

    async fn set_parents(
        &self,
        writes: &[onetaskgraph_plugin_api::ParentWrite],
    ) -> Vec<Result<onetaskgraph_plugin_api::ParentAnswer, SourceError>> {
        if self.issue_plans() {
            return writes
                .iter()
                .map(|_| {
                    Err(SourceError::Refused {
                        message: format!(
                            "source {} holds plans as issues, so a task's parent is its plan; \
                             nothing was written; next: move the task to another plan with a \
                             copy, or set parents on a source with `plans: project`",
                            self.name
                        ),
                    })
                })
                .collect();
        }
        self.parents_written(writes).await
    }

    fn link_types(&self) -> onetaskgraph_plugin_api::LinkTypes {
        self.link_types.clone()
    }

    async fn add_native_links(
        &self,
        links: &[onetaskgraph_plugin_api::NativeLink],
    ) -> Vec<Result<(), SourceError>> {
        self.native_links_added(links).await
    }

    async fn remove_native_links(
        &self,
        links: &[onetaskgraph_plugin_api::NativeLink],
    ) -> Vec<Result<(), SourceError>> {
        self.native_links_removed(links).await
    }

    /// Every issue read in one aliased read and every update that changes something sent in
    /// one aliased `issueUpdate` document — see the `batch` module for where one is sent alone.
    async fn update_tasks(
        &self,
        updates: &[onetaskgraph_plugin_api::BatchUpdate],
    ) -> Vec<Result<onetaskgraph_plugin_api::BatchAnswer<TaskUpdateOutcome>, SourceError>> {
        self.update_batched(updates).await
    }
    /// Every issue read in one aliased read and every comment created in one aliased
    /// `commentCreate` document — see the `batch` module.
    async fn add_comments(
        &self,
        comments: &[onetaskgraph_plugin_api::BatchComment],
    ) -> Vec<Result<onetaskgraph_plugin_api::BatchAnswer<Comment>, SourceError>> {
        self.comment_batched(comments).await
    }
    /// The issue as this process last read or wrote it, whole, for the store's cache to keep
    /// beside its entry.
    fn write_context(&self, id: &NativeId) -> Option<Value> {
        self.contexts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .cloned()
    }
    /// The issue the cache kept at the version a write expects, taken as that write's read of it,
    /// so a write of what differs sends its `issueUpdate` and nothing before it. A context that
    /// does not read as this issue — another issue's included — is not taken.
    fn prime_write(&self, id: &NativeId, context: &Value, _board: Option<&Value>) -> bool {
        let reads = map_task(
            context,
            &self.name,
            &self.statuses,
            self.spelling(),
            self.assignees,
        )
        .is_ok_and(|task| task.id == *id)
            && context.get("description").is_some();
        if reads {
            self.written
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert((MetadataRecord::Task, id.clone()), context.clone());
        }
        reads
    }
    /// Let go of a context `prime_write` took, its write not made.
    fn unprime(&self, id: &NativeId) {
        self.take_written(MetadataRecord::Task, id);
    }
    /// As many as one aliased `issueCreate` document carries — see the `batch` module.
    fn create_batch_limit(&self) -> usize {
        batch::CREATE_BATCH
    }
    /// Linear answers a batched create with exactly what it stored for each issue, so each may
    /// carry the copy's record as a create alone does.
    fn records_created_together(&self) -> bool {
        true
    }
    /// Every create in one aliased `issueCreate` document, each answered as a create alone is
    /// — see the `batch` module.
    async fn write_tasks(&self, writes: &[ItemWrite<Task>]) -> Result<Vec<NativeId>, SourceError> {
        if self.issue_plans() {
            let mut written = Vec::with_capacity(writes.len());
            for write in writes {
                written.push(self.write_plan_task(write).await?);
            }
            return Ok(written);
        }
        self.create_batched(writes).await
    }
    /// The relations of every issue the copy creates from here on are created together, in
    /// [`finish_writes`](Self::finish_writes).
    fn begin_deferred_writes(&self) {
        self.deferring
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
    /// Every relation held back since `begin_deferred_writes`, created in one aliased
    /// `issueRelationCreate` document — see the `batch` module.
    async fn finish_writes(&self) -> Result<(), SourceError> {
        self.deferring
            .store(false, std::sync::atomic::Ordering::SeqCst);
        self.finish_relations().await
    }
    /// Every task and project with its forward relations, and every document, the copy names
    /// read in one mixed aliased read — see the `batch` module.
    async fn read_ahead_records_for_copy(
        &self,
        records: &[(MetadataRecord, NativeId)],
    ) -> Result<(), SourceError> {
        if self.issue_plans() {
            return Ok(());
        }
        self.read_ahead_batched(records).await
    }
    /// Every query not by origin as one aliased `issues` read per round — see the `batch`
    /// module.
    async fn query_tasks_batch(
        &self,
        asks: &[(TaskQuery, PageRequest)],
    ) -> Vec<Result<Page<Task>, SourceError>> {
        self.query_batched(asks).await
    }

    /// Every issue, project and document holding its metadata in a superseded spelling, sent one
    /// update writing it as the collapsed block — see the `migrate` module.
    async fn migrate_stored_forms(
        &self,
        dry_run: bool,
    ) -> Result<onetaskgraph_plugin_api::StoredFormMigration, SourceError> {
        self.migrate(dry_run).await
    }
    /// Nothing under `plans: project`, whose documents are Linear documents, and nothing sent.
    async fn record_document_titles(
        &self,
        title: &TitleTemplate,
        except: &[NativeId],
        dry_run: bool,
    ) -> Result<onetaskgraph_plugin_api::StoredFormMigration, SourceError> {
        if !self.issue_plans() {
            return Ok(onetaskgraph_plugin_api::StoredFormMigration::default());
        }
        self.record_titles(title, except, dry_run).await
    }

    /// What the last response this source received said about each rate-limit window, held
    /// as it came and never merged — empty before its first. No request is sent for it, so it
    /// spends nothing of Linear's allowance and is kept across a command's end, as the
    /// allowance it describes is not anybody's work. See the `quota` module.
    async fn quota(&self) -> Result<Vec<onetaskgraph_plugin_api::QuotaReading>, SourceError> {
        Ok(self
            .quota
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone())
    }

    /// The tokens its dependency walks spelled and the items its writes were answered with, and
    /// nothing else: what this source holds across a command is its [`Vocabulary`] — the team's
    /// id, its workflow states and the workspace's project statuses — which stays valid in
    /// normal use and is read afresh when a name misses. No issue, project, document or search
    /// answer outlives the call that read it but what a copy's batched origin read held, and the
    /// organization id it carried, which this drops too; and no write's answer outlives the
    /// command that wrote it, so the next command already reads each item as a person left it.
    async fn end_command(&self) -> Result<(), SourceError> {
        self.edges_versions().clear();
        self.forget_ahead();
        self.forget_origins_ahead(true);
        self.written
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.locations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.headings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        // A person may edit an issue between commands, so the whole issue a read answered is
        // never a later command's write context.
        self.contexts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.answered().clear();
        // A person may join the workspace between commands under a name refused before.
        self.forget_people_at_end_of_call();
        self.forget_unknown_people();
        Ok(())
    }
}

/// What a whole write's own answer says of the relations its item holds: none for an item it
/// created, and for one it rewrote the first page its selection read back.
fn held_relations<'a>(
    target: Option<&NativeId>,
    written: &'a Value,
) -> Result<HeldRelations<'a>, SourceError> {
    if target.is_none() {
        return Ok(HeldRelations::None);
    }
    written
        .get("relations")
        .filter(|relations| !relations.is_null())
        .map(|_| HeldRelations::Page(written))
        .ok_or_else(|| SourceError::Malformed {
            message: "a rewrite answered without the relations it was asked for".into(),
        })
}

/// Refuse a narrow project or document write whose payload names another item than the one it
/// was sent for, on the terms [`written_is`] refuses an issue's.
fn acknowledged(item: &Value, asked: &NativeId, root: MutationRoot) -> Result<(), SourceError> {
    let written = backend_id(item, "id")?;
    if written == asked.0 {
        return Ok(());
    }
    Err(SourceError::Malformed {
        message: format!(
            "{} for {asked} answered with the item {written}",
            root.as_str()
        ),
    })
}

/// Refuse a narrow write's payload naming an issue other than the one it was sent for.
///
/// An `issueUpdate` answering with another issue is not this write landing, so it is reported
/// as the malformed answer it is rather than as the task having been written.
fn written_is(issue: &Value, asked: &NativeId) -> Result<(), SourceError> {
    let written = backend_id(issue, "id")?;
    if written == asked.0 {
        return Ok(());
    }
    Err(SourceError::Malformed {
        message: format!("issueUpdate for {asked} answered with the issue {written}"),
    })
}

/// Why a project and a document carry neither [`Task::delivers`] nor [`Task::delivered_by`].
///
/// Only a task delivers or is delivered, so the two reserved keys name nothing a project or a
/// document has. A task keeps both in its description's metadata slot; anything else naming
/// one is refused by name rather than written.
const NO_DELIVERY: &str = "only a task delivers or is delivered, so neither list has a place \
                           on anything else";

/// The reserved delivery key `metadata` carries, if it carries one.
fn delivery_key_in(metadata: &std::collections::BTreeMap<String, Value>) -> Option<&'static str> {
    [TaskRef::DELIVERS_KEY, TaskRef::DELIVERED_BY_KEY]
        .into_iter()
        .find(|key| metadata.contains_key(*key))
}

/// A category as the wire spells it — `in-progress`, `queued` — for a message.
fn category_word(category: StatusCategory) -> String {
    serde_json::to_value(category)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{category:?}"))
}

impl LinearSource {
    /// The refusal a write naming `named` — a field or a reserved key — on a `what` gets.
    fn undeliverable(&self, named: &str, what: &str) -> SourceError {
        SourceError::Refused {
            message: format!(
                "source {} cannot carry {named} on a {what}: {NO_DELIVERY}; write the {what} \
                 without it",
                self.name
            ),
        }
    }

    /// Whether `task`, an issue read by id, holds a document under `plans: issue`: by id as in a
    /// listing, such an issue is never a task.
    fn holds_document(&self, task: &Task) -> Result<bool, SourceError> {
        Ok(self.issue_plans() && plans::kind_of(task)? == plans::IssueKind::Document)
    }

    /// The backend id of the issue `task` names, or `None` when this source holds no such
    /// issue — resolved by the read `get_task` makes, so a comment call and a task read cannot
    /// disagree about whether an issue is there. Under `plans: issue` a document is an issue too,
    /// and its comments are that issue's.
    ///
    /// The id Linear answers with rather than the one asked for, because `issue(id:)` also
    /// takes an identifier such as `ENG-1`, and the comment's own `issue{id}` is compared
    /// against — and a comment is created on — the backend id.
    async fn commented_issue(&self, task: &NativeId) -> Result<Option<NativeId>, SourceError> {
        Ok(self
            .issue_held(task, Read::Load)
            .await?
            .map(|(issue, _)| issue.id))
    }

    /// Whether `comment` is a comment on the issue `task` names.
    ///
    /// Asked before any edit or removal, so an id belonging to another issue — or to no
    /// issue, or to nothing — is answered as no such comment without a mutation reaching
    /// Linear. `commentUpdate` and `commentDelete` address a comment by its id alone, so
    /// without this a task named in error would edit or remove somebody else's comment.
    async fn comment_is_on(
        &self,
        task: &NativeId,
        comment: &NativeId,
    ) -> Result<bool, SourceError> {
        Ok(self.comment_on(task, comment).await?.is_some())
    }

    /// The body the comment `comment` holds, exactly as Linear holds it, when it is one of
    /// `task`'s own — the read [`Self::comment_is_on`] makes, answering with what it selected.
    async fn comment_on(
        &self,
        task: &NativeId,
        comment: &NativeId,
    ) -> Result<Option<String>, SourceError> {
        let Some(issue) = self.commented_issue(task).await? else {
            return Ok(None);
        };
        let data = self.send(graphql::COMMENT, json!({"id":comment.0})).await?;
        let held = optional(&data, "comment", |v| {
            Ok((comment_issue(v)?, str_at(v, "body")?.to_owned()))
        })?;
        Ok(held
            .filter(|(on, _)| on.as_ref() == Some(&issue))
            .map(|(_, body)| body))
    }

    /// The id of the user this source's key acts as, read once per source with [`VIEWER`].
    async fn viewer_id(&self) -> Result<String, SourceError> {
        if let Some(id) = self.viewer.get() {
            return Ok(id.clone());
        }
        let data = self.send(VIEWER, json!({})).await?;
        let id = str_at(
            data.get("viewer").ok_or_else(|| SourceError::Malformed {
                message: "missing viewer".into(),
            })?,
            "id",
        )?
        .to_owned();
        Ok(self.viewer.get_or_init(|| id).clone())
    }
}

impl LinearSource {
    /// The spelling this source's tokens take: [`change_token::Spelling::Attached`] while the
    /// store's cache stands in front of it.
    fn spelling(&self) -> change_token::Spelling {
        if self.attached() {
            change_token::Spelling::Attached
        } else {
            change_token::Spelling::Plain
        }
    }

    /// Whether the store's cache stands in front of this source.
    fn attached(&self) -> bool {
        self.attached.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The document a read sends: `plain`, or — while the cache stands in front of this source
    /// — its counterpart carrying what a `lin1` token's parts are read from.
    fn read_document(&self, plain: &'static str) -> &'static str {
        if !self.attached() {
            return plain;
        }
        match plain {
            ISSUES => graphql::ISSUES_CACHED,
            ISSUE => graphql::ISSUE_CACHED,
            graphql::ISSUE_DETAIL => graphql::ISSUE_DETAIL_CACHED,
            ISSUE_RELATIONS | graphql::ISSUE_DEPENDS_ON | graphql::ISSUE_DEPENDED_ON_BY => {
                graphql::ISSUE_RELATIONS_CACHED
            }
            PROJECTS => graphql::PROJECTS_CACHED,
            graphql::COUNTERPART_LOOKUPS => graphql::COUNTERPART_LOOKUPS_CACHED,
            PROJECT => graphql::PROJECT_CACHED,
            PROJECT_RELATIONS | graphql::PROJECT_DEPENDS_ON | graphql::PROJECT_DEPENDED_ON_BY => {
                graphql::PROJECT_RELATIONS_CACHED
            }
            other => other,
        }
    }

    /// The most rows a projects listing asks for: [`PROJECTS_CACHED_PAGE`] while the cache
    /// stands in front of this source, whose relations page prices each row higher, and
    /// [`MAX_PAGE_SIZE`] otherwise.
    fn projects_page(&self) -> u32 {
        if self.attached() {
            PROJECTS_CACHED_PAGE
        } else {
            MAX_PAGE_SIZE
        }
    }

    /// [`Coverage::Covered`](onetaskgraph_plugin_api::Coverage::Covered) while the cache stands
    /// in front of this source, and uncovered for `reason` otherwise.
    fn attached_coverage(&self, reason: &str) -> onetaskgraph_plugin_api::Coverage {
        if self.attached() {
            onetaskgraph_plugin_api::Coverage::Covered
        } else {
            onetaskgraph_plugin_api::Coverage::Uncovered {
                reason: reason.to_owned(),
            }
        }
    }

    /// Hold what `payload` — a long-form write's own answer — says Linear now stores as the
    /// content of `record` `id`, its slot taken off exactly as a read takes it off.
    ///
    /// # Errors
    ///
    /// [`SourceError::Malformed`] naming the field when the answer leaves out the long form the
    /// write selected, gives it as anything but a string or a null, or ends it in a slot no read
    /// could take a content out of: the write landed, and what it stored cannot be vouched for.
    fn hold_stored(
        &self,
        record: MetadataRecord,
        id: &NativeId,
        payload: &Value,
    ) -> Result<(), SourceError> {
        let field = match record {
            MetadataRecord::Task => "description",
            MetadataRecord::Project | MetadataRecord::Document => "content",
        };
        let malformed = |problem: &str| SourceError::Malformed {
            message: format!(
                "the answer to a write of {} {} {problem} `{field}`",
                record.noun(),
                id.0
            ),
        };
        let long_form = match payload.get(field) {
            Some(Value::String(long_form)) => Some(long_form.clone()),
            Some(Value::Null) => None,
            Some(_) => return Err(malformed("gave a non-string")),
            None => return Err(malformed("left out the selected")),
        };
        let (content, metadata) = metadata_description(long_form)?;
        // Under `plans: issue` a plan and a document are issues, written as tasks: what Linear
        // stored is held under the record each reads as too, as that record reads it.
        if self.issue_plans() && record == MetadataRecord::Task {
            let viewed = match plans::kind_by(id, &metadata)? {
                plans::IssueKind::Document => Some((MetadataRecord::Document, content.clone())),
                plans::IssueKind::Project => Some((
                    MetadataRecord::Project,
                    if metadata.get(ADOPTED_KEY) == Some(&Value::Bool(true)) {
                        content
                            .as_deref()
                            .and_then(|text| plans::split_adopted(text).1)
                    } else {
                        content.clone()
                    },
                )),
                plans::IssueKind::Task => None,
            };
            if let Some((viewed, text)) = viewed {
                self.stored
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert((viewed, id.clone()), text.unwrap_or_default());
            }
        }
        self.stored
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((record, id.clone()), content.unwrap_or_default());
        if let Some(url) = payload.get("url").and_then(Value::as_str) {
            self.locations
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert((record, id.clone()), url.to_owned());
        }
        // Held whole only where the answer selected what a read maps.
        let whole = match record {
            MetadataRecord::Task | MetadataRecord::Document => payload.get("title").is_some(),
            MetadataRecord::Project => payload.get("name").is_some(),
        };
        self.note_answered(record, id, whole.then_some(payload));
        let mut written = self
            .written
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if whole {
            written.insert((record, id.clone()), payload.clone());
        } else {
            written.remove(&(record, id.clone()));
        }
        Ok(())
    }

    fn answered(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<(MetadataRecord, NativeId), Answered>>
    {
        // A memo of what responses said: one a panic left behind is read as it stands.
        self.answered
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Note what a long-form write of the `record` `id` was answered with — the whole item
    /// when its selection carried one, and nothing it can vouch for otherwise.
    fn note_answered(&self, record: MetadataRecord, id: &NativeId, payload: Option<&Value>) {
        let answered = payload.map(|payload| match record {
            MetadataRecord::Task => {
                let task = map_task(
                    payload,
                    &self.name,
                    &self.statuses,
                    self.spelling(),
                    self.assignees,
                )
                .ok();
                Answered {
                    version: task.as_ref().and_then(|task| task.version.clone()),
                    task,
                }
            }
            MetadataRecord::Project => Answered {
                version: map_project(payload, &self.statuses, self.spelling())
                    .ok()
                    .and_then(|project| project.version),
                task: None,
            },
            MetadataRecord::Document => Answered {
                version: map_document(payload)
                    .ok()
                    .and_then(|document| document.version),
                task: None,
            },
        });
        let mut held = self.answered();
        match answered {
            Some(answered) => {
                held.insert((record, id.clone()), answered);
            }
            None => {
                held.remove(&(record, id.clone()));
            }
        }
    }

    /// Forget the token an earlier answer gave `id`: a later write of its relations moves what
    /// a read would spell, and Linear's answer to that write does not say what.
    fn unknown_version(&self, id: &NativeId) {
        for answered in self
            .answered()
            .iter_mut()
            .filter(|((_, held), _)| held == id)
            .map(|(_, answered)| answered)
        {
            answered.version = None;
            if let Some(task) = answered.task.as_mut() {
                task.version = None;
            }
        }
    }

    /// What the copy's read ahead read of the `record` `id`, taken.
    fn take_ahead(&self, record: MetadataRecord, id: &NativeId) -> Option<Value> {
        self.ahead
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&(record, id.clone()))
    }

    /// The forward relations page the copy's read ahead read beside the item `id` of `root`,
    /// taken, as the data a relations read of it answers.
    fn take_edges_ahead(&self, root: DependencyRoot, id: &NativeId) -> Option<Value> {
        let (record, field) = match root {
            DependencyRoot::Issue => (MetadataRecord::Task, "issue"),
            DependencyRoot::Project => (MetadataRecord::Project, "project"),
        };
        self.edges_ahead
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&(record, id.clone()))
            .map(|value| json!({ field: value }))
    }

    /// Let go of everything the copy's read ahead holds.
    fn forget_ahead(&self) {
        self.ahead
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.edges_ahead
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }

    /// The whole item the latest long-form write of the `record` `id` was answered with,
    /// taken; see [`Self::written`].
    fn take_written(&self, record: MetadataRecord, id: &NativeId) -> Option<Value> {
        self.written
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&(record, id.clone()))
    }

    fn edges_versions(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<EdgesRead, String>> {
        // A memo of what responses spelled: one a panic left behind is read as it stands.
        self.edges_versions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Note what one page of a dependency walk of the `root` item `id` in `direction` answered,
    /// `data` being the response: its token, for the walk's first page; and, for a later one,
    /// whether it still agrees with the token the first page spelled — the recorded far ends'
    /// page, read from a long form a change of which moves the time the token carries, keeps it
    /// only while the rest of the token before its relations part is the same, and a page of
    /// relations past the first ends it.
    fn note_edges_version(
        &self,
        root: DependencyRoot,
        direction: Direction,
        id: &NativeId,
        data: &Value,
        page: WalkPage,
    ) {
        if !self.attached() {
            return;
        }
        let item = data.get(root.as_str()).unwrap_or(&Value::Null);
        let (whole, before_relations) = match root {
            DependencyRoot::Issue => (
                change_token::task(item, change_token::Spelling::Attached),
                change_token::task_before_relations(item),
            ),
            DependencyRoot::Project => (
                change_token::project_token(item, change_token::Spelling::Attached),
                change_token::project_before_relations(item),
            ),
        };
        let read = (root, direction, id.clone());
        let mut versions = self.edges_versions();
        match page {
            WalkPage::First => match whole {
                Some(token) => {
                    versions.insert(read, token);
                }
                None => {
                    versions.remove(&read);
                }
            },
            WalkPage::Recorded => {
                let agrees = versions.get(&read).is_some_and(|held| {
                    before_relations.as_deref() == Some(change_token::without_relations(held))
                });
                if !agrees {
                    versions.remove(&read);
                }
            }
            WalkPage::Later => {
                versions.remove(&read);
            }
        }
    }
}

/// What a write's own answer said one item holds, for [`TaskSource::written_task`] and
/// [`TaskSource::written_version`].
#[derive(Clone)]
struct Answered {
    /// The item's token after the write, when the answer vouched for one.
    version: Option<String>,
    /// The task, for a task whose answer carried it whole.
    task: Option<Task>,
}

/// What one read of an item by id is for, which decides whether an attached cache widens it.
#[derive(Clone, Copy)]
enum Read {
    /// A load a caller asked for, whose answer the cache fills an entry from.
    Load,
    /// A write's own read of its target, which fills nothing.
    ForWrite,
}

/// Which page of a forward-edge walk a response answered.
#[derive(Clone, Copy)]
enum WalkPage {
    /// The first, with the first page of relations.
    First,
    /// The recorded far ends, after every relation.
    Recorded,
    /// A page of relations past the first.
    Later,
}

impl LinearSource {
    /// One issue as this source reads it, beside its raw `description` — or `None` for an
    /// issue Linear does not hold, has trashed, or that is outside the project this source is
    /// scoped to.
    ///
    /// Every read of one issue goes through here, so a status, a content, a metadata and a
    /// rendering write all answer "no such task" on exactly the terms `get_task` does. Only a
    /// [`Read::Load`] sends the document an attached cache widens: a write's own read of its
    /// target fills no entry, so the token's parts would only add complexity, and the task it
    /// answers carries no version while the cache is attached.
    async fn issue_held(
        &self,
        id: &NativeId,
        read: Read,
    ) -> Result<Option<(Task, Option<String>)>, SourceError> {
        if let Some(issue) = self.take_ahead(MetadataRecord::Task, id) {
            return Ok(optional(&json!({"issue": issue}), "issue", |v| {
                Ok((
                    map_task(
                        v,
                        &self.name,
                        &self.statuses,
                        self.spelling(),
                        self.assignees,
                    )?,
                    optional_string(v, "description")?,
                ))
            })?
            .filter(|(task, _)| self.in_scope(task.project.as_ref())));
        }
        let document = match read {
            Read::Load => self.read_document(ISSUE),
            Read::ForWrite => {
                if let Some(issue) = self.take_written(MetadataRecord::Task, id) {
                    return Ok(Some((
                        map_task(
                            &issue,
                            &self.name,
                            &self.statuses,
                            self.spelling(),
                            self.assignees,
                        )?,
                        optional_string(&issue, "description")?,
                    ))
                    .filter(|(task, _)| self.in_scope(task.project.as_ref())));
                }
                ISSUE
            }
        };
        let Some(data) = self
            .send_to_read(document, json!({"id":id.0}), Refusal::entity_missing)
            .await?
        else {
            return Ok(None);
        };
        if let Some(issue) = data.get("issue").filter(|issue| !issue.is_null()) {
            self.remember_context(id, issue);
        }
        Ok(optional(&data, "issue", |v| {
            Ok((
                map_task(
                    v,
                    &self.name,
                    &self.statuses,
                    self.spelling(),
                    self.assignees,
                )?,
                optional_string(v, "description")?,
            ))
        })?
        .filter(|(task, _)| self.in_scope(task.project.as_ref())))
    }

    /// Keep `issue`, as a read or a write of `id` answered it whole, for `write_context`.
    fn remember_context(&self, id: &NativeId, issue: &Value) {
        if issue.get("description").is_some() && issue.get("state").is_some() {
            self.contexts
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(id.clone(), issue.clone());
        }
    }

    /// [`Self::issue_held`] for a write, with the resolution a status write needs read in the
    /// same request — [`graphql::ISSUE_RESOLVED`] — and held as [`Self::vocabulary`] holds it,
    /// only when it read completely. A source with no team configured reads the issue alone,
    /// and its status write is refused as it always was.
    async fn issue_resolving(
        &self,
        id: &NativeId,
    ) -> Result<Option<(Task, Option<String>)>, SourceError> {
        let Some(team) = self.team.as_ref() else {
            return self.issue_held(id, Read::ForWrite).await;
        };
        let Some(data) = self
            .send_to_read(
                graphql::ISSUE_RESOLVED,
                json!({"id":id.0,"key":team.0}),
                Refusal::entity_missing,
            )
            .await?
        else {
            return Ok(None);
        };
        let read = std::sync::Arc::new(self.read_vocabulary(&data, &team.0).await?);
        if let Some(key) = self.shared_key() {
            shared::vocabularies().insert(key, read.clone());
        }
        *self
            .vocabulary
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(read);
        Ok(optional(&data, "issue", |v| {
            Ok((
                map_task(
                    v,
                    &self.name,
                    &self.statuses,
                    self.spelling(),
                    self.assignees,
                )?,
                optional_string(v, "description")?,
            ))
        })?
        .filter(|(task, _)| self.in_scope(task.project.as_ref())))
    }

    /// One issue and the page of its comments `page` names, in one request, on the terms of
    /// [`Self::issue_held`] and [`TaskSource::task_comments`] both.
    async fn issue_detail(
        &self,
        id: &NativeId,
        page: &PageRequest,
    ) -> Result<Option<TaskDetailRead>, SourceError> {
        if page.limit == 0 {
            return Err(SourceError::Config {
                message: "a page limit of 0 is not a page; ask for at least 1 comment".to_owned(),
            });
        }
        let Some(data) = self
            .send_to_read(
                self.read_document(graphql::ISSUE_DETAIL),
                json!({"id":id.0,"last":page.limit.min(MAX_PAGE_SIZE),"before":page.cursor.as_ref().map(|c|&c.0)}),
                Refusal::entity_missing,
            )
            .await?
        else {
            return Ok(None);
        };
        Ok(optional(&data, "issue", |v| {
            let mut task = map_task(
                v,
                &self.name,
                &self.statuses,
                self.spelling(),
                self.assignees,
            )?;
            // A page resumed from a cursor is not the whole of the comments, so with the cache
            // attached — whose token carries their digest — it vouches for no version.
            if self.attached() && page.cursor.is_some() {
                task.version = None;
            }
            Ok((task, comment_page(v)?))
        })?
        .filter(|(task, _)| self.in_scope(task.project.as_ref()))
        .map(|(task, comments)| TaskDetailRead {
            task,
            comments: Some(Ok(Some(comments))),
        }))
    }

    /// One project and its raw `content`, on the terms of [`Self::issue_held`]: a source
    /// scoped to one project holds that one alone.
    async fn project_held(
        &self,
        id: &NativeId,
        read: Read,
    ) -> Result<Option<(Project, Option<String>)>, SourceError> {
        if let Some(project) = self.take_ahead(MetadataRecord::Project, id) {
            return Ok(optional(&json!({"project": project}), "project", |v| {
                Ok((
                    map_project(v, &self.statuses, self.spelling())?,
                    optional_string(v, "content")?,
                ))
            })?
            .filter(|(project, _)| self.in_scope(Some(&project.id))));
        }
        let document = match read {
            Read::Load => self.read_document(PROJECT),
            Read::ForWrite => {
                if let Some(project) = self.take_written(MetadataRecord::Project, id) {
                    return Ok(Some((
                        map_project(&project, &self.statuses, self.spelling())?,
                        optional_string(&project, "content")?,
                    ))
                    .filter(|(project, _)| self.in_scope(Some(&project.id))));
                }
                PROJECT
            }
        };
        let Some(data) = self
            .send_to_read(document, json!({"id":id.0}), Refusal::project_missing)
            .await?
        else {
            return Ok(None);
        };
        Ok(optional(&data, "project", |v| {
            Ok((
                map_project(v, &self.statuses, self.spelling())?,
                optional_string(v, "content")?,
            ))
        })?
        .filter(|(project, _)| self.in_scope(Some(&project.id))))
    }

    /// One document and its raw `content`, on the terms of [`Self::issue_held`].
    async fn document_held(
        &self,
        id: &NativeId,
    ) -> Result<Option<(Document, Option<String>)>, SourceError> {
        // Read as an optional although the pinned `document(id:)` returns `Document!`, for
        // the reason `delete_task` records: Linear answers an id naming nothing with an
        // errored response rather than a null, and reading the null defensively is what
        // keeps a responder that does answer one from being a malformed-response failure.
        if let Some(document) = self
            .take_written(MetadataRecord::Document, id)
            .or_else(|| self.take_ahead(MetadataRecord::Document, id))
        {
            return Ok(Some((
                map_document(&document)?,
                optional_string(&document, "content")?,
            ))
            .filter(|(document, _)| self.in_scope(document.project.as_ref())));
        }
        let Some(data) = self
            .send_to_read(DOCUMENT, json!({"id":id.0}), Refusal::document_missing)
            .await?
        else {
            return Ok(None);
        };
        Ok(optional(&data, "document", |v| {
            Ok((map_document(v)?, optional_string(v, "content")?))
        })?
        .filter(|(document, _)| self.in_scope(document.project.as_ref())))
    }

    /// One Linear document's rendering: one read, and one `documentUpdate` carrying the content
    /// alone — its assets uploaded and linked when it carries them, and its title template kept
    /// as the metadata entry it is here when it states one.
    async fn rendered_document(
        &self,
        id: &NativeId,
        content: &str,
        provenance: &Value,
        assets: Option<&onetaskgraph_plugin_api::AssetWrite>,
        title_template: Option<&TitleTemplate>,
    ) -> Result<Option<onetaskgraph_plugin_api::AssetsWritten>, SourceError> {
        let Some((item, held)) = self.document_held(id).await? else {
            return Ok(None);
        };
        let (_, mut metadata) = metadata_description(held.clone())?;
        metadata.insert(MetadataKey::TEMPLATE_KEY.to_owned(), provenance.clone());
        if let Some(title_template) = title_template {
            title_template.record(&mut metadata);
        }
        let content = match assets {
            Some(assets) => {
                self.hold_document_upload(Some(&item.id), None).await?;
                let uploads = self.upload_assets(assets).await?;
                onetaskgraph_plugin_api::serve_asset_references(content, &mut metadata, &uploads)
            }
            None => content.to_owned(),
        };
        let written = Self::described(Some(&content), &metadata)?;
        if assets.is_some() || written != held {
            self.write_document_content(&item.id, written.as_deref())
                .await?;
        }
        Ok(Some(onetaskgraph_plugin_api::AssetsWritten {
            id: item.id,
            content: Some(content),
        }))
    }

    /// Send one issue's new `description` alone, and nothing else about it, answering the issue
    /// as the write's own answer selected it.
    async fn write_description_alone(
        &self,
        id: &NativeId,
        description: Option<&str>,
    ) -> Result<Value, SourceError> {
        self.write_issue_text(id, None, description).await
    }

    /// Send one issue's new `description`, and its `title` beside it when one is given, and
    /// nothing else about it, answering the issue as the write's own answer selected it.
    async fn write_issue_text(
        &self,
        id: &NativeId,
        title: Option<&str>,
        description: Option<&str>,
    ) -> Result<Value, SourceError> {
        let mut input = json!({"description":description});
        if let Some(title) = title {
            input["title"] = Value::String(title.to_owned());
        }
        let data = self
            .send(graphql::ISSUE_UPDATE, json!({"id":id.0,"input":input}))
            .await?;
        let issue = mutation_payload(&data, MutationRoot::IssueUpdate)?
            .get("issue")
            .filter(|issue| !issue.is_null())
            .ok_or_else(|| SourceError::Malformed {
                message: "missing issueUpdate.issue".into(),
            })?;
        written_is(issue, id)?;
        self.hold_stored(MetadataRecord::Task, id, issue)?;
        Ok(issue.clone())
    }

    /// Send one project's new `content` alone, answering the project as the write's own answer
    /// selected it.
    async fn write_project_content(
        &self,
        id: &NativeId,
        content: Option<&str>,
    ) -> Result<Value, SourceError> {
        let data = self
            .send(
                graphql::PROJECT_UPDATE,
                json!({"id":id.0,"input":{"content":content}}),
            )
            .await?;
        let project = mutation_payload(&data, MutationRoot::ProjectUpdate)?
            .get("project")
            .filter(|project| !project.is_null())
            .ok_or_else(|| SourceError::Malformed {
                message: "missing projectUpdate.project".into(),
            })?;
        acknowledged(project, id, MutationRoot::ProjectUpdate)?;
        self.hold_stored(MetadataRecord::Project, id, project)?;
        Ok(project.clone())
    }

    /// Send one document's new `content` alone, answering the document as the write's own
    /// answer selected it.
    async fn write_document_content(
        &self,
        id: &NativeId,
        content: Option<&str>,
    ) -> Result<Value, SourceError> {
        let data = self
            .send(
                graphql::DOCUMENT_UPDATE,
                json!({"id":id.0,"input":{"content":content}}),
            )
            .await?;
        let document = mutation_payload(&data, MutationRoot::DocumentUpdate)?
            .get("document")
            .filter(|document| !document.is_null())
            .ok_or_else(|| SourceError::Malformed {
                message: "missing documentUpdate.document".into(),
            })?;
        acknowledged(document, id, MutationRoot::DocumentUpdate)?;
        self.hold_stored(MetadataRecord::Document, id, document)?;
        Ok(document.clone())
    }

    /// What `sources fields` reports — and, with `apply`, does first: every name the mapping
    /// gives each kind, checked against that kind's vocabulary, each missing one created when
    /// `apply` asks.
    ///
    /// Created one at a time, tasks' then projects', each in category order, so a create Linear
    /// refuses stops the run with every name before it created and reported so. A name present
    /// under another type is reported with its type and left exactly as it is: nothing here
    /// renames, retypes or deletes.
    async fn status_names(&self, apply: bool) -> Result<StatusNamesReport, SourceError> {
        let team = self.team.clone().ok_or_else(|| SourceError::Refused {
            message: format!(
                "source {} needs config.team to report its status names",
                self.name
            ),
        })?;
        let owned = self.team_statuses(&team.0).await?;
        if let Some(project) = self.home.as_ref() {
            self.project_visible(&project.0).await?;
        }
        let (mut vocabulary, _) = self.vocabulary(false).await?;
        if apply && owned.inherited() {
            // Linear refuses every workflow state created on a sub-team that inherits them, so
            // none is sent: the refusal names what is missing and the team it can be added to.
            let mut missing = Vec::new();
            for (_, name) in self.statuses.names(ItemKind::Task) {
                if vocabulary
                    .find(ItemKind::Task, name.as_str(), &self.name)?
                    .is_none()
                    && !missing.contains(&name.as_str())
                {
                    missing.push(name.as_str());
                }
            }
            if !missing.is_empty() {
                return Err(SourceError::Refused {
                    message: format!(
                        "source {} cannot create the workflow states {missing:?} on team {}: it \
                         takes its statuses from team {} ({}), and Linear refuses a workflow \
                         state created on a sub-team that inherits them; nothing was written; \
                         next: add them to team {} in Linear, where every team inheriting its \
                         statuses then has them, or run `onetaskgraph sources fields --apply` \
                         on a source whose team is {}",
                        self.name,
                        owned.team.key,
                        owned.owner.key,
                        owned.owner.name,
                        owned.owner.key,
                        owned.owner.key,
                    ),
                });
            }
        }
        let mut names = Vec::new();
        let mut refused = None;
        for kind in [ItemKind::Task, ItemKind::Project] {
            for (category, name) in self.statuses.names(kind) {
                let found = vocabulary
                    .find(kind, name.as_str(), &self.name)?
                    .map(|held| held.kind.clone());
                let mut mapped = MappedStatusName {
                    kind,
                    category,
                    name: name.clone(),
                    found: found.map_or(Found::Missing, Found::Present),
                };
                if apply && refused.is_none() && mapped.found == Found::Missing {
                    match self
                        .create_status_name(kind, category, name.as_str(), &vocabulary)
                        .await
                    {
                        Ok(created) => {
                            mapped.found = Found::Created(created.held().kind.clone());
                            self.remember(&created);
                            // Here too, so the next project status goes after this one even
                            // when nothing is held.
                            std::sync::Arc::make_mut(&mut vocabulary).add(created);
                        }
                        Err(error) => {
                            refused = Some(RefusedCreate {
                                kind,
                                name: name.clone(),
                                message: error.to_string(),
                            });
                        }
                    }
                }
                names.push(mapped);
            }
        }
        Ok(StatusNamesReport {
            source: self.name.clone(),
            team,
            status_team: owned.owner,
            names,
            refused,
            metadata_fields: self
                .metadata_fields
                .iter()
                .map(|entry| SectionFieldReport {
                    field: entry.field().to_owned(),
                    key: entry.key().to_owned(),
                    path: entry.path().to_vec(),
                    carried: SectionCarried::Section,
                })
                .collect(),
        })
    }

    /// Create one name of `kind` — a workflow state on the vocabulary's team, or a project
    /// status of the workspace placed after its last — of the type its category derives, in
    /// the fixed colour every created name takes.
    async fn create_status_name(
        &self,
        kind: ItemKind,
        category: StatusCategory,
        name: &str,
        vocabulary: &Vocabulary,
    ) -> Result<Created, SourceError> {
        let kind_of = created_type(category, kind);
        let (query, input, root, payload) = match kind {
            ItemKind::Task => (
                graphql::WORKFLOW_STATE_CREATE,
                json!({"teamId": vocabulary.team.0, "name": name, "type": kind_of,
                       "color": CREATED_COLOR}),
                MutationRoot::WorkflowStateCreate,
                "workflowState",
            ),
            ItemKind::Project => (
                graphql::PROJECT_STATUS_CREATE,
                json!({"name": name, "type": kind_of, "color": CREATED_COLOR,
                       "position": vocabulary.last_position + 1.0}),
                MutationRoot::ProjectStatusCreate,
                "status",
            ),
        };
        let data = self.send(query, json!({ "input": input })).await?;
        let created = mutation_payload(&data, root)?
            .get(payload)
            .filter(|created| !created.is_null())
            .ok_or_else(|| SourceError::Malformed {
                message: format!("missing {}.{payload}", root.as_str()),
            })?;
        let held = Held::read(created)?;
        // Held only as what was asked for: an answer naming another name or type would be
        // remembered as this mapping's name, and reported created, when it is not.
        if held.name.as_str() != name || held.kind != kind_of {
            return Err(SourceError::Malformed {
                message: format!(
                    "Linear answered the create of {} {name:?} of type {kind_of} with {:?} of \
                     type {}",
                    vocabulary_word(kind),
                    held.name.as_str(),
                    held.kind
                ),
            });
        }
        Ok(match kind {
            ItemKind::Task => Created::State(held),
            // Placed where Linear says it put it, so the next one goes after.
            ItemKind::Project => Created::Status {
                position: position_of(created)?,
                held,
            },
        })
    }
}

/// `held` with its trailing metadata slot replaced by one holding exactly `slot`, and every
/// byte above the slot exactly as it was — or with a slot appended after one blank line where
/// it had none, and the slot taken off, with the one blank line that set it off, where `slot`
/// is empty.
///
/// The one place a narrow metadata write composes a long-form field, so a metadata set, a
/// `delivered_by` write and a copy-link record move nothing a person wrote.
fn reslotted(
    held: Option<&str>,
    slot: &std::collections::BTreeMap<String, Value>,
) -> Result<Option<String>, SourceError> {
    let held = held.unwrap_or_default();
    let Some(slot::Tail { start, .. }) = slot::tail(held)? else {
        return LinearSource::described((!held.is_empty()).then_some(held), slot);
    };
    let above = &held[..start];
    if slot.is_empty() {
        let visible = content_above(above);
        return Ok((!visible.is_empty()).then(|| visible.to_owned()));
    }
    // A legacy comment slot may stand after a fence its content left open; the block may not.
    if slot::leaves_fence_open(above) {
        return Err(open_fence_refusal());
    }
    Ok(Some(format!("{above}{}", slot::slot_text(slot)?)))
}

/// The address a new upload's URL is spelled at before it is uploaded, as long as the one
/// `fileUpload` answers: three UUIDs under Linear's file storage host.
const PREDICTED_UPLOAD_URL: &str = "https://uploads.linear.app/00000000-0000-0000-0000-000000000000/00000000-0000-0000-0000-000000000000/00000000-0000-0000-0000-000000000000";

/// `content` and `metadata` as a write carrying `assets` sends them: every reference rewritten
/// to its recorded URL, or to one as long as an upload's for an asset not uploaded yet.
fn served(
    content: Option<&str>,
    metadata: &std::collections::BTreeMap<String, Value>,
    assets: Option<&onetaskgraph_plugin_api::AssetWrite>,
) -> (Option<String>, std::collections::BTreeMap<String, Value>) {
    let mut metadata = metadata.clone();
    let Some(assets) = assets else {
        return (content.map(str::to_owned), metadata);
    };
    let mut uploads = onetaskgraph_plugin_api::AssetUploads::default();
    for asset in &assets.assets {
        let url = assets
            .recorded_assets
            .as_ref()
            .and_then(|recorded| recorded.reusable(&asset.name, &asset.sha256))
            .unwrap_or(PREDICTED_UPLOAD_URL)
            .to_owned();
        uploads.0.insert(
            asset.name.clone(),
            onetaskgraph_plugin_api::AssetUpload {
                sha256: asset.sha256.clone(),
                url,
            },
        );
    }
    let served = onetaskgraph_plugin_api::serve_asset_references(
        content.unwrap_or_default(),
        &mut metadata,
        &uploads,
    );
    (content.map(|_| served), metadata)
}

/// The size of a composed long form, in characters, and no limit: Linear states none for an
/// issue's description, a project's content or a document's.
fn body_size(
    composed: Result<Option<String>, SourceError>,
) -> Option<onetaskgraph_plugin_api::BodySize> {
    let size = composed.ok()?.map_or(0, |body| body.chars().count());
    Some(onetaskgraph_plugin_api::BodySize {
        size: u64::try_from(size).unwrap_or(u64::MAX),
        limit: None,
    })
}

/// Hold `entries` under `key` in one slot's metadata, or no such key when there are none.
fn set_task_list(
    metadata: &mut std::collections::BTreeMap<String, Value>,
    key: &str,
    entries: &[TaskRef],
) {
    if entries.is_empty() {
        metadata.remove(key);
    } else {
        metadata.insert(
            key.to_owned(),
            Value::Array(
                entries
                    .iter()
                    .map(|entry| Value::String(entry.as_str().to_owned()))
                    .collect(),
            ),
        );
    }
}

/// One page of an issue's comments, oldest first.
///
/// Linear answered newest first, walking backwards from `before`, so the page is reversed
/// and the next cursor is the one *behind* it; see the ruling on comments in this crate's
/// module documentation for why the walk runs that way.
fn comment_page(v: &Value) -> Result<Page<Comment>, SourceError> {
    let c = v.get("comments").ok_or_else(|| SourceError::Malformed {
        message: "missing comments connection".into(),
    })?;
    let mut items = c
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| SourceError::Malformed {
            message: "missing comment nodes".into(),
        })?
        .iter()
        .map(map_comment)
        .collect::<Result<Vec<_>, _>>()?;
    items.reverse();
    let info = c.get("pageInfo").ok_or_else(|| SourceError::Malformed {
        message: "missing pageInfo".into(),
    })?;
    let older = info
        .get("hasPreviousPage")
        .and_then(Value::as_bool)
        .ok_or_else(|| SourceError::Malformed {
            message: "missing boolean pageInfo.hasPreviousPage".into(),
        })?;
    let next = if older {
        Some(Cursor(str_at(info, "startCursor")?.into()))
    } else {
        None
    };
    Ok(Page { items, next })
}

fn map_comment(v: &Value) -> Result<Comment, SourceError> {
    let author = match v.get("user") {
        None => {
            return Err(SourceError::Malformed {
                message: "missing comment user field".into(),
            });
        }
        // An integration or a bot: Linear names no user, and this source invents none.
        Some(Value::Null) => None,
        Some(user) => Some(str_at(user, "displayName")?.to_owned()),
    };
    // A comment a copy wrote here carries its origin as the hidden marker at the end of its
    // body — Linear sets every comment's author and times itself — and is read back with the
    // marker taken out and reported as its origin.
    Ok(Comment {
        origin: None,
        id: NativeId(backend_id(v, "id")?.into()),
        author,
        created_at: time(v, "createdAt")?,
        updated_at: time(v, "updatedAt")?,
        body: str_at(v, "body")?.into(),
        url: optional_string(v, "url")?,
    }
    .unmarked())
}

/// The comment a `commentCreate` or `commentUpdate` answered with, as Linear now holds it.
fn written_comment(data: &Value, root: MutationRoot) -> Result<Comment, SourceError> {
    let comment = mutation_payload(data, root)?
        .get("comment")
        .ok_or_else(|| SourceError::Malformed {
            message: format!("missing {}.comment", root.as_str()),
        })?;
    map_comment(comment)
}

/// One document comment as Linear answers it, marked whether `viewer` — the id of the user
/// this source's key acts as — wrote it. A comment an integration wrote names no user.
fn document_comment(v: &Value, viewer: &str) -> Result<DocumentComment, SourceError> {
    let written_by = match v.get("user") {
        Some(Value::Null) | None => WrittenBy::Another,
        Some(user) if str_at(user, "id")? == viewer => WrittenBy::ThisSource,
        Some(_) => WrittenBy::Another,
    };
    Ok(DocumentComment {
        comment: map_comment(v)?,
        written_by,
    })
}

/// The document comment a `commentCreate` or `commentUpdate` answered with.
fn written_document_comment(
    data: &Value,
    root: MutationRoot,
    viewer: &str,
) -> Result<DocumentComment, SourceError> {
    let comment = mutation_payload(data, root)?
        .get("comment")
        .ok_or_else(|| SourceError::Malformed {
            message: format!("missing {}.comment", root.as_str()),
        })?;
    document_comment(comment, viewer)
}

/// The issue a comment is on, or `None` for a comment on something else — a project, a
/// document, an update — which is a comment no task of this source has.
fn comment_issue(v: &Value) -> Result<Option<NativeId>, SourceError> {
    match v.get("issue") {
        None => Err(SourceError::Malformed {
            message: "missing comment issue field".into(),
        }),
        Some(Value::Null) => Ok(None),
        Some(issue) => Ok(Some(NativeId(backend_id(issue, "id")?.into()))),
    }
}

/// Linear relates one Linear item to another and nothing else, so an edge whose far end
/// is in a different source is the one edge no `relations` entry can hold. Those edges
/// are read from the near item's own [`DependencyEdge::RECORDED_KEY`] metadata, and they
/// are served *after* the native relations are spent: a page under this cursor is the
/// recorded tail of the same walk, which keeps the native pages exactly what they were.
const RECORDED_CURSOR: &str = "onetaskgraph.depends_on:";

impl LinearSource {
    async fn dependencies(
        &self,
        query: &str,
        root: DependencyRoot,
        id: &NativeId,
        direction: Direction,
        page: &PageRequest,
    ) -> Result<Page<DependencyEdge>, SourceError> {
        // A cached document's token vouches only for a first page of at most
        // `change_token::PAGE` rows, and Linear prices a relations connection by the rows it is
        // asked for, so a cached read asks for that many: a wider page buys the cache nothing.
        // An item with more takes another request per page, which the hour budget counts.
        let ceiling = if matches!(
            query,
            graphql::ISSUE_RELATIONS_CACHED | graphql::PROJECT_RELATIONS_CACHED
        ) {
            u32::try_from(change_token::PAGE).unwrap_or(MAX_PAGE_SIZE)
        } else {
            MAX_PAGE_SIZE
        };
        let limit = page.limit.min(ceiling);
        let cursor = page.cursor.as_ref().map(|c| c.0.as_str());
        if let Some(offset) = cursor.and_then(|c| c.strip_prefix(RECORDED_CURSOR)) {
            // This cursor resumes the *forward* tail and only a forward walk ever issues
            // one, so a reverse read carrying it is resuming a walk it did not come from.
            // Serving it would answer a reverse read with forward edges, which is the one
            // thing a recorded edge must never do — its reverse is derived from the far
            // end and is never written down here.
            if direction != Direction::DependsOn {
                return Err(SourceError::Malformed {
                    message: format!(
                        "{RECORDED_CURSOR}{offset} resumes recorded forward edges, which a                          reverse dependency read never issues; resume it in the direction                          that reported it"
                    ),
                });
            }
            let offset: usize = offset.parse().map_err(|_| SourceError::Malformed {
                message: format!("{RECORDED_CURSOR}{offset} is not a recorded-edge cursor"),
            })?;
            let d = self
                .send(query, json!({"id":id.0,"first":1,"after":null}))
                .await?;
            self.note_edges_version(root, direction, id, &d, WalkPage::Recorded);
            return Ok(recorded_page(
                recorded(&d, root, id, &self.name)?,
                offset,
                limit as usize,
            ));
        }
        let ahead = (cursor.is_none()
            && direction == Direction::DependsOn
            && limit == MAX_PAGE_SIZE
            && matches!(
                query,
                graphql::ISSUE_DEPENDS_ON | graphql::PROJECT_DEPENDS_ON
            ))
        .then(|| self.take_edges_ahead(root, id))
        .flatten();
        let d = match ahead {
            Some(d) => d,
            None => {
                self.send(query, json!({"id":id.0,"first":limit,"after":cursor}))
                    .await?
            }
        };
        let walked = if cursor.is_none() {
            WalkPage::First
        } else {
            WalkPage::Later
        };
        self.note_edges_version(root, direction, id, &d, walked);
        let mut answered = relation_page(&d, root, id, direction)?;
        // A `related` relation mirroring a link the issue holds is the link's, not a dependency.
        if matches!(root, DependencyRoot::Issue) {
            let mirrors =
                self.mirrored_in(d.pointer("/issue/description").and_then(Value::as_str))?;
            if !mirrors.is_empty() {
                answered.items.retain(|edge| {
                    let far = if direction == Direction::DependsOn {
                        edge.to.id()
                    } else {
                        edge.from.id()
                    };
                    edge.kind != DependencyKind::Related || !mirrors.contains(far)
                });
            }
        }
        // Only forwards: the reverse of a recorded edge is derived from the far end, never
        // written down on the near item. They ride on the last page of relations, which read
        // the long form they are recorded in, as far as the page has room — so they cost no
        // request of their own — and only what does not fit is resumed by a cursor. With the
        // store's cache attached they keep a page of their own, because that walk is kept only
        // when each page of it reads at one token, and a hit on it costs no request at all.
        if answered.next.is_none() && direction == Direction::DependsOn {
            let recorded = recorded(&d, root, id, &self.name)?;
            let room = if self.attached() {
                0
            } else {
                (limit as usize).saturating_sub(answered.items.len())
            };
            let total = recorded.len();
            answered.items.extend(recorded.into_iter().take(room));
            if total > room {
                answered.next = Some(Cursor(format!("{RECORDED_CURSOR}{room}")));
            }
        }
        Ok(answered)
    }
}

fn recorded(
    d: &Value,
    root: DependencyRoot,
    id: &NativeId,
    name: &SourceName,
) -> Result<Vec<DependencyEdge>, SourceError> {
    let item = d.get(root.as_str()).ok_or_else(|| SourceError::Malformed {
        message: format!("missing {}", root.as_str()),
    })?;
    let (_, metadata) = metadata_description(optional_string(item, root.long_form())?)?;
    // `relations` on an issue holds issues and on a project holds projects, both of this
    // workspace — so a same-kind far end in this same source is one Linear itself was
    // supposed to hold, and the key is refused rather than quietly read, whether the entry
    // left the source out or spelled this one.
    DependencyEdge::recorded(
        &metadata,
        id,
        root.item_kind(),
        name,
        Some(root.item_kind()),
    )
    .map_err(|message| SourceError::Malformed { message })
}

fn recorded_page(edges: Vec<DependencyEdge>, offset: usize, limit: usize) -> Page<DependencyEdge> {
    let total = edges.len();
    let items: Vec<DependencyEdge> = edges.into_iter().skip(offset).take(limit.max(1)).collect();
    let end = offset.saturating_add(items.len());
    Page {
        items,
        next: (end < total).then(|| Cursor(format!("{RECORDED_CURSOR}{end}"))),
    }
}

/// The status an issue's workflow state or a project's project status reads as, through this
/// instance's `status_mapping` for that kind.
///
/// A name the kind's mapping names reads as that category, under the name Linear holds — which
/// is what lets two states of one type, `Todo` and `Queued`, read as two categories. Every
/// other name reads as `unknown` under its own name, whatever its type: Linear has no built-in
/// names, so a type is not a category, and reading one as if it were would report a category
/// no write of this source could have put it at.
fn mapped_status(
    v: &Value,
    statuses: &StatusMapping,
    kind: ItemKind,
) -> Result<Status, SourceError> {
    let name = str_at(v, "name")?;
    Ok(Status {
        category: statuses
            .category_of(kind, name)
            .unwrap_or(StatusCategory::Unknown),
        name: name.to_owned(),
    })
}
fn str_at<'a>(v: &'a Value, k: &str) -> Result<&'a str, SourceError> {
    v.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| SourceError::Malformed {
            message: format!("missing string field {k}"),
        })
}
fn map_label(v: &Value) -> Result<Label, SourceError> {
    Ok(Label {
        id: NativeId(str_at(v, "id")?.into()),
        name: str_at(v, "name")?.into(),
        color: optional_string(v, "color")?,
    })
}
fn labels_of(v: &Value) -> Result<Vec<Label>, SourceError> {
    v.get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| SourceError::Malformed {
            message: "missing label nodes".into(),
        })?
        .iter()
        .map(map_label)
        .collect()
}
fn time(v: &Value, k: &str) -> Result<Option<DateTime<Utc>>, SourceError> {
    optional_str(v, k)?
        .map(|s| {
            s.parse().map_err(|e| SourceError::Malformed {
                message: format!("invalid {k}: {e}"),
            })
        })
        .transpose()
}
/// One issue as a task, `source` being this source's configured name.
///
/// The name is what lets [`TaskRef::listed`] tell `work:I-1` on the issue `I-1` of the
/// source `work` apart as that issue itself, rather than recognising only the bare spelling.
///
/// Its version is the issue's `lin1` token — see [`change_token`] — spelled with the relations part
/// when `attached`, and absent when the response does not carry every part whole.
fn map_task(
    v: &Value,
    source: &SourceName,
    statuses: &StatusMapping,
    spelling: change_token::Spelling,
    assignees: bool,
) -> Result<Task, SourceError> {
    let (content, mut metadata) = metadata_description(optional_string(v, "description")?)?;
    let repositories = Repository::from_metadata(&metadata)
        .map_err(|message| SourceError::Malformed { message })?;
    let classification = classification_of(&mut metadata)?;
    let url = optional_string(v, "url")?;
    let id = NativeId(str_at(v, "id")?.into());
    // Taken out of the caller's metadata as they are read: a reserved key is this product's,
    // and reporting it there as well would hand a consumer two spellings of one list.
    let delivers = delivery_list(&mut metadata, TaskRef::DELIVERS_KEY, &id, source)?;
    let delivered_by = delivery_list(&mut metadata, TaskRef::DELIVERED_BY_KEY, &id, source)?;
    // The `## Links` section the store renders beside an issue's links is not its content.
    let content = onetaskgraph_plugin_api::read_content(content, &metadata);
    Ok(Task {
        version: change_token::task(v, spelling),
        id,
        // `Issue.identifier` is `String!` and every read of an issue selects it, so a
        // response without one is a response this source cannot read rather than an issue
        // with no handle — Linear gives every issue one.
        key: Some(str_at(v, "identifier")?.into()),
        title: str_at(v, "title")?.into(),
        content,
        status: mapped_status(
            v.get("state").ok_or_else(|| SourceError::Malformed {
                message: "missing state".into(),
            })?,
            statuses,
            ItemKind::Task,
        )?,
        priority: issue_priority(v)?,
        labels: labels_of(v.get("labels").ok_or_else(|| SourceError::Malformed {
            message: "missing labels".into(),
        })?)?,
        project: filed_under(v)?,
        location: web_address(url.as_deref()),
        url,
        created_at: time(v, "createdAt")?,
        updated_at: time(v, "updatedAt")?,
        metadata,
        repositories,
        delivers,
        delivered_by,
        classification,
        assignees: if assignees {
            Some(assignees::read(v)?)
        } else {
            None
        },
    })
}
/// A priority as Linear's `Issue.priority` and its two input members spell it.
///
/// Linear's own scale, as its published schema describes the field: `0` is no priority,
/// `1` urgent, `2` high, `3` normal and `4` low. Normal is this contract's `medium`.
const fn linear_priority(priority: Priority) -> u8 {
    match priority {
        Priority::None => 0,
        Priority::Urgent => 1,
        Priority::High => 2,
        Priority::Medium => 3,
        Priority::Low => 4,
    }
}

/// The priority an issue carries, read from `Issue.priority`.
///
/// Linear declares that field `Float!` while its inputs take an `Int`, so `2` and `2.0` are
/// the same answer. Anything else — absent, null, fractional, or outside `0` to `4` — is a
/// response this source cannot read, never a guess at the nearest level: a priority reported
/// that a filter for it could not find is capability rule 1 broken.
fn issue_priority(v: &Value) -> Result<Priority, SourceError> {
    let raw = v.get("priority").ok_or_else(|| SourceError::Malformed {
        message: "missing number field priority".into(),
    })?;
    let level = raw.as_f64().filter(|level| level.fract() == 0.0);
    Priority::ALL
        .into_iter()
        .find(|priority| level == Some(f64::from(linear_priority(*priority))))
        .ok_or_else(|| SourceError::Malformed {
            message: format!(
                "field priority is {raw}, which is none of Linear's priorities 0 (none), \
                 1 (urgent), 2 (high), 3 (normal) and 4 (low)"
            ),
        })
}

/// One delivery list read out of an issue's metadata slot, and removed from it.
///
/// An entry that is not a task id, that names the issue itself, or that repeats is a
/// malformed response naming the task and the entry, never a list quietly shortened.
fn delivery_list(
    metadata: &mut std::collections::BTreeMap<String, Value>,
    key: &str,
    task: &NativeId,
    source: &SourceName,
) -> Result<Vec<TaskRef>, SourceError> {
    let held = metadata.remove(key);
    TaskRef::from_value(key, task, Some(source), held.as_ref())
        .map_err(|message| SourceError::Malformed { message })
}
/// Remove the two delivery keys from a project's or a document's metadata.
///
/// Neither is work that delivers anything, so a key there names nothing this contract has,
/// and it is not the caller's free metadata either: it is this product's reserved spelling.
fn strip_delivery_keys(metadata: &mut std::collections::BTreeMap<String, Value>) {
    metadata.remove(TaskRef::DELIVERS_KEY);
    metadata.remove(TaskRef::DELIVERED_BY_KEY);
}
/// Its version is the project's `lin1` token in `spelling`, absent when the response does not
/// carry every part whole.
fn map_project(
    v: &Value,
    statuses: &StatusMapping,
    spelling: change_token::Spelling,
) -> Result<Project, SourceError> {
    let (content, mut metadata) = metadata_description(optional_string(v, "content")?)?;
    strip_delivery_keys(&mut metadata);
    let repositories = Repository::from_metadata(&metadata)
        .map_err(|message| SourceError::Malformed { message })?;
    let classification = classification_of(&mut metadata)?;
    let url = optional_string(v, "url")?;
    Ok(Project {
        version: change_token::project_token(v, spelling),
        id: NativeId(str_at(v, "id")?.into()),
        title: str_at(v, "name")?.into(),
        content,
        status: mapped_status(
            v.get("status").ok_or_else(|| SourceError::Malformed {
                message: "missing status".into(),
            })?,
            statuses,
            ItemKind::Project,
        )?,
        labels: labels_of(v.get("labels").ok_or_else(|| SourceError::Malformed {
            message: "missing project labels".into(),
        })?)?,
        location: web_address(url.as_deref()),
        url,
        created_at: time(v, "createdAt")?,
        updated_at: time(v, "updatedAt")?,
        metadata,
        repositories,
        classification,
    })
}

/// Where a Linear entity is: the web address Linear itself reports for it, as a link.
///
/// Every issue, project and document of a Linear workspace has a page a person can open,
/// so this source says so for all three — the counterpart of a folder of Markdown
/// reporting the path of the file behind an item. A source that reported nothing here is
/// what leaves a reader holding an opaque id, and `None` is reserved for the case Linear
/// really did not say, which is not the same as saying the entity is nowhere.
fn web_address(url: Option<&str>) -> Option<Location> {
    url.map(|url| Location::Url(url.to_owned()))
}

/// The project a Linear item is filed under, or `None` for one filed under nothing.
///
/// One reader for issues and documents alike, because the field is the same field: an
/// absent `project` key is a malformed response, a null one is an orphan.
fn filed_under(v: &Value) -> Result<Option<NativeId>, SourceError> {
    match v.get("project") {
        None => Err(SourceError::Malformed {
            message: "missing project field".into(),
        }),
        Some(Value::Null) => Ok(None),
        Some(project) => Ok(Some(NativeId(str_at(project, "id")?.into()))),
    }
}

/// The classification an item's slot records, taken out of the caller's metadata as it is
/// read: the key is this product's, and the item reports it as its own field.
fn classification_of(
    metadata: &mut std::collections::BTreeMap<String, Value>,
) -> Result<Classification, SourceError> {
    let classification = Classification::from_metadata(metadata)
        .map_err(|message| SourceError::Malformed { message })?;
    metadata.remove(Classification::METADATA_KEY);
    Ok(classification)
}

/// `answered`, the id a create's answer gives, held to the id a keyed create sent: Linear's
/// published schema takes a caller's `id` as the item's own, so an answer naming another is one
/// this source cannot vouch for — and it says so rather than answer an id a retry's lookup by key
/// would never find. A refusal is all it is: the item stands where Linear put it, and a later
/// retry looking it up by the id sent will not find it there.
fn created_as(
    answered: NativeId,
    sent: Option<&NativeId>,
    kind: &str,
) -> Result<NativeId, SourceError> {
    let Some(sent) = sent else {
        return Ok(answered);
    };
    if answered == *sent {
        Ok(answered)
    } else {
        Err(SourceError::Malformed {
            message: format!(
                "Linear answered a {kind} create sent with id {} as {}, not the id it was sent; \
                 next: inspect that {kind} before copying again, since a retry looks for the id \
                 that was sent",
                sent.0, answered.0
            ),
        })
    }
}

/// The create key a create of a new item carries, which it sends as the item's own id.
fn create_key_of(
    metadata: &std::collections::BTreeMap<String, Value>,
    target: Option<&NativeId>,
) -> Option<String> {
    metadata
        .get(MetadataKey::CREATE_KEY)
        .and_then(|key| key.as_str().map(str::to_owned))
        .filter(|_| target.is_none())
}

/// The ids a create is sent under, as [`LinearSource::create_id`] chooses them.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CreateId {
    /// None: Linear chooses the id — an update, or a create carrying neither a key nor an
    /// origin.
    Unchosen,
    /// Each generation of the create key the item carries.
    Keyed(uuid::Uuid),
    /// Each generation of the key [`LinearSource::origin_key`] derives for `origin`: a copy's
    /// create that carries an origin and no key of its own.
    Origin {
        key: uuid::Uuid,
        /// The origin the item records, which a record already holding one of those ids is
        /// confirmed against.
        origin: String,
    },
}

fn record_noun(record: MetadataRecord) -> &'static str {
    match record {
        MetadataRecord::Task => "issue",
        MetadataRecord::Project => "project",
        MetadataRecord::Document => "document",
    }
}

/// The id a create carrying `key` is sent to Linear under: the key — a version-5 UUID — with its
/// version nibble set to 4 and its RFC 4122 variant kept, because Linear's published schema
/// (`IssueCreateInput.id`, `ProjectCreateInput.id` and `DocumentCreateInput.id` in
/// linear/linear's `packages/sdk/src/schema.graphql`) documents the id as "in UUID v4 format".
/// Deterministic, so every attempt at one create sends, and looks up, the same id; the key itself
/// stays verbatim in the item's slot at `onetaskgraph.create_key`.
///
/// # Errors
///
/// [`SourceError::Malformed`] for a key that is not a hyphenated RFC 4122 UUID.
pub fn linear_id_of_key(key: &str) -> Result<String, SourceError> {
    let shaped = key.len() == 36
        && key.char_indices().all(|(at, character)| match at {
            8 | 13 | 18 | 23 => character == '-',
            _ => character.is_ascii_hexdigit(),
        });
    if !shaped {
        return Err(SourceError::Malformed {
            message: format!("create key {key:?} is not a hyphenated UUID"),
        });
    }
    // The variant is kept, so it has to be RFC 4122's already for the id to be a v4 UUID.
    let mut id = key.to_ascii_lowercase();
    if !matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b') {
        return Err(SourceError::Malformed {
            message: format!("create key {key:?} is not an RFC 4122 UUID"),
        });
    }
    id.replace_range(14..15, "4");
    Ok(id)
}

/// Every id a create carrying `key` is sent under, in the order it is tried: [`linear_id_of_key`]
/// first — the one id every release before this one sent, so an item written under it still
/// reads back — and then [`CREATE_ID_GENERATIONS`] − 1 more, each that id with its last octet
/// XORed with the generation's number, so still a v4 UUID of RFC 4122's variant.
///
/// More than one because Linear lets an id name one record ever: a create whose key derived an
/// id a since-deleted record held — a copy's undo of an earlier attempt removes what it made —
/// or one of another workspace holds is refused, and only another id lets that create land.
/// Deterministic, so every attempt at one create sends, and looks up, the same ids.
///
/// # Errors
///
/// [`SourceError::Malformed`] for a key that is not a hyphenated RFC 4122 UUID.
pub fn linear_ids_of_key(key: &str) -> Result<Vec<String>, SourceError> {
    let first = linear_id_of_key(key)?;
    let (head, last) = first.split_at(34);
    let octet = u8::from_str_radix(last, 16).map_err(|_| SourceError::Malformed {
        message: format!("create key {key:?} is not a hyphenated UUID"),
    })?;
    Ok((0..CREATE_ID_GENERATIONS)
        .map(|generation| format!("{head}{:02x}", octet ^ generation))
        .collect())
}

fn map_document(v: &Value) -> Result<Document, SourceError> {
    let (content, mut metadata) = metadata_description(optional_string(v, "content")?)?;
    strip_delivery_keys(&mut metadata);
    let repositories = Repository::from_metadata(&metadata)
        .map_err(|message| SourceError::Malformed { message })?;
    let classification = classification_of(&mut metadata)?;
    let url = optional_string(v, "url")?;
    Ok(Document {
        version: change_token::document_token(v),
        id: NativeId(str_at(v, "id")?.into()),
        title: str_at(v, "title")?.into(),
        content,
        project: filed_under(v)?,
        // Linear's `Document` carries no labels, and that is the published schema rather
        // than a gap here: the types of it that carry `labels` are `Issue`, `Project`,
        // `Team`, `Initiative` and `Organization`. Reporting none is what a source with no
        // native slot owes; standing one up beside a first-class type is what this source
        // exists not to do, and `write_document` refuses a label by name for the same
        // reason rather than dropping it.
        labels: Vec::new(),
        location: web_address(url.as_deref()),
        url,
        created_at: time(v, "createdAt")?,
        updated_at: time(v, "updatedAt")?,
        metadata,
        repositories,
        classification,
    })
}

/// Whether this document satisfies the predicates this source applies to a fetched page.
///
/// Two of them reach a page rather than the `documents(filter:)` variables, and each for a
/// reason of Linear's own. `DocumentFilter.project` is a `ProjectFilter` where
/// `IssueFilter.project` is a `NullableProjectFilter`, so only the issue side can be asked
/// for the items belonging to no project. And a Linear document carries no label at all,
/// so a query demanding one keeps nothing and a query excluding one keeps everything —
/// which is this source *applying* the predicate it declares native, over the labels the
/// document really has, rather than ignoring it.
fn document_matches(document: &Document, project: &ProjectFilter, labels: &LabelFilter) -> bool {
    let carries = |name: &String| {
        document
            .labels
            .iter()
            .any(|label| label.name.eq_ignore_ascii_case(name))
    };
    let filed = match project {
        ProjectFilter::Any => true,
        ProjectFilter::Orphans => document.project.is_none(),
        ProjectFilter::Is(id) => document.project.as_ref() == Some(id),
    };
    filed
        && (labels.any_of.is_empty() || labels.any_of.iter().any(&carries))
        && labels.all_of.iter().all(&carries)
        && !labels.none_of.iter().any(&carries)
}

fn optional<T>(
    d: &Value,
    k: &str,
    f: impl Fn(&Value) -> Result<T, SourceError>,
) -> Result<Option<T>, SourceError> {
    match d.get(k) {
        None => Err(SourceError::Malformed {
            message: format!("missing {k}"),
        }),
        Some(Value::Null) => Ok(None),
        // An item Linear no longer shows is not an item this source holds, and Linear says
        // so with `archivedAt` rather than by answering null.
        //
        // **None of Linear's three `delete` verbs removes anything.** `issueDelete`,
        // `projectDelete` and `documentDelete` move the item to the trash: observed on
        // 2026-09-04, each answered `success: true` and the item still read back by id,
        // carrying `archivedAt` and `trashed: true`. Its separate *archive* verb is a third
        // state — `archivedAt` set, `trashed` null — and Linear excludes both from every
        // connection, so `issues`, `projects` and `documents` had already stopped returning
        // them while a read by id still did.
        //
        // `archivedAt` rather than `trashed` for exactly that reason: it is the marker both
        // states share, so a read by id answers what a listing answers, and a delete means
        // what a copy's undo needs it to mean — the item this run created is gone.
        Some(value) if !matches!(value.get("archivedAt"), None | Some(Value::Null)) => Ok(None),
        Some(value) => f(value).map(Some),
    }
}
fn connection<T>(
    d: &Value,
    k: &str,
    f: impl Fn(&Value) -> Result<T, SourceError>,
) -> Result<Page<T>, SourceError> {
    let c = d.get(k).ok_or_else(|| SourceError::Malformed {
        message: format!("missing {k} connection"),
    })?;
    let items = c
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| SourceError::Malformed {
            message: "missing nodes".into(),
        })?
        .iter()
        .map(f)
        .collect::<Result<_, _>>()?;
    let next = page_next(c)?;
    Ok(Page { items, next })
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum DependencyRoot {
    Issue,
    Project,
}
impl DependencyRoot {
    const fn item_kind(self) -> ItemKind {
        match self {
            Self::Issue => ItemKind::Task,
            Self::Project => ItemKind::Project,
        }
    }
    const fn as_str(self) -> &'static str {
        match self {
            Self::Issue => "issue",
            Self::Project => "project",
        }
    }
    /// The field holding the item's long form and its metadata slot: an issue's
    /// `description`, a project's `content`.
    const fn long_form(self) -> &'static str {
        match self {
            Self::Issue => "description",
            Self::Project => "content",
        }
    }
}
fn relation_page(
    d: &Value,
    root: DependencyRoot,
    id: &NativeId,
    direction: Direction,
) -> Result<Page<DependencyEdge>, SourceError> {
    let key = if direction == Direction::DependsOn {
        "relations"
    } else {
        "inverseRelations"
    };
    let c = d
        .get(root.as_str())
        .and_then(|v| v.get(key))
        .ok_or_else(|| SourceError::Malformed {
            message: format!("missing {key}"),
        })?;
    let nodes = c
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| SourceError::Malformed {
            message: "missing relation nodes".into(),
        })?;
    let mut items = Vec::new();
    for n in nodes {
        // A duplicate relation is Linear's record of a duplicate close, kept beside an issue's
        // dependencies and no dependency of its own: the store's typed `duplicate` link is what
        // reports it.
        if root == DependencyRoot::Issue
            && n.get("type").and_then(Value::as_str) == Some("duplicate")
        {
            continue;
        }
        let other = n
            .get(if direction == Direction::DependsOn {
                "relatedIssue"
            } else {
                "issue"
            })
            .or_else(|| {
                n.get(if direction == Direction::DependsOn {
                    "relatedProject"
                } else {
                    "project"
                })
            })
            .and_then(|v| v.get("id"))
            .and_then(Value::as_str)
            .ok_or_else(|| SourceError::Malformed {
                message: "missing related id".into(),
            })?;
        let (from, to) = if direction == Direction::DependsOn {
            (id.clone(), NativeId(other.into()))
        } else {
            (NativeId(other.into()), id.clone())
        };
        // llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] Linear publishes relation type as a string in the accepted 2026-08-24 schema; this boundary deliberately rejects every undocumented value, and real-HTTP tests prove both accepted values and rejection.
        let relation_type =
            n.get("type")
                .and_then(Value::as_str)
                .ok_or_else(|| SourceError::Malformed {
                    message: "missing relation type".into(),
                })?;
        // An issue relation and a project relation do not share a vocabulary. Linear
        // spells a project dependency `dependency`, where an issue's is `blocks`; the
        // write side sends exactly that pair and says why. So each root reads only its
        // own, and a value the other root would have accepted is refused here rather than
        // read as an edge this source could not have written.
        //
        // `related` is one of those values, and only an issue relation has it. Linear's
        // validator enumerates a project relation's `type` as `dependency` alone — see
        // the write side, which had `related` refused by the real API on 2026-09-04 — so
        // a project relation typed `related` is not a relation this workspace can hold.
        let kind = match (root, relation_type) {
            (DependencyRoot::Issue, "blocks") | (DependencyRoot::Project, "dependency") => {
                DependencyKind::Blocks
            }
            (DependencyRoot::Issue, "related") => DependencyKind::Related,
            _ => {
                return Err(SourceError::Malformed {
                    message: format!(
                        "invalid relation type: {relation_type} on a {} relation",
                        root.as_str()
                    ),
                });
            }
        };
        // llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate]
        let item_kind = root.item_kind();
        items.push(DependencyEdge {
            from: DependencyEndpoint::from_native(from, item_kind),
            to: DependencyEndpoint::from_native(to, item_kind),
            kind,
        });
    }
    let next = page_next(c)?;
    Ok(Page { items, next })
}

fn optional_str<'a>(v: &'a Value, k: &str) -> Result<Option<&'a str>, SourceError> {
    match v.get(k) {
        None => Err(SourceError::Malformed {
            message: format!("missing field {k}"),
        }),
        Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(Some)
            .ok_or_else(|| SourceError::Malformed {
                message: format!("field {k} is not a string"),
            }),
    }
}

/// The members a body travels under in a request's variables and an answer's data: an issue's
/// `description`, a project's and a document's `content`, and a comment's `body`.
const BODY_MEMBERS: [&str; 3] = ["description", "content", "body"];

/// The members a long form — the field an item's metadata slot ends — travels under: every
/// body member but a comment's, which carries no slot.
const LONG_FORM_MEMBERS: [&str; 2] = ["description", "content"];

impl LinearSource {
    /// `variables` as a mutation sends them: every body written in the engine's markup, and every
    /// long form that ends in this source's slot sent with that slot as the block this source
    /// writes now — after the `Fields` section its metadata shows, when it shows one — whatever
    /// spelling the long form held it in. Or the refusal of a long form that would be stored ending
    /// in what a read takes for that block, or of a value no `Fields` section can show.
    fn sent(&self, value: Value) -> Result<Value, SourceError> {
        let Value::Object(variables) = value else {
            return self.sent_for(value, None);
        };
        // A mutation names the item it writes as `id` beside its `input`, or as `id_<n>` beside
        // `input_<n>` in an aliased document; a create names none, or its own id inside `input`.
        let targets: std::collections::HashMap<String, String> = variables
            .iter()
            .filter_map(|(name, held)| {
                let suffix = name.strip_prefix("id")?;
                (suffix.is_empty() || suffix.starts_with('_'))
                    .then(|| held.as_str().map(|id| (suffix.to_owned(), id.to_owned())))
                    .flatten()
            })
            .collect();
        let mut sent = serde_json::Map::new();
        for (name, held) in variables {
            let target = name
                .strip_prefix("input")
                .and_then(|suffix| targets.get(suffix).cloned())
                .or_else(|| held.get("id").and_then(Value::as_str).map(str::to_owned));
            sent.insert(name, self.sent_for(held, target.as_deref())?);
        }
        Ok(Value::Object(sent))
    }

    /// `value`, every body in it sent for the item `target` — after the markup reads that item's
    /// own last stored body, or an empty one for a create or an item this source has not read.
    fn sent_for(&self, value: Value, target: Option<&str>) -> Result<Value, SourceError> {
        transported(value, &|key, body| {
            if let Some(markup) = self.body_markup.get() {
                let stored = target.and_then(|id| {
                    self.stored_bodies
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .get(&(id.to_owned(), key.to_owned()))
                        .cloned()
                });
                let _ = markup.read(stored.as_deref().unwrap_or_default());
            }
            if LONG_FORM_MEMBERS.contains(&key) {
                self.sent_long_form(body)
            } else {
                Ok(self
                    .body_markup
                    .get()
                    .map_or_else(|| body.to_owned(), |markup| markup.written(body)))
            }
        })
    }

    /// One long form as it is sent: its content in the engine's markup, then its tail composed
    /// afresh from the metadata it holds.
    fn sent_long_form(&self, long_form: &str) -> Result<String, SourceError> {
        let markup = self.body_markup.get();
        let written =
            |text: &str| markup.map_or_else(|| text.to_owned(), |markup| markup.written(text));
        let Some(tail) = slot::tail(long_form)? else {
            let sent = written(long_form);
            // Content holding no metadata, whose authored block the markup writes as one a read
            // would take for this source's own, would read back as metadata: nothing is sent.
            if slot::tail(&sent)?.is_some() {
                return Err(SourceError::Refused {
                    message: format!(
                        "this content ends in an expandable block source {} would read back as \
                         its own metadata block, so it would not read back as content; next: \
                         change how the content ends, or give the item metadata",
                        self.name
                    ),
                });
            }
            return Ok(sent);
        };
        let metadata = tail.metadata(long_form)?;
        let mut above = written(&long_form[..tail.start]);
        if slot::leaves_fence_open(&above) {
            return Err(open_fence_refusal());
        }
        // The block is set off by one blank line, which a read takes off as the separator.
        if !above.is_empty() && !above.ends_with("\n\n") {
            above.push_str(if above.ends_with('\n') { "\n" } else { "\n\n" });
        }
        let tail = match fields::section(&self.metadata_fields, &metadata, &self.name)? {
            Some(section) => slot::tail_with_fields(&section, &metadata)?,
            None => slot::slot_text(&metadata)?,
        };
        Ok(format!("{above}{tail}"))
    }

    /// Hold, by its id, the body of every item `data` answers: what [`Self::sent_for`] reads
    /// through the markup again before writing that item.
    fn keep_stored_bodies(&self, data: &Value) {
        match data {
            Value::Object(object) => {
                if let Some(id) = object.get("id").and_then(Value::as_str) {
                    for (key, held) in object {
                        let Value::String(body) = held else { continue };
                        if !BODY_MEMBERS.contains(&key.as_str()) {
                            continue;
                        }
                        let above = match LONG_FORM_MEMBERS.contains(&key.as_str()) {
                            true => match slot::tail(body) {
                                Ok(Some(tail)) => &body[..tail.start],
                                _ => body.as_str(),
                            },
                            false => body.as_str(),
                        };
                        self.stored_bodies
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .insert((id.to_owned(), key.clone()), above.to_owned());
                    }
                }
                object
                    .values()
                    .for_each(|held| self.keep_stored_bodies(held));
            }
            Value::Array(items) => items.iter().for_each(|item| self.keep_stored_bodies(item)),
            _ => {}
        }
    }

    /// `data` as an answer is read above the transport: every body read out of the engine's
    /// markup, and every long form's tail taken off before the markup reads the rest and set back
    /// as the read side holds it — no `Fields` section, and the spelling it was stored in kept
    /// legible — so the block is never read as a caller's own, and never reaches one as content.
    fn received(&self, data: Value) -> Value {
        self.keep_stored_bodies(&data);
        let markup = self.body_markup.get();
        let read = |text: &str| markup.map_or_else(|| text.to_owned(), |markup| markup.read(text));
        let answered = transported(data, &|key, body| {
            if !LONG_FORM_MEMBERS.contains(&key) {
                return Ok(read(body));
            }
            Ok(match slot::tail(body) {
                Ok(Some(tail)) => format!("{}{}", read(&body[..tail.start]), tail.canonical(body)),
                // A slot that does not parse is left for the read above to name.
                _ => read(body),
            })
        });
        answered.unwrap_or_else(|_| unreachable!("reading an answer refuses nothing"))
    }
}

/// `value` with `apply` applied to every string held under one of [`BODY_MEMBERS`], at any depth,
/// given the member's name. A member holding anything but a string — a filter on a description,
/// say — is walked into and otherwise left as it is.
fn transported(
    value: Value,
    apply: &dyn Fn(&str, &str) -> Result<String, SourceError>,
) -> Result<Value, SourceError> {
    Ok(match value {
        Value::Object(object) => Value::Object(
            object
                .into_iter()
                .map(|(key, held)| {
                    let held = match held {
                        Value::String(body) if BODY_MEMBERS.contains(&key.as_str()) => {
                            Value::String(apply(&key, &body)?)
                        }
                        other => transported(other, apply)?,
                    };
                    Ok((key, held))
                })
                .collect::<Result<_, SourceError>>()?,
        ),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| transported(item, apply))
                .collect::<Result<_, _>>()?,
        ),
        other => other,
    })
}

/// The refusal of content that leaves a fenced code block open where the item has metadata, whose
/// block would then be stored inside that code.
fn open_fence_refusal() -> SourceError {
    SourceError::Refused {
        message: "this content leaves a fenced code block open, so the metadata block written \
                  after it would be stored as part of that code and read back as content; next: \
                  close the fence with a line of the same backticks or tildes at the end of the \
                  content"
            .into(),
    }
}

/// The metadata slot `description` ends in, as the read side holds it — a block without its
/// `Fields` section, or a comment slot verbatim — or `None`.
fn metadata_slot(description: &str) -> Result<Option<&str>, SourceError> {
    Ok(slot::tail(description)?.map(|tail| &description[tail.start..]))
}

/// The spelling `description`'s metadata is stored in, or `None` when it ends in no slot.
fn stored_form(description: Option<&str>) -> Result<Option<slot::StoredForm>, SourceError> {
    Ok(match description {
        Some(description) => slot::tail(description)?.map(|tail| tail.form),
        None => None,
    })
}

/// Whether `description` holds its metadata in a spelling this source no longer writes, which a
/// write counts as a change even when its content and metadata are as they were.
fn superseded(description: Option<&str>) -> Result<bool, SourceError> {
    Ok(stored_form(description)?.is_some_and(|form| !form.is_current()))
}

fn metadata_description(
    description: Option<String>,
) -> Result<(Option<String>, std::collections::BTreeMap<String, Value>), SourceError> {
    let Some(description) = description else {
        return Ok((None, Default::default()));
    };
    let Some(tail) = slot::tail(&description)? else {
        return Ok((Some(description), Default::default()));
    };
    let metadata = tail.metadata(&description)?;
    let visible = content_above(&description[..tail.start]);
    Ok(((!visible.is_empty()).then(|| visible.to_owned()), metadata))
}

/// The content of a long-form field whose text above its metadata slot is `above`: that text
/// less the separator [`LinearSource::described`] sets the slot off by, and never a byte of the
/// content itself.
///
/// The separator is one blank line, so content whose own end is whitespace reads back as
/// itself. One shape Linear stores in its own way, and spike `spike-linear-stored-content`
/// measured it on an issue and a document alike: content S ending in a table row ends with that
/// row's line break, as Linear stores a table, and `S + "\n\n" + slot` is then stored as
/// `S + "\n" + slot` — one blank line between the table and the slot rather than two. So text
/// above the slot ending in a table row and one blank line is S with its own last line break
/// kept, and only the blank line is the separator; text ending in two blank lines after a row,
/// as a store keeping every byte holds it, is S and the whole separator, so the two read alike.
/// A field edited in Linear down to a single line break before the slot loses just that one.
fn content_above(above: &str) -> &str {
    let Some(visible) = above.strip_suffix("\n\n") else {
        return above.strip_suffix('\n').unwrap_or(above);
    };
    let last = visible.rsplit('\n').next().unwrap_or_default().trim();
    if last.len() > 1 && last.starts_with('|') && last.ends_with('|') {
        &above[..above.len() - 1]
    } else {
        visible
    }
}

/// The narrowing that asks Linear for the issues whose description holds `"<value>"` — a
/// string `value` as any JSON encoder writes it, quotes included — or `None` when `value` holds
/// a character an encoder may write another way, and only the confirmation decides.
///
/// A candidate set rather than the answer: the phrase can sit in the visible prose, or under
/// another key, and both are kept out by the confirmation over the parsed slot that follows
/// every read. What it cannot do is miss an issue whose slot holds the value — in the code span
/// this source writes, in the multi-line slot it wrote before, or in one a person spaced or
/// re-encoded by hand — which is what makes sending it sound. So it names the value alone, never
/// the key beside it, whose spacing a slot is free to vary; and only a value of printable ASCII
/// none of whose characters any encoder escapes — not `"`, `\`, `/`, `<`, `>`, `&`, `'` or a
/// backtick — because one that is escaped would be spelled in a stored slot otherwise than here.
fn slot_phrase(value: &str) -> Option<Value> {
    let verbatim = value.chars().all(|character| {
        (character.is_ascii_graphic() && !"\"\\/<>&'`".contains(character)) || character == ' '
    });
    verbatim.then(|| json!({"description": {"contains": format!("\"{value}\"")}}))
}

/// Whether `title`/`content` satisfies `query`, case-insensitively — the contract's own rule,
/// which the engine applies for a source that does not search, so the two cannot answer one
/// workspace differently.
fn text_holds(title: &str, content: Option<&str>, query: &TextQuery) -> bool {
    let terms = query.terms.to_lowercase();
    let in_title = title.to_lowercase().contains(&terms);
    let in_content = content.is_some_and(|body| body.to_lowercase().contains(&terms));
    match query.fields {
        TextFields::Title => in_title,
        TextFields::Content => in_content,
        TextFields::TitleOrContent => in_title || in_content,
    }
}

fn optional_string(v: &Value, k: &str) -> Result<Option<String>, SourceError> {
    Ok(optional_str(v, k)?.map(Into::into))
}
fn backend_id<'a>(value: &'a Value, field: &str) -> Result<&'a str, SourceError> {
    let id = str_at(value, field)?;
    (!id.is_empty())
        .then_some(id)
        .ok_or_else(|| SourceError::Malformed {
            message: format!("field {field} is an empty backend id"),
        })
}
fn mutation_payload(data: &Value, root: MutationRoot) -> Result<&Value, SourceError> {
    let root = root.as_str();
    let payload = data.get(root).ok_or_else(|| SourceError::Malformed {
        message: format!("missing {root}"),
    })?;
    match payload.get("success").and_then(Value::as_bool) {
        Some(true) => Ok(payload),
        Some(false) => Err(SourceError::Refused {
            message: format!("Linear reported {root} was unsuccessful"),
        }),
        None => Err(SourceError::Malformed {
            message: format!("missing boolean {root}.success"),
        }),
    }
}
fn page_next(c: &Value) -> Result<Option<Cursor>, SourceError> {
    let info = c.get("pageInfo").ok_or_else(|| SourceError::Malformed {
        message: "missing pageInfo".into(),
    })?;
    let more = info
        .get("hasNextPage")
        .and_then(Value::as_bool)
        .ok_or_else(|| SourceError::Malformed {
            message: "missing boolean pageInfo.hasNextPage".into(),
        })?;
    if !more {
        return Ok(None);
    }
    let cursor = str_at(info, "endCursor")?;
    Ok(Some(Cursor(cursor.into())))
}

// llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] https://linear.app/developers/rate-limiting documents these headers and epoch milliseconds, but Linear publishes no machine-readable definition of its codes and headers. One shared parser serves GraphQL and asset HTTP requests; the loopback rate-limit journeys and live asset journey hold the documented response contract.
fn reset_wait(headers: &reqwest::header::HeaderMap) -> Option<std::time::Duration> {
    use std::time::Duration;
    let reset = [
        "x-ratelimit-endpoint-requests-reset",
        "x-ratelimit-requests-reset",
        "x-ratelimit-complexity-reset",
    ]
    .iter()
    .filter_map(|name| headers.get(*name)?.to_str().ok()?.parse::<u64>().ok())
    .max();
    reset
        .map(|reset| {
            Duration::from_millis(reset.saturating_sub(
                u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or_default(),
            ))
        })
        .or_else(|| {
            headers
                .get("retry-after")?
                .to_str()
                .ok()?
                .parse::<u64>()
                .ok()
                .map(Duration::from_secs)
        })
}
// llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate]

/// How many records of one kind one [`graphql::ADDRESSED`] request names, which is the `first`
/// of each of its connections; `addressed_tests` holds the two to one figure.
const ADDRESSED_BATCH: usize = 250;

/// The candidates a public copy names that can be records of a Linear source, by how
/// [`graphql::ADDRESSED`] asks for them.
#[derive(Debug, Default, PartialEq)]
struct Addressed {
    /// Issue identifiers from issue URLs, and native ids, which may be any kind's.
    issues: Vec<String>,
    /// Project slug ids from project URLs.
    project_slugs: Vec<String>,
    /// Native ids, as a project's backend `id`.
    project_ids: Vec<String>,
    /// Document slug ids from document URLs.
    document_slugs: Vec<String>,
    /// Native ids, as a document's backend `id`.
    document_ids: Vec<String>,
}

impl Addressed {
    /// What `candidates` name that a Linear source could hold.
    fn of(candidates: &[onetaskgraph_plugin_api::Address]) -> Self {
        let mut named = Self::default();
        for candidate in candidates {
            match candidate {
                onetaskgraph_plugin_api::Address::Native(id) => {
                    if !id.0.is_empty() {
                        named.issues.push(id.0.clone());
                        named.project_ids.push(id.0.clone());
                        named.document_ids.push(id.0.clone());
                    }
                }
                onetaskgraph_plugin_api::Address::Location(url) => match linear_address(url) {
                    Some(LinearAddress::Issue(identifier)) => named.issues.push(identifier),
                    Some(LinearAddress::Project(slug)) => named.project_slugs.push(slug),
                    Some(LinearAddress::Document(slug)) => named.document_slugs.push(slug),
                    None => {}
                },
            }
        }
        for list in [
            &mut named.issues,
            &mut named.project_slugs,
            &mut named.project_ids,
            &mut named.document_slugs,
            &mut named.document_ids,
        ] {
            list.sort();
            list.dedup();
        }
        named
    }

    /// One request's worth of these at a time, at most [`ADDRESSED_BATCH`] of each kind — a
    /// project's slugs and ids together, as one connection's `first` answers both, and a
    /// document's alike — and none at all when nothing is named.
    fn batches(&self) -> Vec<Self> {
        let tagged = |slugs: &[String], ids: &[String]| -> Vec<Selector> {
            slugs
                .iter()
                .cloned()
                .map(Selector::Slug)
                .chain(ids.iter().cloned().map(Selector::Id))
                .collect()
        };
        let projects = tagged(&self.project_slugs, &self.project_ids);
        let documents = tagged(&self.document_slugs, &self.document_ids);
        let count = [self.issues.len(), projects.len(), documents.len()]
            .into_iter()
            .map(|len| len.div_ceil(ADDRESSED_BATCH))
            .max()
            .unwrap_or_default();
        let split = |list: &[Selector], at: usize| -> (Vec<String>, Vec<String>) {
            let mut slugs = Vec::new();
            let mut ids = Vec::new();
            for selector in list.iter().skip(at).take(ADDRESSED_BATCH) {
                match selector {
                    Selector::Slug(slug) => slugs.push(slug.clone()),
                    Selector::Id(id) => ids.push(id.clone()),
                }
            }
            (slugs, ids)
        };
        (0..count)
            .map(|batch| {
                let at = batch * ADDRESSED_BATCH;
                let (project_slugs, project_ids) = split(&projects, at);
                let (document_slugs, document_ids) = split(&documents, at);
                Self {
                    issues: self
                        .issues
                        .iter()
                        .skip(at)
                        .take(ADDRESSED_BATCH)
                        .cloned()
                        .collect(),
                    project_slugs,
                    project_ids,
                    document_slugs,
                    document_ids,
                }
            })
            .collect()
    }
}

/// How a [`graphql::ADDRESSED`] lookup selects one project or document: by the slug id its
/// URL ends in, or by its backend `id`.
enum Selector {
    Slug(String),
    Id(String),
}

/// What one Linear web address names.
#[derive(Debug, PartialEq)]
enum LinearAddress {
    /// An issue, by its identifier.
    Issue(String),
    /// A project, by its slug id.
    Project(String),
    /// A document, by its slug id.
    Document(String),
}

/// What `url` names when it is a Linear issue, project or document address:
/// `https://linear.app/<org>/issue/<KEY-n>` (or the issue's backend id), with or without the app's `/<title-slug>` after it,
/// `https://linear.app/<org>/project/<name>-<slugId>` and
/// `https://linear.app/<org>/document/<name>-<slugId>`, either with more after it.
fn linear_address(url: &str) -> Option<LinearAddress> {
    let rest = url.strip_prefix("https://linear.app/")?;
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let mut segments = rest.split('/');
    let (Some(org), Some(kind), Some(name)) = (segments.next(), segments.next(), segments.next())
    else {
        return None;
    };
    if org.is_empty() || name.is_empty() {
        return None;
    }
    match kind {
        // An identifier, `KEY-n`, as Linear spells an issue's address — or its backend id, which
        // `IssueFilter.id` matches as well.
        "issue" => name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
            .then(|| LinearAddress::Issue(name.to_owned())),
        "project" | "document" => {
            let slug = name.rsplit('-').next()?;
            let slug = (!slug.is_empty() && slug.chars().all(|c| c.is_ascii_alphanumeric()))
                .then(|| slug.to_owned())?;
            Some(if kind == "project" {
                LinearAddress::Project(slug)
            } else {
                LinearAddress::Document(slug)
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod addressed_tests {
    use super::*;

    /// [`ADDRESSED_BATCH`] restates the `first` of each of [`graphql::ADDRESSED`]'s three
    /// connections: a batch larger than a connection's `first` would leave its last rows
    /// unanswered, and so unscreened.
    #[test]
    fn the_addressed_batch_is_each_lookup_connections_first() {
        let first = format!("(first:{ADDRESSED_BATCH},");
        assert_eq!(
            graphql::ADDRESSED.matches("(first:").count(),
            3,
            "{}",
            graphql::ADDRESSED
        );
        assert_eq!(
            graphql::ADDRESSED.matches(&first).count(),
            3,
            "every connection of the lookup asks for {ADDRESSED_BATCH} rows: {}",
            graphql::ADDRESSED
        );
    }
}
