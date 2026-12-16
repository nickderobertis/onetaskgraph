import { afterAll, beforeAll, expect, test } from "bun:test";
import {
  appendFileSync,
  chmodSync,
  cpSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { resolve } from "node:path";
import { spawnSync } from "node:child_process";
import "./ambient.ts";
import { commandAlternateRoots, commandResponseRoots } from "../src/index.ts";

const packageRoot = resolve(import.meta.dir, "..");
const binary = resolve(packageRoot, "../../target/debug/onetaskgraph");

function executable(directory: string, name: string, body: string) {
  const windows = process.platform === "win32";
  const program = resolve(directory, `${name}.js`);
  const path = windows ? resolve(directory, `${name}.cmd`) : program;
  writeFileSync(program, `#!/usr/bin/env node\n${body}\n`);
  if (windows) writeFileSync(path, `@echo off\r\nnode "%~dp0${name}.js"\r\n`);
  else chmodSync(path, 0o755);
  return path;
}

function emitter(directory: string, name: string, output: string) {
  return executable(directory, name, `process.stdout.write(${JSON.stringify(output)});`);
}

function expectExited(result: ReturnType<typeof spawnSync>) {
  expect(
    result.status,
    `generator was killed by ${result.signal ?? "an unknown signal"}`,
  ).not.toBeNull();
}

function generateWith(binaryPath: string, generated: string) {
  return spawnSync("bun", ["scripts/generate.ts"], {
    cwd: packageRoot,
    encoding: "utf8",
    env: {
      ...process.env,
      NODE_ENV: "test",
      ONETASKGRAPH_BIN: binaryPath,
      ONETASKGRAPH_GENERATED_DIR: generated,
    },
  });
}

// Each case spawns the generator only as often as its own assertions need, because every
// generation compiles the whole bundle and the shared hang timeout bounds each case alone.
type Generate = (...args: string[]) => ReturnType<typeof spawnSync>;

function withGenerated(body: (run: Generate, generated: string) => void) {
  const generated = mkdtempSync(resolve(tmpdir(), "onetaskgraph-generated-"));
  const run: Generate = (...args) =>
    spawnSync("bun", ["scripts/generate.ts", ...args], {
      cwd: packageRoot,
      encoding: "utf8",
      env: {
        ...process.env,
        NODE_ENV: "test",
        ONETASKGRAPH_BIN: binary,
        ONETASKGRAPH_GENERATED_DIR: generated,
      },
    });
  try {
    body(run, generated);
  } finally {
    rmSync(generated, { recursive: true, force: true });
  }
}

// The real binary's bundle is generated once for the suite: one generation compiles the whole
// bundle, and so does each `--check`, which on a loaded runner takes up to half the shared hang
// timeout. Each `--check` assertion is a case of its own over its own copy of that one tree, so no
// case or hook generates or checks the real bundle more than once.
let realTree: string | undefined;

beforeAll(() => {
  realTree = mkdtempSync(resolve(tmpdir(), "onetaskgraph-generated-"));
  const result = generateWith(binary, realTree);
  expectExited(result);
  expect(result.status, String(result.stderr)).toBe(0);
});

afterAll(() => {
  if (realTree) rmSync(realTree, { recursive: true, force: true });
});

function checkCopyOfRealTree(alter: (generated: string) => void) {
  if (!realTree) throw new Error("the suite's generation from the real binary did not run");
  const generated = mkdtempSync(resolve(tmpdir(), "onetaskgraph-generated-"));
  try {
    cpSync(realTree, generated, { recursive: true });
    alter(generated);
    const result = spawnSync("bun", ["scripts/generate.ts", "--check"], {
      cwd: packageRoot,
      encoding: "utf8",
      env: {
        ...process.env,
        NODE_ENV: "test",
        ONETASKGRAPH_BIN: binary,
        ONETASKGRAPH_GENERATED_DIR: generated,
      },
    });
    expectExited(result);
    return result;
  } finally {
    rmSync(generated, { recursive: true, force: true });
  }
}

test("generation from the real binary passes its own clean check", () => {
  const clean = checkCopyOfRealTree(() => {});
  expect(clean.status, String(clean.stderr)).toBe(0);
});

test("a stale generated file fails the check", () => {
  const stale = checkCopyOfRealTree((generated) => {
    appendFileSync(resolve(generated, "commands.ts"), "// stale\n");
  });
  expect(stale.status).toBe(1);
  expect(stale.stderr).toContain("commands.ts would change");
});

test("a missing generated file fails the check", () => {
  const missing = checkCopyOfRealTree((generated) => {
    rmSync(resolve(generated, "commands.ts"));
  });
  expect(missing.status).toBe(1);
  expect(missing.stderr).toContain("commands.ts would change");
});

test("an unknown argument is refused", () => {
  withGenerated((run) => {
    expect(run("--unknown").status).toBe(1);
  });
});

test("a missing or an empty binary path is refused", () => {
  withGenerated((_run, generated) => {
    const unavailable = spawnSync("bun", ["scripts/generate.ts"], {
      cwd: packageRoot,
      encoding: "utf8",
      env: { ...process.env, ONETASKGRAPH_BIN: resolve(generated, "missing-binary") },
    });
    expectExited(unavailable);
    expect(unavailable.status).toBe(1);
    expect(unavailable.stderr).toContain("could not emit the SDK contract");
  });
  const emptyBinary = spawnSync("bun", ["scripts/generate.ts"], {
    cwd: packageRoot,
    encoding: "utf8",
    env: { ...process.env, ONETASKGRAPH_BIN: "" },
  });
  expectExited(emptyBinary);
  expect(emptyBinary.status).toBe(1);
  expect(emptyBinary.stderr).toContain("ONETASKGRAPH_BIN must be a non-empty executable path");
});

test("a caller's own configuration does not reach the binary the contract is emitted with", () => {
  // A source its own plugin refuses — a field that plugin does not accept — is what a host
  // exporting one source's settings into every process can hand the generator, and every verb
  // refuses it, `schema` included.
  const stray = {
    ONETASKGRAPH_SOURCES__STRAY__PLUGIN: "in-memory",
    ONETASKGRAPH_SOURCES__STRAY__CONFIG__TEAM: "ENG",
  };
  const direct = spawnSync(binary, ["schema"], {
    encoding: "utf8",
    env: { ...process.env, ...stray },
  });
  expect(direct.status, "the stray setting no longer makes the binary refuse").not.toBe(0);
  expect(direct.stderr).toContain("sources.stray");
  const generated = mkdtempSync(resolve(tmpdir(), "onetaskgraph-generated-"));
  try {
    const result = spawnSync("bun", ["scripts/generate.ts"], {
      cwd: packageRoot,
      encoding: "utf8",
      env: {
        ...process.env,
        ...stray,
        NODE_ENV: "test",
        ONETASKGRAPH_BIN: binary,
        ONETASKGRAPH_GENERATED_DIR: generated,
      },
    });
    expectExited(result);
    expect(result.status, result.stderr).toBe(0);
    expect(readFileSync(resolve(generated, "commands.ts"), "utf8").length).toBeGreaterThan(0);
  } finally {
    rmSync(generated, { recursive: true, force: true });
  }
});

test("a description in several paragraphs generates without trailing whitespace", () => {
  // `json-schema-to-typescript` renders a paragraph break inside a JSDoc block as a line
  // that is exactly `" * "`. Committed, that is what `git diff --check` reports against
  // every change adding a field documented in more than one paragraph — and the contract's
  // fields really are documented that way, so this is a property of the generator rather
  // than of any one field. A generator without the fix emits `" * "` here and fails.
  const fixtures = mkdtempSync(resolve(tmpdir(), "onetaskgraph-generator-whitespace-"));
  const generated = mkdtempSync(resolve(tmpdir(), "onetaskgraph-generated-"));
  try {
    const bundle = {
      version: 1,
      roots: {
        Thing: {
          $schema: "https://json-schema.org/draft/2020-12/schema",
          type: "object",
          properties: {
            note: {
              description: "The first paragraph.\n\nThe second, after a blank line.",
              type: "string",
            },
          },
        },
      },
      commands: ["thing list"],
    };
    const result = generateWith(emitter(fixtures, "paragraphs", JSON.stringify(bundle)), generated);
    expectExited(result);
    expect(result.status, result.stderr).toBe(0);
    const models = readFileSync(resolve(generated, "models.ts"), "utf8");
    expect(models).toContain("The second, after a blank line.");
    expect(models.split("\n").filter((line) => /[ \t]+$/.test(line))).toEqual([]);
  } finally {
    rmSync(fixtures, { recursive: true, force: true });
    rmSync(generated, { recursive: true, force: true });
  }
});

test("a schema that accepts any JSON value generates as unknown", () => {
  // The binary emits a `serde_json::Value` — `MetadataSet.value` — as a schema holding nothing
  // but its description. `json-schema-to-typescript` renders that as an object with an index
  // signature, which the `null`, number or string the value really holds does not satisfy.
  const fixtures = mkdtempSync(resolve(tmpdir(), "onetaskgraph-generator-any-json-"));
  const generated = mkdtempSync(resolve(tmpdir(), "onetaskgraph-generated-"));
  try {
    const bundle = {
      version: 1,
      roots: {
        Thing: {
          $schema: "https://json-schema.org/draft/2020-12/schema",
          type: "object",
          required: ["value", "anything", "limit", "labels"],
          properties: {
            value: { description: "Any JSON value at all." },
            // The empty schema accepts any JSON value too.
            anything: {},
            // A default is data rather than a schema, so an object literal held there is left
            // exactly as it is even when every key it has is an annotation keyword's name.
            limit: { type: "object", default: { description: "data" } },
            // And a `properties` map is names rather than a schema, so an object whose only
            // property is called `description` is still that object.
            labels: {
              type: "object",
              required: ["description"],
              properties: { description: { type: "string" } },
            },
          },
        },
      },
      commands: ["thing list"],
    };
    const result = generateWith(emitter(fixtures, "any-json", JSON.stringify(bundle)), generated);
    expectExited(result);
    expect(result.status, result.stderr).toBe(0);
    const models = readFileSync(resolve(generated, "models.ts"), "utf8");
    expect(models).toContain("value: unknown");
    expect(models).toContain("anything: unknown");
    expect(models).not.toContain("tsType");
    expect(models).toMatch(/limit: \{/);
    expect(models).toMatch(/labels: \{\s*description: string/);
  } finally {
    rmSync(fixtures, { recursive: true, force: true });
    rmSync(generated, { recursive: true, force: true });
  }
});

test("generator rejects unsafe destinations and malformed executable output", () => {
  const fixtures = mkdtempSync(resolve(tmpdir(), "onetaskgraph-generator-boundary-"));
  try {
    const unsafe = spawnSync("bun", ["scripts/generate.ts"], {
      cwd: packageRoot,
      encoding: "utf8",
      env: {
        ...process.env,
        NODE_ENV: "test",
        ONETASKGRAPH_BIN: binary,
        ONETASKGRAPH_GENERATED_DIR: packageRoot,
      },
    });
    expectExited(unsafe);
    expect(unsafe.status).toBe(1);
    expect(unsafe.stderr).toContain("only accepted under the test temporary directory");

    const missingDestination = spawnSync("bun", ["scripts/generate.ts"], {
      cwd: packageRoot,
      encoding: "utf8",
      env: {
        ...process.env,
        NODE_ENV: "test",
        ONETASKGRAPH_BIN: binary,
        ONETASKGRAPH_GENERATED_DIR: resolve(fixtures, "missing"),
      },
    });
    expectExited(missingDestination);
    expect(missingDestination.status).toBe(1);
    expect(missingDestination.stderr).toContain("could not resolve ONETASKGRAPH_GENERATED_DIR");
    expect(missingDestination.stderr).toContain("next: create the directory");

    const nonJson = generateWith(emitter(fixtures, "non-json", "not JSON"), fixtures);
    expectExited(nonJson);
    expect(nonJson.status).toBe(1);
    expect(nonJson.stderr).toContain("binary emitted malformed JSON");

    const invalid = generateWith(
      emitter(fixtures, "invalid", JSON.stringify({ version: 1 })),
      fixtures,
    );
    expectExited(invalid);
    expect(invalid.status).toBe(1);
    expect(invalid.stderr).toContain("binary emitted an invalid schema bundle");

    const failed = generateWith(
      executable(
        fixtures,
        "failed",
        'process.stderr.write("fixture unavailable"); process.exit(7);',
      ),
      fixtures,
    );
    expectExited(failed);
    expect(failed.status).toBe(1);
    expect(failed.stderr).toContain("fixture unavailable");

    const invalidBundles: ReadonlyArray<readonly [string, unknown]> = [
      ["version", { version: "1", roots: {}, commands: [] }],
      ["negative-version", { version: -1, roots: {}, commands: [] }],
      ["roots", { version: 1, roots: [], commands: [] }],
      [
        "unsafe-root",
        {
          version: 1,
          roots: { "not-safe": { $schema: "https://json-schema.org/draft/2020-12/schema" } },
          commands: [],
        },
      ],
      ["schema", { version: 1, roots: { Broken: { type: "object" } }, commands: [] }],
      ["commands", { version: 1, roots: {}, commands: [1] }],
      ["duplicate-commands", { version: 1, roots: {}, commands: ["schema", "schema"] }],
    ];
    for (const [name, bundle] of invalidBundles) {
      const result = generateWith(emitter(fixtures, name, JSON.stringify(bundle)), fixtures);
      expectExited(result);
      expect(result.status).toBe(1);
      expect(result.stderr).toContain("binary emitted an invalid schema bundle");
    }

    if (process.platform !== "win32") {
      const signalled = resolve(fixtures, "signalled");
      writeFileSync(signalled, "#!/usr/bin/env node\nprocess.kill(process.pid, 'SIGTERM');\n");
      chmodSync(signalled, 0o755);
      const signalFailure = generateWith(signalled, fixtures);
      expectExited(signalFailure);
      expect(signalFailure.status).toBe(1);
      expect(signalFailure.stderr).toContain("signal SIGTERM");
      expect(signalFailure.stderr).toContain("next: build the onetaskgraph binary");
    }
  } finally {
    rmSync(fixtures, { recursive: true, force: true });
  }
});

test("generator reports uncompileable roots and generated-file write failures", () => {
  const fixtures = mkdtempSync(resolve(tmpdir(), "onetaskgraph-generator-failures-"));
  const generated = resolve(fixtures, "generated");
  mkdirSync(generated);
  try {
    const invalidSchema = JSON.stringify({
      version: 1,
      roots: {
        Broken: {
          $schema: "https://json-schema.org/draft/2020-12/schema",
          $ref: "#/definitions/Missing",
        },
      },
      commands: ["schema"],
    });
    const compileFailure = generateWith(
      emitter(fixtures, "invalid-schema", invalidSchema),
      generated,
    );
    expectExited(compileFailure);
    expect(compileFailure.status).toBe(1);
    expect(compileFailure.stderr).toContain("root Broken is not compilable JSON Schema");

    const validBundle = JSON.stringify({
      version: 1,
      roots: {
        Empty: { $schema: "https://json-schema.org/draft/2020-12/schema", type: "object" },
      },
      commands: ["schema"],
    });
    mkdirSync(resolve(generated, "models.ts"));
    const writeFailure = generateWith(emitter(fixtures, "valid", validBundle), generated);
    expectExited(writeFailure);
    expect(writeFailure.status).toBe(1);
    expect(writeFailure.stderr).toContain("could not write");
    expect(writeFailure.stderr).toContain("next: check directory permissions");
  } finally {
    rmSync(fixtures, { recursive: true, force: true });
  }
});

test("every command's response root is the one the Python generator maps it to", () => {
  // Both SDKs keep a table of which schema root each command answers with. The Python one is
  // held to the binary on every generation, and each client validates every real response
  // against its own; this holds the two tables to each other, so neither can drift alone.
  const source = readFileSync(resolve(packageRoot, "../python/generate.py"), "utf8");
  const start = source.indexOf("RESPONSE_ROOTS = {");
  const block = source.slice(start, source.indexOf("\n}\n", start));
  const python = Object.fromEntries(
    [...block.matchAll(/^\s+"(\w+)": "(\w+)",$/gm)].map(([, verb, root]) => [verb, root]),
  );
  const typescript = Object.fromEntries(
    Object.entries(commandResponseRoots).map(([command, root]) => [
      command.replace(/[ -]/g, "_"),
      root,
    ]),
  );
  expect(Object.keys(python).length).toBeGreaterThan(30);
  // Python types `sources list` as a list of `SourceListing`, where this client names the list
  // root the bundle carries for it.
  expect({ ...typescript, sources_list: "SourceListing" }).toEqual(python);
  expect(typescript.sources_list).toBe("SourceListings");

  // And the other shapes a command answers in, which each client accepts beside its root.
  const alternates = source.slice(source.indexOf("ALTERNATE_ROOTS"));
  const pythonAlternates = Object.fromEntries(
    [...alternates.slice(0, alternates.indexOf("\n}\n")).matchAll(/"(\w+)": \(([^)]*)\)/g)].map(
      ([, verb, roots]) => [verb, [...(roots ?? "").matchAll(/"(\w+)"/g)].map(([, root]) => root)],
    ),
  );
  expect(Object.keys(pythonAlternates)).toEqual([
    "sources_fields",
    "project_attestation_check",
    "project_create",
  ]);
  expect(
    Object.fromEntries(
      Object.entries(commandAlternateRoots).map(([command, roots]) => [
        command.replace(/[ -]/g, "_"),
        [...roots],
      ]),
    ),
  ).toEqual(pythonAlternates);
});
