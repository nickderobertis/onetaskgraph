import { afterAll, beforeAll, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import {
  appendFileSync,
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, resolve } from "node:path";
import Ajv2020 from "ajv/dist/2020.js";
import type {
  CopyReport,
  FieldsReport,
  StatusCategory,
  StatusNamesReport,
} from "../src/generated/models.ts";
import { runtimeSchemas } from "../src/generated/schemas.ts";
import {
  assertCompleteCommandSurface,
  clientCommands,
  OnetaskgraphClient,
  OnetaskgraphExecutionError,
  OnetaskgraphValidationError,
  otherwiseChoices,
  projectCopyFlags,
  projectGraphDirections,
  statusPolicies,
  taskCommentsFlags,
  taskCopyFlags,
  taskUpdateFlags,
  taskUpdateOptionFlags,
  updateFieldChoices,
} from "../src/index.ts";
import { CONFIGURATION_PREFIX } from "./ambient.ts";

const binary = resolve(import.meta.dir, "../../../target/debug/onetaskgraph");

// Each item of a copy's report without the `result` every landed item now carries, checked to be
// there on each one that landed and absent from every other — a dry run's, which writes nothing,
// and a skipped item's, which reads nothing of the destination: what is left is what the report
// always said.
const LANDED = new Set(["created", "updated", "unchanged"]);
function withoutResults(items: unknown[], dryRun = false): unknown[] {
  return items.map((item) => {
    if (typeof item !== "object" || item === null) return item;
    // The items arrive untyped — a report's outcomes, a listing's rows — and are compared as
    // plain JSON, so each is read as a record of members to look at them.
    const fields = item as Record<string, unknown>;
    const landed = !dryRun && fields.skipped !== true && LANDED.has(String(fields.action));
    expect("result" in item).toBe(landed);
    if (!("result" in item)) return item;
    // `"result" in item` narrowed it to an object with that member; spelled out so the rest
    // can be taken without it.
    const { result, ...rest } = item as { result: unknown } & Record<string, unknown>;
    expect(typeof result).toBe("object");
    return rest;
  });
}

// A write verb's answer without the `result` it now carries, checked to be there first.
function withoutResult<T extends { result?: unknown }>(answer: T): Omit<T, "result"> {
  const { result, ...rest } = answer;
  expect(typeof result).toBe("object");
  return rest;
}
let root = "";
let client: OnetaskgraphClient;

function executableFixture(
  directory: string,
  name: string,
  stdout: string,
  stderr = "",
  code = 0,
  expectedArgs?: string[],
) {
  const windows = process.platform === "win32";
  const program = resolve(directory, `${name}.js`);
  const path = windows ? resolve(directory, `${name}.cmd`) : program;
  const quote = (value: string) => JSON.stringify(value);
  const guard = expectedArgs
    ? `if (JSON.stringify(process.argv.slice(2)) !== ${quote(JSON.stringify(expectedArgs))}) { process.stderr.write("unexpected arguments: " + JSON.stringify(process.argv.slice(2))); process.exit(9); }\n`
    : "";
  writeFileSync(
    program,
    `#!/usr/bin/env node\n${guard}process.stdout.write(${quote(stdout)});\nprocess.stderr.write(${quote(stderr)});\nprocess.exit(${code});\n`,
  );
  if (windows) writeFileSync(path, `@echo off\r\nnode "%~dp0${name}.js" %*\r\n`);
  else chmodSync(path, 0o755);
  return path;
}

function errorMessage(error: unknown): string {
  if (!(error instanceof Error)) throw new Error(`expected Error, received ${String(error)}`);
  return error.message;
}

beforeAll(() => {
  root = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-"));
  writeFileSync(
    resolve(root, "onetaskgraph.yaml"),
    JSON.stringify({
      sources: {
        work: {
          plugin: "in-memory",
          config: {
            // A source holding documents has to declare it: the engine reads the
            // declaration once at the handshake and never asks a source that says it has
            // none, so a `documents:` list without this key is refused where it is read.
            capabilities: { documents: "native" },
            documents: [
              {
                id: "D-1",
                title: "Alpha design",
                content: "the engine core, reviewed",
                project: "P-1",
                labels: [{ id: "L-1", name: "bug" }],
                location: { url: "https://example.invalid/D-1" },
              },
              { id: "D-2", title: "Loose note", content: "filed nowhere", labels: [] },
            ],
            tasks: [
              {
                id: "T-1",
                title: "Alpha engine",
                status: { category: "todo", name: "Todo" },
                labels: [{ id: "L-1", name: "bug" }],
                project: "P-1",
              },
              { id: "T-2", title: "Beta", status: { category: "done", name: "Done" }, labels: [] },
            ],
            projects: [
              {
                id: "P-1",
                title: "Engine",
                status: { category: "in-progress", name: "Doing" },
                labels: [{ id: "L-1", name: "bug" }],
              },
              { id: "P-2", title: "Docs", status: { category: "todo", name: "Todo" }, labels: [] },
            ],
            labels: [{ id: "L-1", name: "bug" }],
            task_dependencies: [{ from: "T-1", to: "T-2", kind: "blocks" }],
            project_dependencies: [{ from: "P-1", to: "P-2", kind: "blocks" }],
          },
        },
      },
    }),
  );
  client = new OnetaskgraphClient({ binaryPath: binary, cwd: root });
});

afterAll(() => rmSync(root, { recursive: true, force: true }));

test("every emitted command has a client method", async () => {
  assertCompleteCommandSurface();
  const bundle = await client.schema();
  expect(bundle).toHaveProperty("commands", [...clientCommands]);
});

test("status options names a source that is not backed by GitHub Projects", async () => {
  await expect(client.sourcesStatusOptions("work")).rejects.toThrow(
    "source work uses plugin in-memory, not github-projects",
  );
});

test("status options forwards apply through the executable boundary", async () => {
  const fixtures = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-status-options-"));
  try {
    const applyClient = new OnetaskgraphClient({
      binaryPath: executableFixture(
        fixtures,
        "status-options-apply",
        JSON.stringify({ source: "board", missing: [], outcome: "unchanged", existing: [] }),
        "",
        0,
        ["sources", "status-options", "board", "--apply", "--json", "--no-interactive"],
      ),
    });

    expect((await applyClient.sourcesStatusOptions("board", { apply: true })).outcome).toBe(
      "unchanged",
    );
  } finally {
    rmSync(fixtures, { recursive: true, force: true });
  }
});

test("the prefix these tests remove is the one the binary reads its configuration under", async () => {
  const probe = `${CONFIGURATION_PREFIX}SOURCES__PREFIX_PROBE__PLUGIN`;
  const empty = mkdtempSync(resolve(tmpdir(), "onetaskgraph-prefix-"));
  try {
    const shown = await new OnetaskgraphClient({
      binaryPath: binary,
      cwd: empty,
      env: { [probe]: "in-memory" },
    }).configShow();
    const read = shown.settings.flatMap(({ origin }) =>
      origin.layer === "environment" ? [origin.variable] : [],
    );
    expect(read).toEqual([probe]);
  } finally {
    rmSync(empty, { recursive: true, force: true });
  }
});

test("typed methods drive every real binary command", async () => {
  expect((await client.configShow()).settings.length).toBeGreaterThan(0);
  expect((await client.sourcesList())[0]?.source).toBe("work");
  const tasks = await client.taskList({
    sources: ["work"],
    labels: ["bug"],
    excludeLabels: ["chore"],
    statuses: ["todo"],
    search: "Alpha",
    fields: "title",
    limit: 1,
    project: "P-1",
  });
  expect(tasks.items[0]?.id).toBe("work:T-1");
  const firstPage = await client.taskList({ sources: ["work"], limit: 1 });
  expect(firstPage.next).toBeString();
  const secondPage = await client.taskList({
    sources: ["work"],
    limit: 1,
    page: firstPage.next ?? "missing-page-token",
  });
  expect(secondPage.items).toHaveLength(1);
  expect(secondPage.items[0]?.id).not.toBe(firstPage.items[0]?.id);
  expect((await client.taskList({ sources: ["work"], noProject: true })).items[0]?.id).toBe(
    "work:T-2",
  );
  expect((await client.taskShow("work:T-1", { allowPartial: true })).items[0]?.item.title).toBe(
    "Alpha engine",
  );
  expect(
    (
      await client.taskDeps("work:T-2", {
        direction: "depended-on-by",
        limit: 1,
        allowPartial: true,
      })
    ).items[0]?.from,
  ).toEqual({ id: "work:T-1", kind: "task" });
  expect(
    (
      await client.projectList({
        sources: ["work"],
        labels: ["bug"],
        excludeLabels: ["chore"],
        statuses: ["in-progress"],
        search: "Engine",
        fields: "title",
        limit: 1,
        allowPartial: true,
      })
    ).items[0]?.id,
  ).toBe("work:P-1");
  expect((await client.projectShow("work:P-1", { allowPartial: true })).items[0]?.item.title).toBe(
    "Engine",
  );
  expect(
    (
      await client.projectDeps("work:P-2", {
        direction: "depended-on-by",
        limit: 1,
        allowPartial: true,
      })
    ).items[0]?.from,
  ).toEqual({ id: "work:P-1", kind: "project" });
  const documents = await client.documentList({
    sources: ["work"],
    labels: ["bug"],
    excludeLabels: ["chore"],
    search: "Alpha",
    fields: "title",
    limit: 1,
    project: "P-1",
  });
  expect(documents.items[0]?.id).toBe("work:D-1");
  // Where a document is comes back as the contract type's own JSON, so a caller branches
  // on which key is present rather than parsing a sentence.
  expect(documents.items[0]?.item.location).toEqual({ url: "https://example.invalid/D-1" });
  expect((await client.documentList({ sources: ["work"], noProject: true })).items[0]?.id).toBe(
    "work:D-2",
  );
  expect((await client.documentShow("work:D-1", { allowPartial: true })).items[0]?.item.title).toBe(
    "Alpha design",
  );
  expect(
    (await client.labelList({ sources: ["work"], limit: 1, allowPartial: true })).items[0]?.id,
  ).toBe("work:L-1");
  expect(
    (
      await client.search("Alpha", {
        sources: ["work"],
        fields: "title",
        kind: "task",
        limit: 1,
        allowPartial: true,
      })
    ).items[0]?.kind,
  ).toBe("task");
});

test("copy drives the real binary and reports what it did to each item", async () => {
  const copyRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-copy-"));
  mkdirSync(resolve(copyRoot, "from/tasks"), { recursive: true });
  mkdirSync(resolve(copyRoot, "from/projects"), { recursive: true });
  mkdirSync(resolve(copyRoot, "into"), { recursive: true });
  writeFileSync(
    resolve(copyRoot, "from/projects/P-1.md"),
    "---\ntitle: Engine\nstatus: todo\n---\nthe engine\n",
  );
  writeFileSync(
    resolve(copyRoot, "from/tasks/T-1.md"),
    "---\ntitle: Alpha engine\nstatus: todo\nproject: P-1\nmetadata: {caller.count: 3}\n---\nthe engine core\n",
  );
  const folder = (root: string) => ({
    plugin: "local-md",
    config: { root: resolve(copyRoot, root), status_mapping: { todo: "todo" } },
  });
  writeFileSync(
    resolve(copyRoot, "onetaskgraph.yaml"),
    JSON.stringify({ sources: { from: folder("from"), into: folder("into") } }),
  );
  try {
    const copyClient = new OnetaskgraphClient({ binaryPath: binary, cwd: copyRoot });

    const planned = await copyClient.taskCopy(["from:T-1"], "into", { dryRun: true });
    // Null only for a dry run that would create: nothing was, so there is no id.
    // A dry run says which rule would have answered, and leaves the link out: it writes none.
    expect(withoutResults(planned.items, true)).toEqual([
      { source: "from:T-1", action: "created", destination: null, via: "created" },
    ]);

    // The source file's `metadata:` is written on one line, which that folder will not edit
    // one key of without rewriting the rest, so it cannot hold the link and the copy says so.
    const created = await copyClient.taskCopy(["from:T-1"], "into");
    expect(withoutResults(created.items)).toEqual([
      {
        source: "from:T-1",
        action: "created",
        destination: "into:T-1",
        via: "created",
        link: "unrecorded",
      },
    ]);
    // A copy of tasks carries no document, so it recognised no reference and the binary
    // writes no figure at all — which is why a consumer generated before these figures
    // existed reads this document unchanged.
    expect([
      created.references_rewritten,
      created.references_unresolved,
      created.references_ambiguous,
    ]).toEqual([undefined, undefined, undefined]);
    // The destination really holds it, read back through the same binary.
    const copied = await copyClient.taskShow("into:T-1");
    expect(copied.items[0]?.item.metadata).toMatchObject({ "caller.count": 3 });
    expect(readFileSync(resolve(copyRoot, "into/tasks/T-1.md"), "utf8")).toContain(
      "onetaskgraph.origin: from:T-1",
    );

    const again = await copyClient.taskCopy(["from:T-1"], "into");
    expect(again.items[0]?.action).toBe("unchanged");

    const targeted = await copyClient.taskCopy(["from:T-1"], "into", {
      targetTask: "into:T-1",
    });
    expect(targeted.items[0]).toMatchObject({
      action: "unchanged",
      destination: "into:T-1",
      via: "target-task",
    });
    await expect(
      copyClient.taskCopy(["from:T-1"], "into", { targetTask: "into:missing" }),
    ).rejects.toThrow("into:missing");
    expect((await copyClient.taskShow("into:T-1")).items[0]?.item.title).toBe("Alpha engine");
    // Deliberately bypass the static type to prove validation of an invalid runtime value.
    expect(() => taskCopyFlags({ targetTask: 7 } as unknown as { targetTask: string })).toThrow(
      "targetTask",
    );

    // A person deletes the origin key, so neither rule can find the counterpart; the
    // caller-named escape re-establishes it rather than creating a second item.
    writeFileSync(
      resolve(copyRoot, "into/tasks/T-1.md"),
      readFileSync(resolve(copyRoot, "into/tasks/T-1.md"), "utf8").replace(
        /\n\s+onetaskgraph.origin: from:T-1/,
        "",
      ),
    );
    const matched = await copyClient.taskCopy(["from:T-1"], "into", { matchBy: "title" });
    expect(withoutResults(matched.items)).toEqual([
      {
        source: "from:T-1",
        action: "updated",
        destination: "into:T-1",
        via: "match",
        link: "unrecorded",
      },
    ]);

    // An origin naming nothing at the destination refuses, and --recreate says to create.
    rmSync(resolve(copyRoot, "from/tasks/T-1.md"));
    await expect(copyClient.taskCopy(["into:T-1"], "from")).rejects.toThrow(
      "which that destination no longer holds",
    );
    const recreated = await copyClient.taskCopy(["into:T-1"], "from", { recreate: true });
    expect(recreated.items[0]?.action).toBe("created");

    // A project, and the tasks in it, and then the project on its own.
    const project = await copyClient.projectCopy("from:P-1", "into");
    expect(project.items.map((item) => [item.source, item.action])).toEqual([
      ["from:P-1", "created"],
      // The task recreated above already corresponds to the one at the destination, so
      // copying the project it belongs to matches it rather than duplicating it.
      ["from:T-1", "unchanged"],
    ]);
    const alone = await copyClient.projectCopy("from:P-1", "into", { noTasks: true });
    // The project holds no one-line `metadata:`, so the folder could add the link to it: the
    // project copy before this one recorded it, and this one follows it.
    expect(withoutResults(alone.items)).toEqual([
      {
        source: "from:P-1",
        action: "unchanged",
        destination: "into:P-1",
        via: "link",
        link: "unchanged",
        // Read and compared: a copy without `comments`, by id, never skips.
        skipped: false,
      },
    ]);
    // The project and exactly the members named; a folder of Markdown meters nothing, so
    // the report says nothing about what the copy spent.
    const narrowed = await copyClient.projectCopy("from:P-1", "into", { members: ["from:T-1"] });
    expect(narrowed.items.map((item) => [item.source, item.action])).toEqual([
      ["from:P-1", "unchanged"],
      ["from:T-1", "unchanged"],
    ]);
    expect(narrowed.spent).toBeUndefined();
    await expect(
      copyClient.projectCopy("from:P-1", "into", { members: ["from:T-9"] }),
    ).rejects.toThrow("from:T-9 is not a task of from:P-1");
    // Members only: the project already there is left exactly as it is, though its source moved.
    const projectFile = resolve(copyRoot, "from/projects/P-1.md");
    writeFileSync(
      projectFile,
      readFileSync(projectFile, "utf8").replace("title: Engine", "title: Engine, renamed"),
    );
    const held = readFileSync(resolve(copyRoot, "into/projects/P-1.md"), "utf8");
    const only = await copyClient.projectCopy("from:P-1", "into", {
      members: ["from:T-1"],
      membersOnly: true,
    });
    expect(only.items.map((item) => [item.source, item.action])).toEqual([
      ["from:T-1", "unchanged"],
    ]);
    expect(readFileSync(resolve(copyRoot, "into/projects/P-1.md"), "utf8")).toBe(held);
    await expect(copyClient.projectCopy("from:P-1", "into", { membersOnly: true })).rejects.toThrow(
      "--member",
    );

    // A destination with no write side is refused, naming the source and its plugin.
    writeFileSync(
      resolve(copyRoot, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: {
          from: folder("from"),
          into: folder("into"),
          sealed: { plugin: "in-memory", config: { capabilities: { writes: "unsupported" } } },
        },
      }),
    );
    await expect(copyClient.taskCopy(["from:T-1"], "sealed")).rejects.toThrow("cannot be written");

    // `create` lands a task without looking for a counterpart, and once the copy has recorded
    // its link on the source task, asserting there is none is refused naming it.
    writeFileSync(
      resolve(copyRoot, "from/tasks/T-2.md"),
      "---\ntitle: Beta engine\nstatus: todo\n---\nthe rest\n",
    );
    const fresh = await copyClient.taskCopy(["from:T-2"], "into", { create: true });
    expect(withoutResults(fresh.items)).toEqual([
      {
        source: "from:T-2",
        action: "created",
        destination: "into:T-2",
        via: "created",
        link: "recorded",
      },
    ]);
    await expect(copyClient.taskCopy(["from:T-2"], "into", { create: true })).rejects.toThrow(
      "into:T-2",
    );
    await expect(
      copyClient.taskCopy(["from:T-2"], "into", { create: true, recreate: true }),
    ).rejects.toThrow("--create cannot be given with --recreate");
    expect(() =>
      copyClient.taskCopy(["from:T-2"], "into", { create: JSON.parse('"yes"') }),
    ).toThrow("create must be a boolean");
  } finally {
    rmSync(copyRoot, { recursive: true, force: true });
  }
});

