# Custom metadata, repositories, and where each source keeps them

A task and a project each carry `metadata` — an ordered, string-keyed map of arbitrary
JSON — and `repositories`, an ordered list of normalized origins. Both default to empty,
so a document, a configuration and a query written before they existed mean exactly what
they meant.

Metadata is how a consumer's own attributes ride on a task without becoming vocabulary of
a general task framework. A plan node's persona, its turn budget, its publication policy:
none of those belong in this product's model, and all of them have to survive a round
trip through the ticketing system the user already works in.

## Reserved key prefixes

Keys are free-form, with two prefixes reserved:

<!-- llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] Held by a drift gate
     rather than by words: `the_reserved_key_inventory_names_exactly_the_keys_the_code_spells`
     in `crates/onetaskgraph-e2e/tests/e2e/surface.rs` reads this bullet, and fails when the keys it
     lists or the count it states in words differ from the constants each key is spelled once
     as — `MetadataKey::COPIES_KEY` among them. -->
- `onetaskgraph.` belongs to this product. It defines exactly twenty-one keys, each spelled
  once so no source can invent its own: `onetaskgraph.repositories`
  (`Repository::METADATA_KEY`), `onetaskgraph.depends_on`
  (`DependencyEdge::RECORDED_KEY`), `onetaskgraph.delivers` (`TaskRef::DELIVERS_KEY`),
  `onetaskgraph.delivered_by` (`TaskRef::DELIVERED_BY_KEY`), `onetaskgraph.item_kind`
  (`ItemKind::METADATA_KEY`), `onetaskgraph.template` (`MetadataKey::TEMPLATE_KEY`),
  `onetaskgraph.copies` (`MetadataKey::COPIES_KEY`), `onetaskgraph.copy_locations`
  (`MetadataKey::COPY_LOCATIONS_KEY`), `onetaskgraph.members`
  (`MetadataKey::MEMBERS_KEY`), `onetaskgraph.member_of` (`MetadataKey::MEMBER_OF_KEY`),
  `onetaskgraph.copied_version` (`MetadataKey::COPIED_VERSION_KEY`),
  `onetaskgraph.copied_with_comments` (`MetadataKey::COPIED_WITH_COMMENTS_KEY`) and
  `onetaskgraph.copied_destination_version` (`MetadataKey::COPIED_DESTINATION_VERSION_KEY`)
  and `onetaskgraph.edges_on_record` (`MetadataKey::EDGES_ON_RECORD_KEY`), the attestations an
  item holds by kind, `onetaskgraph.attestations` (`MetadataKey::ATTESTATIONS_KEY`; README,
  "Attestations"), which a copy carries like a caller's own key, and the two that make
  a create safe to retry — `onetaskgraph.creating` (`MetadataKey::CREATING_KEY`), held by an item
  only while a copy is creating its counterpart, and `onetaskgraph.create_key`
  (`MetadataKey::CREATE_KEY`), which an item a copy created keeps (README, "A create safe to
  retry") — and the typed links an item holds, `onetaskgraph.links`
  (`TaskLink::METADATA_KEY`; README, "Relations: a parent, and typed links"), which every
  endpoint of a link holds and no copy carries — and how a document held as an issue is titled,
  `onetaskgraph.title_template` (`TitleTemplate::METADATA_KEY`; below) —
  in the contract crate, and
  `onetaskgraph.origin` (`GlobalId::ORIGIN_KEY`) and `onetaskgraph.lineage`
  (`GlobalId::LINEAGE_KEY`) in the engine —
  those last two carry a *qualified* id, whose contents no plugin ever constructs or
  interprets, though `github-projects` routes the key itself into a text field of its own.
<!-- llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate] -->
- `onepipeline.` belongs to that consumer.

Every other key is the caller's. A source returns it exactly as it holds it — the same
value, of the same JSON type — and this product never interprets it.

### `onetaskgraph.template`: where a rendered item came from

A task, a project or a document created or regenerated from a template — `task create`,
`project create`, `document create`, `task render`, `project render`, `document render`, or
the engine's `create_task`, `create_project` and `render_task` from Rust — records this entry,
computed the same way for all three; one created from a plain body records none:

```json
{"template": "<string>", "digest": "sha256:<hex>", "body_digest": "sha256:<hex>", "answers_digest": "sha256:<hex>"}
```

- `template` is the absolute path of a `--template` file, a loader document's `reference`
  verbatim, or a library caller's own string.
