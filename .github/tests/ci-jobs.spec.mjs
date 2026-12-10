import "../test-setup.mjs";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { definitions, refusals } from "./workflow-definitions.mjs";

// The pull request's four jobs, read from the workflow files exactly as GitHub reads them.
// Its inputs (the github-workflows project's `ci-jobs` target) are this directory alone, so it
// reads nothing outside it: whether the required checks are still reported needs the run
// graph, which reads files outside it, and is ci-contexts.spec.mjs's.

const FOUR = {
  lint: "ubuntu-latest",
  "test-linux": "ubuntu-latest",
  "test-windows": "windows-latest",
  "test-macos": "macos-latest",
};
const TESTS = ["test-linux", "test-windows", "test-macos"];
// Each job's execution limit. The three test jobs hold 40 minutes, by the user's decision of
// 2026-10-31: passing runs reached 29.8 minutes against 30, so ordinary variance cancelled them.
// test-linux holds 55 on the release pull request alone, where it also runs the pool-maintenance
// step (8 to 12 minutes) after those tests: release run 48056802172 was cancelled at 40 twice
// with every test passed and that step still running.
const RELEASE_LINUX_MINUTES = 55;
const TIMEOUT_MINUTES = {
  lint: 30,
  "test-linux": `\${{ startsWith(github.head_ref, 'release-plz-') && ${RELEASE_LINUX_MINUTES} || 40 }}`,
  "test-windows": 40,
  "test-macos": 40,
};
// The limits a job must not hold instead: its neighbours, the one that was refused before, none
// at all, and for test-linux either of its two limits alone or the pair the other way round.
const OTHER_LIMITS = (id) =>
  typeof TIMEOUT_MINUTES[id] === "number"
    ? [TIMEOUT_MINUTES[id] - 1, TIMEOUT_MINUTES[id] + 1, 45, undefined]
    : [
        40,
        RELEASE_LINUX_MINUTES,
        45,
        undefined,
        `\${{ startsWith(github.head_ref, 'release-plz-') && 40 || ${RELEASE_LINUX_MINUTES} }}`,
        `\${{ startsWith(github.head_ref, 'release-plz-') && ${RELEASE_LINUX_MINUTES + 1} || 40 }}`,
        `\${{ startsWith(github.head_ref, 'release-plz-') && ${RELEASE_LINUX_MINUTES} || 41 }}`,
      ];
// The release branch runs exactly the same four required jobs as every other branch.
const PULL_REQUEST = "github.event_name == 'pull_request'";
const CONDITIONS = {
  lint: PULL_REQUEST,
  "test-linux": PULL_REQUEST,
  "test-windows": PULL_REQUEST,
  "test-macos": PULL_REQUEST,
};
const SCREENCOMP = [
  /^nickderobertis\/screencomp@v\d+\.\d+\.\d+$/,
  /^nickderobertis\/screencomp\/visual-docs@v\d+\.\d+\.\d+$/,
  /^nickderobertis\/screencomp\/visual-docs-pages@v\d+\.\d+\.\d+$/,
  /^nickderobertis\/screencomp\/visual-docs-aggregate@v\d+\.\d+\.\d+$/,
];
const LOCKFILES = [
  "Cargo.lock",
  "bun.lock",
  "uv.lock",
  "sdks/python/uv.lock",
  ".github/bun.lock",
  "rust-toolchain.toml",
];
// What each cache restores, and every input that produced it (a lockfile as hashFiles names
// it). A cache whose path is not
// named here is refused: its inputs have to be stated before it can be restored.
const CACHES = [
  {
    path: /onetaskgraph\/tools\/release-plz/,
    produced: ["runner.os", "runner.arch", "steps.pins.outputs.release-plz"],
  },
  {
    path: /cargo-prune-superseded/,
    produced: [
      "runner.os",
      "runner.arch",
      "steps.pins.outputs.prune-superseded",
      "hashFiles('rust-toolchain.toml')",
    ],
  },
];

const steps = (job) => (Array.isArray(job?.steps) ? job.steps : []);
const uses = (step) => (typeof step?.uses === "string" ? step.uses : "");
const exactTools = new Set(
  readFileSync(new URL("../../.tool-versions", import.meta.url), "utf8")
    .split(/\r?\n/)
    .flatMap((line) => line.match(/^(\S+)\s+\d+\.\d+\.\d+$/)?.slice(1) ?? []),
);