test("a copy keeps only the statuses it names, by query and beside ids, through the real binary", async () => {
  const statusRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-copy-status-"));
  const plan: Record<string, StatusCategory> = {
    proposal: "backlog",
    ready: "todo",
    shipped: "done",
  };
  mkdirSync(resolve(statusRoot, "plan/tasks"), { recursive: true });
  for (const empty of ["by-query", "by-id"]) mkdirSync(resolve(statusRoot, empty));
  for (const [name, category] of Object.entries(plan)) {
    writeFileSync(
      resolve(statusRoot, `plan/tasks/${name}.md`),
      `---\ntitle: ${name}\nstatus: ${category}\n---\nThe body.\n`,
    );
  }
  const folder = (name: string) => ({
    plugin: "local-md",
    config: { root: resolve(statusRoot, name) },
  });
  writeFileSync(
    resolve(statusRoot, "onetaskgraph.yaml"),
    JSON.stringify({
      sources: { plan: folder("plan"), "by-query": folder("by-query"), "by-id": folder("by-id") },
    }),
  );
  const held = (name: string) => {
    const tasks = resolve(statusRoot, name, "tasks");
    return existsSync(tasks) ? readdirSync(tasks).sort() : [];
  };
  try {
    const statusClient = new OnetaskgraphClient({ binaryPath: binary, cwd: statusRoot });

    // Two categories are two flags: both are kept, and the third task is neither named nor copied.
    const byQuery = await statusClient.taskCopy([], "by-query", {
      sources: ["plan"],
      statuses: ["backlog", "todo"],
    });
    expect(byQuery.items.map((item) => [item.source, item.action])).toEqual([
      ["plan:proposal", "created"],
      ["plan:ready", "created"],
    ]);
    expect(held("by-query")).toEqual(["proposal.md", "ready.md"]);

    // Beside ids, a task at another category is answered skipped with both categories named.
    const byId = await statusClient.taskCopy(["plan:proposal", "plan:shipped"], "by-id", {
      statuses: ["backlog"],
    });
    expect(withoutResults(byId.items)).toEqual([
      {
        source: "plan:proposal",
        action: "created",
        destination: "by-id:proposal",
        via: "created",
        link: "recorded",
      },
      { source: "plan:shipped", action: "skipped", reason: "status done is not one of backlog" },
    ]);
    expect(held("by-id")).toEqual(["proposal.md"]);

    // A board's option name where a category belongs reaches the binary and is refused by it.
    await expect(
      statusClient.taskCopy([], "by-id", {
        sources: ["plan"],
        statuses: JSON.parse('["shipped"]'),
      }),
    ).rejects.toThrow("--status");
    expect(held("by-id")).toEqual(["proposal.md"]);
  } finally {
    rmSync(statusRoot, { recursive: true, force: true });
  }
});

test("a document copy drives the real binary and is refused by a source with none", async () => {
  // `notes` is a folder of Markdown, whose documents are files that outlive the process,
  // so what one client call copied the next one reads back — which is what proves the copy
  // landed rather than only that a report was printed. `sealed` is an in-memory source
  // without the `documents` capability, so it holds none and is refused as a destination
  // before anything is read.
  const documentRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-document-"));
  mkdirSync(resolve(documentRoot, "notes"), { recursive: true });
  writeFileSync(
    resolve(documentRoot, "onetaskgraph.yaml"),
    JSON.stringify({
      sources: {
        from: {
          plugin: "in-memory",
          config: {
            capabilities: { documents: "native" },
            documents: [
              {
                id: "D-1",
                title: "Alpha design",
                content: "reviewed",
                labels: [],
                location: { url: "https://example.invalid/D-1" },
                metadata: { "caller.reviewers": ["ada", "grace"], "caller.rounds": 2 },
              },
            ],
          },
        },
        notes: {
          plugin: "local-md",
          config: { root: resolve(documentRoot, "notes"), status_mapping: { todo: "todo" } },
        },
        sealed: { plugin: "in-memory", config: {} },
      },
    }),
  );
  try {
    const documentClient = new OnetaskgraphClient({ binaryPath: binary, cwd: documentRoot });

    const planned = await documentClient.documentCopy(["from:D-1"], "notes", { dryRun: true });
    expect(withoutResults(planned.items, true)).toEqual([
      { source: "from:D-1", action: "created", destination: null, via: "created" },
    ]);

    const created = await documentClient.documentCopy(["from:D-1"], "notes");
    expect(withoutResults(created.items)).toEqual([
      {
        source: "from:D-1",
        action: "created",
        destination: "notes:D-1",
        via: "created",
        link: "recorded",
      },
    ]);

    // The destination really holds it, read back through the same binary: every
    // caller-defined key with its JSON type intact, and a location that is the
    // destination's own — the path of the file this folder put it in, not the URL the
    // source reported.
    const copied = await documentClient.documentShow("notes:D-1");
    const document = copied.items[0]?.item;
    // The location is compared by the file it names rather than by how it is spelled: this
    // source canonicalizes, and a canonical path is spelled differently on each platform —
    // macOS resolves the temporary tree's symlink under `/var/folders`, and Windows answers
    // with an extended-length `\\?\` path over an account name no other language here
    // writes. `fs.realpathSync` settled macOS and not Windows: run over the path this test
    // built, it left Windows' 8.3 short name in place, so the comparison ran
    // `C:\Users\RUNNER~1\…` against the `\\?\C:\Users\runneradmin\…` the source reported and
    // `check (windows-latest)` refused it. Putting the reported side through it too was
    // not measured and is not the answer to reach for, because what two canonical spellings
    // are is not what this assertion asks. Write a sentinel through the path this test built
    // and read it back through the path the source reported instead: one file has it and no
    // other file can, which is the question the assertion is really making, and reading also
    // fails outright when the reported path names nothing — as comparing two strings does
    // not. The extended-length prefix is dropped first, because it is a spelling for Windows'
    // own API rather than for a file call of this runtime — and only ahead of a drive letter,
    // the one form a temporary tree takes, so the `UNC\\` spelling this test never produces
    // is left whole rather than turned into a bad path.
    // The cast holds because this destination is a folder of Markdown, which reports every
    // document's location as a path; were it anything else, the read below fails outright.
    const located = document?.location as { path: string };
    const openable = located.path.replace(/^\\\\\?\\(?=[A-Za-z]:\\)/, "");
    const sentinel = "read back through the location this source reported";
    appendFileSync(resolve(documentRoot, "notes/documents/D-1.md"), `\n${sentinel}\n`);
    expect(readFileSync(openable, "utf8")).toContain(sentinel);
    expect(document).toMatchObject({
      title: "Alpha design",
      content: "reviewed",
      url: null,
      metadata: {
        "caller.reviewers": ["ada", "grace"],
        "caller.rounds": 2,
        "onetaskgraph.origin": "from:D-1",
      },
    });

    await expect(documentClient.documentCopy(["from:D-1"], "sealed")).rejects.toThrow(
      "has no documents",
    );
  } finally {
    rmSync(documentRoot, { recursive: true, force: true });
  }
});

test("comments are added, listed, edited and deleted through the real binary", async () => {
  // `notes` is a folder of Markdown, whose comments are a section of the task's own file, so
  // what one client call writes the next one reads back. `plain` is an in-memory source that
  // does not say its tasks have comments, so the verbs are refused against it.
  const commentRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-comment-"));
  mkdirSync(resolve(commentRoot, "notes/tasks"), { recursive: true });
  writeFileSync(
    resolve(commentRoot, "notes/tasks/T-1.md"),
    "---\ntitle: Ship the release\nstatus: todo\n---\nLong-form task content.\n",
  );
  writeFileSync(
    resolve(commentRoot, "onetaskgraph.yaml"),
    JSON.stringify({
      sources: {
        notes: { plugin: "local-md", config: { root: resolve(commentRoot, "notes") } },
        plain: {
          plugin: "in-memory",
          config: {
            tasks: [
              {
                id: "T-1",
                title: "Plain",
                status: { category: "todo", name: "Todo" },
                labels: [],
              },
            ],
          },
        },
      },
    }),
  );
  try {
    const commentClient = new OnetaskgraphClient({ binaryPath: binary, cwd: commentRoot });

    // Text handed over as a body reaches the binary on standard input, byte for byte.
    const first = await commentClient.taskCommentAdd("notes:T-1", {
      body: "Seen again on main:\n\n## Evidence\n",
      author: "ada",
    });
    expect([first.body, first.author]).toEqual(["Seen again on main:\n\n## Evidence\n", "ada"]);
    writeFileSync(resolve(commentRoot, "second.md"), "from a file\n");
    const second = await commentClient.taskCommentAdd("notes:T-1", {
      bodyFile: resolve(commentRoot, "second.md"),
    });
    expect(second.body).toBe("from a file\n");

    const listed = await commentClient.taskCommentList("notes:T-1");
    expect(listed.comments.map((comment) => comment.id)).toEqual([first.id, second.id]);

    const edited = await commentClient.taskCommentEdit("notes:T-1", first.id, {
      body: "corrected\n",
    });
    expect(edited).toMatchObject({
      id: first.id,
      author: first.author,
      created_at: first.created_at,
      body: "corrected\n",
    });
    writeFileSync(resolve(commentRoot, "edit.md"), "corrected again\n");
    const editedFromFile = await commentClient.taskCommentEdit("notes:T-1", first.id, {
      bodyFile: resolve(commentRoot, "edit.md"),
    });
    expect(editedFromFile.body).toBe("corrected again\n");

    expect(await commentClient.taskCommentDelete("notes:T-1", second.id)).toEqual({
      deleted: second.id,
    });
    const shown = await commentClient.taskShow("notes:T-1");
    const record = await commentClient.taskShow("notes:T-1", { noComments: true });
    expect(() =>
      commentClient.taskShow("notes:T-1", { noComments: JSON.parse('"false"') }),
    ).toThrow("noComments must be a boolean");
    expect("comments" in record).toBe(false);
    expect(withoutResults(record.items)).toEqual(shown.items);
    expect(shown.comments?.map((comment) => comment.body)).toEqual(["corrected again\n"]);
    expect(shown.items[0]?.item.content).toBe("Long-form task content.");

    // Several tasks at once, in the order asked, each as `taskShow` answers it — and an id
    // naming nothing carries its failure in its own detail rather than refusing the others.
    const many = await commentClient.taskShowMany(["plain:T-1", "notes:T-missing", "notes:T-1"]);
    expect(many.details).toHaveLength(3);
    expect(many.details[0]).toEqual(await commentClient.taskShow("plain:T-1"));
    expect(many.details[2]).toEqual(shown);
    expect(many.details[1]?.items).toEqual([]);
    expect(many.details[1]?.errors[0]?.error.message).toContain(
      "no task with the id notes:T-missing",
    );
    const records = await commentClient.taskShowMany(["notes:T-1"], { noComments: true });
    expect(records.details).toEqual([record]);
    expect(() =>
      commentClient.taskShowMany(["notes:T-1"], { noComments: JSON.parse('"true"') }),
    ).toThrow("noComments must be a boolean");

    // A source whose tasks have none carries no comments key, and refuses the verbs.
    expect("comments" in (await commentClient.taskShow("plain:T-1"))).toBe(false);
    await expect(commentClient.taskCommentList("plain:T-1")).rejects.toThrow("has no comments");
    await expect(commentClient.taskCommentAdd("notes:T-1", { body: "" })).rejects.toBeInstanceOf(
      OnetaskgraphExecutionError,
    );
  } finally {
    rmSync(commentRoot, { recursive: true, force: true });
  }
});

// One folder of Markdown, `work`, holding a task, a project and a document that each already
// carry a metadata key, so a set that disturbed anything beside its own key would show in what a
// later invocation reads back.
function metadataFolder(): string {
  const metadataRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-metadata-"));
  const kept = 'metadata:\n  "myapp.kept": 1\n';
  for (const kind of ["tasks", "projects", "documents"]) {
    mkdirSync(resolve(metadataRoot, "work", kind), { recursive: true });
  }
  writeFileSync(
    resolve(metadataRoot, "work/tasks/T-1.md"),
    `---\ntitle: One\nstatus: todo\n${kept}---\nbody\n`,
  );
  writeFileSync(
    resolve(metadataRoot, "work/projects/P-1.md"),
    `---\ntitle: Plan\nstatus: todo\n${kept}---\n`,
  );
  writeFileSync(
    resolve(metadataRoot, "work/documents/D-1.md"),
    `---\ntitle: Design\n${kept}---\nprose\n`,
  );
  writeFileSync(
    resolve(metadataRoot, "onetaskgraph.yaml"),
    JSON.stringify({
      sources: { work: { plugin: "local-md", config: { root: resolve(metadataRoot, "work") } } },
    }),
  );
  return metadataRoot;
}