- `digest` is the template chain's digest the content was rendered with — the one `template
  variables` reports.
- `body_digest` is the SHA-256 of the item's content exactly as written.
- `answers_digest` is the SHA-256 of the resolved answers, defaults applied, as canonical
  JSON: keys sorted at every depth, no insignificant whitespace, UTF-8.

Its schema is the `TemplateProvenance` root of `onetaskgraph schema`. It has **no length
cap**: three fixed-size hashes and the caller's string, bounded only by what the destination
bounds a whole item by, which the source reports when a write exceeds it. A copy carries it
like any other metadata. Only a rendering write sets it: a `--metadata` key, `metadata set`
and a caller's `MetadataKey` can never name it, because the whole `onetaskgraph.` namespace
is refused there.

From the entry alone, a hand edit — the content's own hash is not `body_digest` — and a
changed template — the chain's digest is not `digest` — are both visible. **The accepted
weakness:** a check that reads only these hashes trusts them, so provenance forged by hand,
hashes and all, passes it. It says what an item was rendered from, not who wrote it.

**The answers are not in it, and are in no other metadata key either.** They are kept only
where an item is authored as a file of its own — `local-md` keeps them in a block of the
item's file, after its body and before any comments section — and nowhere else: not in the
content, not in the metadata, and not in a comment, so a hosted item carries the four
strings above and nothing of its answers but what the template rendered into its content.
A copy carries content and metadata alone, so **it never carries answers**, at either end:
a board item copied from a folder holds the provenance and no answers, and a file copied
back out of the board holds no answers block. A regenerate starts from the stored answers
only when they hash to `answers_digest`; otherwise — a source that keeps none, or answers
edited by hand — it needs every required answer again.

#### The template loader document

A caller that layers templates of its own states the result as a **loader document**, and
this product renders exactly what it says — it never resolves a caller's layers, never runs
a caller's command, and never turns a recorded `reference` into a location:

```json
{"reference": "<string>", "entry": "<name>", "search_path": ["<absolute dir>", "..."], "templates": [{"name": "<name>", "source": "<text>"}], "digest": "sha256:<hex>"}
```

`reference` is required and non-empty, and is what the item records as `template`, verbatim.
`entry` is required, and is loaded over the `search_path` directories in order and then the
`templates` pairs, exactly as a template's own `extends`, `include` and `import` names are.
`digest`, when present, must equal the digest that chain computes, or the render is refused
naming both. Every other key is ignored. A malformed document, a missing key, a directory
that is not absolute or cannot be read, and a mismatched digest are each refused by name,
and nothing is written. It is given as `--template-loader FILE` (`-` for standard input,
never beside `--answers -`), and in Rust as `LoaderDocument`. Regenerating an item whose
recorded `template` is not a readable file **requires** one: the refusal says so and names
the recorded reference.

### `onetaskgraph.item_kind` is one plugin's, and only one plugin's

The first three keys above are obligations on **every** source. `onetaskgraph.item_kind`
is not one, and the difference is the point: it is spelled in the contract crate for the
reason the others are — a key under this product's prefix is the product's to name, so no
plugin can invent a colliding spelling — and it obliges nobody.

**`github-projects` is the one source that reads or writes it.** A GitHub Projects board
holds only issues. A project there *is* an issue and its tasks are that issue's
sub-issues, so an issue with sub-issues is a project and an issue without them is a task —
except for the one state a project copy necessarily passes through, between creating the
project and filing its first task, where an empty project is indistinguishable from a
task. The marker is what makes that state readable. It is **sufficient and never
necessary**: an unmarked issue with sub-issues is still a project, so a person can author
one on the board by hand with no knowledge of this metadata at all, and clearing a marker
never hides a project. A sub-issue is always a task, whatever it carries. The key accepts
exactly `"project"` and `"task"`; anything else is malformed.

**No other source has that problem, so none of them touches the key.** `local-md` has a
folder per kind and Linear has native projects, so each already knows which kind an item
is without being told. To them the key is ordinary caller metadata: they hand it back with
its value and JSON type intact, exactly as they hand back every other key they do not own.

### `onetaskgraph.title_template`: a document held as an issue, and how it is titled

A GitHub Projects board has no document type, and a `linear` source with `plans: issue` holds a
plan's documents among its sub-issues, so in both a document is an ordinary issue. What makes it
one is this entry, a JSON string:

```json
{"onetaskgraph.title_template": "SPIKE: {{ title }}"}
```

It says two things at once: **the issue is a document**, and **its title is made by putting the
document's own title where `{{ title }}` stands**. Every document written to either source
carries one; a document that states none is written with `"{{ title }}"`, its own title alone.
The store names no label of its own: what text goes round a title is whatever the template a
document was rendered from declares (README, "Titling a document").

**Its grammar** is one line of literal text with exactly one `{{ title }}`, the spaces inside the
braces optional. A value that is not a string, a missing or second `{{ title }}`, any other `{{`,
`}}`, `{%`, `%}`, `{#` or `#}`, a line break or control character, and white space at either end
are each refused, naming the key and the rule broken — in a template's front matter, on a write of
a document to either source before anything is sent, and, as malformed, on a read of an issue that
holds one. The own title is put in as it is, braces included, and never rendered. The grammar,
the titling and the recovery of an own title are one type, `TitleTemplate`, in the contract crate.

**Reading** looks at the entry before every other rule of what an issue is:

| The issue records | Its title | Reads as |
| --- | --- | --- |
| a title template | the template's text around a title `X` | a document titled `X` |
| a title template | any other title `T` | a document titled `T`, whole |
| none | anything at all, `SPIKE: X` included | the task or project the sub-issue rule and `onetaskgraph.item_kind` make it, its title whole |

The text is matched exactly, case included. A person who retitles a document on the tracker has
therefore renamed it and never turned it into a task, and its next write puts the label back. One
who cuts the title down to exactly the document's own title has changed nothing this store
reports, so the label returns with the next write that document is owed for another reason.

**Writing** titles the issue through the template it states, else the one the issue already
holds, else the title alone. A write that adds or changes the entry retitles that same issue in
the same write; nothing is created. A task or a project may be titled anything, and no write of
one stores the entry; `metadata set` refuses it everywhere, as it does every key of this product's. An issue that is a document records no
`onetaskgraph.item_kind`, which names what a dependency points at, and nothing may point at a
document: a dependency on one is refused, naming it as a document.

**Every other source keeps the entry as ordinary metadata** — a folder of Markdown, an in-memory
source, a `linear` source with `plans: project` — and titles nothing from it, so a document
carries its template with it wherever it is copied.

An issue an earlier release wrote as a document, known only by its title, is a task until
`sources migrate --document-title` records it (below, and README, "Recording the documents a
tracker already holds").

## Repositories

A repository is identified by its **normalized origin as one string**:
`github.com/nickderobertis/onetaskgraph` — no scheme, no `.git` suffix, at least
`host/owner/name`. That is the identity a person types and the identity other tools
resolve. A list names each origin once; a repeat is refused rather than silently
collapsed.

<!-- llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] The human-facing statement
     of a rule whose one executable source is `GitHubProjectsSource::creation_target` in
     `onetaskgraph-github-projects`; that crate's `tests/plugin.rs` drives every arm stated
     here against the loopback board and asserts on `createIssue`'s own `repositoryId`, so
     the rule cannot change without failing there, and the refusals are not repeated here. -->
A source with a native notion of it reads it from there. `github-projects` derives it
from an issue's own repository, and records the key **only** when the item's list is not
exactly that one repository. The list also decides **where** that source creates an issue,
under one rule: exactly one entry, and the issue is created in that repository — on a source
declared `visibility: private`, only when that repository reads private, and otherwise as for
zero entries; zero entries or two or more, and a task's or a document's issue is created in
the repository its parent project's issue lives in, while a project's issue — or a task's or
document's written with no parent — is created in the source's configured `repository:`. So a task
naming the one repository its work changes is filed where a person looks for it, and the
read side and the write side agree by construction: one entry that is where the issue
lives is derived and never written down, none is recorded as `[]`, and several are
recorded as named. An existing issue is never moved; a list that no longer matches where
it lives is recorded in the key. Every source reads it from `onetaskgraph.repositories`
where it has no native slot, so it is reachable everywhere.
<!-- llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate] -->

## Dependencies that leave the source

One rule decides where an edge lives, and every source follows it: **the backend's own
relationship wherever that relationship can name the far end, and the reserved key only
where it cannot.** A far end in another source is the reserved key's case everywhere,
because no backend relates an id in a system it knows nothing about.

The rule is enforced, not just described. A source **refuses** an `onetaskgraph.depends_on`
entry its own relationship could have held, naming the entry and saying to record it in the
backend instead — otherwise a plan would drift into a text field the backend cannot read
and a person cannot follow, one entry at a time. "Another source" below means another
source *by name*: an entry qualified with the reading source's own configured name is an
item of that source, and is refused exactly as the bare id would be. What each source will
and will not accept:

| near item | its native relationship holds | the key may hold |
| --- | --- | --- |
| `linear` issue | issues of this workspace | another source, or a Linear project |
| `linear` project | projects of this workspace | another source, or a Linear issue |
| `github-projects` task issue | task issues of this board | another source, or a project |
| `github-projects` project issue | project issues of this board | another source, or a task |
| `github-projects` draft item | nothing | anything |
| `github-projects` document issue | nothing | nothing |