function toolPinProblems(all) {
  const found = [];
  for (const [file, workflow] of Object.entries(all))
    for (const [name, job] of Object.entries(workflow.jobs ?? {})) {
      const list = steps(job);
      const reader = list.findIndex(
        (step) => step.id === "pins" && step.run === "bash scripts/ci-tool-pins.sh",
      );
      for (const [index, step] of list.entries()) {
        const action = uses(step);
        const expected = action.startsWith("extractions/setup-just@")
          ? ["just-version", "just"]
          : action.startsWith("astral-sh/setup-uv@")
            ? ["version", "uv"]
            : undefined;
        if (expected) {
          const [input, tool] = expected;
          if (
            !exactTools.has(tool) ||
            reader < 0 ||
            reader >= index ||
            step.with?.[input] !== `\${{ steps.pins.outputs.${tool} }}`
          )
            found.push(
              `${file}/${name}: ${tool} must read its exact tracked pin before installation`,
            );
        }
        if (action.startsWith("taiki-e/install-action@"))
          for (const tool of String(step.with?.tool ?? "").split(",")) {
            // Only release provisioning uses this tool; no cached target runs it.
            if (tool === "cargo-semver-checks") continue;
            const toolName = tool.split("@")[0];
            if (
              !exactTools.has(toolName) ||
              reader < 0 ||
              reader >= index ||
              tool !== `${toolName}@\${{ steps.pins.outputs.${toolName} }}`
            )
              found.push(`${file}/${name}: installed tool must read its exact tracked pin`);
          }
      }
    }
  return found;
}

test("workflow-installed check tools read exact tracked pins before installation", () => {
  assert.deepEqual(toolPinProblems(definitions()), []);
});

test("floating installed tools and a missing pin reader are refused", () => {
  for (const action of [
    "extractions/setup-just@",
    "astral-sh/setup-uv@",
    "taiki-e/install-action@",
  ])
    for (const mutation of ["floating", "missing-reader"]) {
      const changed = structuredClone(definitions());
      const list = changed["ci.yml"].jobs.lint.steps;
      if (mutation === "missing-reader")
        list.splice(
          list.findIndex((step) => step.id === "pins"),
          1,
        );
      else delete list.find((step) => uses(step).startsWith(action)).with;
      assert.ok(toolPinProblems(changed).length > 0, `${action}: ${mutation}`);
    }
  const untracked = structuredClone(definitions());
  untracked["ci.yml"].jobs.lint.steps.find((step) =>
    uses(step).startsWith("taiki-e/install-action@"),
  ).with.tool = `cargo-untracked@\${{ steps.pins.outputs.cargo-untracked }}`;
  assert.ok(toolPinProblems(untracked).some((problem) => problem.includes("installed tool")));
});

