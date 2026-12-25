import "../test-setup.mjs";
// The CD jobs' recipes, driven the way the release workflow drives them: the real
// `just release-<job>` recipes, the real maturin, npm, uv, pip and cargo, and
// scripts/loopback-release-registries.py standing in for the GitHub Release, PyPI, npm and
// crates.io. Only the Linux recipe builds here — it is the one this host can build and run —
// and the macOS and Windows publications are driven over stand-in files bearing their planned
// names, which is all a registry reads. Elsewhere these journeys skip, naming the job that
// drives its own platform on every release.
import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { stripVTControlCharacters } from "node:util";
import { root } from "../workflow-graph.mjs";

const checkout = fileURLToPath(root);
const skip =
  process.platform === "linux" && process.arch === "x64"
    ? false
    : "the Linux recipe builds and installs x86_64 Linux artifacts natively; build-linux-arm64, build-macos and build-windows drive their own on every release";
const version = JSON.parse(readFileSync(join(checkout, "npm/cli/package.json"), "utf8")).version;
const tag = `v${version}`;
const scratch = mkdtempSync(join(tmpdir(), "release-cd-"));
const dist = join(scratch, "dist");
const log = join(scratch, "commands.log");
const publicationBuildDirs = join(scratch, "publication-build-directories.log");
let double;
let ports;

function plan(platform, planTag = tag) {
  return JSON.parse(
    execFileSync(
      "python3",
      ["scripts/release_cd.py", "--platform", platform, "plan", "--tag", planTag],
      {
        cwd: checkout,
        encoding: "utf8",
      },
    ),
  );
}
const sha256 = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");

// A packaged crate names its siblings on crates.io, so `cargo publish`'s verification build
// would compile the binary against whatever crates.io holds at this version — a release
// that predates the tree once the tree's version is published — rather than against the
// siblings this run just sent. So a publication resolves crates.io through the double, which
// answers this repository's crates itself and every other one from crates.io, as its header
// says. Its cache sits in the scratch directory because the double's port, and with it the
// cache directory cargo names, is new on every run; the host's own cargo configuration is
// carried over.
const cargoHome = join(scratch, "cargo-home");
const hostCargoConfig = join(process.env.CARGO_HOME || join(homedir(), ".cargo"), "config.toml");
mkdirSync(cargoHome);
if (existsSync(hostCargoConfig))
  writeFileSync(join(cargoHome, "config.toml"), readFileSync(hostCargoConfig));
const cargoPublication = `if [ "$1" = publish ]; then printf '%s\\n' "$CARGO_BUILD_BUILD_DIR" >> "${publicationBuildDirs}"; export CARGO_HOME="${cargoHome}"; set -- "$@" --config 'source.crates-io.replace-with="release-double"'; fi`;
// Optimising this workspace's crates is most of the release build's CPU, beside every other suite of
// test-linux, and nothing asserted here reads it, so the build maturin starts leaves them
// unoptimised. Dependencies keep the release profile, whose units the job's Rust cache restores, and
// `lint` builds the whole profile as it ships on every pull request (scripts:distribution-test).
const members = JSON.parse(
  execFileSync("cargo", ["metadata", "--no-deps", "--format-version", "1", "--locked"], {
    cwd: checkout,
    encoding: "utf8",
    maxBuffer: 1 << 26,
  }),
).packages.map((member) => member.name);
const unoptimised = members
  .map((name) => `--config 'profile.release.package.${name}.opt-level=0'`)
  .join(" ");
const cargoReleaseBuild = `if [ "$1" = rustc ]; then set -- ${unoptimised} "$@"; fi`;

// A stand-in for each tool a publication could go through, recording every invocation and
// handing it to the real one; `extra` lets a journey make one of them fail.
function shims(directory, extra = {}) {
  mkdirSync(directory, { recursive: true });
  for (const name of ["uv", "npm", "cargo", "gh", "curl"]) {
    const real = spawnSync("bash", ["-c", `command -v ${name}`], {
      encoding: "utf8",
    }).stdout.trim();
    if (!real) continue;
    const path = join(directory, name);
    writeFileSync(
      path,
      `#!/bin/sh\nprintf '%s %s\\n' ${name} "$*" >> "${log}"\n${typeof extra[name] === "function" ? extra[name](real) : extra[name] || ""}\n${name === "cargo" ? `${cargoReleaseBuild}\n${cargoPublication}` : ""}\nexec "${real}" "$@"\n`,
    );
    chmodSync(path, 0o755);
  }
  return directory;
}
function invocations() {
  return existsSync(log) ? readFileSync(log, "utf8").split("\n").filter(Boolean) : [];
}
// The release builds here write a target directory of their own, sharing the checkout's as
// cargo's build directory: maturin stages under <target directory>/maturin, and the CLI-wheel
// lock is that directory's, so these journeys neither share staging with nor wait on a
// distribution journey building into the checkout's target beside them.
const ownTarget = {
  CARGO_TARGET_DIR: join(checkout, "target", "release-cd"),
  CARGO_BUILD_BUILD_DIR: join(checkout, "target"),
};
// With ONETASKGRAPH_CD_TIMINGS=1, which test-linux sets (scripts/ci-job.sh), each recipe call
// names its seconds on standard error, so the job's log says which phase of a journey is slow.
function recipe(job, args, env = {}) {
  const started = Date.now();
  const result = spawnSync("just", [`release-${job}`, ...args], {
    cwd: checkout,
    encoding: "utf8",
    env: {
      ...process.env,
      ...ownTarget,
      PATH: `${shims(join(scratch, "shims"))}:${process.env.PATH}`,
      ...env,
    },
    maxBuffer: 1 << 26,
  });
  if (process.env.ONETASKGRAPH_CD_TIMINGS === "1")
    process.stderr.write(
      `release-cd timing: ${((Date.now() - started) / 1000).toFixed(1)}s release-${job} ${args.join(" ")}\n`,
    );
  return { status: result.status, output: `${result.stdout}${result.stderr}` };
}
// A run still going after `bound` is stopped and fails with what it wrote and the build
// processes alive then, so a release build that hangs on the hosted runner says what it
// waited on before the job's own timeout.
function runAsync(command, args, env, bound = 15 * 60 * 1000) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, {
      cwd: checkout,
      env: { ...process.env, ...ownTarget, ...env },
      detached: true,
    });
    let output = "";
    child.stdout.on("data", (data) => {
      output += data;
    });
    child.stderr.on("data", (data) => {
      output += data;
    });
    const timer = setTimeout(() => {
      const alive = spawnSync("ps", ["-eo", "pid,ppid,etime,args"], { encoding: "utf8" })
        .stdout.split("\n")
        .filter((line) => /cargo|rustc|maturin|\buv\b/.test(line))
        .join("\n");
      output += `\nbuild processes alive then:\n${alive}\n${command} ${args.join(" ")} was still running after ${bound / 1000} s`;
      // The process group this spawn started, and nothing else.
      process.kill(-child.pid, "SIGKILL");
    }, bound);
    child.on("error", reject);
    child.on("close", (status) => {
      clearTimeout(timer);
      resolve({ status, output });
    });
  });
}

function wheelBuildProbe(real) {
  return `case "$*" in
  *"maturin build"*)
    mkdir "${scratch}/wheel-active" || { echo 'CLI wheel builds overlapped' >&2; exit 97; }
    trap 'rmdir "${scratch}/wheel-active"' EXIT
    printf '%s\\n' "$WHEEL_BUILD_CALLER" >> "${scratch}/wheel-builds.log"
    [ "\${FAIL_CLI_WHEEL_BUILD:-}" != 1 ] || exit 37
    sleep 1
    "${real}" "$@"
    exit $?
    ;;
esac`;
}

function expectStatus(result, status, what) {
  assert.equal(result.status, status, `${what}:\n${result.output.slice(-12000)}`);
}

function control(value, state = join(scratch, "registries")) {
  writeFileSync(join(state, "control.json"), JSON.stringify(value));
}
function requests(state = join(scratch, "registries")) {
  const path = join(state, "requests.jsonl");
  return existsSync(path)
    ? readFileSync(path, "utf8")
        .split("\n")
        .filter(Boolean)
        .map((line) => JSON.parse(line))
    : [];
}
// Every registry address, pointed at the double; unset, each is the real registry.
function registries(at = ports) {
  const main = `http://127.0.0.1:${at.main}`;
  return {
    GITHUB_API_URL: `${main}/github/api`,
    GITHUB_REPOSITORY: "nickderobertis/onetaskgraph",
    GH_TOKEN: "fixture-token",
    UV_PUBLISH_TOKEN: "fixture-token",
    ONETASKGRAPH_PYPI_UPLOAD_URL: `${main}/pypi/legacy/`,
    ONETASKGRAPH_PYPI_SIMPLE_URL: `${main}/pypi/simple/`,
    NPM_REGISTRY: `${main}/npm/`,
    NODE_AUTH_TOKEN: "fixture-token",
    npm_config_cache: join(scratch, "npm-cache"),
    ONETASKGRAPH_RELEASE_BASE_URL: `${main}/github/download`,
    ONETASKGRAPH_CHECKSUM_BASE_URL: `http://127.0.0.1:${at.checksums}/github/download`,
    ONETASKGRAPH_CARGO_REGISTRY: "release-double",
    CARGO_REGISTRIES_RELEASE_DOUBLE_INDEX: `sparse+${main}/crates/index/`,
    CARGO_REGISTRIES_RELEASE_DOUBLE_TOKEN: "fixture-token",
    ONETASKGRAPH_CRATES_API_BASE_URL: `${main}/crates/api/v1/crates`,
    ONETASKGRAPH_CRATES_INDEX_URL: `sparse+${main}/crates/index/`,
    CARGO_REGISTRY_TOKEN: "",
  };
}