A document is the one row that holds nothing at either end, and that is the contract
rather than a limit of this backend: a document is not work, so it takes part in no
dependency graph. A write naming a dependency for one is refused, and a board relationship
this source finds pointing at a document's issue is refused by name too — reporting it as a
task or as a project would name an id no task or project read of that source can find.

### The opaque far end

An entry of `onetaskgraph.depends_on` takes a third form beside a native id and a qualified
`<source>:<native>` id: `{"designator": "<plugin>/<64 lowercase hex>", "id": "<native id>",
"kind": "task" | "project"}`, with exactly those three keys (`DependencyEndpoint` in the
contract crate parses it, and the schema bundle and both SDKs carry it). The `designator` names
a tracker without conveying anything about it: `<plugin>/` and the hex SHA-256 of
`<plugin>\n<identifier>`, over the backend's own opaque identifier of itself — a Linear
workspace's organization id, a GitHub Project's node id — or, for a backend with none (a folder
of Markdown), `alias/<public_alias>`, where `public_alias` is a source key matching
`^[A-Za-z0-9_-]{16,64}$` that every host's configuration of that tracker declares identically;
one off the pattern is refused when the configuration loads. The `id` is the item's native id,
never a human key, a URL or a slug.

A source works its designator out with at most one request (`TaskSource::designator`), and the
store keeps it per host in `designator.json` in the directory the source's cache lives in —
`cache.dir`, or the directory named for its remote — whether or not the cache is on. A read
resolves an opaque far end by asking the configured sources whose plugin is the designator's
prefix (or whose `public_alias` it is), in name order, until one is it, and reads the far end
there by its id; it is reported as that source's qualified id. A designator no configured
source is leaves the edge out of the answer and names it in `unanswered`, with `not configured
on this host` — never dropped silently.

### Which sources a dependency read asks

A forward read of task T asks T's own source — its native relations and T's recorded edges —
and, for each recorded opaque edge, only the source that edge's designator resolves to. It also
asks the sources declared private what they record of T under `onetaskgraph.depended_on_by`
(the reverse lookup) only when all three hold: T's source is not declared private, T's record
carries `onetaskgraph.copied_destination_version` — a copy landed it — and T's record lacks
`onetaskgraph.edges_on_record`. A copy onto a destination not declared private writes
`onetaskgraph.edges_on_record: 1` on every task it lands whose edges are all on its own record:
it writes a private prerequisite whose source has a designator in the opaque form instead of
withholding it, and takes the legacy `onetaskgraph.depended_on_by` entry naming that task off the
prerequisite. A prerequisite whose source has a designator but which the task records by a
prefixed human key, a URL, a slug, or an id its source holds no item under is refused before the
copy writes anything, with kind `private-reference-content` naming the form and never its value,
exactly as a direct write refuses it. A task whose prerequisite's source has no designator keeps
the withhold-and-record path and is not marked. Nothing but a copy writes the key, and `project graph` holds each task
of the project to the same rule.

An edge is always oriented `from` **depends on** `to`, whichever way the backend spells it.
GitHub's `blockedBy` and `blocking` are one relationship read from either end, so both
report the same edge with the waiting item as `from`, rather than two mirrored ones.

## Where each source keeps metadata

| source | reads metadata from |
| --- | --- |
| `local-md` | a `metadata:` mapping in the YAML front matter |
| `in-memory` | as given in its configuration |
| `github-projects` | canonical JSON in a trailing comment slot at the end of the issue body, for a project issue, a task issue and a document issue alike |
| `linear` | canonical JSON in one collapsed block the source owns at the end of the item's own long form |

### Linear's slot, settled

Linear gives a caller no field of their own, so the source owns **one collapsed block at the
very end of the item's long form** — an issue's `description`, a project's or a document's
`content` — set off from the content by one blank line, holding the canonical JSON in one code
span on a line of its own, with nothing after its closing `+++`:

```text
The description a person wrote.

+++ onetaskgraph metadata

`{"onepipeline.turn_budget":12}`

+++
```

Linear stores a `+++ <summary>` … `+++` section as a collapsible section of its editor, and
opens one collapsed for any reader who has not opened it: a person reading the item sees its
text and, under it, the one line `onetaskgraph metadata`, which opens to the JSON — one tap away,
and machine-readable. Spike `spike-linear-collapsed-slot` measured exactly these bytes on an
issue, a project and a document of team `TES2`: each stored as sent, read back unchanged, and an
unchanged re-write stored unchanged, Markdown and editor tree alike, a 4,032-byte payload's code
span kept byte for byte. Every other field the item carries — its title, its content, its labels,
its state — still round-trips unchanged beside the metadata, because the block is inside a field
Linear already treats as free text. With no metadata there is no block.

