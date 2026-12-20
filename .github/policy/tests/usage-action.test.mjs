import "../../test-setup.mjs";
import assert from "node:assert/strict";
import { test } from "node:test";
import { workflows } from "../../workflow-graph.mjs";

// Which jobs keep the GitHub requests they make with a token of the account: every one handed
// such a token runs onevcs's usage action first, so that every call after it is recorded, and a
// job with none does not. This proves placement alone.

const ACTION = /^nickderobertis\/onevcs\/actions\/github-usage@v\d+\.\d+\.\d+$/;

// Secrets that reach no GitHub API as the account: the job's own token, and other services'.
const NOT_PERSONAL = new Set([
  "GITHUB_TOKEN",
  "CARGO_REGISTRY_TOKEN",
  "CLAUDE_CODE_OAUTH_TOKEN",
  "LINEAR_API_KEY",
  "NPM_TOKEN",
  "PYPI_TOKEN",
]);

// Jobs handed a personal token that ask GitHub through none of gh, onevcs and onetaskgraph,
// the callers the action records, by what they run instead.
const UNRECORDED = {
  "live-janitor.yml cleanup":
    "onetaskgraph-live-janitor, which sends its requests with an HTTP client of its own",
};

/** The personal-token secrets `value`, any part of a workflow, names. */
function personal(value) {
  const text = JSON.stringify(value ?? {});
  const named = [];
  for (const [, expression] of text.matchAll(/\$\{\{(.*?)\}\}/g)) {
    for (const [, name] of expression.matchAll(/\bsecrets\s*(?:\.\s*|\[\s*')([A-Za-z_]\w*)/g))
      named.push(name.toUpperCase());
    // Handed whole, the context holds every secret, the account's included.
    if (/\bsecrets\b(?!\s*[.[])/.test(expression)) named.push("every secret");
  }
  if (text.includes('"secrets":"inherit"')) named.push("every secret");
  return [...new Set(named)].filter((name) => !NOT_PERSONAL.has(name));
}

/** What is wrong with where `definitions` run the action, each problem naming its job. */
function problems(definitions) {
  const found = [];
  const tokens = new Map();
  const pins = new Set();
  for (const [file, workflow] of Object.entries(definitions))
    for (const [id, job] of Object.entries(workflow.jobs)) {
      const name = `${file} ${id}`;
      const handed = personal([workflow.env, job]);
      tokens.set(name, handed);
      const at = (job.steps ?? []).flatMap(({ uses }, index) =>
        uses?.includes("/actions/github-usage") ? [index] : [],
      );
      for (const index of at) {
        const { uses } = job.steps[index];
        if (!ACTION.test(uses)) found.push(`${name} pins ${uses}, which is no release of onevcs`);
        pins.add(uses);
      }
      if (handed.length === 0 || name in UNRECORDED) {
        if (at.length > 0) found.push(`${name} runs the usage action, which records nothing of it`);
      } else if (at.length !== 1 || at[0] !== 0)
        found.push(
          `${name} is handed ${handed.join(", ")} and does not run the usage action first`,
        );
    }
  for (const name of Object.keys(UNRECORDED))
    if (!tokens.get(name)?.length)
      found.push(`${name} is excepted, and no such job is handed a personal token`);
  if (pins.size > 1)
    found.push(`the usage action is pinned ${pins.size} ways: ${[...pins].join(", ")}`);
  return found;
}

const refuses = (edit, ...expected) => {
  const copy = structuredClone(workflows());
  edit(copy);
  const found = problems(copy);
  assert.equal(found.length, expected.length, found.join("\n"));
  for (const [index, text] of expected.entries()) assert.match(found[index], text);
};
const action = () => workflows()["ci.yml"].jobs["test-linux"].steps[0];
const handed = (secret) => ({
  "runs-on": "ubuntu-latest",
  steps: [{ run: "gh pr list", env: { GH_TOKEN: `\${{ secrets.${secret} }}` } }],
});

test("every job handed a personal token runs the usage action first, and no other job does", () => {
  assert.deepEqual(problems(workflows()), []);
});

test("a job handed a personal token, at any level, needs the action or an entry", () => {
  const missing =
    /^ci\.yml added is handed RELEASE_PLZ_TOKEN and does not run the usage action first$/;
  refuses((all) => {
    all["ci.yml"].jobs.added = handed("RELEASE_PLZ_TOKEN");
  }, missing);
  refuses((all) => {
    all["ci.yml"].jobs.added = {
      "runs-on": "ubuntu-latest",
      env: { GH_TOKEN: `\${{ secrets['RELEASE_PLZ_TOKEN'] || github.token }}` },
      steps: [{ run: "true" }],
    };
  }, missing);
  refuses((all) => {
    all["visual-docs.yml"].env = { GH_TOKEN: `\${{ secrets.VISUAL_DOCS_PUSH_TOKEN }}` };
  }, /^visual-docs\.yml visual-docs is handed VISUAL_DOCS_PUSH_TOKEN /);
  refuses((all) => {
    all["ci.yml"].jobs.added = { uses: "./.github/workflows/called.yml", secrets: "inherit" };
  }, /^ci\.yml added is handed every secret /);
});

test("the action after another step is refused", () => {
  for (const [file, id] of [
    ["ci.yml", "test-linux"],
    ["release-plz.yml", "release-plz"],
  ])
    refuses(
      (all) => {
        const { steps } = all[file].jobs[id];
        steps.splice(1, 0, steps.shift());
      },
      new RegExp(
        `^${file.replace(".", "\\.")} ${id} is handed .* does not run the usage action first$`,
      ),
    );
});

test("the action on a job handed no personal token, or on an excepted one, is refused", () => {
  for (const [file, id] of [
    ["ci.yml", "lint"],
    ["linear-documents.yml", "documents"],
    ["live-janitor.yml", "cleanup"],
  ])
    refuses(
      (all) => {
        all[file].jobs[id].steps.unshift(action());
      },
      new RegExp(`^${file.replace(".", "\\.")} ${id} runs the usage action, which records nothing`),
    );
});

test("an exception whose job is gone, or is handed no personal token, is refused", () => {
  const stale =
    /^live-janitor\.yml cleanup is excepted, and no such job is handed a personal token$/;
  refuses((all) => {
    delete all["live-janitor.yml"].jobs.cleanup;
  }, stale);
  refuses((all) => {
    for (const step of all["live-janitor.yml"].jobs.cleanup.steps) delete step.env;
  }, stale);
});

test("the action at anything but one release of onevcs is refused", () => {
  refuses(
    (all) => {
      all["ci.yml"].jobs["test-linux"].steps[0].uses =
        "nickderobertis/onevcs/actions/github-usage@main";
    },
    /^ci\.yml test-linux pins .*@main, which is no release of onevcs$/,
    /^the usage action is pinned 2 ways/,
  );
});