export function problems(all) {
  const found = [];
  const ci = all["ci.yml"];
  const jobs = ci?.jobs ?? {};
  const pullRequest = ci?.on?.pull_request;
  if (pullRequest === undefined || pullRequest?.types)
    found.push("ci.yml must run on every pull_request event, with no `types` filter");
  for (const [id, runner] of Object.entries(FOUR)) {
    const job = jobs[id];
    if (!job) {
      found.push(`ci.yml has no job \`${id}\``);
      continue;
    }
    if (job.name !== undefined) found.push(`${id} overrides its name; its check context is its id`);
    if (job["timeout-minutes"] !== TIMEOUT_MINUTES[id])
      found.push(`${id} has timeout-minutes other than ${TIMEOUT_MINUTES[id]}`);
    if (job.needs !== undefined) found.push(`${id} has a needs edge`);
    if (job["runs-on"] !== runner) found.push(`${id} runs on ${job["runs-on"]}, not ${runner}`);
    if (job.if !== CONDITIONS[id])
      found.push(`${id} must run on every pull_request event and its condition says otherwise`);
    if (job.strategy !== undefined) found.push(`${id} is a matrix, which splits it into jobs`);
    const recipe = steps(job).filter((step) => step.run === `just ci-${id}`);
    if (recipe.length !== 1) found.push(`${id} does not run its checks through \`just ci-${id}\``);
  }
  for (const [file, workflow] of Object.entries(all))
    for (const [id, job] of Object.entries(workflow?.jobs ?? {}))
      if (file === "ci.yml" && typeof job?.uses === "string" && job.uses.includes("screencomp"))
        found.push(`ci.yml job ${id} runs the visual docs through the reusable workflow`);
  const lint = jobs.lint;
  for (const action of SCREENCOMP)
    if (!steps(lint).some((step) => action.test(uses(step))))
      found.push(`lint does not run ${action.source} as a step`);
  for (const [id, job] of Object.entries(jobs))
    if (
      id !== "lint" &&
      steps(job).some((step) => uses(step).startsWith("nickderobertis/screencomp"))
    )
      found.push(`the visual docs steps left lint for ${id}`);
  if (!steps(lint).some((step) => String(step.run ?? "").includes("scripts/screenshots.sh")))
    found.push("lint does not capture the visual docs");
  const granted = lint?.permissions ?? {};
  for (const [scope, level] of [
    ["contents", "write"],
    ["pull-requests", "write"],
    ["pages", "read"],
  ])
    if (granted[scope] !== level) found.push(`lint does not grant itself ${scope}: ${level}`);
  for (const id of TESTS) {
    const tested = steps(jobs[id]).findIndex((step) => step.run === `just ci-${id}`);
    if (tested >= 0 && steps(jobs[id])[tested].if !== undefined)
      found.push(`${id}'s functional tests must run without a release shortcut`);
    const decided = steps(jobs[id]).findIndex(
      (step) =>
        step.id === "release" &&
        String(step.run ?? "").includes(".github/release-shortcut.mjs decide"),
    );
    if (id === "test-linux") {
      if (decided < 0 || (tested >= 0 && decided > tested))
        found.push("test-linux must decide Rust coverage before its tasks");
      if (
        steps(jobs[id])[tested]?.env?.ONETASKGRAPH_SKIP_RUST_COVERAGE !==
        `\${{ steps.release.outputs.rust_coverage == 'skip' && '1' || '' }}`
      )
        found.push("test-linux must pass only the classified Rust coverage switch");
    } else if (decided >= 0) found.push(`${id} must not consult a coverage shortcut`);
  }
  // test-windows' loopback suites exhaust Windows' default dynamic port range (ci.yml says how).
  const widened = steps(jobs["test-windows"]).findIndex((step) =>
    /netsh int ipv4 set dynamicport tcp start=\d+ num=\d+/.test(String(step.run ?? "")),
  );
  const windowsTests = steps(jobs["test-windows"]).findIndex(
    (step) => step.run === "just ci-test-windows",
  );
  if (widened < 0 || (windowsTests >= 0 && widened > windowsTests))
    found.push("test-windows does not widen the dynamic port range before its tests");
  if (JSON.stringify(lint ?? {}).includes("release-shortcut"))
    found.push("lint consults the release shortcut");
  for (const [file, workflow] of Object.entries(all))
    for (const [id, job] of Object.entries(workflow?.jobs ?? {}))
      for (const step of steps(job)) {
        if (!uses(step).startsWith("actions/cache")) continue;
        const paths = String(step.with?.path ?? "")
          .split("\n")
          .map((line) => line.trim().replace(/^~\//, ""))
          .filter(Boolean);
        for (const keyName of ["key", "restore-keys"]) {
          const key = String(step.with?.[keyName] ?? "");
          if (keyName === "restore-keys" && !key) continue;
          for (const path of paths) {
            const declared = CACHES.find((cache) => cache.path.test(path));
            if (!declared) {
              found.push(`${file} ${id} caches ${path}, whose inputs no rule here states`);
              continue;
            }
            for (const input of declared.produced)
              if (!key.includes(LOCKFILES.includes(input) ? `'${input}'` : input))
                found.push(`${file} ${id} keys ${path} (${keyName}) without ${input}`);
          }
        }
      }
  found.push(...warmerProblems(all, jobs));
  return found;
}

// The Rust cache a new pull request can restore is the one rust-cache-warm.yml saves on main,
// under the shared key each test job restores: a push to main alone, one leg per test job —
// `warm`'s matrix for Linux and Windows, and `warm-macos`, which a release merge skips
// (policy-routing.test.mjs drives that decision over real revisions).
const WARMED = {
  "test-linux": "ubuntu-latest",
  "test-windows": "windows-latest",
  "test-macos": "macos-latest",
};
const toolchainOf = (job) =>
  steps(job).find((step) => uses(step).startsWith("actions-rust-lang/setup-rust-toolchain"));
function warmerProblems(all, jobs) {
  const found = [];
  const warmer = all["rust-cache-warm.yml"];
  const warm = warmer?.jobs?.warm;
  if (!warm) return ["rust-cache-warm.yml has no job `warm`"];
  if (
    JSON.stringify(Object.keys(warmer.on ?? {})) !== '["push"]' ||
    JSON.stringify(warmer.on.push?.branches) !== '["main"]'
  )
    found.push("the Rust cache warmer runs on something other than a push to main");
  // The cache action hashes every installed Rust version, even the runner's unused
  // floating compiler. Its removal must happen before the restore, in every producer
  // and consumer, and under the same condition as the pinned toolchain step.
  for (const [id, job] of [
    ...Object.keys(FOUR).map((id) => [id, jobs[id]]),
    ["warm", warm],
    ["warm-macos", warmer.jobs["warm-macos"]],
  ]) {
    const toolchain = toolchainOf(job);
    const before = steps(job).slice(0, steps(job).indexOf(toolchain));
    if (
      !before.some(
        (step) => step.run === "rustup toolchain uninstall stable" && step.if === toolchain?.if,
      )
    )
      found.push(`${id} must exclude the unused stable toolchain before restoring the build cache`);
  }
  const legs = [...(warm.strategy?.matrix?.include ?? [])];
  if (toolchainOf(warm)?.with?.["cache-shared-key"] !== `\${{ matrix.job }}`)
    found.push("the Rust cache warmer does not save under its leg's job key");
  const mac = warmer.jobs["warm-macos"];
  if (mac) {
    legs.push({ os: mac["runs-on"], job: toolchainOf(mac)?.with?.["cache-shared-key"] });
    if (!steps(mac).some((step) => String(step.run ?? "").includes("scripts/warm-rust-cache.sh")))
      found.push(
        "the Rust cache warmer's macOS leg does not build through scripts/warm-rust-cache.sh",
      );
  }
  for (const [id, os] of Object.entries(WARMED)) {
    if (toolchainOf(jobs[id])?.with?.["cache-shared-key"] !== id)
      found.push(`${id} does not restore the Rust cache under the shared key ${id}`);
    if (!legs.some((leg) => leg.job === id && leg.os === os))
      found.push(`the Rust cache warmer has no ${os} leg saving ${id}'s cache`);
  }
  if (legs.some((leg) => !Object.values(WARMED).includes(leg.os)))
    found.push("the Rust cache warmer runs on a runner no warmed job uses");
  if (!steps(warm).some((step) => String(step.run ?? "").includes("scripts/warm-rust-cache.sh")))
    found.push("the Rust cache warmer does not build through scripts/warm-rust-cache.sh");
  return found;
}

test("the finished workflows hold the four jobs and keyed caches", () => {
  assert.deepEqual(problems(definitions()), []);
});

const refuses = refusals(problems);

test("a job missing, renamed, given a needs edge or another timeout is refused", () => {
  for (const id of Object.keys(FOUR)) {
    refuses((all) => delete all["ci.yml"].jobs[id], new RegExp(`no job \`${id}\``));
    refuses(
      (all) => {
        all["ci.yml"].jobs[`${id}-renamed`] = all["ci.yml"].jobs[id];
        delete all["ci.yml"].jobs[id];
      },
      new RegExp(`no job \`${id}\``),
    );
    refuses((all) => {
      all["ci.yml"].jobs[id].name = `${id} (renamed)`;
    }, /overrides its name/);
    refuses((all) => {
      all["ci.yml"].jobs[id].needs = ["deny"];
    }, /needs edge/);
    const limit = TIMEOUT_MINUTES[id];
    for (const minutes of OTHER_LIMITS(id))
      refuses(
        (all) => {
          all["ci.yml"].jobs[id]["timeout-minutes"] = minutes;
        },
        { test: (problem) => problem.includes(`${id} has timeout-minutes other than ${limit}`) },
      );
    refuses((all) => {
      all["ci.yml"].jobs[id].if = "github.event_name == 'push'";
    }, /every pull_request event/);
  }
});

test("the visual docs capture leaving lint, or running through the reusable workflow, is refused", () => {
  refuses((all) => {
    const lint = all["ci.yml"].jobs.lint;
    const moved = lint.steps.filter((step) => uses(step).startsWith("nickderobertis/screencomp"));
    lint.steps = lint.steps.filter((step) => !moved.includes(step));
    all["ci.yml"].jobs["test-linux"].steps.push(...moved);
  }, /left lint for test-linux/);
  refuses((all) => {
    const lint = all["ci.yml"].jobs.lint;
    lint.steps = lint.steps.filter((step) => !uses(step).startsWith("nickderobertis/screencomp"));
    all["ci.yml"].jobs["visual-docs"] = {
      uses: "nickderobertis/screencomp/.github/workflows/visual-docs-reusable.yml@v0.4.8",
    };
  }, /reusable workflow/);
  refuses((all) => {
    delete all["ci.yml"].jobs.lint.permissions.pages;
  }, /pages: read/);
});

test("a release decision cannot skip functional tests or bypass SDK coverage", () => {
  for (const id of TESTS)
    refuses(
      (all) => {
        all["ci.yml"].jobs[id].steps.find((step) => step.run === `just ci-${id}`).if =
          "steps.release.outputs.tests == 'run'";
      },
      new RegExp(`${id}'s functional tests must run`),
    );
  refuses((all) => {
    all["ci.yml"].jobs["test-linux"].steps = all["ci.yml"].jobs["test-linux"].steps.filter(
      (step) => step.id !== "release",
    );
  }, /must decide Rust coverage/);
  refuses((all) => {
    all["ci.yml"].jobs["test-linux"].steps.find(
      (step) => step.run === "just ci-test-linux",
    ).env.ONETASKGRAPH_SKIP_RUST_COVERAGE = "1";
  }, /only the classified Rust coverage switch/);
  refuses((all) => {
    all["ci.yml"].jobs["test-windows"].steps.push({
      id: "release",
      run: "node .github/release-shortcut.mjs decide",
    });
  }, /must not consult a coverage shortcut/);
  refuses((all) => {
    all["ci.yml"].jobs.lint.steps.push({ run: "node .github/release-shortcut.mjs decide" });
  }, /lint consults/);
});

test("a cache key omitting the lockfile or the pinned tool version it depends on is refused", () => {
  const cacheOf = (all, job, pattern) =>
    all["ci.yml"].jobs[job].steps.find(
      (step) => uses(step).startsWith("actions/cache") && pattern.test(String(step.with.path)),
    );
  for (const job of Object.keys(FOUR)) {
    refuses((all) => {
      const step = cacheOf(all, job, /release-plz/);
      step.with.key = `release-plz-\${{ runner.os }}-\${{ runner.arch }}`;
    }, /without steps\.pins\.outputs\.release-plz/);
    refuses((all) => {
      const step = cacheOf(all, job, /prune-superseded/);
      step.with.key = step.with.key.replace(`-\${{ hashFiles('rust-toolchain.toml') }}`, "");
    }, /without hashFiles\('rust-toolchain\.toml'\)/);
    refuses((all) => {
      const step = cacheOf(all, job, /prune-superseded/);
      step.with.key = step.with.key.replace(`\${{ steps.pins.outputs.prune-superseded }}`, "");
    }, /without steps\.pins\.outputs\.prune-superseded/);
  }
  refuses((all) => {
    all["ci.yml"].jobs.lint.steps.push({
      uses: "actions/cache@v6",
      with: { path: "target", key: `target-\${{ runner.os }}` },
    });
  }, /caches target, whose inputs no rule here states/);
});

test("test-windows' tests running without the widened dynamic port range is refused", () => {
  refuses((all) => {
    const job = all["ci.yml"].jobs["test-windows"];
    job.steps = job.steps.filter((step) => !String(step.run ?? "").includes("dynamicport"));
  }, /does not widen the dynamic port range/);
  refuses((all) => {
    const job = all["ci.yml"].jobs["test-windows"];
    const widen = job.steps.findIndex((step) => String(step.run ?? "").includes("dynamicport"));
    job.steps.push(job.steps.splice(widen, 1)[0]);
  }, /does not widen the dynamic port range before its tests/);
});

test("the Rust cache warmer parting from the key a test job restores is refused", () => {
  refuses((all) => {
    all["ci.yml"].jobs["test-windows"].steps.find((step) =>
      uses(step).startsWith("actions-rust-lang/setup-rust-toolchain"),
    ).with = {};
  }, /test-windows does not restore the Rust cache under the shared key/);
  refuses((all) => {
    all["rust-cache-warm.yml"].jobs.warm.strategy.matrix.include[0].job = "test-linux-renamed";
  }, /no ubuntu-latest leg saving test-linux's cache/);
  refuses((all) => {
    all["rust-cache-warm.yml"].jobs.warm.strategy.matrix.include.push({
      os: "ubuntu-24.04-arm",
      job: "test-linux",
    });
  }, /a runner no warmed job uses/);
  refuses((all) => {
    delete all["rust-cache-warm.yml"].jobs["warm-macos"];
  }, /no macos-latest leg saving test-macos's cache/);
  refuses((all) => {
    all["rust-cache-warm.yml"].jobs["warm-macos"].steps.find((step) =>
      step.run?.includes("scripts/warm-rust-cache.sh"),
    ).run = "cargo build";
  }, /macOS leg does not build through scripts\/warm-rust-cache.sh/);
  refuses((all) => {
    all["rust-cache-warm.yml"].on = { push: { branches: ["main"] }, pull_request: null };
  }, /other than a push to main/);
  refuses((all) => {
    delete all["rust-cache-warm.yml"];
  }, /has no job `warm`/);
});

test("the unused floating compiler cannot invalidate a pinned build cache", () => {
  for (const [file, id] of [
    ...Object.keys(FOUR).map((id) => ["ci.yml", id]),
    ["rust-cache-warm.yml", "warm"],
    ["rust-cache-warm.yml", "warm-macos"],
  ]) {
    refuses((all) => {
      const job = all[file].jobs[id];
      job.steps = job.steps.filter((step) => step.run !== "rustup toolchain uninstall stable");
    }, /must exclude the unused stable toolchain before restoring the build cache/);
  }
  refuses((all) => {
    const job = all["ci.yml"].jobs["test-linux"];
    const at = job.steps.findIndex((step) => step.run === "rustup toolchain uninstall stable");
    job.steps.push(...job.steps.splice(at, 1));
  }, /must exclude the unused stable toolchain before restoring the build cache/);
  refuses((all) => {
    all["ci.yml"].jobs["test-linux"].steps.find(
      (step) => step.run === "rustup toolchain uninstall stable",
    ).if = "false";
  }, /must exclude the unused stable toolchain before restoring the build cache/);
});

// The contract reads .github alone; its execution tools additionally require their
// tracked version file, as every cached target does.
test("the contract's target is keyed on .github and the required execution tool pins", () => {
  const project = JSON.parse(readFileSync(new URL("../project.json", import.meta.url), "utf8"));
  assert.deepEqual(contractInputProblems(project), []);
  const broadened = structuredClone(project);
  broadened.namedInputs.default.push("{workspaceRoot}/screencomp.toml");
  assert.match(contractInputProblems(broadened).join("\n"), /screencomp\.toml/);
  const named = structuredClone(project);
  named.targets["ci-jobs"].inputs = ["workflowGraph"];
  assert.match(contractInputProblems(named).join("\n"), /workspaceRoot/);
  const runtime = structuredClone(project);
  runtime.targets["ci-jobs"].inputs.push({ runtime: "cat Cargo.toml" });
  assert.match(contractInputProblems(runtime).join("\n"), /Cargo\.toml/);
  assert.deepEqual(importProblems(import.meta.url), []);
  assert.match(
    importProblems(import.meta.url, 'import { graph } from "../workflow-graph.mjs";').join("\n"),
    /workflow-graph\.mjs/,
  );
});

// Every input `ci-jobs` resolves to, named inputs expanded, that is not under its own root.
function contractInputProblems(project) {
  const expand = (inputs) =>
    inputs.flatMap((input) =>
      typeof input === "string" && project.namedInputs?.[input]
        ? expand(project.namedInputs[input])
        : [input],
    );
  return expand(project.targets["ci-jobs"].inputs ?? ["default"])
    .filter(
      (input) => JSON.stringify(input) !== JSON.stringify({ runtime: "node -p process.platform" }),
    )
    .filter((input) => typeof input !== "string" || !/^!?\{projectRoot\}\//.test(input))
    .filter((input) => input !== "{workspaceRoot}/.tool-versions")
    .filter((input) => input !== "versionFreeNpm")
    .map((input) => `ci-jobs is keyed on ${JSON.stringify(input)}, outside .github`);
}

// The spec's relative imports, followed through every local module: each stays in .github and
// none is workflow-graph.mjs, which reads files from the repository root.
function importProblems(url, prepended = "") {
  const found = [];
  const seen = new Set();
  const githubRoot = new URL("../", import.meta.url).href;
  const visit = (module, text) => {
    if (seen.has(module)) return;
    seen.add(module);
    for (const [, specifier] of text.matchAll(
      /^\s*(?:import|export)\b[^;]*?\bfrom\s+"([^"]+)"/gm,
    )) {
      if (!specifier.startsWith(".")) continue;
      const target = new URL(specifier, module).href;
      if (!target.startsWith(githubRoot) || target.endsWith("/workflow-graph.mjs"))
        found.push(`${module.slice(githubRoot.length)} imports ${specifier}`);
      else visit(target, readFileSync(new URL(target), "utf8"));
    }
  };
  visit(url, prepended + readFileSync(new URL(url), "utf8"));
  return found;
}

// test-windows provisions its five tools with no `unzip` in reach, on every image: Windows image
// 20261207.335.1 has none on Git Bash's path, taiki-e/install-action unpacks a `.zip` with it,
// and only the runs that drew that image used to prove the provisioning did not need it. So a
// step moves every `unzip` aside before the first installer, a step after the last one refuses
// an `unzip` still in reach and checks each tool runs at the version scripts/ci-tool-pins.sh
// read, and only then is it put back. install-action installs cargo-binstall at its latest
// whatever version it is given, so that tool cannot come from it at a pin.
const WINDOWS_TOOLS = [
  ["cargo-llvm-cov", "cargo llvm-cov --version"],
  ["cargo-nextest", "cargo nextest --version"],
  ["cargo-machete", "cargo machete --version"],
  ["cargo-deny", "cargo deny --version"],
  ["cargo-binstall", "cargo binstall -V"],
];
const envName = (tool) => `${tool.replaceAll("-", "_").toUpperCase()}_VERSION`;
const pinOutput = (tool) => `\${{ steps.pins.outputs.${tool} }}`;
const SEMVER = /\d+\.\d+\.\d+/;

export function windowsProvisioningProblems(all) {
  const found = [];
  const list = steps(all["ci.yml"]?.jobs?.["test-windows"]);
  const at = (id) => list.findIndex((step) => step.id === id);
  const pins = list.findIndex(
    (step) => step.id === "pins" && step.run === "bash scripts/ci-tool-pins.sh",
  );
  const hide = at("unzip-out-of-reach");
  const check = at("provisioned-tools");
  const back = at("unzip-back");
  const bootstrap = list.findIndex((step) => String(step.run ?? "").startsWith("just bootstrap"));
  const hideRun = String(list[hide]?.run ?? "");
  if (
    hide < 0 ||
    list[hide].shell !== "bash" ||
    !/type -aP unzip/.test(hideRun) ||
    !/\bmv -- /.test(hideRun)
  )
    found.push(
      "test-windows does not move every unzip its bash could find aside before provisioning",
    );
  // A step that can be skipped, or whose failure is ignored, guards nothing on the run that skips
  // it: each of these has to run, and fail the job, on every run.
  const unconditional = (step, what) => {
    if (step === undefined) return;
    if (step.if !== undefined)
      found.push(`test-windows ${what} only when '${step.if}' holds, not on every run`);
    if (step["continue-on-error"] !== undefined && step["continue-on-error"] !== false)
      found.push(`test-windows ${what} with its failure ignored`);
  };
  unconditional(list[hide], "moves unzip out of the provisioning's reach");
  unconditional(list[check], "checks the provisioned tools");
  const installed = new Map();
  for (const [index, step] of list.entries()) {
    if (index === check) continue;
    const text = JSON.stringify({ run: step.run, with: step.with, env: step.env });
    const installs = [];
    if (uses(step).startsWith("taiki-e/install-action@")) {
      for (const entry of String(step.with?.tool ?? "").split(",")) {
        const name = entry.split("@")[0];
        if (!WINDOWS_TOOLS.some(([tool]) => tool === name)) continue;
        installs.push(name);
        if (name === "cargo-binstall")
          found.push(
            "test-windows installs cargo-binstall through install-action, which floats it to latest",
          );
        else if (entry !== `${name}@${pinOutput(name)}`)
          found.push(`test-windows installs ${name} at '${entry}', not its pin output`);
      }
    } else
      for (const [tool] of WINDOWS_TOOLS) {
        if (!text.includes(tool)) continue;
        installs.push(tool);
        if (
          step.env?.[envName(tool)] !== pinOutput(tool) ||
          !String(step.run ?? "").includes(envName(tool)) ||
          SEMVER.test(text) ||
          /latest/.test(text)
        )
          found.push(`test-windows installs ${tool} at something other than its pin output`);
      }
    if (installs.length > 0) unconditional(step, `installs ${installs.join(", ")}`);
    for (const tool of installs) {
      installed.set(tool, (installed.get(tool) ?? 0) + 1);
      if (hide < 0 || index < hide || (check >= 0 && index > check) || (back >= 0 && index > back))
        found.push(`test-windows installs ${tool} where an unzip of the runner's could be found`);
      if (pins < 0 || index < pins)
        found.push(`test-windows installs ${tool} before reading its pin`);
    }
  }
  for (const [tool] of WINDOWS_TOOLS)
    if (installed.get(tool) !== 1)
      found.push(`test-windows installs ${tool} ${installed.get(tool) ?? 0} times, not once`);
  const checker = list[check];
  const checkRun = String(checker?.run ?? "");
  if (check < 0 || checker.shell !== "bash" || !/type -P unzip/.test(checkRun))
    found.push(
      "test-windows does not refuse an unzip still in reach once its tools are provisioned",
    );
  for (const [tool, command] of WINDOWS_TOOLS)
    if (
      checker?.env?.[envName(tool)] !== pinOutput(tool) ||
      !checkRun.includes(`check ${tool} "$${envName(tool)}" ${command}`)
    )
      found.push(`test-windows does not check ${tool} runs at its pin output`);
  if (
    SEMVER.test(JSON.stringify(checker?.env ?? {})) ||
    /latest/.test(JSON.stringify(checker?.env ?? {}))
  )
    found.push("test-windows checks a tool against a version other than its pin output");
  if (
    back < 0 ||
    back < check ||
    (bootstrap >= 0 && back > bootstrap) ||
    !String(list[back]?.run ?? "").includes("unzip-moved-aside")
  )
    found.push("test-windows does not put each unzip back after the check and before Bootstrap");
  return found;
}

test("test-windows provisions its five tools at their pins with no unzip in reach", () => {
  assert.deepEqual(windowsProvisioningProblems(definitions()), []);
});

test("test-windows provisioning that could find unzip, floats or hard-codes a version is refused", () => {
  const job = (all) => all["ci.yml"].jobs["test-windows"];
  const mutate = (change) => {
    const all = structuredClone(definitions());
    change(steps(job(all)), all);
    return windowsProvisioningProblems(all);
  };
  const find = (list, id) => list.find((step) => step.id === id);
  const action = (list) => list.find((step) => uses(step).startsWith("taiki-e/install-action@"));
  const cases = {
    // The provisioning before this guard: one install-action step for all five tools.
    "the old provisioning restored": (list) => {
      action(list).with.tool = WINDOWS_TOOLS.map(([tool]) => `${tool}@${pinOutput(tool)}`).join(
        ",",
      );
      for (const id of ["unzip-out-of-reach", "cargo-binstall", "provisioned-tools", "unzip-back"])
        list.splice(list.indexOf(find(list, id)), 1);
    },
    "no unzip moved aside": (list) =>
      list.splice(list.indexOf(find(list, "unzip-out-of-reach")), 1),
    "unzip moved aside after install-action": (list) => {
      const [hide] = list.splice(list.indexOf(find(list, "unzip-out-of-reach")), 1);
      list.splice(list.indexOf(action(list)) + 1, 0, hide);
    },
    "unzip put back before the check": (list) => {
      const [back] = list.splice(list.indexOf(find(list, "unzip-back")), 1);
      list.splice(list.indexOf(find(list, "provisioned-tools")), 0, back);
    },
    "no unzip refused at the check": (list) => {
      const checker = find(list, "provisioned-tools");
      checker.run = checker.run.replaceAll("type -P unzip", "true");
    },
    "cargo-binstall through install-action at its pin": (list) => {
      action(list).with.tool += `,cargo-binstall@${pinOutput("cargo-binstall")}`;
      list.splice(list.indexOf(find(list, "cargo-binstall")), 1);
    },
    "a floating cargo-deny": (list) => {
      const step = action(list);
      step.with.tool = step.with.tool.replace(
        `cargo-deny@${pinOutput("cargo-deny")}`,
        "cargo-deny",
      );
    },
    "a floating cargo-binstall download": (list) => {
      find(list, "cargo-binstall").env.CARGO_BINSTALL_VERSION = "latest";
    },
    "a hard-coded cargo-nextest": (list) => {
      const step = action(list);
      step.with.tool = step.with.tool.replace(
        `cargo-nextest@${pinOutput("cargo-nextest")}`,
        "cargo-nextest@0.9.150",
      );
    },
    "a hard-coded cargo-binstall download": (list) => {
      find(list, "cargo-binstall").env.CARGO_BINSTALL_VERSION = "1.26.2";
    },
    "a hard-coded version in the download's URL": (list) => {
      const step = find(list, "cargo-binstall");
      step.run = step.run.replace("v$env:CARGO_BINSTALL_VERSION", "v1.26.2");
    },
    "a hard-coded version checked": (list) => {
      find(list, "provisioned-tools").env.CARGO_LLVM_COV_VERSION = "0.9.1";
    },
    "a floating version checked": (list) => {
      find(list, "provisioned-tools").env.CARGO_BINSTALL_VERSION = "latest";
    },
    "a tool left unchecked": (list) => {
      const checker = find(list, "provisioned-tools");
      checker.run = checker.run.replace(/^\s*check cargo-machete .*$/m, "");
    },
  };
  for (const [name, change] of Object.entries(cases)) assert.ok(mutate(change).length > 0, name);
});

test("test-windows skipping, or ignoring, its unzip removal, an installer or its tool check is refused", () => {
  const mutate = (id, change) => {
    const all = structuredClone(definitions());
    const list = steps(all["ci.yml"].jobs["test-windows"]);
    change(
      id === "install-action"
        ? list.find((step) => uses(step).startsWith("taiki-e/install-action@"))
        : list.find((step) => step.id === id),
    );
    return windowsProvisioningProblems(all);
  };
  const what = {
    "unzip-out-of-reach": "moves unzip out of the provisioning's reach",
    "provisioned-tools": "checks the provisioned tools",
    "install-action": "installs cargo-llvm-cov, cargo-nextest, cargo-machete, cargo-deny",
    "cargo-binstall": "installs cargo-binstall",
  };
  for (const [id, does] of Object.entries(what)) {
    for (const condition of ["false", `\${{ github.event.pull_request.draft }}`, "always()"])
      assert.deepEqual(
        mutate(id, (step) => {
          step.if = condition;
        }),
        [`test-windows ${does} only when '${condition}' holds, not on every run`],
        `${id} if: ${condition}`,
      );
    assert.deepEqual(
      mutate(id, (step) => {
        step["continue-on-error"] = true;
      }),
      [`test-windows ${does} with its failure ignored`],
      `${id} continue-on-error`,
    );
  }
});