**Linear renders an HTML comment as text, which is why this replaced one.** Earlier releases kept
the slot in a trailing comment, ``<!-- onetaskgraph.metadata `{…}` -->``, on the reasoning that a
Markdown comment does not render. Linear's editor does not drop it: it stores it as a visible
paragraph of its literal characters (`<!-- onetaskgraph.metadata ` unmarked, the JSON marked as
code, ` -->` unmarked), so every item showed its machine data under its own text. **Reads still
accept every spelling an earlier release wrote** — that one-line comment, the multi-line comment
before it (below), and a `Fields` section set off by its comment marker (see "On Linear: one
collapsed `Fields` section") — so an item written then keeps every key it holds. Its next write,
even one that changes nothing, sends the one update that writes it as the block, and none after
it; `onetaskgraph sources migrate <source>` rewrites every one a source still holds at once (see
"Rewriting the legacy spellings" below).

**A project's long form is its `content`, and that is a breaking change from earlier
releases.** Linear's schema documents `Project.description` as "the short description of the
project" and `Project.content` as the project's Markdown body, and a project's description
plus a slot holding a plan's budget answers — about ten kilobytes of JSON under one key — is
a long form. Earlier releases kept a project's description and its slot in `description`; this
source no longer reads that field at all, so a project written by one of them reads with no
content and no metadata — no origin, no member keys, no recorded far ends — until it is copied
again or migrated by moving its `description` into its `content`. Issues and documents are
unchanged.

The code span is Linear's doing. Linear normalizes Markdown prose — observed 2026-10-02: a
domain-like key such as `caller.live` comes back `[caller.live](<http://caller.live>)`, an
array's `[` and `]` come back escaped, `\"` loses its backslash, `_y_` becomes `*y*`, and a line
opening `-->` comes back `\-->` — so JSON written bare does not survive. Inside a code span on one
line every byte comes back as written. `<`, `>` and backticks inside a string are written as
`\u003c`, `\u003e` and `\u0060`, which JSON reads as the same characters, so no value can end the
span. A comment's *body* carries no slot. The source still reads the multi-line comment slot it
wrote before the one-line one,

```text
<!-- onetaskgraph.metadata
{"onepipeline.turn_budget":12}
-->
```

in either close Linear hands it back with.

The read side takes the block off the visible description, so `content` is what the person
wrote. **The block is told from a caller's own by three conditions together:** it is the last
top-level block of the field — set off by a blank line, and outside every fenced code block, closed
or left open, because Linear holds every line after an open fence as code; its first line is exactly `+++ onetaskgraph metadata` and its last
exactly `+++`; and its body is one line holding a single code span whose text is a JSON object —
or the line `` `onetaskgraph.fields` ``, a blank line, then such a line (see "On Linear: one
collapsed `Fields` section"). So a caller's own expandable block of any summary, this one
included, reads back as itself anywhere but last, and so does one with the same summary and any
other body. A write is refused before anything is sent only when the field it would store would
end in what a read takes for this block — content ending in that very block, for an item with no
metadata to follow it — or when its block would stand inside a fence the content leaves open, for
an item with metadata, which would show the JSON as code and read back with none. A legacy comment slot is likewise one only at the very **end** of the
field; one in the middle is visible content and is left alone.

A task's `delivers` and `delivered_by` live in that same slot, under `onetaskgraph.delivers`
and `onetaskgraph.delivered_by`, each a JSON list of qualified ids — the shape and the rules
`github-projects` keeps in its body slot. A narrow write — `metadata set`, the store's
`delivered_by`, a copy recording `onetaskgraph.copies`, a regenerated rendering — sends one
update of the item's long form — an issue's `description`, a project's or a document's
`content` — that differs from what Linear holds only inside the slot.

**So the comment slot is one slot in two spellings, and each source reads both.**
`github-projects` writes and reads the multi-line spelling, because GitHub keeps an issue body as
it was written, renders a comment as nothing, and so needs neither a code span nor a block.
Linear writes the block and still reads both comment spellings. `scripts/check-metadata-slot-encoding.sh`
holds every source that keeps a comment slot to the one multi-line spelling, any source that
spells the code span to the one code-span spelling, and both to the same opening marker, so a
third comment spelling cannot appear in silence.

#### Rewriting the legacy spellings: `sources migrate`

```text
onetaskgraph sources migrate <SOURCE> [--document-title <TITLE_TEMPLATE> [--except <ID>]...] [--dry-run]
```

without `--document-title` lists every issue, project and document of a `linear` source through the reads its queries send,
and sends one update for each item still holding its metadata in a spelling the source no longer
writes — `html-comment-slot`, `multi-line-comment-slot` or `fields-comment-marker` — through the
same composition every other write uses, so its `Fields` section is regenerated and its content
and metadata read back exactly as before. An item already in the block, or holding no metadata,
is counted as current and sent nothing, so a second run rewrites nothing. `--dry-run` sends reads
only and reports what would be rewritten. The report names each item rewritten by kind and
qualified id with the form it left, the current count, and each item that could not be rewritten
with why; the command exits 0 when nothing failed and 1 when anything did. A source of any other
plugin — a folder of Markdown, a board, a plugin served over the stdio protocol — has only ever
written one form, answers that it has nothing to migrate, and is sent nothing. The machine answer
is the `StoredFormsMigrated` schema root.

With `--document-title` it rewrites no stored form and records documents instead: every item of a
source that holds its documents as issues, open or closed, that records no
`onetaskgraph.title_template` and whose title is the given template's text around a title, is
given that one entry and nothing else, sent in one update. It is found in the listing the
source's own reads send — a `linear` source's covers the team or the Linear project it is
configured with, or every team where it names none — and `current` counts the items whose title
fits and that already record one. Each item is reported as a `document` left from
`titled-document`, with the `title` the tracker shows. README, "Recording the documents a tracker
already holds", states the command and the order to upgrade a host in.

**`github-projects` keeps its slot in the issue body for the same reason plus one of its own:
length.** A ProjectV2 custom field is only `TEXT`, `NUMBER`, `DATE`,
`SINGLE_SELECT`, `MULTI_SELECT` or `ITERATION`, a `TEXT` value is length-bounded, and a
board's `shortDescription` is capped at 300 characters — of which the metadata comment
spends about 110 before any content, so a project carrying an ordinary 278-character goal
statement could not be copied at all. Caller metadata is unbounded (`onepipeline.steps`
carries whole task prose), so it goes where the body is: in the issue. Short typed things
do not: status goes to the board's `Status` single-select and the issue's own open or
closed state, `onetaskgraph.origin` goes to a source-owned `onetaskgraph.origin` text
field, and dependencies go to `blockedBy` and to sub-issue links.

### `github-projects` and `linear` can also show a value where a person reads the item

A board filters on its fields and not on an issue's body, and Linear shows the metadata block
collapsed and no field of a caller's own, so a source can be configured to show chosen metadata values
where a person reading the item sees them — the way a board triaging follow-ups from several
machines is sliced by the host each came from:

```yaml
metadata_fields:              # optional; absent or [] shows nothing
  - field: Host               # the name it is shown under
    key: orchestrator.follow-up   # a top-level metadata key
    path: [host]              # optional: object keys walked inside that key's value
```

A `github-projects` source writes each value to the board text field `field` names; a `linear`
source shows them all in one collapsed `Fields` section at the end of the item's description,
directly before its metadata block.
`local-md`, `in-memory` and every other source keep ignoring or refusing the key as they always
have.

**What is shown is a projection and the slot stays the value's one home** — on Linear, the
metadata block. Every read reports
metadata from the slot exactly as it would without the entry, and a value a person types into a
board field or into the section is never read back as metadata.

**Which values are accepted** is one rule on both sources. The value at `key` and `path` is:

- **a string** — the empty string included;
- **an array whose every element is a string**;
- **an object whose every value is a string**;
- **nothing** — the key, or any step of the path, absent — **or `null`**: there is no value;
- **anything else** — a boolean, a number, an array holding any non-string, an object holding
  any non-string value, any nested array or object — is refused before any mutation, naming
  the source, the key, the path, the field and the type found; for a mixed array or object the
  refusal also names the first offending index or key and that element's type (`an array whose
  element 1 is a number`, `an object whose value at key "b" is an array`).

The configuration read refuses, naming the source and the entry: a blank `field` or `key`; a
`key` under the reserved `onetaskgraph.` prefix; for `github-projects` alone, a `field` equal,
ignoring case, to `Status`, `Priority`, `onetaskgraph.origin` or a field GitHub owns on every board (Title, Assignees,
Labels, Linked pull requests, Milestone, Repository, Reviewers, Parent issue, Sub-issues
progress, Type); and two entries naming one field. Those board field names mean nothing on
Linear, which takes them.

#### On a GitHub board: a text field

On every item write that reaches the board — a create, an update and a copy, of a task, a
project and a document alike, `metadata set` and `task update` of the projected key included —
the field holds:

- **a string** as itself, the empty string included;
- **an array** as its elements in array order, joined by one line feed (LF), with no trailing
  line feed;
- **an object** as one line `KEY: VALUE` per entry, in ascending byte order of the keys whatever
  order the JSON was written in, joined by one line feed, with no trailing line feed;
- **the empty array and the empty object** as the empty string;
- **nothing or `null`** by clearing the field when it holds a value.

Nothing is sent when the field already holds exactly that text. The value travels in the one
ordered field write a write already sends beside `Status`, `Priority` and the origin, so
projecting adds no request to a copy, and a list or a map is the same one field operation a
string is. It adds one mutation operation to a first copy and one to a write whose value moved,
and GitHub's secondary content-creation limit may count each aliased operation: the budget
`github-metadata-field-content-creation-share` in
`crates/onetaskgraph-github-projects-e2e/budgets.yaml` holds that share.

**A text field holds at most 1,024, counted here in UTF-8 bytes.** Spike `spike-sample-ticket`
measured it on a live board through this store: 1,024 accepted, 1,025 refused whole with
`Column value must be a valid value for text column`, and nothing on the item changed. It wrote
ASCII values only, where characters, code points and bytes are the same count, and GitHub's
documentation and its GraphQL schema state neither the limit nor its unit. So this source counts
UTF-8 bytes — never fewer than characters or UTF-16 units — which can only shorten a non-ASCII
value earlier than GitHub would, never send one it refuses.

**A longer value is shortened, never refused.** The field holds the longest prefix of the
rendered value's whole lines that fits within the limit together with one line feed and the
elision line, then the elision line itself: `… N more lines in this item's metadata`, or
`… 1 more line in this item's metadata` when N is 1, where N counts the rendered lines left out
and `…` is U+2026. When not even the first line fits, the field holds the elision line alone, N
counting every line. A value within the limit is written whole, and a line is never split. The
item's metadata keeps the whole value, and the repeat-write rule compares against the shortened
text, so an unchanged over-long value sends no field mutation.

**Reads and writes never create the field.** A board without it, or with a field of that name
that is not a text field, refuses the write before any mutation, naming the source, the field
and `onetaskgraph sources fields <source> --apply`. That command reports each configured field
as there or missing, creates a missing one as a text field, and never alters a field that is
there: a same-named field of another type is reported as a conflict and left as it is.

#### On Linear: one collapsed `Fields` section

Linear has no custom fields. On every write of a task's, a project's or a document's long form,
a `linear` source writes one store-owned collapsible section between the caller's content and the
metadata block, in Linear's own form, and opens the block after it with the paragraph
`` `onetaskgraph.fields` `` — the record that a `Fields` section stands directly before it, which
is never a key of the metadata JSON. For an item whose `orchestrator.follow-up` record held a
host, two runs and a basis, the field ends:

```text
+++ Fields

* **Host**: `workstation-1`
* **Owning runs**:
  * `run-a`
  * `run-b`
* **Basis**:
  * `github.com/acme/widget: 0123456789abcdef0123456789abcdef01234567`

+++

+++ onetaskgraph metadata

`onetaskgraph.fields`

`{"orchestrator.follow-up":{…}}`

+++
```

- The summary is the fixed word `Fields`, and the block's is `onetaskgraph metadata` with or
  without it.
- There is one top-level bullet per configured entry, in configuration order: the field name in
  bold, a colon, then the value. Bullets are written `* `, because Linear stores a `- ` bullet as
  `* ` (measured): writing what Linear stores is what lets an unchanged write send nothing.
- A string is one code span on the field's line; a string holding a line break gives one nested
  bullet per line.
- An array gives one nested bullet per element, in order; an object one nested bullet
  `KEY: VALUE` per entry, in byte order of the keys, the whole line one code span.
- Every value sits in a code span, the one spelling Linear keeps byte for byte; a value holding
  a backtick takes a longer backtick fence, as CommonMark specifies, and a line break inside an
  element is the space CommonMark reads it as.
- An entry with no value, an empty string, an empty array or an empty object gets no bullet, and
  an item with no bullet gets no section — and its block no sentinel — at all.
- No HTML comment is written. Earlier releases set the section off by the comment
  ``<!-- `onetaskgraph.fields` -->`` on the line before it, which Linear renders as text; reads
  still take a section set off that way off with it, and `sources migrate` reports such an item
  as `fields-comment-marker`.

**The section is display only.** The block stays the metadata's one home. Every read gives back
the caller's content with the section removed — the one `+++ Fields` section standing directly
before a block that opens with the sentinel, and no other — so a read of content is the caller's
content and nothing else; a caller's own expandable block of any summary, `Fields` included,
that no such block follows reads back exactly as before. Every write regenerates the section from
the metadata, so a person's edit to it is overwritten, and an unchanged repeat write sends no
description update, however Linear normalised the section's text. A write sends no request beyond
what the same write sends without `metadata_fields`: the section rides the description write
each write already sends, and `metadata set` rewrites it with the block when a shown value moved.
Comments carry no metadata and get no section. `onetaskgraph sources fields <linear source>`
reports each configured entry as carried in the section, none ever missing, and `--apply`
changes nothing for them.

<!-- llmlint: ignore[contracts_have_one_source_or_a_drift_gate] This metadata guide must explain the two fields status occupies; the github-projects loopback tests and shared live journey reconcile the mapping, mutation order, and read-back at the real interface. -->
For terminal status, those two GitHub fields move together: `done` selects the mapped
`Done` option and closes as completed; `cancelled` selects the mapped `Cancelled` option
and closes as not planned. An open-category write reopens a closed issue before selecting
its mapped option. A missing option refuses the write before either half changes. On read,
the close reason decides `done` versus `cancelled` for a closed issue regardless of its
displayed Status, while the Status option decides an open issue's category.

## Setting one key on its own

`onetaskgraph task|project|document metadata set <ID> <KEY> <VALUE>` sets one key of one
record's metadata and changes nothing else about the record: the key is added when the record
does not hold it and replaced when it does, every other key and every other field is left as
it was, and a key already holding the value is a write that changes nothing. Metadata is not
status, so no delivered task is re-evaluated after one.

- **`ID`** is qualified, `<source>:<native-id>`.
- **`KEY`** is `<namespace>.<name>`: two or more non-empty dot-separated segments whose first
  segment is not `onetaskgraph`. The whole namespace is refused rather than the six keys above,
  because every key this product reserves — now or later — lives under it and is the store's
  to keep in step. `MetadataKey` in the contract crate is the one spelling of that rule, and it
  is enforced wherever one is decoded, the plugin protocol included.
- **`VALUE`** is exactly one JSON value, parsed strictly as JSON and never as YAML, so `yes`
  and `2026-01-01` are refused rather than silently given a type.

An unqualified id, a key or a value outside those shapes is refused **before any source is
built or asked**. What the verb answers — the `MetadataSet` root of the schema bundle — is the
id, the key, the value **as the source reads the record back after the write**, which is not
always the value it was handed, and the record's location when the source reports one.

| source | a metadata set |
| --- | --- |
| `local-md` | edits the one entry of the front matter's `metadata:` block and no other byte, atomically, and refuses by name a block it cannot edit that narrowly |
| `github-projects` | one update of the issue body that changes only its trailing metadata slot, for a task, a project and a document issue alike; no title, label or status request, no field request unless `metadata_fields` projects the key and its field's value moves, and nothing at all when the key already holds the value |
| `in-memory` | holds the value for the life of its process |
| `linear` | one update of the issue's `description`, or the project's or the document's `content`, that changes only its trailing metadata slot — every byte above the slot as it was; nothing at all when the key already holds the value |
| a stdio plugin | answers the three methods of `docs/plugin-protocol.md` §4.18 when its handshake declares `metadata_updates` (§3.7), and is refused, without being asked, when it does not: `the <kind> plugin cannot write a task's metadata on its own`, with `a project's` or `a document's` for the other two verbs |

A source with no write side is refused naming its plugin, a record the source does not hold is
refused naming the id, and a source declaring it has no documents is never asked for a document
one. These are the same refusals `task status set` makes.

## Reading and writing are different obligations

**On read, every source is faithful about what it holds.** It returns the metadata it can
represent with its value and its JSON type intact, including a source whose only native
slot is text and which therefore decodes the canonical JSON encoding it stored. A source
with no representation for caller-defined metadata at all returns it empty and never
fabricates one — a rule kept for a source somebody else writes, since no source this
repository ships is that case.

**On write, every writable source round-trips exactly.** Reading back a value a copy wrote
returns what was written, value and JSON type alike. A source with only a text slot stores
the canonical JSON encoding and decodes it on read. A destination that cannot carry a key
**refuses the write, naming the source and the keys it could not carry**, rather than
dropping them — and so does one handed a field it cannot represent, naming the field.

The write seam arrived with the **copy verb**: `TaskSource::writes` says whether a source
has a write side at all, and `write_task` and `write_project` are how a destination is
reached. Both are defaulted to refusing, so a source with nothing to write into needs no
edit. `local-md` and `in-memory` are writable today; each remote source's own write side
lands with its own node, and Linear's writes back to the slot described above.

Four keys never travel as metadata even though a source may store them that way.
`onetaskgraph.repositories`, `onetaskgraph.depends_on`, `onetaskgraph.delivers` and
`onetaskgraph.delivered_by` are the *encoding* a source without a native slot uses; the truth
is the typed `repositories`, `delivers` and `delivered_by` fields and the item's own edges,
and those are what a copy carries — `delivered_by` excepted, which a copy never takes from its
source and which the destination keeps as it holds it. Writing the encoding beside them would have a
destination hold one thing twice and disagree with itself the moment one changed.

A copy adds one reserved key of its own, `onetaskgraph.origin`, whose value is the
qualified id the item was copied from. It is what makes a second copy an update rather
than a duplicate, and it lives on the item inside the plugin that owns it — nothing
anywhere holds a mapping.

One copy does not write it: a copy **back**, which is a copy whose counterpart was found
because the item being copied already named it. There the destination is the original and
the item being copied came out of it, so the destination keeps the origin it holds — and
keeps holding none where it holds none. The original's provenance is its own, and
overwriting it with the id of its own copy would leave the next ordinary copy from the
store the item was authored in matching nothing and creating a second item beside it.

### What a copy writes over an item the destination already holds

**A copy never deletes a key the destination holds** — the two source-owned reserved keys at
the foot of the table below, and a key `project copy --metadata` names, aside. A copy that creates an item writes the source's metadata,
as it always has. A copy that updates an item the destination already
holds — a task, a project or a document alike — writes the destination's metadata with the
source's laid over it: a key only the destination holds stays as it is, and a key both hold
takes the source's value. So a key recorded on the copy itself — an approval of the document
somebody judged there, say — outlives every re-copy, and a re-copy that changes nothing else
is reported `unchanged` and writes nothing. Removing a key from an existing copy is done at
the destination — `task update --remove-metadata` for a task, the destination's own store for
a project or a document — or by deleting the copy there and copying again, with `--recreate` when
the source's link still names the item deleted.

`project copy --metadata KEY=JSON` is the one caller-named override, written last: on every item
the copy writes — each it creates or updates, the project included — `KEY` holds that JSON value,
whatever either end held, and a JSON `null` removes `KEY`, one only the destination held
included. It applies whatever `--update-fields` says. `--update-fields status` narrows what an
update writes to the status alone, by the destination's narrow status write, plus those keys:
every other field and key stays as the destination holds it and no record of the copy (below) is
stamped there. An item the copy creates is written whole either way. A key in the `onetaskgraph.`
namespace is refused, as `metadata set` refuses it, before anything is read.

The reserved keys keep the owners they had:

<!-- llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] Held by a drift gate:
     `every_reserved_key_has_the_owner_docs_metadata_states_on_an_update` in
     `crates/onetaskgraph-core/tests/copy.rs` reads this table out of this page and puts every
     row to a real updating copy, failing naming the key whose owner the engine disagrees with. -->
| Key | Owner on an update |
| --- | --- |
| `onetaskgraph.origin` | the copy, which records the id it copied from — or, on a copy back, keeps the destination's own (above) |
| `onetaskgraph.lineage` | the copy, which records the root of the chain of copies its source is one of — the source's own lineage, else its origin — where that is not the origin it records, and keeps the destination's own wherever it keeps its origin; never an id whose provenance the write withholds |
| `onetaskgraph.copies`, `onetaskgraph.members`, `onetaskgraph.member_of`, `onetaskgraph.assets`, `onetaskgraph.create_key` | the destination, which keeps what it holds whatever the source carries |
| `onetaskgraph.creating` | neither: an intent to create is the copied item's own, so it is never carried to a counterpart |
| `onetaskgraph.links` | the destination, which keeps the links it holds of its own: a link names its two endpoints, and the copy is neither |
| `onetaskgraph.repositories`, `onetaskgraph.depends_on`, `onetaskgraph.delivers`, `onetaskgraph.delivered_by` | neither: the typed fields carry them, so they are dropped from both sides' metadata (above) |
| `onetaskgraph.template`, `onetaskgraph.item_kind` | the source: where the source holds none, the destination's is dropped, so provenance that no longer describes the content does not survive it |
| `onetaskgraph.title_template` | the source where it states one; where it states none the destination keeps its own |
| `onetaskgraph.copied_version`, `onetaskgraph.copied_with_comments`, `onetaskgraph.copied_destination_version` | the copy, which writes its own record of itself on every task, project and document it writes and keeps neither end's (below) |
<!-- llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate] -->

