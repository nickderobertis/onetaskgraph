# onetaskgraph-sdk

**Releases of this library have ended.** The last one on PyPI is 0.23.0, which drives the
`onetaskgraph` 0.23.0 command it installs beside itself and gets no later version of either.
A Python program that wants current releases installs the command from npm and runs it with
`--json`:

```bash
npm install -g @onetaskgraph/cli
```

```python
import json
import subprocess

listed = subprocess.run(
    ["onetaskgraph", "task", "list", "--status", "todo", "--json"],
    check=True,
    capture_output=True,
    encoding="utf-8",
)
for task in json.loads(listed.stdout)["items"]:
    print(task["id"], task["item"]["title"])
```

`check=True` raises on every failure, exit `4` included, which is a partial answer: some
source could not be read. npm installs a `.cmd` on Windows, so pass `shutil.which("onetaskgraph")` there in place of
the bare name. `onetaskgraph schema` prints the JSON Schema of every answer.

The source stays in this repository with its tests, and the rest of this file describes it.

## The client

The typed Python client for `onetaskgraph`. Its request vocabulary, response models,
and method surface are generated from the JSON Schema and command help emitted by the
real binary; the workspace's `just lint` rejects committed output that has drifted.

```python
import asyncio
from onetaskgraph_sdk import Client

tasks = asyncio.run(Client().task_list(status=["todo"]))
```

Each async call runs one binary subprocess and validates its JSON response. The executable is
resolved in this order: the `binary=` constructor argument, the
`ONETASKGRAPH_SDK_BINARY` environment variable, then the `onetaskgraph` executable supplied
on `PATH` by the packaged binary distribution. Pass `cwd=` to select the directory from
which configuration is discovered. Partial query exit status 4 is parsed and returned,
so callers can inspect each typed `SourceFailure`; other non-zero statuses raise
`OnetaskgraphError` with the exit code, and with the failure document the binary wrote as its
`failure` — so a caller branches on `failure.kind` — or `None` when it wrote none. Its
`document` is the whole failure document and `answer` that document's JSON; a write held by
`if_version` to a version the item has left raises the subclass `VersionMovedError`, whose
`current_version` is the version the item is at. A write that lands in part (exit 4) is
returned like a partial query by default; a client built with `Client(raise_on_partial=True)`
raises `PartialWriteError` for it instead — a write command only, never a read — carrying the
typed answer as `result` (a copy's `CopyReport`, every item's outcome in it) and its JSON as
`answer`.

Every call also passes `--no-interactive`, so no call ever waits on a prompt: a template
variable nothing answers takes its default, and a required one left unanswered raises with
exit code 2. `template_render(file, search_path=..., answers={...}, var=[...])` hands the
`answers` mapping to the binary on standard input, and each `var` (`NAME=VALUE`) outranks it.

`task_create(source, project, title, template=..., answers={...})` and
`document_create(...)` create an item from a template file — or from
`template_loader=` (the path of a loader document naming what to render), or from a plain
`body=` — and answer as `task_show` and `document_show` do; the item records its
`onetaskgraph.template` provenance, which `TemplateProvenance` reads. `task_render(id, ...)`
and `document_render(id, ...)` regenerate one in place from its stored answers, with
`answers`, `var` and `unset` laid over them, and answer with a `Regenerated`;
`task_answers(id)` and `document_answers(id)` answer with the stored `TemplateAnswers`.
`template_variables` and `template_render` take `template_loader=` in place of a file. A
`body` and `answers` are never passed together: both would go to the binary's one standard
input, so the call raises `TypeError` instead.
