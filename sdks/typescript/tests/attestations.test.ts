import "./ambient.ts";
import { afterAll, beforeAll, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { resolve } from "node:path";
import { OnetaskgraphClient, OnetaskgraphExecutionError } from "../src/index.ts";

// Content-keyed attestations recorded and checked through the SDK, driving the real binary over
// a real folder of Markdown; every answer is validated against the root the binary emits for it,
// a check that is not valid (exit 3) included.

const binary = resolve(import.meta.dir, "../../../target/debug/onetaskgraph");

let root = "";
let client: OnetaskgraphClient;
let task = "";

beforeAll(async () => {
  root = mkdtempSync(resolve(tmpdir(), "onetaskgraph-attestations-"));
  mkdirSync(resolve(root, "notes"));
  writeFileSync(
    resolve(root, "onetaskgraph.yaml"),
    JSON.stringify({ sources: { notes: { plugin: "local-md", config: { root: "notes" } } } }),
  );
  // The store's home is the scratch tree, so a user configuration on the host adds no source.
  client = new OnetaskgraphClient({
    binaryPath: binary,
    cwd: root,
    env: { ...process.env, HOME: root, XDG_CONFIG_HOME: root },
  });
  await client.projectCreate("notes", "P-1", "Plan", { body: "The plan.\n" });
  const created = await client.taskCreate("notes", "P-1", "Build", { body: "Build it.\n" });
  task = created.items[0]?.id ?? "";
});

afterAll(() => {
  rmSync(root, { recursive: true, force: true });
});

test("an attestation is recorded, holds, and is void once the content it cleared moves", async () => {
  expect((await client.taskAttestationCheck(task, "plan-review")).state).toBe("absent");
  const attested = await client.taskAttest(task, "plan-review", "ada", "bar-1", {
    note: "fine",
  });
  expect("record" in attested && attested.record.bar).toBe("bar-1");
  const valid = await client.taskAttestationCheck(task, "plan-review", { bar: "bar-1" });
  expect([valid.state, valid.reason]).toEqual(["valid", null]);
  const moved = await client.taskAttestationCheck(task, "plan-review", { bar: "bar-2" });
  expect([moved.state, moved.reason]).toEqual(["void", "bar-moved"]);
  await client.taskMetadataSet(task, "myapp.size", "2");
  const content = await client.taskAttestationCheck(task, "plan-review", { bar: "bar-1" });
  expect([content.state, content.reason]).toEqual(["void", "content-moved"]);

  await client.projectAttest("notes:P-1", "plan-review", "ada", "bar-1");
  const tasks = await client.projectAttestationCheck("notes:P-1", "plan-review", { tasks: true });
  expect(
    "tasks" in tasks &&
      tasks.tasks.map((entry: { id: string; state: string }) => [entry.id, entry.state]),
  ).toEqual([[task, "void"]]);
  const own = await client.projectAttestationCheck("notes:P-1", "plan-review");
  expect("state" in own && own.state).toBe("valid");
});

test("a document's record and a planned project validate as their roots", async () => {
  const design = await client.documentCreate("notes", "P-1", "Design", { body: "Design.\n" });
  const doc = design.items[0]?.id ?? "";
  const attested = await client.documentAttest(doc, "design-approval", "ada", "bar-1", {
    exclude: ["myapp.owner"],
  });
  expect("record" in attested && attested.record.excludes).toEqual(["myapp.owner"]);
  expect((await client.documentAttestationCheck(doc, "design-approval")).state).toBe("valid");

  const planned = await client.projectCreate("notes", "P-2", "Planned", {
    body: "Later.\n",
    dryRun: true,
  });
  expect([planned.id, planned.title, planned.content, planned.members]).toEqual([
    "P-2",
    "Planned",
    "Later.\n",
    [],
  ]);
  const listed = await client.projectList();
  expect(listed.items.map((project) => project.id)).toEqual(["notes:P-1"]);
});

test("a document approval is recorded by its snapshot's key, answered its current key once the bar moves, and undone", async () => {
  const design = await client.documentCreate("notes", "P-1", "Approved", { body: "Design.\n" });
  const doc = design.items[0]?.id ?? "";
  const snapshot = await client.documentApprovalSnapshot(doc, "design-approval", "bar-1");
  expect(snapshot.board_copy).toBe(doc);
  expect(snapshot.key).toMatch(/^v1:[0-9a-f]{64}$/);
  expect((await client.documentAttestationCheck(doc, "design-approval")).state).toBe("absent");

  const request = { ...snapshot, actor: "ada", on_behalf_of: "grace" };
  expect(await client.documentApprovalRecord(request, "design-approval", "bar-1")).toEqual(
    snapshot,
  );
  const valid = await client.documentAttestationCheck(doc, "design-approval", { bar: "bar-1" });
  const contentDigest = valid.record?.content_digest ?? "";
  expect(contentDigest).toMatch(/^sha256:/);
  expect(
    await client.documentApprovalSnapshot(doc, "design-approval", "bar-1", { contentDigest }),
  ).toEqual(snapshot);
  expect([valid.state, valid.record?.by, JSON.parse(valid.record?.note ?? "{}")]).toEqual([
    "valid",
    "ada",
    { actor: "ada", on_behalf_of: "grace" },
  ]);

  // The bar moved: the answer is the key the document has now, and the record stays as it was.
  const stale = await client.documentApprovalRecord(request, "design-approval", "bar-2");
  expect(stale.key).not.toBe(snapshot.key);
  expect((await client.documentAttestationCheck(doc, "design-approval")).record?.bar).toBe("bar-1");

  // A key that made no record on the document is refused, and the record it names stays.
  let refused: unknown;
  try {
    await client.documentApprovalUndo({ ...request, key: stale.key }, "design-approval");
  } catch (error) {
    refused = error;
  }
  if (!(refused instanceof OnetaskgraphExecutionError)) {
    throw new Error(`an undo under another key was not refused: ${String(refused)}`);
  }
  expect(refused.failure?.kind).toBe("approval-superseded");

  expect(await client.documentApprovalUndo(request, "design-approval")).toEqual(snapshot);
  expect(await client.documentApprovalUndo(request, "design-approval")).toEqual(snapshot);
  expect((await client.documentAttestationCheck(doc, "design-approval")).state).toBe("absent");

  // A JavaScript caller can hand the client what its types forbid; the cast is deliberate, so
  // the test reaches the runtime check of the request, made before the binary is started.
  expect(() =>
    client.documentApprovalRecord(
      "request" as unknown as typeof request,
      "design-approval",
      "bar-1",
    ),
  ).toThrow(TypeError);
});

// Each call below hands the client a value its types forbid, as a JavaScript caller can; the
// casts are deliberate, so the test reaches the runtime check those types would otherwise stop
// at compile time.
test("an option of the wrong type is refused before the binary is started", async () => {
  expect(() =>
    client.projectAttestationCheck("notes:P-1", "plan-review", {
      tasks: "yes" as unknown as boolean,
    }),
  ).toThrow(TypeError);
  await expect(
    client.projectCreate("notes", "P-3", "Typed", { dryRun: "yes" as unknown as boolean }),
  ).rejects.toBeInstanceOf(TypeError);
  expect(() => client.taskAttest(task, 7 as unknown as string, "ada", "bar-1")).toThrow(TypeError);
  expect(() =>
    client.taskAttestationCheck(task, "plan-review", "bar-1" as unknown as { bar?: string }),
  ).toThrow(TypeError);
});

test("an attestation held to a version records at it and is refused at another", async () => {
  const created = await client.taskCreate("notes", "P-1", "Versioned", { body: "V.\n" });
  const id = created.items[0]?.id ?? "";
  const version = created.items[0]?.item.version ?? "";
  expect(version).not.toBe("");
  const attested = await client.taskAttest(id, "plan-review", "ada", "bar-1", {
    ifVersion: version,
  });
  expect("record" in attested && attested.record.kind).toBe("plan-review");
  await expect(
    client.taskAttest(id, "plan-review", "ada", "bar-1", { ifVersion: version }),
  ).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
});

test("a kind the binary refuses rejects with its failure", async () => {
  const refused = client.taskAttest(task, "two words", "ada", "bar-1");
  await expect(refused).rejects.toBeInstanceOf(OnetaskgraphExecutionError);
});

test("whole-project checks retain each kind's bar and absent answers", async () => {
  await client.projectCreate("notes", "P-batch", "Batch plan");
  const created = await client.taskCreate("notes", "P-batch", "Batch task");
  const batchTask = created.items[0]?.id ?? "";
  await client.projectAttest("notes:P-batch", "batch-a", "reviewer", "bar-a");
  await client.taskAttest(batchTask, "batch-b", "reviewer", "bar-b");
  const answer = await client.projectAttestationCheckAll("notes:P-batch", [
    "batch-a=bar-a",
    "batch-b=wrong-bar",
  ]);
  expect(
    answer.entries.map((entry) => [entry.record, entry.kind, entry.state, entry.reason]),
  ).toEqual([
    ["project", "batch-a", "valid", null],
    ["project", "batch-b", "absent", null],
    ["task", "batch-a", "absent", null],
    ["task", "batch-b", "void", "bar-moved"],
  ]);
});

test("a review binds its document's images, and an earlier one decodes as images-unbound", async () => {
  const image = resolve(root, "diagram.png");
  writeFileSync(
    image,
    Buffer.concat([Buffer.from("\x89PNG\r\n\x1a\n", "latin1"), Buffer.from("first")]),
  );
  const created = await client.documentCreate("notes", "P-1", "Design", {
    body: "The design.\n\n![The flow](./diagram.png)\n",
    assets: [image],
  });
  const document = created.items[0]?.id ?? "";
  const attested = await client.documentAttest(document, "plan-review", "ada", "bar-1");
  expect(attested.record.digest_version).toBe(4);
  const valid = await client.documentAttestationCheck(document, "plan-review", { bar: "bar-1" });
  expect([valid.state, valid.reason]).toEqual(["valid", null]);

  // The same record restated as version 3, which read an image's reference and never its bytes.
  const path = resolve(root, "notes", "documents", `${document.split(":")[1]}.md`);
  const text = readFileSync(path, "utf8");
  expect(text).toContain('"digest_version":4');
  writeFileSync(path, text.replace('"digest_version":4', '"digest_version":3'));
  const unbound = await client.documentAttestationCheck(document, "plan-review", { bar: "bar-1" });
  expect([unbound.state, unbound.reason]).toEqual(["void", "images-unbound"]);
  expect(unbound.record?.digest_version).toBe(3);
});