### The copy's record of itself

Every task, project and document a copy writes carries three keys recording that copy, on the
**destination** item, so the next copy can tell whether anything changed at either end without
reading the item again:

- `onetaskgraph.copied_version` — what the source item was: its change token (`Task.version`,
  `Project.version`, `Document.version`) where its source gives one, as the source holds it once
  the copy has recorded its own link there. Where the source gives none — a folder of Markdown
  gives none for a project or a document — it is `sha256:` and 64 lowercase hex digits over the
  item the copy composed from the source: its content after reference and image rewriting, and
  its title, status, priority, labels, repositories, classification and metadata as the source
  holds them, without the three keys and the copy's own links (`onetaskgraph.copies`,
  `onetaskgraph.copy_locations`), and before a rendering's `body_digest` is moved onto what the
  destination stores. A later copy compares the digest of what it would send now with it.
- `onetaskgraph.copied_with_comments` — `true` when the copy carried the task's comments
  (`--comments`), and absent after one that did not.
- `onetaskgraph.copied_destination_version` — `sha256:<hex>`, a digest of the destination item
  as a read returns it once the copy left it — over the content the destination reported
  storing, which a destination that rewrites the Markdown it is sent — Linear — stores rather
  than what was sent, as that write's own answer reports it. For a
  task: every member a copy writes and compares, its forward edges, and — after
  a `--comments` copy — its comments, each copy by its origin's identity and body and each
  comment native to the destination by its id and body. The three keys themselves, the task's
  `delivered_by` and `onetaskgraph.depended_on_by` (which the store keeps in step after the
  copy) and the destination's own id, url, location and times are left out — and so, for every
  kind, are the links a later copy *out of* the item records on it (`onetaskgraph.copies`,
  `onetaskgraph.copy_locations`), which no copy into it writes, so a copy onward leaves the
  record of the copy into it true. A record stamped before those links were left out is still
  read as current.

  It is not the destination's own change token (`Task.version`), and cannot be: a hosted
  board's token is times the service assigns, which the write of this key itself moves, and
  Linear gives none. The digest is `sha256:` and the lowercase hex SHA-256 of one JSON object
  written canonically — keys sorted at every depth, no insignificant whitespace, UTF-8 — whose
  members are the task's `title`, `content`, `status`, `priority`, `labels`, `project`,
  `repositories` and `classification` (`"public"` when a read leaves it out) as the task's own
  JSON spells them; `metadata` without the three keys and `onetaskgraph.depended_on_by`; `delivers` as qualified ids naming the
  destination source, `[]` when there are none; `edges`, each forward edge as
  `[<far end id>, <item kind>, <dependency kind>]` — the far end's native id when it is an item
  of the destination, and its qualified id otherwise — sorted by its canonical JSON; and, after a
  `--comments` copy only, `comments`, each copy as `{"origin": [<task>, <id>], "body": …}` and
  each comment native to the destination as `{"id": …, "body": …}`, sorted by its canonical
  JSON. `copy_skip.rs`'s
  `the_recorded_destination_digest_is_the_documented_digest_of_the_destination_as_read` holds
  the engine to this, by recomputing it from what the binary reads back. A project's and a
  document's are taken the same way over the members a copy writes of each, a project's forward
  edges among them.