test("one metadata key of a task, a project and a document is set through the real binary", async () => {
  const metadataRoot = metadataFolder();
  try {
    const metadataClient = new OnetaskgraphClient({ binaryPath: binary, cwd: metadataRoot });

    const task = await metadataClient.taskMetadataSet(
      "work:T-1",
      "myapp.review",
      '{"approved": true}',
    );
    expect(withoutResult(task)).toEqual({
      id: "work:T-1",
      key: "myapp.review",
      value: { approved: true },
      location: { path: expect.any(String) },
    });
    // Compared by the file it names, as the document copy above explains: a canonical path
    // is spelled differently on each platform.
    const location = task.location;
    if (!location || !("path" in location)) {
      throw new Error(`a local-md task reports a path, not ${JSON.stringify(location)}`);
    }
    const located = location.path.replace(/^\\\\\?\\(?=[A-Za-z]:\\)/, "");
    expect(readFileSync(located, "utf8")).toBe(
      readFileSync(resolve(metadataRoot, "work/tasks/T-1.md"), "utf8"),
    );
    const project = await metadataClient.projectMetadataSet("work:P-1", "myapp.review", "3");
    expect([project.id, project.key, project.value]).toEqual(["work:P-1", "myapp.review", 3]);
    const document = await metadataClient.documentMetadataSet("work:D-1", "myapp.review", "null");
    expect([document.id, document.value]).toEqual(["work:D-1", null]);

    // The folder really holds each: a later invocation reads what these wrote, beside the
    // key each record already had.
    const shown = await metadataClient.taskShow("work:T-1");
    expect(shown.items[0]?.item.metadata).toEqual({
      "myapp.kept": 1,
      "myapp.review": { approved: true },
    });
    const projects = await metadataClient.projectShow("work:P-1");
    expect(projects.items[0]?.item.metadata).toEqual({ "myapp.kept": 1, "myapp.review": 3 });
    const documents = await metadataClient.documentShow("work:D-1");
    expect(documents.items[0]?.item.metadata).toEqual({ "myapp.kept": 1, "myapp.review": null });

    const reserved = metadataClient.taskMetadataSet("work:T-1", "onetaskgraph.origin", '"x"');
    await expect(reserved).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(reserved).rejects.toMatchObject({ exitCode: 1 });
    await expect(reserved).rejects.toThrow("which this product owns");
    await expect(metadataClient.taskMetadataSet("work:T-1", "myapp.review", "yes")).rejects.toThrow(
      "is not JSON",
    );
  } finally {
    rmSync(metadataRoot, { recursive: true, force: true });
  }
});

test("several fields of one task are updated in one call through the real binary", async () => {
  const updateRoot = metadataFolder();
  try {
    const updateClient = new OnetaskgraphClient({ binaryPath: binary, cwd: updateRoot });
    const body = resolve(updateRoot, "body.md");
    writeFileSync(body, "a new body\n");

    const answer = await updateClient.taskUpdate("work:T-1", {
      title: "One, again",
      bodyFile: body,
      status: "in-progress",
      metadata: { "myapp.review": { approved: true } },
      removeMetadata: ["myapp.kept"],
      delivers: [],
    });
    expect(answer.id).toBe("work:T-1");
    expect([...answer.written].sort()).toEqual(["content", "metadata", "status", "title"]);
    expect(answer.delivered).toEqual([]);

    // The folder really holds it: a later invocation reads what this one wrote.
    const shown = (await updateClient.taskShow("work:T-1")).items[0]?.item;
    expect([shown?.title, shown?.content, shown?.status.category]).toEqual([
      "One, again",
      "a new body\n",
      "in-progress",
    ]);
    expect(shown?.metadata).toEqual({ "myapp.review": { approved: true } });

    // Naming only what it holds writes nothing, and says so.
    expect((await updateClient.taskUpdate("work:T-1", { title: "One, again" })).written).toEqual(
      [],
    );
    const empty = updateClient.taskUpdate("work:T-1", {});
    await expect(empty).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(empty).rejects.toMatchObject({ exitCode: 2 });
    await expect(updateClient.taskUpdate("work:T-404", { title: "x" })).rejects.toThrow(
      "no task with the id work:T-404",
    );
    expect(() => updateClient.taskUpdate("work:T-1", { bodyFile: "-" })).toThrow("bodyFile");
  } finally {
    rmSync(updateRoot, { recursive: true, force: true });
  }
});

test("a limited search answers the first matches and an answer written before limits still validates", async () => {
  const limitRoot = metadataFolder();
  try {
    writeFileSync(
      resolve(limitRoot, "work/tasks/T-2.md"),
      "---\ntitle: Two\nstatus: todo\n---\nsecond body\n",
    );
    const limitClient = new OnetaskgraphClient({ binaryPath: binary, cwd: limitRoot });
    const found = await limitClient.taskFind("work", {
      schema_version: 1,
      queries: [
        { key: "every", text: "body", in: "content" },
        { key: "first", text: "body", in: "content", limit: 1 },
        { key: "roomy", text: "body", in: "content", limit: 5 },
      ],
    });
    const every = found.answers[0]?.items.map((item) => item.id) ?? [];
    expect(every).toHaveLength(2);
    expect(
      found.answers.map((answer) => [
        answer.key,
        answer.items.map((item) => item.id),
        answer.complete,
        answer.limited,
      ]),
    ).toEqual([
      ["every", every, true, false],
      ["first", every.slice(0, 1), true, true],
      ["roomy", every, true, false],
    ]);
    await expect(
      limitClient.taskFind("work", {
        schema_version: 1,
        queries: [{ key: "zero", text: "body", limit: 0 }],
      }),
    ).rejects.toThrow('query "zero" asks for a limit of 0');

    const ajv = new Ajv2020({ strict: false });
    expect(
      ajv.validate(runtimeSchemas.FoundTasks, {
        schema_version: 1,
        answers: [{ key: "old", items: [], complete: true, reason: null }],
      }),
    ).toBe(true);
    expect(
      ajv.validate(runtimeSchemas.FindRequest, {
        schema_version: 1,
        queries: [{ key: "old", text: "body" }],
      }),
    ).toBe(true);
  } finally {
    rmSync(limitRoot, { recursive: true, force: true });
  }
});

test("batched searches, updates and comments drive the real binary, each answered on its own", async () => {
  const batchRoot = metadataFolder();
  try {
    writeFileSync(
      resolve(batchRoot, "work/tasks/T-2.md"),
      "---\ntitle: Two\nstatus: todo\npriority: high\n---\nsecond body\n",
    );
    const batchClient = new OnetaskgraphClient({ binaryPath: binary, cwd: batchRoot });

    const found = await batchClient.taskFind("work", {
      schema_version: 1,
      queries: [
        { key: "one", text: "One", in: "title" },
        { key: "kept", metadata: { "myapp.kept": "1" } },
        { key: "none", text: "nothing holds this" },
      ],
    });
    expect(found.answers.map((answer) => [answer.key, answer.complete])).toEqual([
      ["one", true],
      ["kept", true],
      ["none", true],
    ]);
    expect(found.answers[0]?.items.map((item) => item.id)).toEqual(["work:T-1"]);
    expect(found.answers[2]?.items).toEqual([]);
    const unnarrowed = batchClient.taskFind("work", {
      schema_version: 1,
      queries: [{ key: "everything" }],
    });
    await expect(unnarrowed).rejects.toThrow("everything");

    const current = (await batchClient.taskShow("work:T-1")).items[0]?.item.version ?? null;
    const updated = await batchClient.taskUpdateMany("work", {
      schema_version: 1,
      updates: [
        { item: "work:T-1", title: "One, batched", if_version: current },
        { item: "work:T-2", title: "Two, batched", if_version: "md1|stale" },
        { item: "work:T-2", priority: "low", when_priority: ["none"] },
      ],
    });
    expect(updated.results.map((result) => result.outcome)).toEqual([
      "written",
      "version-moved",
      "held",
    ]);
    expect(updated.results[1]?.current_version).toEqual(expect.any(String));
    expect((await batchClient.taskShow("work:T-2")).items[0]?.item.title).toBe("Two");

    const commented = await batchClient.taskCommentAddMany("work", {
      schema_version: 1,
      comments: [
        { item: "work:T-1", body: "first" },
        { item: "work:T-404", body: "nowhere" },
      ],
    });
    expect(commented.results.map((result) => result.outcome)).toEqual(["written", "error"]);
    expect(commented.results[1]?.reason).toContain("work:T-404");
  } finally {
    rmSync(batchRoot, { recursive: true, force: true });
  }
});

test("parents and typed links drive the real binary, each answered on its own", async () => {
  const relationsRoot = metadataFolder();
  try {
    for (const id of ["T-2", "T-3"]) {
      writeFileSync(
        resolve(relationsRoot, `work/tasks/${id}.md`),
        `---\ntitle: ${id}\nstatus: todo\n---\n${id} body\n`,
      );
    }
    const client = new OnetaskgraphClient({ binaryPath: binary, cwd: relationsRoot });

    const parents = await client.taskParentSetMany({
      schema_version: 1,
      edges: [
        { child: "work:T-2", parent: "work:T-1" },
        { child: "work:T-1", parent: "work:T-2" },
      ],
    });
    expect(parents.results.map((result) => result.outcome)).toEqual(["written", "refused"]);
    expect(parents.results[1]?.reason).toContain("cycle");

    const added = await client.taskLinkAddMany({
      schema_version: 1,
      links: [{ from: "work:T-3", to: "work:T-1", type: "caused-by" }],
    });
    expect(added.results.map((result) => result.outcome)).toEqual(["written"]);

    const relations = await client.taskRelations(["work:T-1", "work:T-3"], { complete: true });
    expect(relations.items.map((item) => [item.item, item.children, item.links])).toEqual([
      [
        "work:T-1",
        ["work:T-2"],
        [{ type: "caused-by", direction: "in", other: "work:T-3", other_end: "present" }],
      ],
      [
        "work:T-3",
        [],
        [{ type: "caused-by", direction: "out", other: "work:T-1", other_end: "present" }],
      ],
    ]);

    const removed = await client.taskLinkRemoveMany({
      schema_version: 1,
      links: [{ from: "work:T-3", to: "work:T-1", type: "caused-by" }],
    });
    expect(removed.results.map((result) => result.outcome)).toEqual(["written"]);
    // An edge leaving `parent` out is refused, writing nothing; `null` alone removes the parent.
    const omitted = { schema_version: 1, edges: [{ child: "work:T-2" }] } as unknown as Parameters<
      typeof client.taskParentSetMany
    >[0];
    await expect(client.taskParentSetMany(omitted)).rejects.toThrow("missing field `parent`");
    expect((await client.taskRelations(["work:T-2"])).items[0]?.parent).toBe("work:T-1");
    const unparented = await client.taskParentSetMany({
      schema_version: 1,
      edges: [{ child: "work:T-2", parent: null }],
    });
    expect(unparented.results.map((result) => result.outcome)).toEqual(["written"]);
    expect((await client.taskRelations(["work:T-2"])).items[0]?.parent).toBeNull();
    // A JavaScript caller is not held to the types: the cast hands the method a number where an
    // id goes, so the check it makes at runtime, before the binary is started, is what is proven.
    expect(() => client.taskRelations([3 as unknown as string])).toThrow("ids");
    // And a `complete` that is not a boolean is refused rather than read as asking for it.
    expect(() =>
      client.taskRelations(["work:T-1"], { complete: "false" as unknown as boolean }),
    ).toThrow("complete");
  } finally {
    rmSync(relationsRoot, { recursive: true, force: true });
  }
});

test("taskUpdate sends exactly the flags the binary's task update reports, no more and no fewer", () => {
  // The option-to-flag table is a second statement of the command line, so it is reconciled
  // against the binary's own help both ways: a flag the binary gains that no option sends, and
  // an option sending a flag the binary does not have, each fail here.
  const flags = (verb: string[]) => {
    const help = spawnSync(binary, [...verb, "--help"], { encoding: "utf8" });
    expect(help.status, help.stderr).toBe(0);
    return new Set(
      [...help.stdout.matchAll(/^\s+(?:-[a-zA-Z], )?(--[a-z][a-z-]*)/gm)].flatMap((found) =>
        found[1] === undefined ? [] : [found[1]],
      ),
    );
  };
  // The global flags every verb takes, which `config show`, having none of its own, reports alone.
  const global = flags(["config", "show"]);
  const own = [...flags(["task", "update"])].filter((flag) => !global.has(flag)).sort();
  const sent = new Set(
    [
      ...taskUpdateFlags({
        title: "t",
        bodyFile: "body.md",
        status: "done",
        statusName: "Shipped",
        priority: "low",
        metadata: { "myapp.a": 1 },
        removeMetadata: ["myapp.b"],
        delivers: ["work:T-2"],
        dependsOn: ["work:T-3"],
        termScope: ["github.com/example-org/widget"],
        expect: "gh2|v",
        ifVersion: "md1|v",
        repositories: ["github.com/example-org/widget"],
        whenPriority: ["none", "low"],
        duplicateOf: "work:T-4",
      }),
      ...taskUpdateFlags({ delivers: [], dependsOn: [], termScope: [], repositories: [] }),
    ].filter((argument) => argument.startsWith("--")),
  );
  expect([...sent].sort()).toEqual(own);
  // Per-call sanitization options use global flags, also accepted by task update.
  const accepted = new Set([...own, ...global]);
  for (const flag of Object.values(taskUpdateOptionFlags)) expect(accepted.has(flag)).toBe(true);
});

test("taskCopy sends exactly the flags the binary's task copy reports, no more and no fewer", () => {
  // `CopyOptions`, `CopyQueryOptions` and `create` are a second statement of `task copy`'s
  // command line, reconciled against the binary's own help both ways as taskUpdate's are.
  const flags = (verb: string[]) => {
    const help = spawnSync(binary, [...verb, "--help"], { encoding: "utf8" });
    expect(help.status, help.stderr).toBe(0);
    return new Set(
      [...help.stdout.matchAll(/^\s+(?:-[a-zA-Z], )?(--[a-z][a-z-]*)/gm)].flatMap((found) =>
        found[1] === undefined ? [] : [found[1]],
      ),
    );
  };
  const global = flags(["config", "show"]);
  // `--to` is the destination, which `taskCopy` takes as an argument of its own.
  const own = [...flags(["task", "copy"])]
    .filter((flag) => !global.has(flag) && flag !== "--to")
    .sort();
  const sent = new Set(
    [
      ...taskCopyFlags({
        matchBy: "title",
        recreate: true,
        dryRun: true,
        noLink: true,
        comments: true,
        create: true,
        sources: ["work"],
        commentedSince: "2026-09-01T00:00:00Z",
        metadata: ["myapp.a=1"],
        statuses: ["backlog"],
        termScope: ["github.com/example-org/widget"],
        expect: "gh2|v",
        statusPolicy: "preserve-destination",
        targetTask: "work:T-2",
        whenDestinationStatus: ["backlog"],
        otherwise: "refuse",
        whenDestinationPriority: ["none"],
        whenDestinationAssignees: ["none"],
        ifVersion: "md1|v",
      }),
      ...taskCopyFlags({ termScope: [] }),
    ].filter((argument) => argument.startsWith("--")),
  );
  expect([...sent].sort()).toEqual(own);
  // Each counterpart held to its own version is one `--if-version <ID>=<VERSION>`.
  expect(taskCopyFlags({ ifVersion: ["work:T-1=md1|a", "work:T-2=md1|b"] })).toEqual([
    "--if-version",
    "work:T-1=md1|a",
    "--if-version",
    "work:T-2=md1|b",
  ]);
  // An untyped JavaScript caller can pass a number despite the declaration: bypass it on purpose.
  expect(() => taskCopyFlags({ ifVersion: [3] as unknown as string[] })).toThrow(
    "ifVersion[0] is not a string",
  );
});

