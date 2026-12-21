# Local Markdown source

<!-- llmlint: ignore-file[contracts_have_one_source_or_a_drift_gate] This page is the
     human-facing description of the input contract whose single executable source is
     `onetaskgraph-local-md/src/lib.rs`: `FrontMatter`, `DocumentFrontMatter`, `Dependency`,
     `LabelInput`, `EdgeKind`, `Kind`, `default_statuses`, `MAX_PAGE_SIZE`, and the
     traversal implementation.
     Public integration tests exercise the documented defaults, mappings, paging,
     traversal, and confinement at the plugin boundary. Generating prose from those Rust
     types would make the documentation less useful without adding an independent source
     of truth; contract changes therefore update this page and their boundary tests in the
     same change. -->

Configure `plugin: local-md` with a `root` directory. The plugin reads Markdown from
`root/tasks/`, `root/projects/` and `root/documents/`, recursively.

A file's native
identifier is its path relative to *its own* directory without `.md`; for example
`tasks/team/release.md` is task `team/release` and `documents/design/engine.md` is document
`design/engine`. This makes identifiers stable and permits human-organized subfolders.

`root` may be relative, and where it is measured from is the layer that supplied it: a
configuration document's relative `root` is resolved against **the directory holding that
document**, while one from the environment layer or a flag resolves against the **process
working directory**. That holds whether the source runs in process or behind the
`subprocess` seam through the reference host, which measures a hosted `root` from the
`document_dir` the handshake carries. The whole rule, for a reader of either side, is
[Relative paths in a configuration document](../README.md#relative-paths-in-a-configuration-document).

Each file starts with YAML front matter and continues with ordinary Markdown:

```markdown
---
title: Ship the release
status: doing
priority: high
labels: [release, urgent]
project: platform
metadata:
  onepipeline.turn_budget: 12
  caller.reviewers: [ada, grace]
repositories: [github.com/nickderobertis/onetaskgraph]
depends_on:
  - design
  - id: security/review
    kind: related
  - id: work:PLAT-9
    item: project
delivers: [security/review, "tracker:ENG-42"]
---
# Ship the release

Long-form task content goes here.
```

`title` is optional; it falls back to the first level-one heading, then the file name.
`status` defaults to `backlog`, so a task that says nothing about its status is
work that has been written down but not yet queued. `priority` is optional and holds one of
`none`, `urgent`, `high`, `medium` or `low`; a task with no `priority:` key has priority
`none`, and any other value makes the file malformed, naming the key `priority` and the five
it may hold. `task list --priority <value>` keeps the tasks holding any value it names, and is
applied here. `labels`, `project`, `metadata`, `repositories`, and
`depends_on` are optional. `metadata` is an ordered mapping of JSON-compatible YAML
values; `repositories` is an ordered list of normalized origins. A simple
dependency is a blocking edge; the expanded form accepts `kind: blocks` or `related`.
Labels may also use `{id: label-id, name: release, color: red}` when an explicit stable
identifier or color is useful. `url` is optional.
Projects use the same fields except that `project` is ignored conceptually and should be
omitted, and a project has no priority: a `priority:` key in a project's file is refused
naming the key rather than read and ignored.

A bare `depends_on` entry is this source's own item, colons and all, so an identifier
containing one is never mistaken for a source name. The expanded form is where an author
says otherwise: `item: task` or `item: project` names what the far end is — it defaults to
the kind of the near item — and an `id` of the form `<source>:<native>` names an item
of another source entirely. The engine reports that far end without fetching it; opening
it is a command of your own against that qualified id.

`metadata` keys beginning `onetaskgraph.` and `onepipeline.` are reserved; see
[`metadata.md`](./metadata.md). Two of them are written into this block by a copy:
`onetaskgraph.origin` on an item a copy wrote here, and `onetaskgraph.copies` on an item a
copy read from here, naming where it landed. A copy over a file this folder already holds
removes no caller's key from this block: a key only the file holds stays, and a key the copied
item also carries takes its value. A stale `onetaskgraph.template` or `onetaskgraph.item_kind`
the copied item does not carry is the exception, for the reason `metadata.md` gives. The second is written the way `metadata set`
writes one key, so a file whose `metadata:` is written on one line is copied from without it
and the copy reports the link `unrecorded`.

`delivers` names the tasks this one delivers: finishing it finishes them. A bare entry is a
task of this folder — `security/review` above — and `<source>:<id>` is a task of any source,
as `tracker:ENG-42` is. `delivered_by` is the other half and is onetaskgraph's to keep:
whenever it writes a task's `delivers` — a copy into this folder, or `task status set` on the
task — each task that list names gains `delivered_by: ["<source>:<id>"]` naming it, a task it
stopped naming loses that entry, and nothing else in the delivered task's file changes. Both
keys belong to a task alone; an entry that is not a task id, that names its own task, or that
names one task twice is refused naming the task and the entry, and so is either key in a
project's file. The same write moves a delivered task's status along with its deliverers while
it reads `todo`, `queued`, `in-progress` or `in-review`, rewriting only its `status:` line as
`task status set` does; it is written `in-progress` where its deliverers put it `in-review` and
this folder's mapping has no word for `in-review`.

Status names are preserved for display and mapped case-insensitively to normalized
categories. **Every normalized category's own canonical spelling is accepted and reads back
as that category** — the words onetaskgraph itself prints and `task status set` takes:
`draft`, `backlog`, `todo`, `queued`, `in-progress`, `in-review`, `done` and `cancelled`. The
default mapping is those eight words, each to the category it names, plus the display aliases
`in progress` and `doing` → in-progress, `in review` → in-review and `canceled` → cancelled.
`queued` is work claimed by something that will do it and not yet started, where `todo` is
work ready to be picked up that nothing has claimed; `in-review` is work done and waiting on a
reviewer before it is finished. Other words map to unknown, and this source writes the original
<!-- llmlint: ignore[contracts_have_one_source_or_a_drift_gate] This comparison must distinguish the two plugins; github-projects' loopback tests and shared live journey are the drift gate for its terminal projection. -->
word into the Markdown so it round-trips by name. That differs from `github-projects`, which
can only write an existing board option: its terminal categories also close the issue with
their fixed reasons, and its unknown category is disabled by default. Mapping unknown to
one option folds every unknown word into that option. Replace
the mapping with `status_mapping` in the source configuration:

```yaml
sources:
  notes:
    plugin: local-md
    config:
      root: /home/me/notes
      status_mapping: { next: todo, active: in-progress, shipped: done }
```

## What a read reads

A task's project is its `project:` key, not the folder it sits in, so every task query lists
the whole of `tasks/` — and a document query the whole of `documents/` — however the files
are arranged in subfolders. What a query then does with each file depends on whether it
names a project:

- **Unscoped** (`task list` with no `--project`, the source's labels, a dependency read):
  every listed file is read and parsed in full, and one that does not
  parse fails the query as **malformed**, naming the file and what is wrong with it.
- **Scoped to a project** (`--project <id>`, or `--no-project` for tasks filed under none):
  every listed file is read, but only its front matter's `project:` key is looked at first.
  A file that key files under another project — or, for `--no-project`, under any project —
  is passed over without being parsed, so a record another project holds cannot fail a
  query about this one, however broken it is. A file with no front matter names no project.
  Every other file is parsed in full, and one that does not parse fails the query naming it
  — including a file whose front matter is not YAML at all, or whose `project:` cannot be
  read as a project id, because nothing shows it is not in the project asked about.

A file that is **gone** by the time the walk resolves or reads it — another process deleted
or renamed it after its folder was listed — is skipped, in every query: nothing of it was
read, so there is nothing to call malformed. A link that is still there and leads nowhere is
not a vanish; it is reported as malformed, because it is the author's to mend. A link is
followed, and one that resolves outside `root` is refused as a configuration error; any
other entry is named by the folder it was listed in, so a record being replaced in place by
another process at that moment is never mistaken for one outside `root`.

`task list --metadata <KEY>[/<SEGMENT>…]=<VALUE>` and `task list --origin <SOURCE>:<ID>` are
unscoped reads like any other, answered in process from each task file's `metadata:` block: a
task is kept when every value the first names is a string equal to it at that key and nested
path, and when the block's `onetaskgraph.origin` is exactly the qualified id the second names.
A copy writes that entry into the file it lands, so a task copied in is found by its origin as
soon as the copy returns.

## Setting a status on its own

`onetaskgraph task status set <source>:<id> <category>` rewrites the one `status:` line of
the task's front matter and **no other byte of the file** — title, labels, metadata,
`depends_on`, `delivers`, `delivered_by`, body and comments are left exactly as they were,
and a Windows file keeps its line endings. The word written is one `status_mapping` reads
back as that category: the category's own spelling when the mapping has it — for
`in-progress` alone preferring the spaced form where the mapping holds both, so the default
mapping writes `queued`, `in progress` and `in-review` — otherwise the first word the mapping
sends there. A task
already in the category is left byte for byte, word and all. A category the mapping reaches
with no word is refused in the words a copy of that status is refused with — `this source
reads "queued" as unknown, not queued` — and a task with no `status:` line gains one as the
last line of its front matter.

## Setting a priority on its own

`onetaskgraph task priority set <source>:<id> <priority>` rewrites the one `priority:` line of
the task's front matter and **no other byte of the file**, exactly as a status write rewrites
`status:`. A task with no `priority:` line gains one as the last line of its front matter;
`none` removes the line, so a task whose priority is cleared is byte for byte the file it was
before it had one. A task already holding the priority is left byte for byte, an explicit
`priority: none` included.

A copy writes `priority:` on the same terms: under `status:` for any priority but `none`, and
not at all for `none`, so a task with no priority is written exactly as it was before this
source held one.

## Replacing a task's content on its own

`onetaskgraph task content set <source>:<id> --file <path>` replaces the task's content — the
Markdown between the front matter and the comments section — with the file's bytes, byte for
byte, line endings and all. **The front matter and the comments section are left byte for
byte.** Content identical to what the file holds writes nothing.

What `task show` then reports is exactly those bytes, whitespace at either end included:
trailing spaces, a run of trailing newlines, an indented first line. The file frames the
content in the one way this source reads back: the content, then the one line break that ends
it, then — when there is a comments section — the one blank line that sets the section off; and
content that itself begins with a line break is written with one more above it. A read takes
that framing off and nothing else, so a hand-written file with a single blank line under its
front matter or before its comments reads without it; any further blank lines or spaces at
either end of a hand-written body are read as the content they are, where a read once trimmed
them. Content with no text at
all reads as none. The edited file is read back before it is written, and content that would
not read back as itself is refused rather than written.

Two things are refused, naming the file and the field, and leave the file as it was: content
that would itself read back as a comments section, which would turn part of it into comments
nobody wrote; and, for a task whose front matter has no `title:`, content whose first `# `
heading would change the title the task is read with. The refusal's next action for the second
is to give the task a `title:` or keep its heading.

A status write, a priority write, a content write, and the `delivered_by:` write a copy makes,
replace the file the way a metadata write does — through a staging file beside it and a
rename, described under the next heading — so a reader listing or reading the folder while one
lands sees the task as it was or as it is now, never part of it. So does every other write of a
task, project or document file: a create, a copy over one, a render, and a comment added,
edited, deleted or copied in. A write that fails part-way leaves the file as it was, or none for
a create, and no staging file behind.

## Setting one metadata key on its own

`onetaskgraph task|project|document metadata set <source>:<id> <key> <value>` edits exactly
one entry of the record's `metadata:` block and **no other byte of the file**. An entry
already holding the key is replaced where it is; a missing one is added as the last entry of
the block; a file with no `metadata:` block gains one as the last line of its front matter.
The entry written is one line, `"<key>": <compact JSON>`, at the block's own indent — two
spaces when the block is new — and a Windows file keeps its line endings. A key is matched by
what it decodes to, so `myapp.note:`, `'myapp.note':` and `"myapp.note":` all name the same
entry, and an entry is everything that belongs to it: a nested block mapping, a block scalar
with blank lines inside it, and an indentless `- item` sequence under its key.

Setting the value a key already holds writes nothing at all — the file's bytes, inode and
modification time are unchanged, and no staging file is created.

The edit is checked before anything is written: the edited front matter has to read back as
the same record with that one key set to that value. Front matter that cannot be edited that
narrowly is **refused naming the file and the reason**, and the file is left as it was — it
is never reformatted to make room. That covers a `metadata:` written on one line as a flow
mapping, a block indented with a tab or unevenly, an entry whose key this source cannot read,
a key held twice, and a value whose JSON would not read back as itself; the refusal's next
action is to write the block as one `key: value` entry to a line and set the key again.

The file is replaced atomically: the new text is written to a staging file beside the record,
named `.<file>.<pid>-<n>.onetaskgraph-staging`, and renamed over it, so a reader walking the
folder at the same moment reads the old file or the new one and never a part of either. The
staging name does not end in `.md`, and a walk of the folder skips it by name, so it is never
listed as a record.

## A write held to a version

A task's version here is `md1|` and the SHA-256 of its file. A write made with `--if-version`
takes the lock beside the task's file — `<file>.lock`, the same exclusive, cross-process lock a
copy takes — reads the file, compares its token and writes, all before letting go, so no other
held write of that task, from any process, lands between the check and the write: of two racing
at one version, exactly one lands and the other is refused as `version-moved`. A write without
`--if-version`, and an edit made in an editor, take no lock, so they are not excluded.

## Documents

A document is one piece of information that lives in a project and is not work — a design,
a runbook, a note. It goes in `root/documents/`, read recursively on exactly the terms
above, and its front matter is a task's minus the two things a document does not have:

```markdown
---
title: Engine design
labels: [spec]
project: platform
url: https://example.invalid/design
metadata:
  caller.reviewers: [ada, grace]
repositories: [github.com/nickderobertis/onetaskgraph]
---
# Engine design

The long-form document goes here.
```

So: `title`, `labels`, `project`, `metadata`, `repositories` and `url`, all optional and
all read exactly as a task's are — and **no `status`** and **no `depends_on`**. Both are
refused naming the key rather than read and quietly ignored, because a document is not
work: it has no place in a status filter and none in a dependency graph. `document list`
accordingly has no status filter and `document` has no dependency verb.

### Why the folder is what tells a document from a task

The folder is already how this source tells a task from a project, so a document needs no
new mechanism: a source with a folder per kind knows which kind an item is without being
told. Two alternatives were considered and rejected.

A **metadata marker** — a reserved front-matter key naming the kind — belongs to a source
whose backend has one undifferentiated pile of items and no other way to say. That is one
plugin's problem and only that plugin's; adopting it here would add a key every file has to
carry to say what its own folder already says, and would let a file's folder and its marker
disagree.

A **distinct file extension** breaks this source's identifier rule. An identifier here is
the path with `.md` removed, so a second extension either makes that rule untrue or makes
`design.md` and `design.mdx` both claim the identifier `design`. The folder keeps one rule
for all three kinds.

## Comments

A task's comments are an **optional trailing section of the task's own file**, after its
body — readable by a person at full fidelity, and never JSON:

```markdown
---
title: Ship the release
status: todo
---
Long-form task content.

## Comments

<!-- onetaskgraph:comment id="20260913T151107Z-1" author="ada" created_at="2026-09-13T15:11:07Z" updated_at="2026-09-13T15:11:07Z" -->
### ada — 2026-09-13T15:11:07Z

The body, byte-for-byte: any Markdown, including its own `##` headings.

<!-- /onetaskgraph:comment -->
```

`onetaskgraph task comment add|list|edit|delete` read and write this section; so can you, by
hand. The rules, all of which the plugin enforces:

- **The section** is the heading line `## Comments` followed by one or more comment blocks
  separated by blank lines, and nothing else to the end of the file. A `## Comments` heading
  anywhere else, or one followed by anything that is not a comment block, is ordinary task
  content. A task with no comments has no section: deleting the last comment removes the
  heading too.
- **A block** opens with the marker line `<!-- onetaskgraph:comment ... -->`, carrying `id`,
  `author` when one was given, `created_at` and `updated_at`. Each value is double-quoted,
  with `&`, `"`, `<` and `>` written as `&amp;`, `&quot;`, `&lt;` and `&gt;`. A heading line
  for a person follows — `### <author> — <created_at>`, or `### comment — <created_at>` when
  there is no author — then a blank line, the body exactly as written, a blank line, and the
  closing line `<!-- /onetaskgraph:comment -->`. The marker line is what the plugin reads;
  the heading is regenerated whenever the section is written.
- **The body** is stored byte for byte, its own headings and a trailing newline included. A
  body with a line that is exactly the closing line is refused on `add` and `edit`, saying
  why, rather than escaped — an escaped body would not be the one you wrote.
- **A comment id** is minted as the comment's creation time in UTC as `YYYYMMDDTHHMMSSZ`,
  a dash, and the microsecond within that second it was minted at, plus one:
  `20260913T151107Z-482311`. An id the file already holds — a copied comment's, or one written
  by hand, such as `20260913T151107Z-1` — is passed over for a later instant's. Ids are never
  renumbered, and none is minted twice: a comment deleted and another added in the same second
  get different ids, so a `--comments` copy reading the folder sees one comment gone and one
  new rather than one edited.
- **The section is not the task's content.** `task show` and every query report the content
  as the body above the section, so `search --in content` never matches a comment's text.
- **A copy without `--comments` never touches it.** Copying a task into this folder over an
  existing file keeps that file's section byte for byte, and no comment of the task being
  copied is written into it. Content that would itself read back as a section is refused
  rather than turned into comments nobody wrote.
- **A copy with `--comments` keeps its copies of the source's comments in step** — adding,
  editing and deleting only comments that record an origin, never one written here.
- **A copied comment records where it came from natively.** It takes its origin's own id,
  author and times — so the copy of a board comment is addressed here by the board's own
  comment id — and its body opens with one more line recording the rest:

  ```markdown
  <!-- onetaskgraph:comment id="IC_kwDOA" author="ada" created_at="2026-09-01T00:00:05Z" updated_at="2026-09-01T00:00:05Z" -->
  ### ada — 2026-09-01T00:00:05Z

  <!-- onetaskgraph:comment-origin task="board:I_kwDOB" url="https://github.com/acme/sync/issues/7#issuecomment-1" -->
  Seen on main.

  <!-- /onetaskgraph:comment -->
  ```

  `task` is the qualified id of the task the comment was written on; `id` is added only when
  the comment's own id here had to differ from the origin's, because this task already held
  one by that id; `url` is the origin's address when it has one; and `created_at` and
  `updated_at` are added only when the marker's whole second is not the origin's own time —
  the instant in full when the origin gave one finer than a second, as Linear does, and empty
  when it gave none — so the origin reads back exactly as it was copied. An origin naming no
  qualified task, or whose id or address holds a line break, is refused rather than written.
  `task show` reports the line
  as the comment's `origin` and never as part of its body. It is a line of the body rather than
  attributes of the marker line on purpose: a release of this plugin from before comments had
  origins refuses a marker carrying an attribute it does not know — and would then read the
  whole section as task content — while it reads this line as part of the comment's text and
  every comment as a comment. A body a person writes whose first line opens with
  `<!-- onetaskgraph:comment-origin` is refused, rather than read as a copy's origin.

`--author` is recorded here as given — this folder has no signed-in account to record
instead — and must be one line with no control characters.

`task list --commented-since <INSTANT>` is answered from this section: a task is kept when one
of its markers carries a `created_at` or an `updated_at` at or after the instant. A task file
carries no time of its own, so those two attributes are the only evidence read — a task with
no section never matches, and editing a marker's `updated_at` by hand is an edit as far as the
filter is concerned. Only the files every other filter of the query already kept are read for
their sections.

## Stored template answers

A task, a project or a document created or regenerated from a template keeps the answers it
was rendered from **in its own file and nowhere else** — the one place this product stores them
— after its content and, for a task, before its comments section:

```markdown
---
title: Ship the release
status: todo
metadata:
  onetaskgraph.template: {template: /templates/task.md, digest: "sha256:…", body_digest: "sha256:…", answers_digest: "sha256:…"}
---
The rendered content, byte for byte.

<!-- onetaskgraph:template-answers
goal: Ship the release
steps:
- build
- publish
-->

## Comments
…
```

- **The block** is the line `<!-- onetaskgraph:template-answers`, the resolved answers as a
  YAML mapping — defaults applied, `null` for an optional variable given neither — and a
  line that is exactly `-->`. It is the last thing above the comments section, or in the
  file, and a Markdown renderer shows none of it.
- **It is in neither the content nor the metadata.** `task show`, every query and every copy
  read the content above it; `task answers`, `project answers` and `document answers` are what
  print it.
- **It is written only with the content and the provenance**, in the same write: a create
  from a template and a `task render`, `project render` or `document render` replace all three
  through a staging file and a rename, so a failed write — a file or a folder this process
  cannot write — leaves the file exactly as it was, and no staging file behind. A render that
  would change nothing writes nothing.
- **Every other write keeps it byte for byte**: a status, priority, metadata, delivered-by,
  content or comment write edits around it, and a hand-written block is read on the same
  terms. Content that would itself end in a block where none follows is refused, rather than
  turned into answers nobody gave.
- **A copy writes no answers.** Copying an item into this folder writes the item it carries,
  and a copy over an existing task or document file leaves no block behind: answers belong to
  the file an item was rendered in, never to its copies.
- **A project differs on one point: a copy over its file keeps the block.** A project's
  answers block is read exactly as a document's is — the last thing in the file, in neither
  the content nor the metadata — and `project create --id` over a held project replaces it
  with the content and the provenance. But a write over a project file that still records an
  `onetaskgraph.template` entry — a copy over it, a status a copy writes — keeps the block the
  file holds byte for byte, where a task or a document file would lose it. The entry that
  travelled with the copy is ordinarily another rendering's, so those answers no longer hash
  to its `answers_digest`: a `project render` reads them as out of step, does not trust them,
  and asks for every required answer — which is how they are brought back in step. A write
  over a project recording no entry — a plain body replacing a rendering — keeps no block,
  because nothing it records says which answers are its.

## Image and file assets

A task's or a document's assets — the pictures its content references as `![alt](./<name>)`
and the other files it links as `[text](./<name>)` — are kept in **a directory of their own beside the record's file**, named
after that file with `.assets` in place of `.md`, each under the name the content references it
by:

```text
documents/design/settings-redesign.md
documents/design/settings-redesign.assets/before.png
documents/design/settings-redesign.assets/after.png
tasks/alpha/fix-login.md
tasks/alpha/fix-login.assets/before.png
```

- **Two records' assets never collide.** The directory is named after the record's own file,
  and no two records share a file, so two records may each hold an asset called `before.png`
  and keep their own bytes. A record with no asset has no directory.
- **Each reference already names its file.** `./before.png` in
  `documents/design/settings-redesign.md` is not the file beside it — it is the one in the
  record's own directory — and `document show --json` reports that file's absolute path as the
  asset's `path`. The content is stored exactly as written; nothing here rewrites a reference.
- **A write carrying assets replaces the set whole.** `task create`, `document create`, `task
  render`, `document render` and a copy into this folder write the record's file, then write
  each asset through a staging file and a rename and remove every asset the write does not
  name. Only files this source wrote are ever removed there: an image's name is an asset
  wherever it is found, and any other file is one only while the directory's `.files` list —
  which every write keeps to exactly the files it wrote — names it, so anything else a person
  put in the directory stays where it is.
- **Removing or replacing the record removes or replaces its assets with it.** A record a copy
  that could not finish takes back loses its directory with its file, and `document create
  --id` over a document leaves it holding exactly that call's assets. A write that carries no
  assets — a status, a priority, a metadata key, a content set, an update — never touches the
  directory. A removal whose assets will not go removes the file, fails naming the asset that
  stayed, and removing the record again clears what it left.
- **Nothing in it is a record.** This source reads only `.md` files, and walking `tasks/`,
  `projects/` and `documents/` passes over every asset directory beside a record's file, so an
  asset named `notes.md` is never read as one.
- **Nothing is read or written through a link out of the folder.** The asset directory, and
  any asset in it, may be a link, as a record may; one that leads outside the configured root
  is refused as a configuration error — a read, a write and a removal of the record alike —
  before anything is read, written or removed through it, and the record is left as it was.

## Where this source says an entity is

Every task, project and document this source reports carries a **location**: the
canonicalized absolute path of the file it was read from, as the contract's `{"path": …}`
shape. That is what a location is for on this backend — a reader holding one of these
entities can print the path or read the contents out for a person, without knowing anything
about this plugin. A path that would escape the configured root is refused rather than
reported, exactly as an identifier that would is.

The location does not replace, derive from or interact with the `url` front-matter key: a
file that names a URL goes on reporting it, and every consumer sees exactly what it saw.

Traversal is lexicographic by canonical path. Cursors encode an offset in that traversal,
so the plugin holds no index or state between calls. The maximum page size is 200: large
enough for interactive folder use while bounding one scan response. The configured root
and every traversed path are canonicalized; a symlink or identifier escaping the root is
rejected as a configuration error and is never read.

## Being copied into

This source has a write side, so it is a destination `onetaskgraph task copy --to`,
`onetaskgraph project copy --to` and `onetaskgraph document copy --to` can name. A copy
writes one file per item — a document under `documents/`, on the same terms as the other
two — with the front matter above and the item's body beneath it, and reads back exactly
what it wrote: every caller-defined `metadata` key with its value and its JSON type intact.
A document's front matter is written without a `status` and without a `depends_on`, so what
lands under `documents/` is a document rather than a task with fields left blank.

The body is the item's content byte for byte, framed exactly as a content write frames it, so
a trailing newline — or two — reads back as it was written and a rendered item's
`body_digest` still matches its content. Content that would not read back as itself — one
ending in what this source reads as a comments section or a stored answers block, or in a lone
carriage return — is refused naming the field, and nothing is written.

Three things it refuses rather than doing quietly. A `target` naming an item this folder
does not hold is refused instead of created, because the engine established that id before
asking. A **status** this folder's `status_mapping` would read back as a different category
is refused naming the field and the mapping to add, because writing it would quietly change
what the item says — a document reaches none of this, having no status to disagree about.
And a create never takes a name an item of that kind already answers to: it files the new
item under the next free `<id>-2`, `<id>-3`, and so on, so nothing is written over.

A created file is named after the id the item was read under at its source, with every
character a path gives meaning to replaced — `..` cannot be spelled and no separator can
reach outside the configured root. `url`, the **location**, and the created and updated
times are the destination's own and are never written: an item copied in reports the path
of the file this folder put it in, whatever its source said about where it was.