Each fingerprint an item keeps has one job: a rendering's `body_digest` lets any reader verify
the item is its template's rendering unedited; `copied_version` says whether the source changed;
`copied_destination_version` says whether the destination changed, its title, status and edges
included.

A `--comments` copy and a copy by query report a task `unchanged` with `skipped: true` — and
read nothing more of it — when the source's token is still `copied_version`, the destination
digests to `copied_destination_version` over the reads the copy makes to find it anyway, a
`--comments` copy finds `copied_with_comments`, and the edges and `delivers` the copy would
write are the ones the destination holds. So an edit at either end since, a copied comment
edited or deleted at the destination included, is read and copied again rather than skipped.
A copy by id without `--comments` reads every item as it always did, and writes nothing to a
task, a project or a document whose record says neither end changed — `copied_version` still
matching the source, the destination still digesting to `copied_destination_version`, and the
edges, `delivers`, filing and status it would write the ones the destination holds — reporting
it `unchanged`; any other it compares as it always did. That is what recognises an unchanged item
on a destination that rewrites the Markdown it is sent, where what the copy composes and what
the destination stores never compare equal. It records itself on every item it writes, and
brings a stale task record up to date only to take away a `copied_with_comments` an earlier copy
left. Items an earlier release wrote carry no record on a project or a document, and are written
once more on their next copy, which records it. The keys are refused to a caller as every
key of the namespace is, and a copy never carries one from its source.