test("taskUpdate refuses options it could not send as the caller wrote them", () => {
  expect(() => taskUpdateFlags(null)).toThrow("options is not an object");
  expect(() => taskUpdateFlags([])).toThrow("options is not an object");
  expect(() => taskUpdateFlags({ title: 3 })).toThrow("title is not a string");
  expect(() => taskUpdateFlags({ status: ["done"] })).toThrow("status is not a string");
  expect(() => taskUpdateFlags({ labels: ["x"] })).toThrow("labels, which names no field");
  // A member every object inherits is not one the table declares, and is refused rather than
  // dropped.
  for (const inherited of ["toString", "constructor", "hasOwnProperty"]) {
    expect(() => taskUpdateFlags({ [inherited]: "x" })).toThrow(
      `${inherited}, which names no field`,
    );
  }
  expect(() => taskUpdateFlags({ removeMetadata: "myapp.a" })).toThrow("is not an array");
  expect(() => taskUpdateFlags({ metadata: { "myapp.a": () => 1 } })).toThrow("metadata");
});

test("a task's key reaches list, show and search beside its id, and is absent where none", async () => {
  const keyedRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-key-"));
  try {
    writeFileSync(
      resolve(keyedRoot, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: {
          tracker: {
            plugin: "subprocess",
            // Absolute, because the engine spawns a plugin with a cleared environment and so
            // no PATH to resolve a bare name against.
            config: {
              command: process.execPath,
              args: [resolve(import.meta.dir, "keyed_source.ts")],
            },
          },
        },
      }),
    );
    const keyedClient = new OnetaskgraphClient({ binaryPath: binary, cwd: keyedRoot });

    const listed = (await keyedClient.taskList()).items.map((task) => [task.id, task.item.key]);
    expect(listed).toEqual([
      ["tracker:iss_8f2c", "ENG-7"],
      ["tracker:iss_91d0", null],
    ]);

    const shown = (await keyedClient.taskShow("tracker:iss_8f2c")).items[0];
    expect([shown?.id, shown?.item.id, shown?.item.key]).toEqual([
      "tracker:iss_8f2c",
      "iss_8f2c",
      "ENG-7",
    ]);
    expect((await keyedClient.taskShow("tracker:iss_91d0")).items[0]?.item.key).toBeNull();

    const hit = (await keyedClient.search("Engine handle", { kind: "task" })).items[0];
    expect([hit?.item.id, hit?.item.key]).toEqual(["iss_8f2c", "ENG-7"]);
  } finally {
    rmSync(keyedRoot, { recursive: true, force: true });
  }
});

// One folder of Markdown, `work`, which outlives the invocation so what one call writes the
// next one reads back. `P` delivers a task of `nowhere`, which no configuration names, so every
// write of its status re-evaluates a delivered task that cannot be read.
function deliveringFolder(): string {
  const statusRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-status-"));
  mkdirSync(resolve(statusRoot, "work/tasks"), { recursive: true });
  writeFileSync(resolve(statusRoot, "work/tasks/T-1.md"), "---\ntitle: One\nstatus: todo\n---\n");
  writeFileSync(
    resolve(statusRoot, "work/tasks/P.md"),
    '---\ntitle: Parent\nstatus: todo\ndelivers: ["nowhere:T-9"]\n---\n',
  );
  writeFileSync(
    resolve(statusRoot, "onetaskgraph.yaml"),
    JSON.stringify({
      sources: { work: { plugin: "local-md", config: { root: resolve(statusRoot, "work") } } },
    }),
  );
  return statusRoot;
}

test("a task's status is set through the real binary, read back, and refused by name", async () => {
  const statusRoot = deliveringFolder();
  try {
    const statusClient = new OnetaskgraphClient({ binaryPath: binary, cwd: statusRoot });

    const answer = await statusClient.taskStatusSet("work:T-1", "queued");
    expect(answer.id).toBe("work:T-1");
    expect(answer.status.category).toBe("queued");
    expect(answer.delivered).toEqual([]);

    // The folder really holds it: a later invocation reads the status this one wrote.
    const shown = await statusClient.taskShow("work:T-1");
    expect(shown.items[0]?.item.status.category).toBe("queued");

    const refused = statusClient.taskStatusSet("missing:T-1", "queued");
    await expect(refused).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(refused).rejects.toMatchObject({ exitCode: 1 });
    await expect(refused).rejects.toThrow('no source named "missing" is configured');
  } finally {
    rmSync(statusRoot, { recursive: true, force: true });
  }
});

test("task status set answers when a delivered task could not be kept in step", async () => {
  // Exit 4 is a write that landed with a delivered task it could not reach, not a failure,
  // so the client hands back the whole answer rather than rejecting on the exit code.
  const statusRoot = deliveringFolder();
  try {
    const statusClient = new OnetaskgraphClient({ binaryPath: binary, cwd: statusRoot });

    // The invocation the client makes, observed at the process boundary: it exits 4.
    const observed = spawnSync(
      binary,
      ["task", "status", "set", "work:P", "in-progress", "--json", "--no-interactive"],
      // Named rather than defaulted: Bun hands a child the environment it started with, not
      // `process.env` as `ambient.ts` left it, so a default would carry the shell's own
      // configuration back in.
      { cwd: statusRoot, encoding: "utf8", env: process.env },
    );
    expect(observed.status).toBe(4);
    expect(observed.stderr).toContain("nowhere:T-9 could not be kept in step with work:P");

    const answer = await statusClient.taskStatusSet("work:P", "queued");
    expect(answer.id).toBe("work:P");
    expect(answer.status.category).toBe("queued");
    expect(answer.delivered).toHaveLength(1);
    expect(answer.delivered[0]).toMatchObject({
      ticket: "nowhere:T-9",
      deliverer: "work:P",
      outcome: "failed",
      failure: { kind: "unknown-source" },
    });

    const shown = await statusClient.taskShow("work:P");
    expect(shown.items[0]?.item.status.category).toBe("queued");
    expect(shown.items[0]?.item.delivers).toEqual(["nowhere:T-9"]);
  } finally {
    rmSync(statusRoot, { recursive: true, force: true });
  }
});

// A folder of Markdown `work` holding project `P-1`, beside `closures`, a stdio peer answering
// both closure methods with a plan's home project `home` and a task `t1` (closure_source.ts).
function closureFolder(): string {
  const closureRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-closure-"));
  mkdirSync(resolve(closureRoot, "work/projects"), { recursive: true });
  writeFileSync(
    resolve(closureRoot, "work/projects/P-1.md"),
    "---\ntitle: Engine\nstatus: todo\n---\nPlan.\n",
  );
  writeFileSync(
    resolve(closureRoot, "onetaskgraph.yaml"),
    JSON.stringify({
      sources: {
        work: { plugin: "local-md", config: { root: resolve(closureRoot, "work") } },
        closures: {
          plugin: "subprocess",
          // Absolute, because the engine spawns a plugin with a cleared environment and so no
          // PATH to resolve a bare name against.
          config: {
            command: process.execPath,
            args: [resolve(import.meta.dir, "closure_source.ts")],
          },
        },
      },
    }),
  );
  return closureRoot;
}

test("a reconcile and a completion name each item's kind through the real binary", async () => {
  const closureRoot = closureFolder();
  try {
    const closureClient = new OnetaskgraphClient({ binaryPath: binary, cwd: closureRoot });
    const reconciled = await closureClient.taskStatusReconcile("closures");
    expect(
      reconciled.items.map((item) => [item.source, item.kind, item.to.name, item.action]),
    ).toEqual([
      ["closures:home", "project", "Done", "updated"],
      ["closures:t1", "task", "Cancelled", "updated"],
    ]);
    const completed = await closureClient.taskStatusComplete(
      ["acme/plan#1", "acme/plan#2", "acme/plan#3"],
      { sources: ["closures"] },
    );
    expect(completed.items.map((item) => [item.issue, item.task, item.kind, item.action])).toEqual([
      ["acme/plan#1", "closures:home", "project", "updated"],
      ["acme/plan#2", "closures:t1", "task", "updated"],
      ["acme/plan#3", null, "task", "absent"],
    ]);
    expect(completed.items[0]?.delivered ?? []).toEqual([]);
  } finally {
    rmSync(closureRoot, { recursive: true, force: true });
  }
});

test("a project's status is set through the real binary, read back, and refused by name", async () => {
  const closureRoot = closureFolder();
  try {
    const closureClient = new OnetaskgraphClient({ binaryPath: binary, cwd: closureRoot });
    const answer = await closureClient.projectStatusSet("work:P-1", "done");
    expect(answer).toEqual({ id: "work:P-1", status: { category: "done", name: "done" } });
    expect(readFileSync(resolve(closureRoot, "work/projects/P-1.md"), "utf8")).toBe(
      "---\ntitle: Engine\nstatus: done\n---\nPlan.\n",
    );
    const shown = await closureClient.projectShow("work:P-1");
    expect(shown.items[0]?.item.status.category).toBe("done");

    const hosted = await closureClient.projectStatusSet("closures:home", "cancelled");
    expect(hosted.status).toEqual({ category: "cancelled", name: "Cancelled" });

    const refused = closureClient.projectStatusSet("work:P-404", "done");
    await expect(refused).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(refused).rejects.toMatchObject({ exitCode: 1 });
    await expect(refused).rejects.toThrow("no project with the id work:P-404");
  } finally {
    rmSync(closureRoot, { recursive: true, force: true });
  }
});

test("a reconcile and a completion drive the real binary over a source whose status is its closure", async () => {
  // A folder of Markdown has no card beside a closure, so both verbs answer nothing for it and
  // send it nothing: what is proven here is the client's flags and the documents it validates.
  const statusRoot = deliveringFolder();
  try {
    const statusClient = new OnetaskgraphClient({ binaryPath: binary, cwd: statusRoot });
    expect(await statusClient.taskStatusReconcile("work", { dryRun: true })).toEqual({
      items: [],
    });
    expect(
      await statusClient.taskStatusComplete(["nickderobertis/onetaskgraph#3"], {
        sources: ["work"],
        dryRun: true,
      }),
    ).toEqual({ items: [], unsupported: ["work"] });
    const malformed = statusClient.taskStatusComplete(["onetaskgraph#3"]);
    await expect(malformed).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(malformed).rejects.toMatchObject({ exitCode: 2 });
    await expect(malformed).rejects.toThrow('"onetaskgraph#3" is not an issue reference');
    // Refused before the binary is run at all.
    expect(() => statusClient.taskStatusReconcile("work", { dryRun: JSON.parse('"yes"') })).toThrow(
      "taskStatusReconcile: dryRun must be a boolean",
    );
    expect(() =>
      statusClient.taskStatusComplete(["nickderobertis/onetaskgraph#3"], {
        dryRun: JSON.parse('"yes"'),
      }),
    ).toThrow("taskStatusComplete: dryRun must be a boolean");
  } finally {
    rmSync(statusRoot, { recursive: true, force: true });
  }
});

// A loopback Linear answering the two documents a cold projection sends: the team's resolution
// and `issueCreate`, answered with the issue it stored. Every request is recorded, with the id a
// create names.
function linearProjectionDouble(received: { query: string; id?: string }[]) {
  return Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(request) {
      const parsed: unknown = await request.json();
      if (
        typeof parsed !== "object" ||
        parsed === null ||
        !("query" in parsed) ||
        typeof parsed.query !== "string"
      ) {
        return new Response("a GraphQL request names its query", { status: 400 });
      }
      const variables = "variables" in parsed ? parsed.variables : undefined;
      const input =
        typeof variables === "object" &&
        variables !== null &&
        "input" in variables &&
        typeof variables.input === "object" &&
        variables.input !== null
          ? Object.fromEntries(Object.entries(variables.input))
          : undefined;
      const body = {
        query: parsed.query,
        ...(typeof input?.id === "string" ? { id: input.id } : {}),
      };
      received.push(body);
      if (body.query.includes("teams(")) {
        return Response.json({
          data: {
            organization: { id: "ORG-1" },
            teams: {
              nodes: [
                {
                  id: "TEAM-1",
                  states: {
                    nodes: [
                      { id: "STATE-todo", name: "Todo", type: "unstarted" },
                      { id: "STATE-done", name: "Done", type: "completed" },
                      { id: "STATE-canceled", name: "Canceled", type: "canceled" },
                    ],
                    pageInfo: { hasNextPage: false },
                  },
                },
              ],
            },
            projectStatuses: { nodes: [], pageInfo: { hasNextPage: false } },
          },
        });
      }
      if (body.query.includes("issueCreate(")) {
        if (input === undefined) {
          return new Response("issueCreate names its input", { status: 400 });
        }
        const stored = input;
        // An issue is stored under the id its create names, and the backend generates one when
        // none is given, as `IssueCreateInput.id` in the pinned
        // `crates/onetaskgraph-linear/tests/fixtures/schema.graphql` documents. The binary refuses
        // an answer under any other id, so this double diverging from that contract fails the test.
        if ("id" in stored && typeof stored.id !== "string") {
          return new Response("issueCreate names its id as a string", { status: 400 });
        }
        const id = typeof stored.id === "string" ? stored.id : "ISSUE-1";
        return Response.json({
          data: {
            issueCreate: {
              success: true,
              issue: {
                id,
                identifier: "FIX-1",
                title: stored.title,
                description: stored.description,
                url: "https://linear.app/fixture/issue/FIX-1",
                createdAt: null,
                updatedAt: "2026-09-01T00:00:00Z",
                archivedAt: null,
                state: { name: "Todo", type: "unstarted" },
                priority: stored.priority,
                labels: { nodes: [] },
                project: { id: stored.projectId },
              },
            },
          },
        });
      }
      return new Response("unexpected document", { status: 400 });
    },
  });
}

test("a human task is projected through the real binary into a loopback Linear", async () => {
  const root = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-projection-"));
  const received: { query: string; id?: string }[] = [];
  const server = linearProjectionDouble(received);
  try {
    writeFileSync(
      resolve(root, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: {
          org: {
            plugin: "linear",
            config: {
              endpoint: `http://127.0.0.1:${server.port}/graphql`,
              team: "FIX",
              status_mapping: { todo: "Todo", done: "Done", cancelled: "Canceled" },
            },
            cache: { dir: resolve(root, "cache") },
            task_projection: {
              host: "sdk-host",
              directory: resolve(root, "intents"),
              project: "P-1",
            },
          },
        },
      }),
    );
    const input = resolve(root, "request.json");
    writeFileSync(
      input,
      JSON.stringify({
        schema_version: 1,
        item_id: "sdk-item",
        owner: { session: "session-1", run: null, plan: null },
        title: "Decide on the release",
        body: "Choose a date.",
        priority: "high",
        repositories: [],
        project: null,
        source: "org",
        state: "open",
        reason: null,
      }),
    );
    const client = new OnetaskgraphClient({
      binaryPath: binary,
      cwd: root,
      env: { LINEAR_API_KEY: "fixture-key", ONETASKGRAPH_HOST: "sdk-host" },
    });
    const projected = await client.taskProjectHuman(input);
    const creates = received.filter((call) => call.query.includes("issueCreate("));
    expect(creates.length).toBe(1);
    expect(projected).toEqual({
      task: `org:${creates[0]?.id}`,
      url: "https://linear.app/fixture/issue/FIX-1",
      project: "P-1",
      source: "org",
    });
    // Bound: the same request again is the same answer, and the tracker is asked nothing.
    const before = received.length;
    expect(await client.taskProjectHuman(input)).toEqual(projected);
    expect(received.length).toBe(before);
  } finally {
    server.stop(true);
    rmSync(root, { recursive: true, force: true });
  }
});