async function startDouble(state) {
  mkdirSync(state);
  const started = spawn("python3", ["scripts/loopback-release-registries.py", state], {
    cwd: checkout,
    stdio: ["ignore", "ignore", "inherit"],
  });
  for (let waited = 0; !existsSync(join(state, "ports.json")); waited += 100) {
    assert.ok(waited < 30000, "the registry double never reported its ports");
    assert.equal(started.exitCode, null, "the registry double exited before it bound");
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  return { process: started, ports: JSON.parse(readFileSync(join(state, "ports.json"), "utf8")) };
}

before(async () => {
  if (skip) return;
  ({ process: double, ports } = await startDouble(join(scratch, "registries")));
});
after(() => {
  double?.kill();
  rmSync(scratch, { recursive: true, force: true });
});

test("the Linux recipe builds once, packages every artifact from that binary, installs them and publishes nothing in its dry run", {
  skip,
}, async () => {
  const probePath = `${shims(join(scratch, "wheel-probe"), { uv: wheelBuildProbe })}:${process.env.PATH}`;
  const refused = recipe("linux", ["build", "--tag", tag, "--dist", dist], {
    PATH: probePath,
    WHEEL_BUILD_CALLER: "failed",
    FAIL_CLI_WHEEL_BUILD: "1",
  });
  expectStatus(refused, 1, "a failed CLI-wheel build");
  assert.match(refused.output, /maturin.*exit 37/);
  // A failed build names what else held maturin's staging then, so a second build over the
  // same target directory outside the CLI-wheel lock says so rather than a missing file.
  assert.match(refused.output, /release-cd: target\/maturin holds: /);
  const commandOffset = invocations().length;
  const [result, distribution] = await Promise.all([
    runAsync("just", ["release-linux", "run", "--tag", tag, "--dry-run", "--dist", dist], {
      PATH: probePath,
      WHEEL_BUILD_CALLER: "release",
    }),
    runAsync("bash", ["scripts/test-distribution.sh", "--release-build-only"], {
      PATH: probePath,
      WHEEL_BUILD_CALLER: "distribution",
      ONETASKGRAPH_DISTRIBUTION_UNDER_RELATIVE_INTERPRETER: "",
      ONETASKGRAPH_DISTRIBUTION_JOURNEY_LOCKED: "",
    }),
  ]);
  expectStatus(result, 0, "the Linux recipe's dry run beside the distribution build");
  expectStatus(distribution, 0, "the concurrent distribution build after a failure");
  assert.deepEqual(
    readFileSync(join(scratch, "wheel-builds.log"), "utf8").trim().split("\n").sort(),
    ["distribution", "failed", "release"],
  );
  const commands = invocations().slice(commandOffset);
  const builds = commands.filter((line) => /^uv tool run .* maturin build /.test(line));
  assert.equal(builds.length, 2, "one build per consumer, without overlap");
  assert.match(builds[0], /--target x86_64-unknown-linux-gnu/);
  assert.ok(
    !commands.some((line) => /^(uv publish|npm publish|cargo publish|gh |curl )/.test(line)),
  );
  const planned = plan("linux");
  for (const artifact of planned)
    assert.match(
      result.output,
      new RegExp(
        `would publish (?:[^\\n;]*, )?${artifact.file.replaceAll(".", "\\.")}(?:, [^\\n;]*)? to ${artifact.registry}\\b`,
      ),
    );
  // The whole run reports itself on one line, naming each registry's files.
  assert.deepEqual(result.output.match(/^release-cd: .*$/gm), [
    result.output.match(/^release-cd: built linux for v[^;\n]*; dry run: .*$/m)?.[0],
  ]);
  // What it built is what v0.7.1 published for this target, at this version.
  const published = JSON.parse(
    readFileSync(join(checkout, ".github/tests/fixtures/v0.7.1-published.json"), "utf8"),
  );
  const golden = JSON.parse(
    JSON.stringify(published.targets["x86_64-unknown-linux-gnu"]).replaceAll("0.7.1", version),
  );
  assert.deepEqual(readdirSync(join(dist, "assets")).sort(), [...golden.assets].sort());
  assert.deepEqual(readdirSync(join(dist, "wheels/x86_64-unknown-linux-gnu")), [golden.wheel]);
  const carrier = `onetaskgraph-cli-linux-x64-${version}.tgz`;
  assert.deepEqual(readdirSync(join(dist, "carriers/linux-x64")), [carrier]);
  // One binary: the bytes inside the archive, the wheel and the npm package are the build's,
  // the wheel is tagged and the binary linked no later than the glibc floor v0.7.1 had.
  const inspected = JSON.parse(
    execFileSync(
      "python3",
      [
        "-c",
        `import hashlib, io, json, re, sys, tarfile, zipfile
assets, wheel, carrier = sys.argv[1:]
digest = lambda data: hashlib.sha256(data).hexdigest()
with tarfile.open(assets) as packed:
    names = packed.getnames()
    archived = packed.extractfile('onetaskgraph').read()
with zipfile.ZipFile(wheel) as packed:
    wheeled = packed.read(next(n for n in packed.namelist() if n.endswith('.data/scripts/onetaskgraph')))
    tags = [line[5:] for line in packed.read(next(n for n in packed.namelist() if n.endswith('.dist-info/WHEEL'))).decode().splitlines() if line.startswith('Tag: ')]
with tarfile.open(carrier) as packed:
    carried = packed.extractfile('package/bin/onetaskgraph').read()
    manifest = json.load(packed.extractfile('package/package.json'))
glibc = max((int(a), int(b)) for a, b in re.findall(rb'GLIBC_(\\d+)\\.(\\d+)', archived))
print(json.dumps({'names': names, 'digests': [digest(archived), digest(wheeled), digest(carried)], 'tags': tags, 'manifest': manifest, 'glibc': list(glibc)}))`,
        join(
          dist,
          "assets",
          golden.assets.find((name) => name.endsWith(".tar.gz")),
        ),
        join(dist, "wheels/x86_64-unknown-linux-gnu", golden.wheel),
        join(dist, "carriers/linux-x64", carrier),
      ],
      { encoding: "utf8" },
    ),
  );
  assert.deepEqual(inspected.names, ["onetaskgraph"]);
  // The staged wheel owns the canonical bytes; a later maturin build may move the
  // shared target binary as soon as the release build lets its lock go.
  const binary = inspected.digests[1];
  assert.deepEqual(inspected.digests, [binary, binary, binary]);
  assert.deepEqual(inspected.tags, ["py3-none-manylinux_2_39_x86_64"]);
  assert.ok(inspected.glibc[0] === 2 && inspected.glibc[1] <= 39, `links GLIBC ${inspected.glibc}`);
  assert.equal(inspected.manifest.name, golden.npm.name);
  assert.deepEqual(
    [inspected.manifest.os, inspected.manifest.cpu],
    [golden.npm.os, golden.npm.cpu],
  );
  assert.equal(inspected.manifest.version, version);
});

test("a test-install that fails stops the Linux recipe before any publication", { skip }, () => {
  writeFileSync(log, "");
  const failing = shims(join(scratch, "failing-shims"), {
    npm: 'case "$1" in install) echo "simulated test-install failure" >&2; exit 1;; esac',
  });
  // The wheel the Linux recipe built above, so this run starts where the build hands over: the
  // recipe's own packaging, test-install and publication, in its own order, without a second
  // release build of the same tree.
  const failingDist = join(scratch, "dist-failing");
  mkdirSync(failingDist, { recursive: true });
  execFileSync("cp", ["-R", join(dist, "wheels"), join(failingDist, "wheels")]);
  const result = spawnSync(
    "just",
    ["release-linux", "run", "--tag", tag, "--dry-run", "--prebuilt", "--dist", failingDist],
    {
      cwd: checkout,
      encoding: "utf8",
      env: { ...process.env, ...ownTarget, PATH: `${failing}:${process.env.PATH}` },
    },
  );
  const output = `${result.stdout}${result.stderr}`;
  assert.notEqual(result.status, 0, output);
  assert.ok(
    !invocations().some((line) => /maturin build/.test(line)),
    "a prebuilt run built nothing",
  );
  assert.match(output, /simulated test-install failure/);
  assert.match(output, /did not install and run/);
  assert.match(output, /nothing was published/);
  assert.doesNotMatch(output, /would publish/);
  const commands = invocations();
  assert.ok(
    commands.some((line) => line.startsWith("npm install")),
    "the test-install was reached",
  );
  assert.ok(
    !commands.some((line) => /^(uv publish|npm publish|cargo publish|gh |curl )/.test(line)),
  );
  // A prebuilt run over a dist holding no wheel refuses at its packaging, installing nothing.
  writeFileSync(log, "");
  const empty = join(scratch, "dist-prebuilt-empty");
  mkdirSync(join(empty, "wheels", "x86_64-unknown-linux-gnu"), { recursive: true });
  const refused = recipe("linux", [
    "run",
    "--tag",
    tag,
    "--dry-run",
    "--prebuilt",
    "--dist",
    empty,
  ]);
  assert.notEqual(refused.status, 0, refused.output);
  assert.match(refused.output, /no wheel for x86_64-unknown-linux-gnu/);
  assert.ok(!invocations().some((line) => line.startsWith("npm install")), refused.output);
});

test("the Linux job publishes exactly what it built, re-runs only what is missing, and installs it back", {
  skip,
}, () => {
  const planned = plan("linux");
  const file = (kind) => planned.find((artifact) => artifact.kind === kind).file;
  const env = registries();
  // A failed upload: the archive lands, its checksum is interrupted part of the way — GitHub
  // keeps a short asset under its name — and the step fails.
  control({
    releases: [tag],
    refuse: [{ registry: "github", file: file("checksum"), partial: true }],
  });
  expectStatus(
    recipe("linux", ["publish", "--to", "github", "--tag", tag, "--dist", dist], env),
    1,
    "a refused upload",
  );
  const first = requests().filter((r) => r.action === "upload");
  assert.deepEqual(
    first.map((r) => [r.file, r.refused]),
    [
      [file("archive"), false],
      [file("checksum"), true],
    ],
  );
  // Re-run: only what is missing is sent, the interrupted asset taken back first.
  control({ releases: [tag] });
  let mark = requests().length;
  expectStatus(
    recipe("linux", ["publish", "--to", "github", "--tag", tag, "--dist", dist], env),
    0,
    "the re-run",
  );
  assert.deepEqual(
    requests()
      .slice(mark)
      .filter((r) => ["upload", "delete-asset"].includes(r.action))
      .map((r) => [r.action, r.file]),
    [
      ["delete-asset", file("checksum")],
      ["upload", file("checksum")],
    ],
  );
  for (const registry of ["pypi", "npm"]) {
    mark = requests().length;
    expectStatus(
      recipe("linux", ["publish", "--to", registry, "--tag", tag, "--dist", dist], env),
      0,
      registry,
    );
    const sent = requests()
      .slice(mark)
      .filter((r) => ["upload", "publish"].includes(r.action));
    if (registry === "pypi")
      assert.deepEqual(
        sent.map((r) => [r.file, r.version]),
        [[file("wheel"), version]],
      );
    else
      assert.deepEqual(
        sent.map((r) => [r.package, r.versions]),
        [["@onetaskgraph/cli-linux-x64", [version]]],
      );
    mark = requests().length;
    const again = recipe("linux", ["publish", "--to", registry, "--tag", tag, "--dist", dist], env);
    expectStatus(again, 0, `${registry} again`);
    if (registry === "pypi")
      assert.match(
        again.output,
        new RegExp(
          `release-cd: PyPI already holds, with this build's bytes: ${file("wheel").replaceAll(".", "\\.")}\n`,
        ),
      );
    assert.deepEqual(
      requests()
        .slice(mark)
        .filter((r) => ["upload", "publish"].includes(r.action)),
      [],
    );
  }
  // The bytes each registry holds are the bytes the build staged.
  const main = `http://127.0.0.1:${ports.main}`;
  const fetched = (url) => execFileSync("curl", ["-fsS", url], { maxBuffer: 1 << 28 });
  const hash = (data) => createHash("sha256").update(data).digest("hex");
  assert.equal(
    hash(fetched(`${main}/github/download/${tag}/${file("archive")}`)),
    sha256(join(dist, "assets", file("archive"))),
  );
  assert.equal(
    hash(fetched(`${main}/pypi/files/${file("wheel")}`)),
    sha256(join(dist, "wheels/x86_64-unknown-linux-gnu", file("wheel"))),
  );
  assert.equal(
    hash(fetched(`${main}/npm/@onetaskgraph/cli-linux-x64/-/cli-linux-x64-${version}.tgz`)),
    sha256(join(dist, "carriers/linux-x64", file("npm-platform"))),
  );
  for (const registry of ["github", "pypi", "npm"])
    expectStatus(
      recipe("linux", ["verify", "--from", registry, "--tag", tag, "--wait", "0"], env),
      0,
      `verify ${registry}`,
    );
  // A release read GitHub moves within its own origin is followed with the token, and finds
  // every asset already there.
  control({ releases: [tag], redirect_api_same_origin: true });
  mark = requests().length;
  expectStatus(
    recipe("linux", ["publish", "--to", "github", "--tag", tag, "--dist", dist], env),
    0,
    "a same-origin redirect",
  );
  const redirected = requests().slice(mark);
  const moved = redirected.findIndex((r) => r.action === "redirected-same-origin");
  assert.ok(moved >= 0, JSON.stringify(redirected));
  assert.match(redirected[moved + 1].path, /redirected=1/);
  assert.equal(redirected[moved + 1].port, ports.main);
  assert.ok(redirected[moved + 1].authorized, "the token was dropped on a same-origin redirect");
  assert.deepEqual(
    redirected.filter((r) => ["upload", "delete-asset"].includes(r.action)),
    [],
  );
  // An upload GitHub answers with anything but the asset it was sent fails the step.
  const archive = file("archive");
  const size = statSync(join(dist, "assets", archive)).size;
  for (const [name, answer] of [
    ["no asset", null],
    ["an empty object", {}],
    ["another asset", { id: 9, name: "other.tar.gz", size, state: "uploaded" }],
    ["a short asset", { id: 9, name: archive, size: size - 1, state: "uploaded" }],
    ["an asset not uploaded", { id: 9, name: archive, size, state: "starter" }],
    [
      "an asset of other bytes",
      { id: 9, name: archive, size, state: "uploaded", digest: `sha256:${"0".repeat(64)}` },
    ],
  ]) {
    control({ releases: [tag], hide: [archive], upload_answer: answer });
    const result = recipe(
      "linux",
      ["publish", "--to", "github", "--tag", tag, "--dist", dist],
      env,
    );
    assert.equal(result.status, 1, `${name}:\n${result.output}`);
    assert.match(
      result.output,
      new RegExp(`GitHub answered the upload of ${archive.replaceAll(".", "\\.")}`),
      name,
    );
    assert.match(result.output, /release-cd: next: re-run this step/, name);
  }
  control({ releases: [tag] });
});

// A release cut off part-way — here an earlier attempt of the job uploaded the archive, was
// interrupted on its checksum, and had already published the wheel and the npm package — is
// re-run, and the re-run rebuilds: the files it stages carry the same content under other
// bytes, as a build that does not reproduce byte for byte leaves them. PyPI and npm never
// replace a published file, so the re-run must take what they hold as the release's and go
// on to verify it, rather than refuse the release for ever; and the GitHub Release keeps its
// archive with a checksum that is true of it.
test("a re-run keeps a file a registry holds with other bytes than its rebuild, completes the release and verifies what is served", {
  skip,
}, async () => {
  const planned = plan("linux");
  const file = (kind) => planned.find((artifact) => artifact.kind === kind).file;
  const state = join(scratch, "registries-rerun");
  const { process: registry, ports: at } = await startDouble(state);
  try {
    const env = registries(at);
    // The earlier attempt's build: this build's files, each repacked to other bytes with the
    // same content, and the manifest that attempt's build would have written for them.
    const earlier = join(scratch, "earlier-attempt");
    rmSync(earlier, { recursive: true, force: true });
    execFileSync("cp", ["-a", dist, earlier]);
    execFileSync(
      "python3",
      [
        "-c",
        `import gzip, hashlib, json, sys, zipfile
from pathlib import Path
dist = Path(sys.argv[1])
manifest_path = dist / 'release-linux.json'
manifest = json.loads(manifest_path.read_text())
def located(name):
    [path] = [path for path in dist.rglob(name) if path.is_file()]
    return path
def regzip(path):
    path.write_bytes(gzip.compress(gzip.decompress(path.read_bytes()), compresslevel=1, mtime=1))
def rezip(path):
    with zipfile.ZipFile(path) as source:
        entries = [(entry, source.read(entry)) for entry in source.infolist()]
    with zipfile.ZipFile(path, 'w') as packed:
        for entry, data in reversed(entries):
            entry.compress_type = zipfile.ZIP_DEFLATED
            packed.writestr(entry, data, compresslevel=1)
order = {'archive': 0, 'wheel': 0, 'npm-platform': 0, 'checksum': 1}
for entry in sorted(manifest['artifacts'], key=lambda entry: order[entry['kind']]):
    path = located(entry['file'])
    if entry['kind'] in ('archive', 'npm-platform'):
        regzip(path)
    elif entry['kind'] == 'wheel':
        rezip(path)
    else:
        archive = located(entry['file'].removesuffix('.sha256'))
        path.write_text(hashlib.sha256(archive.read_bytes()).hexdigest() + '  ' + archive.name + '\\n')
    entry['sha256'] = hashlib.sha256(path.read_bytes()).hexdigest()
manifest_path.write_text(json.dumps(manifest, indent=2) + '\\n')`,
        earlier,
      ],
      { cwd: checkout },
    );
    const staged = {
      archive: (root) => join(root, "assets", file("archive")),
      checksum: (root) => join(root, "assets", file("checksum")),
      wheel: (root) => join(root, "wheels/x86_64-unknown-linux-gnu", file("wheel")),
      "npm-platform": (root) => join(root, "carriers/linux-x64", file("npm-platform")),
    };
    for (const kind of ["archive", "wheel", "npm-platform"])
      assert.notEqual(
        sha256(staged[kind](earlier)),
        sha256(staged[kind](dist)),
        `the earlier attempt's ${kind} has the rebuild's bytes, so this journey proves nothing`,
      );

    // The earlier attempt: the archive lands and its checksum is cut off part of the way;
    // the wheel and the npm package land, PyPI answering 404 for a project it holds nothing of.
    control(
      { releases: [tag], refuse: [{ registry: "github", file: file("checksum"), partial: true }] },
      state,
    );
    expectStatus(
      recipe("linux", ["publish", "--to", "github", "--tag", tag, "--dist", earlier], env),
      1,
      "the earlier attempt's interrupted upload",
    );
    control({ releases: [tag] }, state);
    for (const to of ["pypi", "npm"])
      expectStatus(
        recipe("linux", ["publish", "--to", to, "--tag", tag, "--dist", earlier], env),
        0,
        `the earlier attempt's ${to} publication`,
      );

    // The re-run publishes its rebuild: each step finishes, sending only the checksum the
    // release is missing, and none of the files a registry already holds.
    const mark = requests(state).length;
    const outputs = {};
    for (const to of ["github", "pypi", "npm"]) {
      const result = recipe("linux", ["publish", "--to", to, "--tag", tag, "--dist", dist], env);
      expectStatus(result, 0, `the re-run's ${to} publication`);
      outputs[to] = result.output;
    }
    assert.deepEqual(
      requests(state)
        .slice(mark)
        .filter((r) => ["upload", "delete-asset", "publish"].includes(r.action))
        .map((r) => [r.registry, r.action, r.file ?? r.package]),
      [
        ["github", "delete-asset", file("checksum")],
        ["github", "upload", file("checksum")],
      ],
    );
    assert.match(
      outputs.github,
      new RegExp(
        `kept with other bytes than this build's, checksums written from what the release holds: ${file("archive").replaceAll(".", "\\.")}`,
      ),
    );
    assert.match(
      outputs.pypi,
      new RegExp(
        `PyPI already holds, with this build's bytes: none; with other bytes than this build's, kept as the release's: ${file("wheel").replaceAll(".", "\\.")}`,
      ),
    );

    // What every registry serves is the earlier attempt's, and the checksum is true of the
    // archive the release holds rather than of the rebuild's.
    const main = `http://127.0.0.1:${at.main}`;
    const fetched = (url) => execFileSync("curl", ["-fsS", url], { maxBuffer: 1 << 28 });
    const hash = (data) => createHash("sha256").update(data).digest("hex");
    assert.equal(
      hash(fetched(`${main}/github/download/${tag}/${file("archive")}`)),
      sha256(staged.archive(earlier)),
    );
    assert.equal(
      fetched(`${main}/github/download/${tag}/${file("checksum")}`).toString("utf8"),
      `${sha256(staged.archive(earlier))}  ${file("archive")}\n`,
    );
    assert.equal(
      hash(fetched(`${main}/pypi/files/${file("wheel")}`)),
      sha256(staged.wheel(earlier)),
    );
    assert.equal(
      hash(fetched(`${main}/npm/@onetaskgraph/cli-linux-x64/-/cli-linux-x64-${version}.tgz`)),
      sha256(staged["npm-platform"](earlier)),
    );

    // The index the PyPI step read is held to PyPI's own, pinned in
    // config/pypi-simple-index.toml: the step asks what the pin describes, the parser accepts
    // the pinned capture, every field the pin says it reads changes its answer when gone and
    // no other field does, and the double answers no field PyPI does not. The Accept header is
    // proven by the run itself too: the double answers JSON only to that header.
    const listing = execFileSync("curl", [
      "-fsS",
      "-H",
      "Accept: application/vnd.pypi.simple.v1+json",
      `${main}/pypi/simple/onetaskgraph-cli/`,
    ]).toString("utf8");
    const drift = spawnSync(
      "python3",
      [
        "-c",
        `import copy, json, sys, tomllib
sys.path.insert(0, 'scripts')
import release_cd
with open('config/pypi-simple-index.toml', 'rb') as pinned:
    pin = tomllib.load(pinned)
answer, served, reads = json.loads(pin['answer']), json.loads(sys.argv[1]), set(pin['reads'])
def shape(value, prefix=''):
    if isinstance(value, dict):
        return {path for key, child in value.items() for path in {f'{prefix}.{key}' if prefix else key} | shape(child, f'{prefix}.{key}' if prefix else key)}
    if isinstance(value, list):
        return {path for child in value for path in shape(child, prefix + '[]')}
    return set()
def without(value, field):
    value = copy.deepcopy(value)
    def drop(node, parts):
        key = parts[0].removesuffix('[]')
        if not isinstance(node, dict) or key not in node:
            return
        if len(parts) == 1:
            del node[key]
        else:
            for child in (node[key] if parts[0].endswith('[]') else [node[key]]):
                drop(child, parts[1:])
    drop(value, field.split('.'))
    return value
problems = []
# The request: the one pypi_held_files makes of PyPI by default for this release's wheel.
wheel = release_cd.Path(sys.argv[2])
asked = release_cd.DEFAULT_PYPI_SIMPLE.rstrip('/') + '/' + release_cd.pypi_project(wheel) + '/'
if (pin['method'], pin['url'].format(project=release_cd.pypi_project(wheel)), pin['accept']) != ('GET', asked, release_cd.PYPI_SIMPLE_JSON):
    problems.append(f"the pin asks {pin['method']} {pin['url']} with Accept {pin['accept']}, but the step asks GET {asked} with Accept {release_cd.PYPI_SIMPLE_JSON}")
whole = release_cd.parse_pypi_index(answer)
if whole != {entry['filename']: entry['hashes']['sha256'] for entry in answer['files']}:
    problems.append(f'the parser reads the pinned answer as {whole}')
for field in sorted(reads - shape(answer)):
    problems.append(f'the pin reads {field}, which the pinned answer does not carry')
for field in sorted(shape(answer)):
    try:
        same = release_cd.parse_pypi_index(without(answer, field)) == whole
    except ValueError:
        same = False
    ancestor = any(read.startswith((field + '.', field + '[]')) for read in reads)
    if field in reads and same:
        problems.append(f'removing {field} leaves the parser unchanged, so it does not read what the pin says')
    elif field not in reads and not ancestor and not same:
        problems.append(f'the parser reads {field}, which the pin does not name')
for field in sorted(shape(served) - shape(answer)):
    problems.append(f'the double answers {field}, which PyPI does not')
if not release_cd.parse_pypi_index(served):
    problems.append('the double listed nothing, so its answer was not compared')
print('\\n'.join(problems))
sys.exit(1 if problems else 0)`,
        listing,
        file("wheel"),
      ],
      { cwd: checkout, encoding: "utf8" },
    );
    assert.equal(
      drift.status,
      0,
      `PyPI's index drifted from its pin:\n${drift.stdout}${drift.stderr}`,
    );

    for (const from of ["github", "pypi", "npm"])
      expectStatus(
        recipe("linux", ["verify", "--from", from, "--tag", tag, "--wait", "0"], env),
        0,
        `verify ${from} after the re-run`,
      );
    // Keeping a file is no exemption from verification: one that does not install still
    // fails the job, so the publish job that needs it never starts.
    for (const [from, unusable] of [
      ["github", file("archive")],
      ["pypi", file("wheel")],
      ["npm", `cli-linux-x64-${version}.tgz`],
    ]) {
      control({ releases: [tag], corrupt: [unusable] }, state);
      const result = recipe("linux", ["verify", "--from", from, "--tag", tag, "--wait", "0"], env);
      assert.equal(
        result.status,
        1,
        `${from} serving a kept file that is unusable verified:\n${result.output.slice(-2000)}`,
      );
    }
    control({ releases: [tag] }, state);

    const sentSince = (since) =>
      requests(state)
        .slice(since)
        .filter((r) => ["upload", "delete-asset", "publish"].includes(r.action))
        .map((r) => [r.registry, r.action, r.file ?? r.package]);
    const derived = (archive) => `${sha256(archive)}  ${file("archive")}\n`;
    const served = (name) => fetched(`${main}/github/download/${tag}/${name}`);

    // A checksum asset the release holds whole that disagrees with the archive it keeps is no
    // checksum: the re-run replaces it with one true of that archive.
    const wrong = join(scratch, "wrong-checksum");
    writeFileSync(wrong, `${"0".repeat(64)}  ${file("archive")}\n`);
    control({ releases: [tag], replace: { [file("checksum")]: wrong } }, state);
    let since = requests(state).length;
    expectStatus(
      recipe("linux", ["publish", "--to", "github", "--tag", tag, "--dist", dist], env),
      0,
      "a re-run over a checksum that disagrees with its archive",
    );
    assert.deepEqual(sentSince(since), [
      ["github", "delete-asset", file("checksum")],
      ["github", "upload", file("checksum")],
    ]);
    control({ releases: [tag] }, state);
    assert.equal(served(file("checksum")).toString("utf8"), derived(staged.archive(earlier)));

    // An asset digest GitHub answers in no form it documents is refused before anything is sent.
    control({ releases: [tag], digest: { [file("archive")]: "md5:0123" } }, state);
    since = requests(state).length;
    const malformed = recipe(
      "linux",
      ["publish", "--to", "github", "--tag", tag, "--dist", dist],
      env,
    );
    expectStatus(malformed, 1, "a release listing a malformed digest");
    assert.match(malformed.output, /its digest is 'md5:0123', not sha256:<64 hex digits>/);
    assert.deepEqual(sentSince(since), []);

    // PyPI's index unreadable in any way fails the step naming why, and sends nothing: read
    // as nothing held, it would send the wheel PyPI then refuses.
    const unreachable = { ...env, ONETASKGRAPH_PYPI_SIMPLE_URL: "http://127.0.0.1:1/pypi/simple/" };
    for (const [why, index, at, reason] of [
      ["answers 503", { status: 503 }, env, /PyPI answered \S+ with HTTP 503/],
      ["is unreachable", null, unreachable, /could not read what PyPI holds of onetaskgraph-cli/],
      ["answers no JSON", { raw: "<html>" }, env, /with something that is not JSON/],
      ["lists no files", { raw: '{"meta": {}}' }, env, /is unreadable: it lists no files array/],
      [
        "lists a file without its hash",
        { raw: `{"files": [{"filename": "${file("wheel")}"}]}` },
        env,
        /is unreadable: it lists .* without a file name and SHA-256/,
      ],
    ]) {
      control(index ? { releases: [tag], pypi_index: index } : { releases: [tag] }, state);
      since = requests(state).length;
      const result = recipe("linux", ["publish", "--to", "pypi", "--tag", tag, "--dist", dist], at);
      expectStatus(result, 1, `PyPI's index ${why}`);
      assert.match(result.output, reason, why);
      assert.match(result.output, /nothing was sent/, why);
      assert.deepEqual(sentSince(since), [], why);
    }

    // An asset GitHub reports no digest for is held to its size, as before digests existed:
    // an archive of another size is replaced, and its checksum follows it, whatever the size
    // of the checksum asset already there; one of the same size is left alone.
    const rebuilt = staged.archive(dist);
    assert.notEqual(statSync(rebuilt).size, statSync(staged.archive(earlier)).size);
    control(
      { releases: [tag], digest: { [file("archive")]: null, [file("checksum")]: null } },
      state,
    );
    since = requests(state).length;
    expectStatus(
      recipe("linux", ["publish", "--to", "github", "--tag", tag, "--dist", dist], env),
      0,
      "a re-run over assets with no digest",
    );
    assert.deepEqual(sentSince(since), [
      ["github", "delete-asset", file("archive")],
      ["github", "upload", file("archive")],
      ["github", "delete-asset", file("checksum")],
      ["github", "upload", file("checksum")],
    ]);
    assert.equal(hash(served(file("archive"))), sha256(rebuilt));
    assert.equal(served(file("checksum")).toString("utf8"), derived(rebuilt));
    since = requests(state).length;
    expectStatus(
      recipe("linux", ["publish", "--to", "github", "--tag", tag, "--dist", dist], env),
      0,
      "a re-run over same-sized assets with no digest",
    );
    assert.deepEqual(sentSince(since), []);
    control({ releases: [tag] }, state);
    expectStatus(
      recipe("linux", ["verify", "--from", "github", "--tag", tag, "--wait", "0"], env),
      0,
      "verify github after the replaced archive",
    );
  } finally {
    registry.kill();
  }
});

test("the Linux job's registry verification fails on another version, an unusable package or none", {
  skip,
}, () => {
  const planned = plan("linux");
  const file = (kind) => planned.find((artifact) => artifact.kind === kind).file;
  const env = registries();
  const served = {
    github: { missing: file("archive"), unusable: file("archive") },
    pypi: { missing: file("wheel"), unusable: file("wheel") },
    npm: {
      missing: `@onetaskgraph/cli-linux-x64@${version}`,
      unusable: `cli-linux-x64-${version}.tgz`,
    },
  };
  for (const [registry, names] of Object.entries(served))
    for (const [why, state] of [
      ["serves another version", { releases: [tag], relabel: { from: version, to: "0.0.1" } }],
      ["serves no package for this platform", { releases: [tag], hide: [names.missing] }],
      ["serves an unusable package", { releases: [tag], corrupt: [names.unusable] }],
    ]) {
      control(state);
      const result = recipe(
        "linux",
        ["verify", "--from", registry, "--tag", tag, "--wait", "0"],
        env,
      );
      assert.equal(
        result.status,
        1,
        `${registry} ${why} and verification passed:\n${result.output.slice(-2000)}`,
      );
      assert.match(result.output, /release-cd: next: /, `${registry} ${why}`);
    }
  // An installable package whose binary will not run, or answers as another release.
  const binaries = join(scratch, "binaries");
  mkdirSync(binaries, { recursive: true });
  execFileSync(
    "python3",
    [
      "-c",
      `import io, json, sys, tarfile
from pathlib import Path
out, version = Path(sys.argv[1]), sys.argv[2]
manifest = json.loads(Path('npm/platforms/linux-x64/package.json').read_text())
for name, binary in [('another-version.tgz', b'#!/bin/sh\\necho onetaskgraph 0.0.1\\n'), ('failing.tgz', b'#!/bin/sh\\necho broken >&2; exit 3\\n'), ('unstartable.tgz', b'not a program this host can execute\\n'), ('hanging.tgz', b'#!/bin/sh\\nexec sleep 300\\n')]:
    with tarfile.open(out / name, 'w:gz') as packed:
        for path, data in [('package/package.json', json.dumps({**manifest, 'version': version}).encode()), ('package/bin/onetaskgraph', binary)]:
            info = tarfile.TarInfo(path); info.size = len(data); info.mode = 0o755
            packed.addfile(info, io.BytesIO(data))`,
      binaries,
      version,
    ],
    { cwd: checkout },
  );
  for (const [why, file, reason] of [
    [
      "a binary reporting another release",
      "another-version.tgz",
      /answered 'onetaskgraph 0\.0\.1', not 'onetaskgraph /,
    ],
    ["a binary that fails", "failing.tgz", /answered 'broken', not 'onetaskgraph /],
    // Neither answers at all: one the host cannot start, and one that never returns, which
    // costs this journey the 60 seconds verification waits before it gives up.
    [
      "a binary that cannot start",
      "unstartable.tgz",
      /installed from npm did not run: .*Exec format error/,
    ],
    [
      "a binary that never answers",
      "hanging.tgz",
      /installed from npm did not run: .*timed out after 60 seconds/,
    ],
  ]) {
    control({
      releases: [tag],
      replace: { [`cli-linux-x64-${version}.tgz`]: join(binaries, file) },
    });
    const result = recipe("linux", ["verify", "--from", "npm", "--tag", tag, "--wait", "0"], env);
    assert.equal(result.status, 1, `npm serving ${why}:\n${result.output.slice(-2000)}`);
    assert.match(result.output, reason, why);
  }
  control({ releases: [tag] });
});

// The macOS and Windows jobs' publications, run for real over files bearing their planned
// names: what the publish job reads is that every platform is there.
function standIns(platform) {
  const directory = join(scratch, `dist-${platform}`);
  execFileSync(
    "python3",
    [
      "-c",
      `import hashlib, io, json, sys, tarfile, zipfile
from pathlib import Path
sys.path.insert(0, 'scripts')
from release_cd import plan, staged_path
platform, tag, root = sys.argv[1], sys.argv[2], Path(sys.argv[3])
version = tag[1:]
entries = []
artifacts = plan(platform, tag)
for artifact in artifacts:
    path = staged_path(root, artifact)
    path.parent.mkdir(parents=True, exist_ok=True)
    binary = 'onetaskgraph.exe' if platform == 'windows' else 'onetaskgraph'
    payload = f'stand-in {platform} binary'.encode()
    if artifact.kind == 'archive':
        if path.suffix == '.zip':
            with zipfile.ZipFile(path, 'w') as packed:
                packed.writestr(binary, payload)
        else:
            with tarfile.open(path, 'w:gz') as packed:
                info = tarfile.TarInfo(binary); info.size = len(payload); info.mode = 0o755
                packed.addfile(info, io.BytesIO(payload))
    elif artifact.kind == 'wheel':
        with zipfile.ZipFile(path, 'w') as packed:
            packed.writestr(f'onetaskgraph_cli-{version}.data/scripts/{binary}', payload)
            packed.writestr(f'onetaskgraph_cli-{version}.dist-info/METADATA', f'Metadata-Version: 2.1\\nName: onetaskgraph-cli\\nVersion: {version}\\n')
            packed.writestr(f'onetaskgraph_cli-{version}.dist-info/WHEEL', f'Wheel-Version: 1.0\\nRoot-Is-Purelib: false\\nTag: {artifact.wheel_tags[0]}\\n')
            packed.writestr(f'onetaskgraph_cli-{version}.dist-info/RECORD', '')
    elif artifact.kind == 'npm-platform':
        npm = path.parent.name
        manifest = json.loads(Path(f'npm/platforms/{npm}/package.json').read_text())
        with tarfile.open(path, 'w:gz') as packed:
            for name, data in [('package/package.json', json.dumps({**manifest, 'version': version}).encode()), (f'package/bin/{binary}', payload)]:
                info = tarfile.TarInfo(name); info.size = len(data); info.mode = 0o755
                packed.addfile(info, io.BytesIO(data))
for artifact in artifacts:
    if artifact.kind == 'checksum':
        archive = staged_path(root, next(a for a in artifacts if a.kind == 'archive'))
        staged_path(root, artifact).write_text(hashlib.sha256(archive.read_bytes()).hexdigest() + '  ' + archive.name + '\\n')
for artifact in artifacts:
    entries.append({**artifact.record(), 'sha256': hashlib.sha256(staged_path(root, artifact).read_bytes()).hexdigest()})
(root / f'release-{platform}.json').write_text(json.dumps({'tag': tag, 'platform': platform, 'artifacts': entries}))`,
      platform,
      tag,
      directory,
    ],
    { cwd: checkout },
  );
  return directory;
}

test("the publish job waits for every platform, then publishes the crates, SDKs and launcher once", {
  skip,
}, async () => {
  const env = registries();
  control({ releases: [tag] });
  // Only Linux has published: every registry is missing a platform, and the check says which.
  for (const registry of ["github", "pypi", "npm"]) {
    const result = recipe(
      "publish",
      ["available", "--from", registry, "--tag", tag, "--wait", "0"],
      env,
    );
    assert.equal(
      result.status,
      1,
      `${registry} with three platforms missing:\n${result.output.slice(-2000)}`,
    );
    assert.match(result.output, /aarch64-unknown-linux-gnu|linux-arm64/);
  }
  for (const platform of ["linux-arm64", "macos", "windows"]) {
    const directory = standIns(platform);
    for (const registry of ["github", "pypi", "npm"])
      expectStatus(
        recipe(platform, ["publish", "--to", registry, "--tag", tag, "--dist", directory], env),
        0,
        `${platform} to ${registry}`,
      );
  }
  for (const registry of ["github", "pypi", "npm"])
    expectStatus(
      recipe("publish", ["available", "--from", registry, "--tag", tag, "--wait", "0"], env),
      0,
      `${registry} with every platform`,
    );
  // A platform there but unusable is refused like a missing one: an archive that is not its
  // checksum's, a wheel or an npm package that is not what was published.
  const macos = Object.fromEntries(plan("macos").map((artifact) => [artifact.kind, artifact.file]));
  const windows = Object.fromEntries(
    plan("windows").map((artifact) => [artifact.kind, artifact.file]),
  );
  for (const [registry, corrupt] of [
    ["github", macos.archive],
    ["pypi", macos.wheel],
    ["npm", `cli-darwin-arm64-${version}.tgz`],
  ]) {
    control({ releases: [tag], corrupt: [corrupt] });
    const result = recipe(
      "publish",
      ["available", "--from", registry, "--tag", tag, "--wait", "0"],
      env,
    );
    assert.equal(
      result.status,
      1,
      `${registry} serving a corrupt macOS artifact:\n${result.output.slice(-2000)}`,
    );
    assert.match(result.output, /release-cd: next: re-run/);
  }
  // Readable but wrong: a wheel naming another version, and npm packages naming another
  // version or carrying no binary, each served under the macOS name.
  const wrong = join(scratch, "wrong");
  mkdirSync(wrong, { recursive: true });
  execFileSync("python3", [
    "-c",
    `import io, json, sys, tarfile, zipfile
from pathlib import Path
out, version = Path(sys.argv[1]), sys.argv[2]
with zipfile.ZipFile(out / 'wheel.whl', 'w') as packed:
    packed.writestr('onetaskgraph_cli-0.0.1.dist-info/METADATA', 'Metadata-Version: 2.1\\nName: onetaskgraph-cli\\nVersion: 0.0.1\\n')
for name, manifest, binary in [('version.tgz', {'name': '@onetaskgraph/cli-darwin-arm64', 'version': '0.0.1'}, True), ('binary.tgz', {'name': '@onetaskgraph/cli-darwin-arm64', 'version': version}, False)]:
    with tarfile.open(out / name, 'w:gz') as packed:
        for path, data in [('package/package.json', json.dumps(manifest).encode())] + ([('package/bin/onetaskgraph', b'stand-in')] if binary else []):
            info = tarfile.TarInfo(path); info.size = len(data)
            packed.addfile(info, io.BytesIO(data))
with tarfile.open(out / 'directory.tgz', 'w:gz') as packed:
    data = json.dumps({'name': '@onetaskgraph/cli-darwin-arm64', 'version': version}).encode()
    info = tarfile.TarInfo('package/package.json'); info.size = len(data)
    packed.addfile(info, io.BytesIO(data))
    folder = tarfile.TarInfo('package/bin/onetaskgraph'); folder.type = tarfile.DIRTYPE
    packed.addfile(folder)
with zipfile.ZipFile(out / 'empty.whl', 'w') as packed:
    packed.writestr(f'onetaskgraph_cli-{version}.dist-info/METADATA', f'Metadata-Version: 2.1\\nName: onetaskgraph-cli\\nVersion: {version}\\n')
    packed.writestr(f'onetaskgraph_cli-{version}.dist-info/WHEEL', 'Wheel-Version: 1.0\\nRoot-Is-Purelib: false\\nTag: py3-none-macosx_11_0_arm64\\n')
    packed.writestr(f'onetaskgraph_cli-{version}.dist-info/RECORD', '')
import hashlib
(out / 'not-an-archive').write_bytes(b'not a gzip archive')
with tarfile.open(out / 'two-members.tar.gz', 'w:gz') as packed:
    for path in ('onetaskgraph', 'extra'):
        info = tarfile.TarInfo(path); info.size = 1
        packed.addfile(info, io.BytesIO(b'x'))
def zipped(name, members, wheel=False):
    with zipfile.ZipFile(out / name, 'w') as packed:
        for member in members:
            if isinstance(member, zipfile.ZipInfo):
                packed.writestr(member, b'')
            else:
                packed.writestr(member[0], member[1])
    (out / (name + '.sha256')).write_text(hashlib.sha256((out / name).read_bytes()).hexdigest() + '  archive\\n')
folder = zipfile.ZipInfo('onetaskgraph.exe/'); folder.external_attr = 0o40755 << 16
link = zipfile.ZipInfo('onetaskgraph.exe'); link.create_system = 3; link.external_attr = 0o120777 << 16
zipped('extra.zip', [('onetaskgraph.exe', b'x'), ('extra', b'x')])
zipped('folder.zip', [folder])
zipped('link.zip', [link])
(out / 'not-a-zip').write_bytes(b'not a zip archive')
(out / 'not-a-zip.sha256').write_text(hashlib.sha256(b'not a zip archive').hexdigest() + '  archive\\n')
info = f'onetaskgraph_cli-{version}.dist-info'
good_metadata = f'Metadata-Version: 2.1\\nName: onetaskgraph-cli\\nVersion: {version}\\n'
good_wheel = 'Wheel-Version: 1.0\\nRoot-Is-Purelib: false\\nTag: py3-none-macosx_11_0_arm64\\n'
binary = (f'onetaskgraph_cli-{version}.data/scripts/onetaskgraph', b'stand-in')
for name, members in [
    ('wrong-tag.whl', [(f'{info}/METADATA', good_metadata), (f'{info}/WHEEL', good_wheel.replace('macosx_11_0_arm64', 'macosx_10_12_x86_64')), binary]),
    ('two-metadata.whl', [(f'{info}/METADATA', good_metadata), (f'other.dist-info/METADATA', good_metadata), (f'{info}/WHEEL', good_wheel), binary]),
    ('wrong-name.whl', [(f'{info}/METADATA', good_metadata.replace('Name: onetaskgraph-cli', 'Name: someone-else')), (f'{info}/WHEEL', good_wheel), binary]),
    ('two-binaries.whl', [(f'{info}/METADATA', good_metadata), (f'{info}/WHEEL', good_wheel), binary, (f'other.data/scripts/onetaskgraph', b'stand-in')]),
]:
    with zipfile.ZipFile(out / name, 'w') as packed:
        for path, data in members:
            packed.writestr(path, data)
    with zipfile.ZipFile(out / name, 'a') as packed:
        packed.writestr(f'{info}/RECORD', '')
(out / 'two-members.sha256').write_text(hashlib.sha256((out / 'two-members.tar.gz').read_bytes()).hexdigest() + '  archive\\n')
(out / 'not-an-archive.sha256').write_text(hashlib.sha256(b'not a gzip archive').hexdigest() + '  archive\\n')`,
    wrong,
    version,
  ]);
  const carrierFile = `cli-darwin-arm64-${version}.tgz`;
  for (const [registry, replace, reason] of [
    [
      "pypi",
      { [macos.wheel]: join(wrong, "wheel.whl") },
      /as served is onetaskgraph-cli 0\.0\.1|has an invalid wheel|inconsistent version/,
    ],
    ["npm", { [carrierFile]: join(wrong, "version.tgz") }, /npm serves .*0\.0\.1/],
    ["npm", { [carrierFile]: join(wrong, "binary.tgz") }, /as served carries no binary/],
    ["npm", { [carrierFile]: join(wrong, "directory.tgz") }, /as served carries no binary/],
    ["pypi", { [macos.wheel]: join(wrong, "empty.whl") }, /as served carries no onetaskgraph/],
    [
      "github",
      {
        [macos.archive]: join(wrong, "not-an-archive"),
        [macos.checksum]: join(wrong, "not-an-archive.sha256"),
      },
      /archive on the release is not a readable archive/,
    ],
    ...[
      ["not-a-zip", /archive on the release is not a readable archive/],
      ["extra.zip", /holds .*'extra'.*, not the one regular file onetaskgraph\.exe/],
      ["folder.zip", /not the one regular file onetaskgraph\.exe/],
      ["link.zip", /not the one regular file onetaskgraph\.exe/],
    ].map(([file, reason]) => [
      "github",
      { [windows.archive]: join(wrong, file), [windows.checksum]: join(wrong, `${file}.sha256`) },
      reason,
    ]),
    ...[
      ["wrong-tag.whl", /as served is tagged \['py3-none-macosx_10_12_x86_64'\]|invalid wheel/],
      ["two-metadata.whl", /has 2 METADATA and 1 WHEEL files|invalid wheel|multiple \.dist-info/],
      [
        "wrong-name.whl",
        /as served is \['someone-else'\]|invalid wheel|inconsistent name|No matching distribution/,
      ],
      ["two-binaries.whl", /carries no onetaskgraph it could install|invalid wheel/],
    ].map(([file, reason]) => ["pypi", { [macos.wheel]: join(wrong, file) }, reason]),
    [
      "github",
      {
        [macos.archive]: join(wrong, "two-members.tar.gz"),
        [macos.checksum]: join(wrong, "two-members.sha256"),
      },
      /archive on the release holds .*'extra'.*, not the one regular file onetaskgraph/,
    ],
  ]) {
    control({ releases: [tag], replace });
    const result = recipe(
      "publish",
      ["available", "--from", registry, "--tag", tag, "--wait", "0"],
      env,
    );
    assert.equal(
      result.status,
      1,
      `${registry} ${JSON.stringify(replace)}:\n${result.output.slice(-2000)}`,
    );
    assert.match(result.output, reason);
  }
  control({ releases: [tag] });
  // Nothing platform-independent reached a registry before this point.
  const independentNames = plan("independent").map((artifact) => artifact.package);
  assert.ok(
    !requests().some(
      (r) => ["upload", "publish"].includes(r.action) && independentNames.includes(r.package),
    ),
  );
  const independent = join(scratch, "dist-independent");
  expectStatus(
    recipe("publish", ["build", "--tag", tag, "--dist", independent], env),
    0,
    "the publish job's build",
  );
  // What cargo and npm pack at publication is held to what the build checked: a crate's
  // sources, the launcher or the SDK changed since are refused before anything is sent.
  for (const [registry, path, packedFrom] of [
    ["crates", "README.md", /the source onetaskgraph-plugin-api-[\d.]+\.crate is packed from/],
    [
      "npm",
      "npm/cli/bin/onetaskgraph.js",
      /the source onetaskgraph-cli-[\d.]+\.tgz is packed from/,
    ],
    [
      "npm",
      "sdks/typescript/dist/index.js",
      /the source onetaskgraph-sdk-[\d.]+\.tgz is packed from/,
    ],
  ]) {
    const changed = join(checkout, path);
    const original = readFileSync(changed);
    writeFileSync(
      changed,
      Buffer.concat([original, Buffer.from("\n// changed after the build\n")]),
    );
    try {
      const before = requests().length;
      const moved = recipe(
        "publish",
        ["publish", "--to", registry, "--tag", tag, "--dist", independent],
        env,
      );
      assert.equal(moved.status, 1, `${path}: ${moved.output}`);
      assert.match(moved.output, packedFrom, path);
      assert.match(moved.output, /is not what the build produced/, path);
      assert.deepEqual(
        requests()
          .slice(before)
          .filter((r) => ["publish", "upload"].includes(r.action)),
        [],
        path,
      );
    } finally {
      writeFileSync(changed, original);
    }
  }
  // A crate refused part of the way through: those before it land, and the re-run sends only
  // the rest.
  control({ releases: [tag], refuse: [{ registry: "crates", package: "onetaskgraph-core" }] });
  let mark = requests().length;
  const refusedCrate = recipe(
    "publish",
    ["publish", "--to", "crates", "--tag", tag, "--dist", independent],
    env,
  );
  expectStatus(refusedCrate, 1, "a refused crate");
  const order = plan("independent")
    .filter((a) => a.registry === "crates")
    .map((a) => a.package);
  const sent = () =>
    requests()
      .slice(mark)
      .filter((r) => r.action === "publish" && r.registry === "crates");
  assert.deepEqual(
    sent().map((r) => [r.package, r.version, r.refused]),
    [
      ...order.slice(0, 6).map((name) => [name, version, false]),
      ["onetaskgraph-core", version, true],
    ],
    refusedCrate.output,
  );
  control({ releases: [tag] });
  mark = requests().length;
  const retriedCrates = recipe(
    "publish",
    ["publish", "--to", "crates", "--tag", tag, "--dist", independent],
    env,
  );
  expectStatus(retriedCrates, 0, "the crates re-run");
  // CI's cargo colours its status words, so a status line is matched with its escapes removed.
  const verification = stripVTControlCharacters(refusedCrate.output + retriedCrates.output);
  for (const crate of order)
    assert.ok(
      verification.includes(`Verifying ${crate} v${version}`),
      `${crate} was not verified from its packaged source:\n${verification}`,
    );
  assert.deepEqual(
    sent().map((r) => r.package),
    order.slice(6),
  );
  // The SDK's sdist refused after its wheel landed (uv sends wheels first); the re-run sends
  // the sdist alone.
  const [sdist, sdkWheel] = plan("independent")
    .filter((a) => a.registry === "pypi")
    .map((a) => a.file);
  control({ releases: [tag], refuse: [{ registry: "pypi", file: sdist, status: 403 }] });
  mark = requests().length;
  expectStatus(
    recipe("publish", ["publish", "--to", "pypi", "--tag", tag, "--dist", independent], env),
    1,
    "a refused SDK sdist",
  );
  const uploads = () =>
    requests()
      .slice(mark)
      .filter((r) => r.action === "upload")
      .map((r) => [r.file, r.refused]);
  assert.deepEqual(uploads(), [
    [sdkWheel, false],
    [sdist, true],
  ]);
  control({ releases: [tag] });
  mark = requests().length;
  expectStatus(
    recipe("publish", ["publish", "--to", "pypi", "--tag", tag, "--dist", independent], env),
    0,
    "the Python SDK re-run",
  );
  assert.deepEqual(uploads(), [[sdist, false]]);
  for (const artifact of plan("independent").filter((a) => a.registry === "pypi"))
    assert.ok(existsSync(join(independent, "python-sdk", artifact.file)), artifact.file);
  // The TypeScript SDK refused after the launcher landed; the re-run sends the SDK alone.
  control({
    releases: [tag],
    refuse: [{ registry: "npm", package: "@onetaskgraph/sdk", status: 403 }],
  });
  mark = requests().length;
  expectStatus(
    recipe("publish", ["publish", "--to", "npm", "--tag", tag, "--dist", independent], env),
    1,
    "a refused TypeScript SDK",
  );
  const published = () =>
    requests()
      .slice(mark)
      .filter((r) => r.action === "publish")
      .map((r) => [r.package, r.versions, r.refused]);
  assert.deepEqual(published(), [
    ["@onetaskgraph/cli", [version], false],
    ["@onetaskgraph/sdk", [version], true],
  ]);
  control({ releases: [tag] });
  mark = requests().length;
  expectStatus(
    recipe("publish", ["publish", "--to", "npm", "--tag", tag, "--dist", independent], env),
    0,
    "the launcher and TypeScript SDK re-run",
  );
  assert.deepEqual(published(), [["@onetaskgraph/sdk", [version], false]]);
  for (const registry of ["crates", "pypi", "npm"])
    expectStatus(
      recipe("publish", ["verify", "--from", registry, "--tag", tag, "--wait", "0"], env),
      0,
      `the publish job's ${registry} check`,
    );
  // And it fails when a registry does not serve one of them, until it does again.
  const sdk = plan("independent")
    .filter((a) => a.registry === "pypi")
    .map((a) => a.file);
  for (const [registry, hide] of [
    ["crates", [`onetaskgraph@${version}`]],
    ["pypi", sdk],
    ["npm", [`@onetaskgraph/sdk@${version}`]],
  ]) {
    control({ releases: [tag], hide });
    const missing = recipe(
      "publish",
      ["verify", "--from", registry, "--tag", tag, "--wait", "0"],
      env,
    );
    assert.equal(
      missing.status,
      1,
      `${registry} missing a package:\n${missing.output.slice(-2000)}`,
    );
    assert.match(missing.output, /release-cd: next: /);
    control({ releases: [tag] });
    expectStatus(
      recipe("publish", ["verify", "--from", registry, "--tag", tag, "--wait", "0"], env),
      0,
      `the publish job's ${registry} check once it is served again`,
    );
  }
  // A crates read the registry refuses fails at the deadline with the status script's own
  // diagnostic, and one it answers after a refusal passes without printing that diagnostic.
  control({ releases: [tag], refuse: [{ registry: "crates", action: "read", status: 503 }] });
  const refusedRead = recipe(
    "publish",
    ["verify", "--from", "crates", "--tag", tag, "--wait", "1"],
    env,
  );
  assert.equal(refusedRead.status, 1, refusedRead.output);
  assert.match(refusedRead.output, /crates\.io answered HTTP 503 for onetaskgraph-plugin-api /);
  assert.match(refusedRead.output, /\(still, after asking for \d+ s\)/);
  const crateReads = () =>
    requests().filter((r) => r.registry === "crates" && r.action === "read").length;
  const readsBefore = crateReads();
  const waiting = spawn(
    "just",
    ["release-publish", "verify", "--from", "crates", "--tag", tag, "--wait", "120"],
    {
      cwd: checkout,
      env: { ...process.env, PATH: `${shims(join(scratch, "shims"))}:${process.env.PATH}`, ...env },
    },
  );
  let waitingOutput = "";
  for (const stream of [waiting.stdout, waiting.stderr])
    stream.on("data", (chunk) => {
      waitingOutput += chunk;
    });
  const waited = new Promise((resolve) => waiting.on("exit", resolve));
  while (crateReads() === readsBefore) await new Promise((resolve) => setTimeout(resolve, 200));
  control({ releases: [tag] });
  assert.equal(await waited, 0, waitingOutput);
  assert.doesNotMatch(waitingOutput, /crates\.io answered HTTP|next: request /);
  // Packaging verification builds under other RUSTFLAGS than onetaskgraph:build, so in the
  // shared target it relinked target/debug/onetaskgraph while the e2e suites spawned it.
  const crateBuilds = invocations().filter((line) => line.startsWith("cargo publish "));
  assert.ok(crateBuilds.length > 0, "the journey published no crate");
  assert.deepEqual(
    readFileSync(publicationBuildDirs, "utf8").trim().split("\n"),
    crateBuilds.map(() => join(checkout, "target", "crate-publication")),
    "verification shares intermediates with other verifications, not ordinary test builds",
  );
  for (const line of crateBuilds)
    assert.ok(
      line.includes(`--target-dir ${join(checkout, "target", "crate-publication")}`),
      `a crate publication verifies in the target the e2e suites spawn from: ${line}`,
    );
});

test("the GitHub upload refuses a missing token, a malformed release and an untrusted upload host", {
  skip,
}, () => {
  for (const [name, env, state, reason] of [
    ["no token", { GH_TOKEN: "", GITHUB_TOKEN: "" }, { releases: [tag] }, /no GitHub token/],
    [
      "a malformed release",
      {},
      { releases: [tag], release_answer: { assets: "none" } },
      /is not a release/,
    ],
    [
      "a malformed asset",
      {},
      {
        releases: [tag],
        release_answer: {
          tag_name: tag,
          upload_url: "http://127.0.0.1:9/u",
          assets: [{ name: 5 }],
        },
      },
      /not a release asset/,
    ],
    ...[
      ["an asset id that is a boolean", { id: true, name: "x", size: 1 }],
      ["an asset id of zero", { id: 0, name: "x", size: 1 }],
      ["a negative asset size", { id: 1, name: "x", size: -1 }],
    ].map(([name, asset]) => [
      name,
      {},
      {
        releases: [tag],
        release_answer: { tag_name: tag, upload_url: "http://127.0.0.1:9/u", assets: [asset] },
      },
      /not a release asset/,
    ]),
    [
      "another tag's release",
      {},
      {
        releases: [tag],
        release_answer: { tag_name: "v0.0.1", upload_url: "http://127.0.0.1:9/u", assets: [] },
      },
      /it is the release of 'v0\.0\.1'/,
    ],
    [
      "a redirect to another origin",
      {},
      { releases: [tag], redirect_api: true },
      /refusing to follow a redirect to http:\/\/127\.0\.0\.1:\d+ with credentials/,
    ],
    [
      "an untrusted upload host",
      {},
      { releases: [tag], upload_host: "http://198.51.100.7:9/uploads" },
      /not a plain URL on GitHub's API or upload host/,
    ],
    ...[
      ["an upload path holding a space", "/github/uploads/a b{?name,label}"],
      ["an upload URL with a query of its own", "/github/uploads/assets?x=1{?name,label}"],
    ].map(([name, path]) => [
      name,
      {},
      {
        releases: [tag],
        release_answer: {
          tag_name: tag,
          upload_url: `http://127.0.0.1:${ports.main}${path}`,
          assets: [],
        },
      },
      /not a plain URL on GitHub's API or upload host/,
    ]),
  ]) {
    control(state);
    const mark = requests().length;
    const result = recipe(
      "macos",
      ["publish", "--to", "github", "--tag", tag, "--dist", join(scratch, "dist-macos")],
      {
        ...registries(),
        ...env,
      },
    );
    assert.equal(result.status, 1, `${name}:\n${result.output}`);
    assert.match(result.output, reason, name);
    assert.deepEqual(
      requests()
        .slice(mark)
        .filter((r) => r.action === "upload"),
      [],
      name,
    );
    // The token never reaches an origin other than the API it was given for.
    assert.ok(
      !requests()
        .slice(mark)
        .some((r) => r.port === ports.checksums && r.authorized),
      name,
    );
  }
  control({ releases: [tag] });
});

test("a publication refuses a build it cannot vouch for before it sends anything", { skip }, () => {
  const wheel = plan("linux").find((artifact) => artifact.kind === "wheel");
  const manifest = JSON.parse(readFileSync(join(dist, "release-linux.json"), "utf8"));
  const copy = (name, change) => {
    const directory = join(scratch, `refused-${name.replaceAll(" ", "-")}`);
    execFileSync("cp", ["-R", dist, directory]);
    change(directory);
    return directory;
  };
  const rewrite = (directory, value) =>
    writeFileSync(join(directory, "release-linux.json"), JSON.stringify(value));
  const cases = [
    ["no build", (d) => rmSync(join(d, "release-linux.json")), /no usable build of linux/],
    [
      "another tag",
      (d) => rewrite(d, { ...manifest, tag: "v0.0.1" }),
      /records a linux build of v0\.0\.1/,
    ],
    [
      "a file the build did not produce",
      (d) => writeFileSync(join(d, "wheels/x86_64-unknown-linux-gnu", wheel.file), "tampered"),
      /is not what the build produced/,
    ],
    [
      "a file with no recorded digest",
      (d) =>
        rewrite(d, {
          ...manifest,
          artifacts: manifest.artifacts.map(({ sha256: _, ...entry }) => entry),
        }),
      /is not what the build produced/,
    ],
    [
      "a list that is not the plan",
      (d) => rewrite(d, { ...manifest, artifacts: manifest.artifacts.slice(1) }),
      /does not list exactly the files linux releases/,
    ],
    [
      "a manifest that is not an object",
      (d) => rewrite(d, []),
      /no usable build of linux.*not a build manifest/,
    ],
    [
      "an entry that is not a file",
      (d) => rewrite(d, { ...manifest, artifacts: [5, ...manifest.artifacts] }),
      /no usable build of linux.*an artifact entry is not a file/,
    ],
    [
      "a digest that is not SHA-256",
      (d) =>
        rewrite(d, {
          ...manifest,
          artifacts: manifest.artifacts.map((entry) => ({ ...entry, sha256: "not-a-digest" })),
        }),
      /no usable build of linux.*an artifact entry is not a file/,
    ],
  ];
  for (const [name, change, reason] of cases) {
    writeFileSync(log, "");
    const result = recipe(
      "linux",
      ["publish", "--to", "pypi", "--tag", tag, "--dist", copy(name, change)],
      registries(),
    );
    assert.equal(result.status, 1, `${name}:\n${result.output}`);
    assert.match(result.output, reason, name);
    assert.match(result.output, /next: run `just release-linux build/, name);
    assert.ok(!invocations().some((line) => line.startsWith("uv publish")), `${name} reached uv`);
  }
});

test("a publication's dry run names exactly what it would send to each registry and sends nothing", {
  skip,
}, () => {
  const planned = plan("linux");
  const env = registries();
  control({ releases: [tag] });
  for (const registry of ["github", "pypi", "npm"]) {
    writeFileSync(log, "");
    const mark = requests().length;
    const result = recipe(
      "linux",
      ["publish", "--to", registry, "--tag", tag, "--dist", dist, "--dry-run"],
      env,
    );
    expectStatus(result, 0, `a dry run to ${registry}`);
    const files = planned.filter((artifact) => artifact.registry === registry).map((a) => a.file);
    assert.match(
      result.output,
      new RegExp(
        `dry run: would publish ${files.join(", ").replaceAll(".", "\\.")} to ${registry}`,
      ),
      registry,
    );
    assert.deepEqual(requests().slice(mark), [], `a dry run to ${registry} reached the double`);
    assert.ok(
      !invocations().some((line) => /^(uv publish|npm publish|cargo publish|gh |curl )/.test(line)),
      `a dry run to ${registry} ran a publication tool:\n${invocations().join("\n")}`,
    );
  }
});

test("registry verification waits out a registry that has not caught up, and fails at its deadline", {
  skip,
}, async () => {
  const wheel = plan("linux").find((artifact) => artifact.kind === "wheel").file;
  control({ releases: [tag], hide: [wheel] });
  const deadline = recipe(
    "linux",
    ["verify", "--from", "pypi", "--tag", tag, "--wait", "1"],
    registries(),
  );
  // Past its deadline the step fails, naming what the index lacks, rather than waiting on.
  assert.equal(deadline.status, 1, deadline.output);
  assert.match(deadline.output, /No matching distribution found for onetaskgraph-cli==/);
  assert.match(deadline.output, /next: check what the index serves/);
  assert.match(deadline.output, /\(still, after asking for \d+ s\)/);
  const waiting = spawn(
    "just",
    ["release-linux", "verify", "--from", "pypi", "--tag", tag, "--wait", "120"],
    { cwd: checkout, env: { ...process.env, ...registries() } },
  );
  let output = "";
  for (const stream of [waiting.stdout, waiting.stderr])
    stream.on("data", (chunk) => {
      output += chunk;
    });
  const exited = new Promise((resolve) => waiting.on("exit", resolve));
  const reads = () =>
    requests().filter((r) => r.registry === "pypi" && r.action === "read-index").length;
  const before = reads();
  // The first read is refused; the wheel is served only once it has been, so a pass needs a retry.
  while (reads() === before) await new Promise((resolve) => setTimeout(resolve, 200));
  await new Promise((resolve) => setTimeout(resolve, 3000));
  control({ releases: [tag] });
  assert.equal(await exited, 0, output);
  assert.ok(reads() - before >= 2, `verification read the index ${reads() - before} time(s)`);
  // It waited quietly: one line, the install it made.
  assert.deepEqual(output.match(/^release-cd: .*$/gm), [
    output.match(
      /^release-cd: installed v[\d.]+ for x86_64-unknown-linux-gnu from pypi and ran it$/m,
    )?.[0],
  ]);
});

test("the npm publication refuses a package set or platform it does not publish", {
  skip:
    process.platform === "win32" && "a Linux-shaped scratch directory stands in for the carriers",
}, () => {
  for (const [env, reason] of [
    [{ NPM_PUBLISH_SET: "everything" }, /NPM_PUBLISH_SET must be all, carriers or root/],
    [
      { NPM_PUBLISH_SET: "carriers", NPM_PLATFORMS: "../platforms/linux-x64" },
      /not one of the platforms under npm\/platforms/,
    ],
    [{ NPM_PUBLISH_SET: "carriers", NPM_PLATFORMS: "   " }, /NPM_PLATFORMS names no platform/],
    [
      { NPM_PUBLISH_SET: "carriers", NPM_PLATFORMS: "darwin-x64" },
      /not one of the platforms under npm\/platforms/,
    ],
  ]) {
    const result = spawnSync("bash", ["scripts/publish-npm.sh"], {
      cwd: checkout,
      encoding: "utf8",
      env: {
        ...process.env,
        NODE_AUTH_TOKEN: "fixture-token",
        NPM_CARRIERS: scratch,
        NPM_REGISTRY: "http://127.0.0.1:9/",
        ...env,
      },
    });
    assert.equal(result.status, 64, result.stderr);
    assert.match(result.stderr, reason);
    assert.match(result.stderr, /next: /);
  }
});

test("the driver refuses a registry address it would send a token to, and a publication with no token", {
  skip,
}, () => {
  control({ releases: [tag] });
  const independent = join(scratch, "dist-independent");
  const before = requests().length;
  for (const [name, args, env, reason] of [
    [
      "an npm registry carrying credentials",
      ["linux", "verify", "--from", "npm", "--wait", "0"],
      { NPM_REGISTRY: "http://someone:secret@127.0.0.1:9/" },
      /NPM_REGISTRY is .*, not an http\(s\) URL naming a host/,
    ],
    [
      "a PyPI index with a query",
      ["linux", "verify", "--from", "pypi", "--wait", "0"],
      { ONETASKGRAPH_PYPI_SIMPLE_URL: "http://127.0.0.1:9/simple/?mirror=1" },
      /ONETASKGRAPH_PYPI_SIMPLE_URL is .*, not an http\(s\) URL naming a host/,
    ],
    [
      "a GitHub API on no valid port",
      ["linux", "publish", "--to", "github", "--dist", dist],
      { GITHUB_API_URL: "http://127.0.0.1:99999" },
      /GITHUB_API_URL is .*, not an http\(s\) URL naming a host/,
    ],
    [
      "a GitHub API whose host holds a space",
      ["linux", "publish", "--to", "github", "--dist", dist],
      { GITHUB_API_URL: "http://bad host.invalid/" },
      /GITHUB_API_URL is .*, not an http\(s\) URL naming a host/,
    ],
    [
      "an npm registry whose path holds a control character",
      ["linux", "verify", "--from", "npm", "--wait", "0"],
      { NPM_REGISTRY: "http://127.0.0.1:9/a\tb/" },
      /NPM_REGISTRY is .*, not an http\(s\) URL naming a host/,
    ],
    [
      "a release download base that is not http(s)",
      ["publish", "available", "--from", "github", "--wait", "0"],
      { ONETASKGRAPH_RELEASE_BASE_URL: "ftp://example.invalid/releases" },
      /ONETASKGRAPH_RELEASE_BASE_URL is .*, not an http\(s\) URL naming a host/,
    ],
    [
      "PyPI with no token",
      ["linux", "publish", "--to", "pypi", "--dist", dist],
      { UV_PUBLISH_TOKEN: "" },
      /PYPI_TOKEN is required/,
    ],
    [
      "crates.io with no token",
      ["publish", "publish", "--to", "crates", "--dist", independent],
      { ONETASKGRAPH_CARGO_REGISTRY: "", CARGO_REGISTRY_TOKEN: "" },
      /CARGO_REGISTRY_TOKEN is required/,
    ],
  ]) {
    const [job, ...phase] = args;
    const result = recipe(job, [...phase, "--tag", tag], { ...registries(), ...env });
    assert.equal(result.status, 1, `${name}:\n${result.output}`);
    assert.match(result.output, reason, name);
    assert.match(result.output, /release-cd: next: /, name);
  }
  assert.deepEqual(
    requests()
      .slice(before)
      .filter((r) => ["upload", "publish"].includes(r.action)),
    [],
  );
});

test("a build refuses another tag's release, and a wheel or npm package named otherwise than the plan", {
  skip,
}, () => {
  const other = recipe("linux", [
    "build",
    "--tag",
    "v9.8.7",
    "--dist",
    join(scratch, "dist-other-tag"),
  ]);
  assert.equal(other.status, 1, other.output);
  assert.match(other.output, /the tree is not at the release version 9\.8\.7/);
  assert.ok(!existsSync(join(scratch, "dist-other-tag", "release-linux.json")));
  // The packaging half over stand-in wheels, in a copy of the scripts and carrier manifests,
  // so the checkout's own built binary is never replaced by a stand-in.
  const tree = join(scratch, "package-tree");
  mkdirSync(tree);
  for (const directory of ["scripts", "npm"])
    execFileSync("cp", ["-R", join(checkout, directory), tree]);
  const wheelFor = (planTag, name) => {
    const directory = join(tree, `dist-${planTag}`, "wheels/x86_64-unknown-linux-gnu");
    mkdirSync(directory, { recursive: true });
    execFileSync("python3", [
      "-c",
      "import sys, zipfile\nwith zipfile.ZipFile(sys.argv[1], 'w') as packed:\n    packed.writestr('cli.data/scripts/onetaskgraph', b'stand-in')",
      join(directory, name),
    ]);
    return join(tree, `dist-${planTag}`);
  };
  const planned = plan("linux").find((artifact) => artifact.kind === "wheel").file;
  for (const [name, planTag, wheel, reason] of [
    [
      "a wheel maturin tagged otherwise",
      tag,
      planned.replace("manylinux_2_39", "manylinux_2_40"),
      /maturin built .*manylinux_2_40.*, where the release publishes .*manylinux_2_39/,
    ],
    [
      "an npm package at another version than the release",
      "v9.8.7",
      plan("linux", "v9.8.7").find((artifact) => artifact.kind === "wheel").file,
      /npm packed .*onetaskgraph-cli-linux-x64-[\d.]+\.tgz.*, where the release publishes onetaskgraph-cli-linux-x64-9\.8\.7\.tgz/,
    ],
  ]) {
    const result = spawnSync(
      "python3",
      [
        "scripts/release_cd.py",
        "--platform",
        "linux",
        "package",
        "--tag",
        planTag,
        "--dist",
        wheelFor(planTag, wheel),
      ],
      { cwd: tree, encoding: "utf8" },
    );
    assert.equal(result.status, 1, `${name}:\n${result.stdout}${result.stderr}`);
    assert.match(result.stderr, reason, name);
    assert.match(result.stderr, /release-cd: next: /, name);
  }
});