### `onetaskgraph.copies`: where a copied item landed

<!-- llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] Held by a drift gate:
     `a_served_plugin_takes_the_copy_link_key_only_with_a_value_that_is_links` in
     `crates/onetaskgraph-core/tests/subprocess.rs` reads the example below out of this page and
     fails unless the one validator of this value, at the stdio boundary, accepts it — beside
     the shapes that validator refuses. -->
`onetaskgraph.origin` is on the copy and names where it came from; `onetaskgraph.copies` is
on the item that was copied and names where it went. Its value is a JSON object mapping a
destination **source name** to the **qualified id** of that item's counterpart there, with at
most one entry per destination:

```json
{"followups": "followups:I_kwDOAbc123", "notes": "notes:T-1"}
```
<!-- llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate] -->

A copy that is not a dry run records or refreshes the entry for its destination on every item
whose counterpart it found by `--target-task`, by this link, by searching the destination, or by `--match-by`,
and on every item it created — once the whole copy has landed, through the item's own
source's narrow metadata write (the one `metadata set` uses), and undone with the rest of the
copy if the copy cannot finish. Every other destination's entry is left as it is, so long as
it is a link at all: an entry whose value is not a qualified id of the source it is filed
under is dropped when the entry is written, because no copy could follow it. A copy that found its
counterpart by the item's own `onetaskgraph.origin` records nothing, because that
correspondence is already written down, on the destination item. The next copy of the item
reads the entry first: when the item it names still records this item as its origin, it is
the counterpart, found by one read by id and no search — see the copy section of the README
for the order the rules are tried in and the `stale-link` refusal.