test("a human task projection's request reaches the real binary, which refuses what it cannot project", async () => {
  const root = deliveringFolder();
  try {
    const client = new OnetaskgraphClient({
      binaryPath: binary,
      cwd: root,
      env: { ONETASKGRAPH_HOST: "sdk-host" },
    });
    const request = {
      schema_version: 1,
      item_id: "item-1",
      owner: { session: "session-1", run: null, plan: null },
      title: "Decide on the release",
      body: "Choose a date.",
      priority: "high",
      repositories: [],
      project: null,
      source: "work",
      state: "open",
      reason: null,
    };
    const valid = resolve(root, "request.json");
    writeFileSync(valid, JSON.stringify(request));
    // The binary read the request whole and refused this host, which no source's
    // task_projection names, before starting any source.
    const unconfigured = client.taskProjectHuman(valid);
    await expect(unconfigured).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(unconfigured).rejects.toThrow(
      'host "sdk-host" is not the host any source\'s task_projection names',
    );
    const question = resolve(root, "question.json");
    writeFileSync(question, JSON.stringify({ ...request, state: "question" }));
    const malformed = client.taskProjectHuman(question);
    await expect(malformed).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(malformed).rejects.toThrow("is not a v1 HumanTaskProjection request");
    expect(() => client.taskProjectHuman(JSON.parse("7"))).toThrow("taskProjectHuman");
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

function priorityFolder(): string {
  const priorityRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-priority-"));
  mkdirSync(resolve(priorityRoot, "work/tasks"), { recursive: true });
  writeFileSync(
    resolve(priorityRoot, "work/tasks/T-1.md"),
    "---\ntitle: Ranked\nstatus: todo\npriority: high\n---\nThe old body.\n",
  );
  writeFileSync(
    resolve(priorityRoot, "work/tasks/T-2.md"),
    "---\ntitle: Unranked\nstatus: todo\n---\nAnother body.\n",
  );
  writeFileSync(
    resolve(priorityRoot, "onetaskgraph.yaml"),
    JSON.stringify({
      sources: { work: { plugin: "local-md", config: { root: resolve(priorityRoot, "work") } } },
    }),
  );
  return priorityRoot;
}

test("a task's priority is listed, filtered and set through the real binary", async () => {
  const priorityRoot = priorityFolder();
  try {
    const priorityClient = new OnetaskgraphClient({ binaryPath: binary, cwd: priorityRoot });

    const ranked = await priorityClient.taskList({ priorities: ["high", "urgent"] });
    expect(ranked.items.map((task) => [task.id, task.item.priority])).toEqual([
      ["work:T-1", "high"],
    ]);
    const unranked = await priorityClient.taskList({ priorities: ["none"] });
    expect(unranked.items.map((task) => task.id)).toEqual(["work:T-2"]);

    const answer = await priorityClient.taskPrioritySet("work:T-2", "urgent");
    expect(withoutResult(answer)).toEqual({ id: "work:T-2", priority: "urgent" });
    const shown = await priorityClient.taskShow("work:T-2");
    expect(shown.items[0]?.item.priority).toBe("urgent");

    const refused = priorityClient.taskPrioritySet("missing:T-1", "low");
    await expect(refused).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(refused).rejects.toMatchObject({ exitCode: 1 });
  } finally {
    rmSync(priorityRoot, { recursive: true, force: true });
  }
});

test("a task's assignee is created, replaced, cleared and guarded through the real binary", async () => {
  const root = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-assignees-"));
  try {
    mkdirSync(resolve(root, "work/tasks"), { recursive: true });
    writeFileSync(resolve(root, "body.md"), "Route me.\n");
    writeFileSync(
      resolve(root, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: {
          work: { plugin: "local-md", config: { root: resolve(root, "work"), assignees: true } },
        },
      }),
    );
    const assigning = new OnetaskgraphClient({ binaryPath: binary, cwd: root });

    await assigning.taskCreate("work", "p", "Routed", { bodyFile: "body.md", assignee: "ana" });
    const created = await assigning.taskShow("work:routed");
    expect(created.items[0]?.item.assignees).toEqual(["ana"]);

    const replaced = await assigning.taskAssigneeSet("work:routed", "ben");
    expect(replaced.assignees).toEqual(["ben"]);
    const cleared = await assigning.taskAssigneeSet("work:routed");
    expect(cleared.assignees).toEqual([]);

    // Held to a version the task has since moved past, the write is refused and lands nothing.
    const stale = replaced.result?.version;
    if (typeof stale !== "string") throw new Error("the replacing write answered no version");
    const moved = assigning.taskAssigneeSet("work:routed", "cara", { ifVersion: stale });
    await expect(moved).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    const shown = await assigning.taskShow("work:routed");
    expect(shown.items[0]?.item.assignees).toEqual([]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("a copy guarded on the destination's assignees writes only over exactly that set", async () => {
  const root = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-assignee-copy-"));
  try {
    for (const folder of ["work", "snap"]) {
      mkdirSync(resolve(root, `${folder}/tasks`), { recursive: true });
    }
    writeFileSync(
      resolve(root, "work/tasks/w1.md"),
      "---\ntitle: Guarded\nstatus: todo\nassignees: [ana]\n---\nThe body.\n",
    );
    writeFileSync(
      resolve(root, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: Object.fromEntries(
          ["work", "snap"].map((folder) => [
            folder,
            { plugin: "local-md", config: { root: resolve(root, folder), assignees: true } },
          ]),
        ),
      }),
    );
    const copying = new OnetaskgraphClient({ binaryPath: binary, cwd: root });
    const created = await copying.taskCopy(["work:w1"], "snap");
    const destination = created.items[0]?.destination;
    if (typeof destination !== "string") throw new Error("the copy created no counterpart");
    // A person gives the counterpart two people of their own.
    const file = resolve(root, "snap/tasks", `${destination.replace("snap:", "")}.md`);
    writeFileSync(
      file,
      readFileSync(file, "utf8").replace("assignees:\n- ana\n", "assignees: [ben, cara]\n"),
    );
    const condition = (report: Awaited<ReturnType<typeof copying.taskCopy>>) =>
      report.items[0]?.assignee_condition;
    const shown = async () => (await copying.taskShow(destination)).items[0]?.item.assignees;

    // One of the two is not the set it holds: it keeps both.
    const subset = await copying.taskCopy(["work:w1"], "snap", {
      whenDestinationAssignees: ["ben"],
    });
    expect(condition(subset)).toEqual({ held: ["ben", "cara"], met: false });
    expect(await shown()).toEqual(["ben", "cara"]);
    // Both, repeated in another order, are: the source's one person replaces them.
    const whole = await copying.taskCopy(["work:w1"], "snap", {
      whenDestinationAssignees: ["cara", "ben"],
    });
    expect(condition(whole)).toEqual({ held: ["ben", "cara"], met: true });
    expect(await shown()).toEqual(["ana"]);
    // `none` alone names an unassigned counterpart, which it is not.
    const nobody = await copying.taskCopy(["work:w1"], "snap", {
      whenDestinationAssignees: ["none"],
    });
    expect(condition(nobody)).toEqual({ held: ["ana"], met: false });
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

function commentedFolder(): string {
  const root = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-commented-"));
  mkdirSync(resolve(root, "work/tasks"), { recursive: true });
  const comment = (created: string, updated: string) =>
    `\n## Comments\n\n<!-- onetaskgraph:comment id="c-1" author="ada" created_at="${created}" updated_at="${updated}" -->\n### ada — ${created}\n\nA word.\n\n<!-- /onetaskgraph:comment -->\n`;
  const task = (name: string, comments: string) =>
    writeFileSync(
      resolve(root, `work/tasks/${name}.md`),
      `---\ntitle: ${name}\nstatus: todo\n---\nThe body.\n${comments}`,
    );
  task("new", comment("2026-09-21T09:00:00Z", "2026-09-21T09:00:00Z"));
  task("edited", comment("2026-09-01T09:00:00Z", "2026-09-25T09:00:00Z"));
  task("old", comment("2026-09-01T09:00:00Z", "2026-09-02T09:00:00Z"));
  task("silent", "");
  writeFileSync(
    resolve(root, "onetaskgraph.yaml"),
    JSON.stringify({
      sources: { work: { plugin: "local-md", config: { root: resolve(root, "work") } } },
    }),
  );
  return root;
}

test("a task list is narrowed to comment activity since an instant through the real binary", async () => {
  const root = commentedFolder();
  try {
    const client = new OnetaskgraphClient({ binaryPath: binary, cwd: root });
    const commented = await client.taskList({ commentedSince: "2026-09-20T12:00:00Z" });
    expect(commented.items.map((task) => task.id).sort()).toEqual(["work:edited", "work:new"]);
    const everything = await client.taskList();
    expect(everything.items).toHaveLength(4);

    const refused = client.taskList({ commentedSince: "2026-09-20T12:00:00" });
    await expect(refused).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(refused).rejects.toMatchObject({ exitCode: 2 });
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("a task list is narrowed to a metadata value and to a copy origin through the real binary", async () => {
  const root = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-metadata-"));
  try {
    mkdirSync(resolve(root, "work/tasks"), { recursive: true });
    const task = (name: string, metadata: string) =>
      writeFileSync(
        resolve(root, `work/tasks/${name}.md`),
        `---\ntitle: ${name}\nstatus: todo\nmetadata: ${metadata}\n---\nThe body.\n`,
      );
    task("tagged", "{orchestrator.follow-up: {root_cause: stale-cache}}");
    task("shallow", "{orchestrator.follow-up: stale-cache}");
    task("copied", '{onetaskgraph.origin: "work:ENG-1"}');
    task("near", '{onetaskgraph.origin: "work:ENG-10"}');
    writeFileSync(
      resolve(root, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: { work: { plugin: "local-md", config: { root: resolve(root, "work") } } },
      }),
    );
    const client = new OnetaskgraphClient({ binaryPath: binary, cwd: root });
    const ids = async (options: Parameters<OnetaskgraphClient["taskList"]>[0]) =>
      (await client.taskList(options)).items.map((item) => item.id).sort();
    expect(await ids({ metadata: ["orchestrator.follow-up/root_cause=stale-cache"] })).toEqual([
      "work:tagged",
    ]);
    expect(await ids({ metadata: ["orchestrator.follow-up=stale-cache"] })).toEqual([
      "work:shallow",
    ]);
    expect(await ids({ origin: "work:ENG-1" })).toEqual(["work:copied"]);
    expect(await ids({ origin: "work:ENG" })).toEqual([]);

    const refused = client.taskList({ origin: "ENG-1" });
    await expect(refused).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(refused).rejects.toMatchObject({ exitCode: 2 });

    // A value that is not the text a command line takes is refused before anything is started.
    const malformed = [
      { metadata: "orchestrator.follow-up/root_cause=stale-cache" },
      { metadata: [7] },
      { origin: 7 },
    ] as unknown as Parameters<OnetaskgraphClient["taskList"]>[0][];
    for (const options of malformed) {
      expect(() => client.taskList(options)).toThrow(TypeError);
    }
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("projectGraph offers exactly the directions the binary's project graph accepts", () => {
  // Every verb validates the configuration it is handed, `--help` included, so none of the
  // ambient configuration reaches it.
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([name]) => !name.startsWith(CONFIGURATION_PREFIX)),
  );
  const help = spawnSync(binary, ["project", "graph", "--help"], { encoding: "utf8", env }).stdout;
  const block = help.slice(help.indexOf("--direction <DIRECTION>"), help.indexOf("--group-by"));
  const offered = [...block.matchAll(/^\s+- ([a-z]+):/gm)].map(([, value]) => value);
  expect(offered).toEqual([...projectGraphDirections]);
});

test("a project's graph is read through the real binary as its JSON form, grouped and refused", async () => {
  const root = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-graph-"));
  try {
    mkdirSync(resolve(root, "work/tasks"), { recursive: true });
    mkdirSync(resolve(root, "work/projects"), { recursive: true });
    writeFileSync(resolve(root, "work/projects/P-1.md"), "---\ntitle: Engine\n---\n");
    const task = (name: string, title: string, extra: string) =>
      writeFileSync(
        resolve(root, `work/tasks/${name}.md`),
        `---\ntitle: ${title}\nproject: P-1\n${extra}---\n`,
      );
    task("T-1", "Design", "metadata:\n  unit: core\n");
    task("T-2", "Build", "depends_on: [T-1]\nmetadata:\n  unit: core\n");
    task("T-3", "Ship", "depends_on: [T-2]\n");
    writeFileSync(
      resolve(root, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: { work: { plugin: "local-md", config: { root: resolve(root, "work") } } },
      }),
    );
    const client = new OnetaskgraphClient({ binaryPath: binary, cwd: root });

    const graph = await client.projectGraph("work:P-1", { groupBy: "unit", direction: "lr" });
    expect(graph.schema_version).toBe(1);
    expect(graph.direction).toBe("lr");
    expect(graph.group_by).toBe("unit");
    expect(graph.nodes.map((node) => [node.key, node.id, node.title, node.group])).toEqual([
      ["n1", "work:T-1", "Design", "core"],
      ["n2", "work:T-2", "Build", "core"],
      ["n3", "work:T-3", "Ship", null],
    ]);
    expect(graph.edges).toEqual([
      { from: "work:T-1", to: "work:T-2" },
      { from: "work:T-2", to: "work:T-3" },
    ]);
    expect((await client.projectGraph("work:P-1")).direction).toBe("td");

    task("T-3", "Ship", "metadata:\n  unit: 3\n");
    const refused = client.projectGraph("work:P-1", { groupBy: "unit" });
    await expect(refused).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(refused).rejects.toMatchObject({ exitCode: 1 });
    await expect(refused).rejects.toThrow("work:T-3");
    expect(() => client.projectGraph("work:P-1", { groupBy: "" })).toThrow(TypeError);
    // A caller outside TypeScript's checks can hand over any value, so the type is bypassed
    // on purpose here: the refusal under test is the runtime one.
    expect(() =>
      client.projectGraph("work:P-1", { groupBy: 7 } as unknown as { groupBy: string }),
    ).toThrow(TypeError);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("a project graph answers without a private source it cannot authenticate to, unless complete", async () => {
  const root = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-unasked-"));
  try {
    for (const folder of ["work/tasks", "work/projects", "vault/tasks"]) {
      mkdirSync(resolve(root, folder), { recursive: true });
    }
    writeFileSync(resolve(root, "work/projects/P-1.md"), "---\ntitle: Engine\n---\n");
    // Landed by a copy that kept its edge on the private side: only such a task's read asks the
    // private source what it records of it.
    writeFileSync(
      resolve(root, "work/tasks/T-1.md"),
      "---\ntitle: Ship\nproject: P-1\nmetadata:\n" +
        "  onetaskgraph.copied_destination_version: sha256:00\n---\n",
    );
    writeFileSync(
      resolve(root, "vault/tasks/V-1.md"),
      "---\ntitle: Approve\nmetadata:\n  onetaskgraph.depended_on_by:\n" +
        "    'work:T-1':\n      id: work:T-1\n      kind: task\n---\n",
    );
    writeFileSync(
      resolve(root, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: {
          work: { plugin: "local-md", config: { root: resolve(root, "work") } },
          vault: {
            plugin: "local-md",
            config: { root: resolve(root, "vault") },
            visibility: "private",
          },
          // Declared private, and nothing sets its credential.
          ledger: {
            plugin: "linear",
            config: { api_key_env: "ONETASKGRAPH_SDK_ABSENT_KEY", team: "LED" },
            visibility: "private",
          },
        },
      }),
    );
    const client = new OnetaskgraphClient({ binaryPath: binary, cwd: root });

    const graph = await client.projectGraph("work:P-1");
    expect(graph.edges).toEqual([{ from: "vault:V-1", to: "work:T-1" }]);
    expect(graph.unanswered?.map((failure) => [failure.source, failure.error.kind])).toEqual([
      ["ledger", "auth"],
    ]);
    const deps = await client.taskDeps("work:T-1");
    expect(deps.items.map((edge) => [edge.from.id, edge.to.id])).toEqual([
      ["work:T-1", "vault:V-1"],
    ]);
    expect(deps.errors).toEqual([]);
    expect(deps.unanswered?.map((failure) => failure.source)).toEqual(["ledger"]);

    const refusedGraph = client.projectGraph("work:P-1", { complete: true });
    await expect(refusedGraph).rejects.toMatchObject({ exitCode: 1 });
    await expect(refusedGraph).rejects.toThrow("ledger");
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("a task's content is replaced from a file through the real binary, and nothing else", async () => {
  const contentRoot = priorityFolder();
  try {
    const contentClient = new OnetaskgraphClient({ binaryPath: binary, cwd: contentRoot });
    const before = (await contentClient.taskShow("work:T-1")).items[0]?.item;
    const body = resolve(contentRoot, "body.md");
    writeFileSync(body, "The new body.\n\nWith a second paragraph.");

    // The answer carries the content the task then holds: the bytes sent, from a source that
    // reports nothing else of what it stores.
    expect(withoutResult(await contentClient.taskContentSet("work:T-1", body))).toEqual({
      id: "work:T-1",
      content: "The new body.\n\nWith a second paragraph.",
    });
    const after = (await contentClient.taskShow("work:T-1")).items[0]?.item;
    expect(after?.content).toBe("The new body.\n\nWith a second paragraph.");
    // The task's change token moves with its content; nothing else does.
    expect(after?.version).not.toBe(before?.version);
    expect({ ...after, content: null, version: null }).toEqual({
      ...before,
      content: null,
      version: null,
    });

    const refused = contentClient.taskContentSet("work:T-1", resolve(contentRoot, "absent.md"));
    await expect(refused).rejects.toThrow("--file");
  } finally {
    rmSync(contentRoot, { recursive: true, force: true });
  }
});

test("sources fields names a source that is not backed by GitHub Projects", async () => {
  await expect(client.sourcesFields("work")).rejects.toThrow(
    "source work uses plugin in-memory, not github-projects; fields is only available",
  );
});

/** Whether `sources fields` answered with a board's fields rather than a Linear source's names. */
function isFieldsReport(report: FieldsReport | StatusNamesReport): report is FieldsReport {
  return "fields" in report;
}

test("sources fields forwards apply through the executable boundary", async () => {
  const fixtures = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-fields-"));
  try {
    const report = {
      source: "board",
      fields: [
        { field: "Status", exists: true, missing: [], outcome: "unchanged", existing: [] },
        {
          field: "Priority",
          exists: false,
          missing: ["Urgent", "High", "Medium", "Low"],
          outcome: "created",
          existing: [],
        },
      ],
    };
    const applyClient = new OnetaskgraphClient({
      binaryPath: executableFixture(fixtures, "fields-apply", JSON.stringify(report), "", 0, [
        "sources",
        "fields",
        "board",
        "--apply",
        "--json",
        "--no-interactive",
      ]),
    });
    const answered = await applyClient.sourcesFields("board", { apply: true });
    if (!isFieldsReport(answered)) throw new Error("a board answers with its fields");
    expect(answered.fields.map((field) => [field.field, field.outcome])).toEqual([
      ["Status", "unchanged"],
      ["Priority", "created"],
    ]);

    // One board, answered whole or not at all: exit 4 is no answer this verb gives, so a
    // report beside it is refused rather than read as a partial one.
    const partialClient = new OnetaskgraphClient({
      binaryPath: executableFixture(fixtures, "fields-partial", JSON.stringify(report), "", 4),
    });
    const refused = partialClient.sourcesFields("board");
    await expect(refused).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(refused).rejects.toMatchObject({ exitCode: 4 });
  } finally {
    rmSync(fixtures, { recursive: true, force: true });
  }
});

test("sources fields answers a Linear source's status names for both kinds", async () => {
  const fixtures = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-states-"));
  try {
    const report = {
      source: "team",
      team: "FIX",
      status_team: { key: "FIX", name: "Fixture" },
      names: [
        {
          kind: "task",
          category: "queued",
          name: "Queued",
          present: true,
          type: "unstarted",
          expected_type: "unstarted",
        },
        {
          kind: "project",
          category: "done",
          name: "Shipped",
          present: false,
          expected_type: "completed",
        },
      ],
    };
    const statesClient = new OnetaskgraphClient({
      binaryPath: executableFixture(fixtures, "fields-linear", JSON.stringify(report), "", 0, [
        "sources",
        "fields",
        "team",
        "--json",
        "--no-interactive",
      ]),
    });
    const answered = await statesClient.sourcesFields("team");
    if (isFieldsReport(answered)) throw new Error("a Linear source answers with its status names");
    expect(answered.names.map((name) => [name.kind, name.name, name.present])).toEqual([
      ["task", "Queued", true],
      ["project", "Shipped", false],
    ]);
    expect(answered.status_team).toEqual({ key: "FIX", name: "Fixture" });

    // A shape neither root describes is still refused.
    const strayClient = new OnetaskgraphClient({
      binaryPath: executableFixture(fixtures, "fields-stray", JSON.stringify({ source: 7 }), "", 0),
    });
    await expect(strayClient.sourcesFields("team")).rejects.toBeInstanceOf(
      OnetaskgraphValidationError,
    );
  } finally {
    rmSync(fixtures, { recursive: true, force: true });
  }
});

test("a source failure remains typed for partial and accepted-partial exits", async () => {
  const failureRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-failure-"));
  writeFileSync(
    resolve(failureRoot, "onetaskgraph.yaml"),
    JSON.stringify({
      sources: {
        work: { plugin: "in-memory", config: { tasks: [] } },
        broken: { plugin: "linear", config: { endpoint: "://invalid" } },
      },
    }),
  );
  try {
    const failureClient = new OnetaskgraphClient({ binaryPath: binary, cwd: failureRoot });
    const partial = await failureClient.taskList({ sources: ["work", "broken"] });
    expect(partial.errors[0]?.source).toBe("broken");
    expect(partial.errors[0]?.error.kind).toBe("config");
    const accepted = await failureClient.taskList({
      sources: ["work", "broken"],
      allowPartial: true,
    });
    expect(accepted.errors[0]?.error.kind).toBe("config");
  } finally {
    rmSync(failureRoot, { recursive: true, force: true });
  }
});

test("explicit binary path takes precedence over the environment", () => {
  const resolved = new OnetaskgraphClient({
    binaryPath: binary,
    env: { ONETASKGRAPH_BIN: resolve(root, "wrong") },
  });
  expect(resolved.binaryPath).toBe(binary);
});

test("empty explicit and environment binary paths are rejected", () => {
  expect(() => new OnetaskgraphClient({ binaryPath: "" })).toThrow("non-empty executable path");
  expect(() => new OnetaskgraphClient({ env: { ONETASKGRAPH_BIN: " " } })).toThrow(
    "non-empty executable path",
  );
});

test("the supplied environment precedes packaged resolution", () => {
  const fromEnvironment = resolve(root, "from-environment");
  expect(new OnetaskgraphClient({ env: { ONETASKGRAPH_BIN: fromEnvironment } }).binaryPath).toBe(
    fromEnvironment,
  );
});

test("the process environment resolves and drives the real binary", async () => {
  const previous = process.env.ONETASKGRAPH_BIN;
  process.env.ONETASKGRAPH_BIN = binary;
  try {
    const processEnvironmentClient = new OnetaskgraphClient({ cwd: root });
    expect((await processEnvironmentClient.taskList({ sources: ["work"] })).items[0]?.id).toBe(
      "work:T-1",
    );
  } finally {
    if (previous === undefined) delete process.env.ONETASKGRAPH_BIN;
    else process.env.ONETASKGRAPH_BIN = previous;
  }
});

test("the PATH fallback drives the real binary", async () => {
  const pathClient = new OnetaskgraphClient({
    cwd: root,
    env: { PATH: [resolve(binary, ".."), "/usr/bin", "/bin"].join(delimiter) },
  });
  expect(pathClient.binaryPath).toBe("onetaskgraph");
  expect((await pathClient.taskList({ sources: ["work"] })).items[0]?.id).toBe("work:T-1");
});

test("a real command failure is a typed execution error", async () => {
  try {
    await client.taskShow("work:absent");
    throw new Error("the absent task unexpectedly succeeded");
  } catch (error) {
    expect(error).toBeInstanceOf(OnetaskgraphExecutionError);
    expect(errorMessage(error)).toContain("next:");
  }
});

test("an unavailable explicit executable is a typed execution error", async () => {
  const unavailable = new OnetaskgraphClient({ binaryPath: resolve(root, "missing-binary") });
  await expect(unavailable.taskList()).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
});

test("non-JSON and malformed command output are rejected at the executable boundary", async () => {
  const fixtures = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-output-"));
  try {
    const nonJson = new OnetaskgraphClient({
      binaryPath: executableFixture(fixtures, "non-json", "not JSON"),
    });
    await expect(nonJson.taskList()).rejects.toBeInstanceOf(OnetaskgraphValidationError);

    const malformed = new OnetaskgraphClient({
      binaryPath: executableFixture(fixtures, "malformed", JSON.stringify({ items: [] })),
    });
    await expect(malformed.taskList()).rejects.toBeInstanceOf(OnetaskgraphValidationError);
  } finally {
    rmSync(fixtures, { recursive: true, force: true });
  }
});

test("schema output and unsupported exit statuses are validated from real executables", async () => {
  const fixtures = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-schema-output-"));
  try {
    const invalidBundle = new OnetaskgraphClient({
      binaryPath: executableFixture(fixtures, "invalid-bundle", JSON.stringify({ version: 1 })),
    });
    await expect(invalidBundle.schema()).rejects.toBeInstanceOf(OnetaskgraphValidationError);

    const validResponse = JSON.stringify(await client.taskList({ sources: ["work"] }));
    const wrongExit = new OnetaskgraphClient({
      binaryPath: executableFixture(fixtures, "wrong-exit", validResponse, "next: retry later", 9),
    });
    try {
      await wrongExit.taskList();
      throw new Error("the unsupported exit status unexpectedly succeeded");
    } catch (error) {
      expect(error).toBeInstanceOf(OnetaskgraphExecutionError);
      expect(errorMessage(error)).toContain("next: retry later");
      expect(errorMessage(error)).not.toContain("without a valid response");
    }

    const configResponse = JSON.stringify(await client.configShow());
    const partialConfig = new OnetaskgraphClient({
      binaryPath: executableFixture(fixtures, "partial-config", configResponse, "", 4),
    });
    await expect(partialConfig.configShow()).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
  } finally {
    rmSync(fixtures, { recursive: true, force: true });
  }
});

test("the reference figures round-trip absent, zero and non-zero through the generated model", () => {
  // This SDK's model of a root is two halves — a compile-time type and the runtime schema
  // the client validates responses against — so both have to say the same thing about a
  // figure the binary omits when it has nothing to report.
  const schema = runtimeSchemas.CopyReport;

  // The schema declares each figure optional with a default of nought, so a validator that
  // applies defaults reads an absent figure as zero rather than as null. That default is
  // the only thing standing between a generated consumer and branching on `undefined`.
  const withDefaults = new Ajv2020({ strict: false, useDefaults: true }).compile(schema);
  const absent: Record<string, unknown> = {
    items: [{ source: "work:D-1", action: "created", destination: "notes:D-1" }],
  };
  expect(withDefaults(absent)).toBe(true);
  expect(absent.references_rewritten).toBe(0);
  expect(absent.references_unresolved).toBe(0);
  expect(absent.references_ambiguous).toBe(0);

  const validate = new Ajv2020({ strict: false }).compile(schema);
  expect(
    validate({ items: [{ source: "work:D-1", action: "created", destination: "notes:D-1" }] }),
  ).toBe(true);

  // A figure with something to say validates and is carried by the type, the ambiguous one
  // being a sub-count of the unresolved one rather than a second total.
  const reported: CopyReport = {
    items: [],
    references_rewritten: 3,
    references_unresolved: 2,
    references_ambiguous: 1,
  };
  expect(validate(reported)).toBe(true);
  expect(reported.references_ambiguous ?? 0).toBeLessThanOrEqual(
    reported.references_unresolved ?? 0,
  );

  const partial: Record<string, unknown> = { items: [], references_rewritten: 2 };
  expect(validate(partial)).toBe(true);
  expect(withDefaults(partial)).toBe(true);
  expect(partial.references_unresolved).toBe(0);
  expect(partial.references_ambiguous).toBe(0);

  expect(validate({ items: [], references_rewritten: -1 })).toBe(false);
});

test("taskLocate answers where a copy lands each task through the real binary", async () => {
  const locateRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-locate-"));
  try {
    const record = (folder: string, name: string, front: string) => {
      mkdirSync(resolve(locateRoot, folder, "tasks"), { recursive: true });
      writeFileSync(
        resolve(locateRoot, folder, "tasks", `${name}.md`),
        `---\ntitle: ${name}\nstatus: todo\n${front}\n---\nBody of ${name}.\n`,
      );
    };
    record("plan", "fresh", "");
    // A link naming an item `site` no longer holds, and the item that names the task back.
    record("plan", "pinned", 'metadata: {onetaskgraph.copies: {site: "site:gone"}}');
    record("site", "held", 'metadata: {onetaskgraph.origin: "plan:pinned"}');
    const folder = { status_mapping: { todo: "todo" } };
    writeFileSync(
      resolve(locateRoot, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: {
          plan: { plugin: "local-md", config: { root: resolve(locateRoot, "plan"), ...folder } },
          site: { plugin: "local-md", config: { root: resolve(locateRoot, "site"), ...folder } },
        },
      }),
    );
    const locateClient = new OnetaskgraphClient({ binaryPath: binary, cwd: locateRoot });

    // A plain lookup: placed on `site` by no route, nothing found, so a copy would create.
    const fresh = await locateClient.taskLocate(["plan:fresh"], { to: "site" });
    expect(withoutResults(fresh.items)).toEqual([
      {
        source: "plan:fresh",
        classification: "public",
        destination: "site",
        route: null,
        counterpart: null,
        carriers: [],
        creates_in: null,
      },
    ]);
    await locateClient.taskCopy(["plan:fresh"], "site");
    const linked = await locateClient.taskLocate(["plan:fresh"], { to: "site" });
    expect(linked.items[0]?.counterpart?.via).toBe("link");
    // `noCounterpart` looks nothing up, so the answer names neither a counterpart nor carriers.
    const placed = await locateClient.taskLocate(["plan:fresh"], {
      to: "site",
      noCounterpart: true,
    });
    expect(placed.items[0]?.destination).toBe("site");
    expect(placed.items[0] && "counterpart" in placed.items[0]).toBe(false);
    expect(placed.items[0] && "carriers" in placed.items[0]).toBe(false);

    // The stale link refuses a plain lookup; the named counterpart answers without following it.
    await expect(locateClient.taskLocate(["plan:pinned"], { to: "site" })).rejects.toThrow(
      "site:gone",
    );
    const targeted = await locateClient.taskLocate(["plan:pinned"], {
      to: "site",
      targetNative: "held",
    });
    expect(targeted.items[0]?.counterpart).toEqual({ id: "site:held", via: "target-task" });
    expect(targeted.items[0]?.carriers).toEqual([]);

    // Each refusal carries the binary's own failure kind.
    const kindOf = async (call: Promise<unknown>) => {
      try {
        await call;
      } catch (error) {
        if (error instanceof OnetaskgraphExecutionError) return error.failure?.kind;
        throw error;
      }
      throw new Error("expected a refusal");
    };
    expect(
      await kindOf(
        locateClient.taskLocate(["plan:pinned"], {
          to: "site",
          targetNative: "held",
          noCounterpart: true,
        }),
      ),
    ).toBe("target-native-with");
    expect(
      await kindOf(
        locateClient.taskLocate(["plan:pinned", "plan:fresh"], {
          to: "site",
          targetNative: "held",
        }),
      ),
    ).toBe("target-native-needs-one");
    expect(await kindOf(locateClient.taskLocate(["plan:pinned"], { to: "site" }))).toBe(
      "stale-link",
    );
    expect(() =>
      locateClient.taskLocate(["plan:fresh"], {
        to: "site",
        noCounterpart: JSON.parse('"yes"'),
      }),
    ).toThrow("noCounterpart must be a boolean");

    // Only a document the binary's schema describes becomes the error's `failure`.
    for (const written of ["", "not a document", '{"failure": {"kind": 7}}']) {
      const refusing = executableFixture(locateRoot, "refusing", written, "refused", 1);
      const refusingClient = new OnetaskgraphClient({ binaryPath: refusing, cwd: locateRoot });
      const refused = await refusingClient.taskLocate(["plan:fresh"], { to: "site" }).then(
        () => undefined,
        (error: unknown) => error,
      );
      expect(refused).toBeInstanceOf(OnetaskgraphExecutionError);
      if (!(refused instanceof OnetaskgraphExecutionError)) throw new Error("not refused");
      expect([refused.exitCode, refused.stderr, refused.failure]).toEqual([
        1,
        "refused",
        undefined,
      ]);
    }
  } finally {
    rmSync(locateRoot, { recursive: true, force: true });
  }
});

test("sources route answers from configuration, and a home reads with its members", async () => {
  const routeRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-route-"));
  try {
    const record = (kind: string, name: string, front: string) => {
      mkdirSync(resolve(routeRoot, "plan", kind), { recursive: true });
      writeFileSync(resolve(routeRoot, "plan", kind, `${name}.md`), `---\n${front}\n---\n`);
    };
    record("projects", "goal", "title: Goal\nstatus: todo");
    record(
      "tasks",
      "lib",
      "title: Lib\nstatus: todo\nproject: goal\nrepositories: [github.com/me/lib]",
    );
    record(
      "tasks",
      "app",
      "title: App\nstatus: todo\nproject: goal\nrepositories: [github.com/example-org/app]",
    );
    mkdirSync(resolve(routeRoot, "notes"));
    mkdirSync(resolve(routeRoot, "team"));
    const folder = { status_mapping: { todo: "todo" } };
    writeFileSync(
      resolve(routeRoot, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: {
          plan: { plugin: "local-md", config: { root: resolve(routeRoot, "plan"), ...folder } },
          notes: {
            plugin: "local-md",
            config: { root: resolve(routeRoot, "notes"), ...folder },
            routes: [{ repositories: ["github.com/example-org/*"], to: "team" }],
          },
          team: { plugin: "local-md", config: { root: resolve(routeRoot, "team"), ...folder } },
        },
      }),
    );
    const routeClient = new OnetaskgraphClient({ binaryPath: binary, cwd: routeRoot });

    expect(
      await routeClient.sourcesRoute("notes", { repositories: ["github.com/example-org/x"] }),
    ).toEqual({
      source: "notes",
      destination: "team",
      route: 0,
      reachable: ["notes", "team"],
    });
    expect(await routeClient.sourcesRoute("notes")).toEqual({
      source: "notes",
      destination: "notes",
      route: null,
      reachable: ["notes", "team"],
    });
    expect((await routeClient.sourcesRoute("team")).reachable).toEqual(["team"]);
    await expect(routeClient.sourcesRoute("nowhere")).rejects.toThrow('"nowhere"');

    const copied = await routeClient.projectCopy("plan:goal", "notes");
    expect(copied.items.map((item) => [item.source, item.placed?.destination])).toEqual([
      ["plan:goal", "notes"],
      ["plan:app", "team"],
      ["plan:lib", "notes"],
    ]);
    const both = await routeClient.taskList({ project: "notes:goal", members: true });
    expect(both.items.map((task) => task.id.split(":")[0]).sort()).toEqual(["notes", "team"]);
    expect(() =>
      routeClient.taskList({ project: "notes:goal", members: JSON.parse('"false"') }),
    ).toThrow("members must be a boolean");
    const own = await routeClient.taskList({ project: "notes:goal" });
    expect(own.items.map((task) => task.id.split(":")[0])).toEqual(["notes"]);
  } finally {
    rmSync(routeRoot, { recursive: true, force: true });
  }
});

test("a copy with comments carries them, and a repeat by query skips the unchanged task", async () => {
  const root = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-comments-copy-"));
  mkdirSync(resolve(root, "from/tasks"), { recursive: true });
  mkdirSync(resolve(root, "into"), { recursive: true });
  writeFileSync(
    resolve(root, "from/tasks/T-1.md"),
    "---\ntitle: Alpha engine\nstatus: todo\n---\nthe engine core\n",
  );
  const folder = (at: string) => ({
    plugin: "local-md",
    config: { root: resolve(root, at), status_mapping: { todo: "todo" } },
  });
  mkdirSync(resolve(root, "elsewhere"), { recursive: true });
  writeFileSync(
    resolve(root, "onetaskgraph.yaml"),
    JSON.stringify({
      sources: { from: folder("from"), into: folder("into"), elsewhere: folder("elsewhere") },
    }),
  );
  try {
    const client = new OnetaskgraphClient({ binaryPath: binary, cwd: root });
    const said = await client.taskCommentAdd("from:T-1", {
      body: "said at the source\n",
      author: "ada",
    });

    // `noLink`, so the source file is left as it was and its token with it.
    const copied = await client.taskCopy(["from:T-1"], "into", { comments: true, noLink: true });
    expect(copied.items[0]?.action).toBe("created");
    expect(copied.items[0]?.comments).toEqual({ added: 1, edited: 0, deleted: 0, unchanged: 0 });
    const carried = (await client.taskCommentList("into:T-1")).comments;
    expect(carried.map((comment) => comment.body)).toEqual(["said at the source\n"]);
    expect(carried[0]?.origin?.task).toBe("from:T-1");
    expect(carried[0]?.origin?.id).toBe(said.id);
    expect(carried[0]?.origin?.author).toBe("ada");
    expect((await client.taskShow("from:T-1")).items[0]?.item.version).toMatch(/^md1\|/);

    // The same task named by `task list`'s narrowing, unchanged at both ends: skipped, and
    // nothing written to the source.
    const again = await client.taskCopy([], "into", {
      sources: ["from"],
      comments: true,
      noLink: true,
    });
    expect(withoutResults(again.items)).toEqual([
      expect.objectContaining({
        source: "from:T-1",
        action: "unchanged",
        skipped: true,
        link: "skipped",
      }),
    ]);
    // Narrowed as `task list` narrows: commented since an instant and holding a metadata
    // value. `T-2` holds the value and no comment; `T-3` a comment and another value.
    const tagged = (title: string, tag: string) =>
      `---\ntitle: ${title}\nstatus: todo\nmetadata:\n  caller.tag: ${tag}\n---\nbody\n`;
    writeFileSync(
      resolve(root, "from/tasks/T-1.md"),
      readFileSync(resolve(root, "from/tasks/T-1.md"), "utf8").replace(
        "status: todo\n",
        "status: todo\nmetadata:\n  caller.tag: keep\n",
      ),
    );
    writeFileSync(resolve(root, "from/tasks/T-2.md"), tagged("Beta", "keep"));
    writeFileSync(resolve(root, "from/tasks/T-3.md"), tagged("Gamma", "other"));
    await client.taskCommentAdd("from:T-3", { body: "said elsewhere\n" });
    const narrowing = {
      sources: ["from"],
      commentedSince: "2000-01-01T00:00:00Z",
      metadata: ["caller.tag=keep"],
    };
    const listed = await client.taskList(narrowing);
    expect(listed.items.map((task) => task.id)).toEqual(["from:T-1"]);
    const narrowed = await client.taskCopy([], "elsewhere", { ...narrowing, noLink: true });
    expect(narrowed.items.map((item) => item.source)).toEqual(["from:T-1"]);
    // Cast past the type on purpose: a JavaScript caller can pass a number, and the client is
    // what refuses it, before the binary is asked.
    expect(() =>
      client.taskCopy([], "elsewhere", { commentedSince: 7 } as unknown as {
        commentedSince: string;
      }),
    ).toThrow(TypeError);

    // Refused on the client before the binary is asked, as every option of the wrong type is.
    expect(() =>
      client.taskCopy(["from:T-1"], "into", { comments: "yes" } as unknown as {
        comments: boolean;
      }),
    ).toThrow(TypeError);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("projectCopy carries the project's documents when asked", async () => {
  const folders = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-documents-"));
  try {
    for (const directory of ["from/projects", "from/tasks", "from/documents", "into"]) {
      mkdirSync(resolve(folders, directory), { recursive: true });
    }
    writeFileSync(
      resolve(folders, "from/projects/P-1.md"),
      "---\ntitle: Engine\nstatus: todo\n---\nthe engine\n",
    );
    writeFileSync(
      resolve(folders, "from/tasks/T-1.md"),
      "---\ntitle: Alpha engine\nstatus: todo\nproject: P-1\n---\nthe core\n",
    );
    writeFileSync(
      resolve(folders, "from/documents/D-1.md"),
      "---\ntitle: Design of the engine\nproject: P-1\n---\nwhy the core\n",
    );
    writeFileSync(
      resolve(folders, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: {
          from: { plugin: "local-md", config: { root: resolve(folders, "from") } },
          into: { plugin: "local-md", config: { root: resolve(folders, "into") } },
        },
      }),
    );
    const folderClient = new OnetaskgraphClient({ binaryPath: binary, cwd: folders });
    // Without the flag a project copy reads and writes no document.
    const alone = await folderClient.projectCopy("from:P-1", "into", { dryRun: true });
    expect(alone.items.map((item) => item.source)).toEqual(["from:P-1", "from:T-1"]);
    const copied = await folderClient.projectCopy("from:P-1", "into", { documents: true });
    expect(copied.items.map((item) => [item.source, item.action])).toEqual([
      ["from:P-1", "created"],
      ["from:T-1", "created"],
      ["from:D-1", "created"],
    ]);
    const landed = await folderClient.documentList({ sources: ["into"] });
    expect(landed.items.map((document) => document.item.title)).toEqual(["Design of the engine"]);
  } finally {
    rmSync(folders, { recursive: true, force: true });
  }
});

test("projectCopy flags agree with the binary help and validate membersOnly and documents", () => {
  const flags = (verb: string[]) => {
    const help = spawnSync(binary, [...verb, "--help"], { encoding: "utf8" });
    expect(help.status, help.stderr).toBe(0);
    return new Set(
      [...help.stdout.matchAll(/^\s+(?:-[a-zA-Z], )?(--[a-z][a-z-]*)/gm)].flatMap((found) =>
        found[1] === undefined ? [] : [found[1]],
      ),
    );
  };
  const global = flags(["config", "show"]);
  const own = [...flags(["project", "copy"])]
    .filter((flag) => !global.has(flag) && flag !== "--to")
    .sort();
  const sent = projectCopyFlags({
    matchBy: "title",
    recreate: true,
    dryRun: true,
    noLink: true,
    comments: true,
    noTasks: true,
    documents: true,
    members: ["from:T-1"],
    membersOnly: true,
    into: "into:I-1",
    termScope: ["github.com/example/project"],
    statusPolicy: "preserve-destination",
    updateFields: "status",
    metadata: ["host.key=null"],
  });
  const all = new Set(
    [...sent, ...projectCopyFlags({ termScope: [] })].filter((flag) => flag.startsWith("--")),
  );
  expect([...all].sort()).toEqual(own);
  expect(projectCopyFlags({ membersOnly: false })).not.toContain("--members-only");
  // Untyped JavaScript callers can pass a string despite this TypeScript declaration.
  expect(() =>
    client.projectCopy("from:P-1", "into", {
      members: ["from:T-1"],
      membersOnly: "false" as unknown as boolean,
    }),
  ).toThrow("membersOnly must be a boolean");
  expect(projectCopyFlags({ documents: false })).not.toContain("--documents");
  expect(() =>
    client.projectCopy("from:P-1", "into", {
      documents: "true" as unknown as boolean,
    }),
  ).toThrow("documents must be a boolean");
});

test("taskAssets rejects a partial exit even beside valid asset names", async () => {
  const fixtures = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-assets-partial-"));
  try {
    const partial = new OnetaskgraphClient({
      binaryPath: executableFixture(
        fixtures,
        "assets-partial",
        '["diagram.png"]',
        "store failed",
        4,
      ),
    });
    const refused = partial.taskAssets("notes:T-1", resolve(fixtures, "out"));
    await expect(refused).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(refused).rejects.toMatchObject({ exitCode: 4, stderr: "store failed" });
  } finally {
    rmSync(fixtures, { recursive: true, force: true });
  }
});

test("both SDK copy verbs preserve destination status on updates and default to source", async () => {
  const policyRoot = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-policy-"));
  try {
    for (const folder of ["from/tasks", "from/projects", "into"]) {
      mkdirSync(resolve(policyRoot, folder), { recursive: true });
    }
    for (const kind of ["task", "project"]) {
      writeFileSync(
        resolve(policyRoot, `from/${kind}s/one.md`),
        "---\ntitle: One\nstatus: todo\n---\noriginal body\n",
      );
    }
    writeFileSync(
      resolve(policyRoot, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: {
          from: { plugin: "local-md", config: { root: "from" } },
          into: { plugin: "local-md", config: { root: "into" } },
        },
      }),
    );
    const policyClient = new OnetaskgraphClient({
      binaryPath: binary,
      cwd: policyRoot,
      env: { ...process.env, HOME: policyRoot, XDG_CONFIG_HOME: policyRoot },
    });
    for (const kind of ["task", "project"] as const) {
      const copy = (statusPolicy?: "source" | "preserve-destination") =>
        kind === "task"
          ? policyClient.taskCopy(
              ["from:one"],
              "into",
              statusPolicy === undefined ? {} : { statusPolicy },
            )
          : policyClient.projectCopy(
              "from:one",
              "into",
              statusPolicy === undefined ? {} : { statusPolicy },
            );
      await copy("preserve-destination");
      const destination = resolve(policyRoot, `into/${kind}s/one.md`);
      expect(readFileSync(destination, "utf8")).toContain("status: todo");
      writeFileSync(
        destination,
        readFileSync(destination, "utf8").replace("status: todo", "status: done"),
      );
      const source = resolve(policyRoot, `from/${kind}s/one.md`);
      writeFileSync(source, `${readFileSync(source, "utf8")}\nrevised body\n`);
      await copy("preserve-destination");
      expect(readFileSync(destination, "utf8")).toContain("status: done");
      expect(readFileSync(destination, "utf8")).toContain("revised body");
      await copy();
      expect(readFileSync(destination, "utf8")).toContain("status: todo");
    }
    await expect(
      policyClient.taskCopy(["from:missing"], "into", { statusPolicy: "preserve-destination" }),
    ).rejects.toThrow();
    // A runtime caller can arrive without TypeScript's union check.
    expect(() => taskCopyFlags({ statusPolicy: "guess" as "source" })).toThrow("statusPolicy");
  } finally {
    rmSync(policyRoot, { recursive: true, force: true });
  }
});

test("copy status policy choices agree with both CLI verbs", () => {
  for (const verb of ["task", "project"]) {
    const help = spawnSync(binary, [verb, "copy", "--help"], { encoding: "utf8" });
    expect(help.status, help.stderr).toBe(0);
    const block = help.stdout.split("--status-policy <STATUS_POLICY>")[1]?.split(/\n +--/)[0];
    expect(block).toBeDefined();
    const choices = [...(block ?? "").matchAll(/^ +- ([a-z-]+):/gm)].map((match) => match[1]);
    expect(choices).toEqual([...statusPolicies]);
    for (const statusPolicy of statusPolicies) {
      expect(taskCopyFlags({ statusPolicy })).toEqual(["--status-policy", statusPolicy]);
      expect(projectCopyFlags({ statusPolicy })).toEqual(["--status-policy", statusPolicy]);
    }
  }
});

test("project copy update-fields choices agree with the binary", () => {
  const help = spawnSync(binary, ["project", "copy", "--help"], { encoding: "utf8" });
  expect(help.status, help.stderr).toBe(0);
  const block = help.stdout.split("--update-fields <FIELDS>")[1]?.split(/\n +--/)[0];
  expect(block).toBeDefined();
  const choices = [...(block ?? "").matchAll(/^ +- ([a-z-]+):/gm)].map((match) => match[1]);
  expect(choices).toEqual([...updateFieldChoices]);
  for (const updateFields of updateFieldChoices) {
    expect(projectCopyFlags({ updateFields })).toEqual(["--update-fields", updateFields]);
  }
});

test("the otherwise choices agree with the binary's task copy", () => {
  const help = spawnSync(binary, ["task", "copy", "--help"], { encoding: "utf8" });
  expect(help.status, help.stderr).toBe(0);
  const block = help.stdout.split("--otherwise <WHAT>")[1]?.split(/\n +--/)[0];
  expect(block).toBeDefined();
  const choices = [...(block ?? "").matchAll(/^ +- ([a-z-]+):/gm)].map((match) => match[1]);
  expect(choices).toEqual([...otherwiseChoices]);
  for (const otherwise of otherwiseChoices) {
    expect(taskCopyFlags({ otherwise })).toEqual(["--otherwise", otherwise]);
  }
});

test("taskCopy guards its writes, reports what each held and left, and retries a create via its intent", async () => {
  // A folder `plan` holding one task, copied into the folder `snap` through the real binary.
  const store = mkdtempSync(resolve(tmpdir(), "onetaskgraph-sdk-guards-"));
  try {
    mkdirSync(resolve(store, "plan", "tasks"), { recursive: true });
    mkdirSync(resolve(store, "snap"));
    const task = resolve(store, "plan", "tasks", "ready.md");
    writeFileSync(task, "---\ntitle: Ready\nstatus: todo\npriority: high\n---\nThe body.\n");
    const configure = (lease?: number) =>
      writeFileSync(
        resolve(store, "onetaskgraph.yaml"),
        JSON.stringify({
          sources: {
            plan: {
              plugin: "local-md",
              config: { root: "plan" },
              ...(lease === undefined ? {} : { create_lease_seconds: lease }),
            },
            snap: { plugin: "local-md", config: { root: "snap" } },
          },
        }),
      );
    configure(1);
    const environment = { ...process.env, HOME: store, XDG_CONFIG_HOME: store };
    const client = new OnetaskgraphClient({ binaryPath: binary, cwd: store, env: environment });

    // Stopped right before its link, as a killed copy would be; the retry finishes that item.
    const stopped = new OnetaskgraphClient({
      binaryPath: binary,
      cwd: store,
      env: { ...environment, OTG_TEST_STOP_AT: "before-link" },
    });
    await expect(stopped.taskCopy(["plan:ready"], "snap")).rejects.toThrow();
    await new Promise((settle) => setTimeout(settle, 1500));
    const retried = await client.taskCopy(["plan:ready"], "snap");
    const found = retried.items[0];
    if (found?.action !== "updated" && found?.action !== "unchanged") {
      throw new Error(`the retry found the item its first attempt made: ${JSON.stringify(found)}`);
    }
    expect(found.via).toBe("intent");
    expect(found.result?.priority).toBe("high");
    expect(readdirSync(resolve(store, "snap", "tasks"))).toHaveLength(1);
    expect(readFileSync(task, "utf8")).not.toContain("onetaskgraph.creating");

    // A counterpart at another category is refused as a parsed outcome, not an exception.
    writeFileSync(task, readFileSync(task, "utf8").replace("title: Ready", "title: Revised"));
    const refused = await client.taskCopy(["plan:ready"], "snap", {
      whenDestinationStatus: ["backlog"],
      otherwise: "refuse",
      whenDestinationPriority: ["high"],
    });
    const outcome = refused.items[0];
    if (outcome?.action !== "failed") {
      throw new Error(`the counterpart was refused: ${JSON.stringify(outcome)}`);
    }
    expect(outcome.error.kind).toBe("destination-status");
    expect(outcome.held?.priority).toBe("high");
    expect(outcome.status_condition).toEqual({ held: "todo", met: false });
    expect(outcome.priority_condition).toEqual({ held: "high", met: true });
    // A caller in plain JavaScript can pass any string: the cast stands in for one, getting a
    // value the types refuse past them so the runtime check that refuses it is what is proven.
    expect(() => taskCopyFlags({ otherwise: "maybe" as "refuse" })).toThrow("otherwise must be");
  } finally {
    rmSync(store, { recursive: true, force: true });
  }
});

test("a held copy, a repositories update and a comments listing drive the real binary", async () => {
  const root = metadataFolder();
  try {
    mkdirSync(resolve(root, "into", "tasks"), { recursive: true });
    writeFileSync(
      resolve(root, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: {
          work: { plugin: "local-md", config: { root: resolve(root, "work") } },
          into: { plugin: "local-md", config: { root: resolve(root, "into") } },
        },
      }),
    );
    const client = new OnetaskgraphClient({ binaryPath: binary, cwd: root });

    // The repositories list alone, replaced and then cleared.
    const updated = await client.taskUpdate("work:T-1", {
      repositories: ["github.com/acme/widgets"],
    });
    expect(updated.task.repositories).toEqual(["github.com/acme/widgets"]);
    expect(updated.written).toEqual(["repositories"]);
    expect(updated.task.title).toBe("One");
    const cleared = await client.taskUpdate("work:T-1", { repositories: [] });
    expect(cleared.task.repositories).toEqual([]);

    // A copy held to its destination task's version lands at it, and is refused at one another
    // writer moved the task past.
    const created = await client.taskCopy(["work:T-1"], "into");
    const outcome = created.items[0];
    if (outcome === undefined || !("destination" in outcome)) {
      throw new Error(`the copy names what it created: ${JSON.stringify(created)}`);
    }
    const landed = String(outcome.destination);
    const versionOf = async (id: string): Promise<string> => {
      const version = (await client.taskShow(id)).items[0]?.item.version;
      if (typeof version !== "string") throw new Error(`${id} is read with a version`);
      return version;
    };
    const read = await versionOf(landed);
    await client.taskUpdate("work:T-1", { title: "One, revised" });
    await client.taskCopy(["work:T-1"], "into", { ifVersion: read });
    expect((await client.taskShow(landed)).items[0]?.item.title).toBe("One, revised");
    const written = await versionOf(landed);
    await client.taskUpdate(landed, { title: "Moved by another writer" });
    await client.taskUpdate("work:T-1", { title: "One, again" });
    const stale = client.taskCopy(["work:T-1"], "into", { ifVersion: written });
    await expect(stale).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(stale).rejects.toMatchObject({ failure: { kind: "version-moved" } });
    expect((await client.taskShow(landed)).items[0]?.item.title).toBe("Moved by another writer");

    // An update held to the task's version lands at it, and is refused at one it moved past.
    const before = await versionOf("work:T-1");
    await client.taskUpdate("work:T-1", { title: "Held", ifVersion: before });
    expect((await client.taskShow("work:T-1")).items[0]?.item.title).toBe("Held");
    const refused = client.taskUpdate("work:T-1", { title: "Stale", ifVersion: before });
    await expect(refused).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
    await expect(refused).rejects.toMatchObject({ failure: { kind: "version-moved" } });
    expect((await client.taskShow("work:T-1")).items[0]?.item.title).toBe("Held");

    // Every comment since an instant, who wrote it, and the watermark to read from next.
    await client.taskCommentAdd("work:T-1", {
      body: "A bot follows up.\n",
      author: "ci-helper[bot]",
    });
    const listed = await client.taskComments("work", "2020-01-01T00:00:00Z", {
      items: ["work:T-1"],
    });
    expect(listed.schema_version).toBe(2);
    expect(listed.comments.map((comment) => comment.author_kind)).toEqual(["bot"]);
    // The task each comment is on, once, as the listing read it.
    expect(listed.tasks.map((task) => task.item)).toEqual(["work:T-1"]);
    expect(listed.tasks[0]?.projected).toEqual([]);
    expect(listed.comments[0]?.item).toBe("work:T-1");
    expect(typeof listed.watermark).toBe("string");
    const none = await client.taskComments("work", "2020-01-01T00:00:00Z", { statuses: ["done"] });
    expect(none.comments).toEqual([]);
    const kept = await client.taskComments("work", "2020-01-01T00:00:00Z", {
      metadata: ["myapp.kept=1"],
    });
    expect(kept.comments).toEqual([]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("a projected match narrows taskList and taskComments through the real binary", async () => {
  const root = metadataFolder();
  try {
    const client = new OnetaskgraphClient({ binaryPath: binary, cwd: root });
    await client.taskMetadataSet("work:T-1", "myapp.host", '"lima-hp"');
    await client.taskCommentAdd("work:T-1", { body: "A question.\n" });

    // On a source projecting nothing, a projected match holds each task's stored metadata.
    const mine = await client.taskComments("work", "2020-01-01T00:00:00Z", {
      projected: ["myapp.host=lima-hp"],
    });
    expect(mine.tasks.map((task) => task.item)).toEqual(["work:T-1"]);
    expect(mine.tasks[0]?.projected).toEqual([]);
    const theirs = await client.taskComments("work", "2020-01-01T00:00:00Z", {
      projected: ["myapp.host=shulgin"],
    });
    expect(theirs.comments).toEqual([]);
    expect(theirs.tasks).toEqual([]);

    const listed = await client.taskList({ sources: ["work"], projected: ["myapp.host=lima-hp"] });
    expect(listed.items.map((item) => item.id)).toEqual(["work:T-1"]);
    expect(listed.items[0]?.projected).toEqual([]);
    const none = await client.taskList({ sources: ["work"], projected: ["myapp.host=shulgin"] });
    expect(none.items).toEqual([]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("taskComments sends exactly the flags the binary's task comments reports, no more and no fewer", () => {
  // `TaskCommentsOptions` is a second statement of `task comments`'s command line, reconciled
  // against the binary's own help both ways, as taskUpdate's options are.
  const flags = (verb: string[]) => {
    const help = spawnSync(binary, [...verb, "--help"], { encoding: "utf8" });
    expect(help.status, help.stderr).toBe(0);
    return new Set(
      [...help.stdout.matchAll(/^\s+(?:-[a-zA-Z], )?(--[a-z][a-z-]*)/gm)].flatMap((found) =>
        found[1] === undefined ? [] : [found[1]],
      ),
    );
  };
  const global = flags(["config", "show"]);
  const own = [...flags(["task", "comments"])].filter((flag) => !global.has(flag)).sort();
  const sent = new Set(
    taskCommentsFlags("2026-01-01T00:00:00Z", {
      metadata: ["myapp.a=1"],
      projected: ["myapp.a=1"],
      statuses: ["done"],
      items: ["work:T-1"],
    }).filter((argument) => argument.startsWith("--")),
  );
  expect([...sent].sort()).toEqual(own);
  // A narrowing it does not carry, or options that are not an object, are refused rather than
  // dropped — either would widen the listing past what the caller asked for.
  expect(() => taskCommentsFlags("2026-01-01T00:00:00Z", { status: ["done"] })).toThrow("status");
  expect(() => taskCommentsFlags("2026-01-01T00:00:00Z", "done")).toThrow("not an object");
  expect(() => taskCommentsFlags("2026-01-01T00:00:00Z", ["done"])).toThrow("not an object");
});

test("a guarded update and a copy holding each counterpart to its own version drive the real binary", async () => {
  const root = metadataFolder();
  try {
    writeFileSync(resolve(root, "work/tasks/T-2.md"), "---\ntitle: Two\nstatus: todo\n---\nbody\n");
    mkdirSync(resolve(root, "into", "tasks"), { recursive: true });
    writeFileSync(
      resolve(root, "onetaskgraph.yaml"),
      JSON.stringify({
        sources: {
          work: { plugin: "local-md", config: { root: resolve(root, "work") } },
          into: { plugin: "local-md", config: { root: resolve(root, "into") } },
        },
      }),
    );
    const client = new OnetaskgraphClient({ binaryPath: binary, cwd: root });

    // T-1 holds no priority: a guard naming `high` holds the update back, one naming `none`
    // lets every field it names through.
    const held = await client.taskUpdate("work:T-1", {
      title: "Not yet",
      priority: "urgent",
      whenPriority: ["high"],
    });
    expect(held.guard?.outcome).toBe("held");
    expect(held.written).toEqual([]);
    expect((await client.taskShow("work:T-1")).items[0]?.item.title).toBe("One");
    const written = await client.taskUpdate("work:T-1", {
      title: "Now",
      priority: "urgent",
      whenPriority: ["none", "low"],
    });
    expect(written.guard?.outcome).toBe("written");
    const now = (await client.taskShow("work:T-1")).items[0]?.item;
    expect([now?.title, now?.priority]).toEqual(["Now", "urgent"]);

    // Both copied, then each counterpart held to its own version: another writer moves the
    // first, so it alone is refused and the second lands.
    const created = await client.taskCopy(["work:T-1", "work:T-2"], "into");
    const landed = created.items.map((item) => {
      if (!("destination" in item)) throw new Error(`a destination: ${JSON.stringify(item)}`);
      return String(item.destination);
    });
    const versions = await Promise.all(
      landed.map(async (id) => String((await client.taskShow(id)).items[0]?.item.version)),
    );
    await client.taskUpdate(String(landed[0]), { title: "Moved by another writer" });
    await client.taskUpdate("work:T-1", { title: "Now, again" });
    await client.taskUpdate("work:T-2", { title: "Two, again" });
    const copy = client.taskCopy(["work:T-1", "work:T-2"], "into", {
      ifVersion: [`work:T-1=${versions[0]}`, `work:T-2=${versions[1]}`],
    });
    const report = await copy;
    const outcomes = report.items.map((item) => [
      item.action,
      "error" in item ? item.error?.kind : undefined,
    ]);
    expect(outcomes).toEqual([
      ["failed", "version-moved"],
      ["updated", undefined],
    ]);
    const titles = await Promise.all(
      landed.map(async (id) => (await client.taskShow(id)).items[0]?.item.title),
    );
    expect(titles).toEqual(["Moved by another writer", "Two, again"]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