The link is also what a copy **back** finds its counterpart by where the copy the other way
withheld its origin. A copy out of a source declared private into one that is not records no
`onetaskgraph.origin` on the public item, so nothing there names the private one. Copying that
public item back into the private source — a board's copy of a plan returning its statuses to
the authoring plan, say — asks the destination for the item whose own `onetaskgraph.copies`
entry for the public item's source names the public item: the original it was copied from. That
is its counterpart, updated in place and reported `via: scan`, for the project and every task
alike; and a task the copy back creates, one added on the public side, has each edge to such a
task written to the original found, never to the public item's id. It is asked only where a copy
the other way would have withheld the origin, so no other copy reads anything more; the README's
copy section gives the order it is tried in among the other rules.

To select a survivor and replace a stale link, use `task copy --target-task`.

It lives in the `onetaskgraph.` namespace like the origin: `metadata set` refuses to write it,
and a copy never carries it onto a destination — a destination item keeps the entry it holds,
which says where *it* was copied to. A source that cannot hold it is copied from exactly as
before, and the copy reports the link `unrecorded` rather than failing.

<!-- llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] Held by behaviour, row by
     row: `crates/onetaskgraph-e2e/tests/e2e/copy_link.rs` records the link in a folder's front
     matter and reports a one-line `metadata:` as not recorded, over both boundaries;
     `crates/onetaskgraph-core/tests/copy_link.rs` records it on an in-memory source;
     `the_copy_link_is_kept_in_the_body_slot_and_reads_back_on_every_kind` in the
     github-projects plugin tests holds the body slot; the Linear plugin's
     `a_metadata_key_is_set_by_rewriting_the_slot_alone_for_every_record` holds its slot, and
     `a_metadata_set_moves_only_the_slot_and_a_render_only_the_body_and_its_provenance_on_linear`
     in `crates/onetaskgraph-linear-e2e/tests/e2e/linear.rs` records one on a Linear item through the binary,
     by a copy out of Linear; and
     `a_plugin_whose_handshake_does_not_declare_metadata_updates_is_refused_without_being_asked`
     with `a_served_plugin_takes_the_copy_link_key_only_with_a_value_that_is_links` hold the
     stdio row. -->
| source | where it keeps `onetaskgraph.copies` |
| --- | --- |
| `local-md` | an entry of the front matter's `metadata:` block, one line of compact JSON; a record whose `metadata:` is written on one line, or that this source otherwise cannot edit one key of narrowly, cannot hold it |
| `in-memory` | beside its other metadata, for the life of its process |
| `github-projects` | the trailing metadata slot of the issue body, beside the caller's keys — the value is small |
| `linear` | the trailing metadata slot of the issue's `description`, or the project's or the document's `content`, beside the caller's keys |
| a stdio plugin | wherever it keeps metadata, when its handshake declares `metadata_updates` (`docs/plugin-protocol.md` §4.18); otherwise nowhere, and unrecorded |
<!-- llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate] -->

### `onetaskgraph.copy_locations`: where each counterpart a link names is

<!-- llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] Held by a drift gate:
     `a_served_plugin_takes_the_copy_location_key_only_with_a_value_that_is_locations` in
     `crates/onetaskgraph-core/tests/subprocess.rs` reads the example below out of this page and
     fails unless the one validator of this value, at the stdio boundary, accepts it — beside
     the shapes that validator refuses. -->
Beside `onetaskgraph.copies`, on the same item, a copy records where each counterpart that link
names is, as its destination reports it. The value is a JSON object mapping a destination
**source name** to the qualified `id` the link names there and that record's `location`:

```json
{"followups": {"id": "followups:I_kwDOAbc123", "location": {"url": "https://github.com/acme/plans/issues/7"}}}
```
<!-- llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate] -->

<!-- llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] Held by behaviour:
     `crates/onetaskgraph-github-projects-e2e/tests/e2e/plan_locations.rs` drives a document copy
     answered from these entries, a link with none beside it, and an entry its link does not
     name; `a_copy_records_where_its_counterpart_is_beside_the_link_once_it_knows` in
     `crates/onetaskgraph-e2e/tests/e2e/copy_link.rs` drives when a copy records one, over both
     boundaries. -->
An entry is read only while its `id` is exactly what `onetaskgraph.copies` names for the same
destination: one whose link moved since, or that no link stands beside, says nothing. It exists
so a document copy can point a reference at a related record's counterpart without reading that
counterpart — see "What a copied document's references are pointed at" — and every reference
whose record has no such entry is resolved by reading, exactly as before the key existed.
`onetaskgraph.copies` itself is unchanged by it, so a release that knows only the link reads
every item exactly as it did.

A copy records the entry when it knows the location without asking: the counterpart's read, or
what the destination's write answered — a `github-projects` create answers with the issue's
address, and a `local-md` write's location is its file. Otherwise, as over the stdio plugin
protocol, which carries no location with a write, the next copy that reads the counterpart
records it. It is written like the link, after it, through the same narrow metadata write, and
undone with it; a source that will not hold it leaves the link as recorded, and the copy reports
only the link. Like every key in the namespace, `metadata set` refuses it and a copy never carries
it onto a destination.
<!-- llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate] -->

### `onetaskgraph.members` and `onetaskgraph.member_of`: a plan that spans sources

A routed copy can land one plan in two sources: a **home** project, and at most one **member** project in each other source a
task of it routes to. The two keys are what tie them together, and the store is where they
live:

- `onetaskgraph.members`, on a home, is a JSON list of qualified project ids, each in a
  different source from the home and from the others: `["example-team:a1b2c3"]`.
- `onetaskgraph.member_of`, on a member, is the qualified id of its home: `"plans:42"`.

Both are written by a routed write alone — a copy, or a `task create` routed away from the
source its project is in: a member's `member_of` when the write creates it, and the home's
`members` once the member exists, through the home's own project write, and taken back with
the rest of the write if it cannot finish. `metadata set` refuses either, as it
refuses every key in the namespace, and a copy never carries either onto a destination: a
destination project keeps the ones it holds, which describe *its* plan. `task list --project
<home> --members` reads `members` off the home on every request, and nothing else is kept.

<!-- llmlint: ignore-block[contracts_have_one_source_or_a_drift_gate] Held by behaviour, row by
     row: `crates/onetaskgraph-e2e/tests/e2e/routes.rs` writes and reads both keys back through a
     folder of Markdown, a GitHub board home with a Linear member, and a Linear home with a
     folder member; the in-memory row is the engine's own write path, driven by
     `crates/onetaskgraph-e2e/tests/e2e/no_persistence.rs`. -->
| source | where it keeps `onetaskgraph.members` and `onetaskgraph.member_of` |
| --- | --- |
| `local-md` | entries of the project file's front matter `metadata:` block |
| `in-memory` | beside its other metadata, for the life of its process |
| `github-projects` | the trailing metadata slot of the project issue's body, beside the caller's keys |
| `linear` | the trailing metadata slot of the project's `content`, beside the caller's keys |
| a stdio plugin | wherever it keeps a project's metadata, through its project write |
<!-- llmlint: ignore-end[contracts_have_one_source_or_a_drift_gate] -->
