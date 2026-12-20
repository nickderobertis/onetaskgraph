// board-recording-added-requests's command: reports, through the onebudgetspec SDK, how many
// requests the usage journey's GitHub stand-in received beyond those each operation is expected
// to send. It measures nothing itself: tests/journey/usage.rs saved both lists. A missing or
// malformed recording is an error, never a figure.
import { readFileSync } from "node:fs";
import { report } from "@onebudgetspec/sdk";

const isLines = (value) =>
  Array.isArray(value) && value.every((line) => typeof line === "string" && line !== "");

function recorded(path) {
  const next = "run `cargo test -p onetaskgraph-github-projects --test plugin usage::`";
  let recording;
  try {
    recording = JSON.parse(readFileSync(path, "utf8"));
  } catch (error) {
    throw Error(`cannot read the usage journey's recording ${path} (${error.message}): ${next}`);
  }
  const operations = recording?.schema_version === 1 ? recording.operations : undefined;
  if (
    !Array.isArray(operations) ||
    operations.length === 0 ||
    !operations.every(
      (one) =>
        typeof one?.operation === "string" &&
        isLines(one.received) &&
        isLines(one.expected) &&
        one.received.length > 0,
    )
  )
    throw Error(`${path} is not a recording the usage journey wrote: delete it and ${next}`);
  return operations;
}

/** The lines of `received` left once each of `expected` has accounted for one. */
function extras(received, expected) {
  const left = [...expected];
  return received.filter((line) => {
    const at = left.indexOf(line);
    if (at < 0) return true;
    left.splice(at, 1);
    return false;
  });
}

try {
  const [path, ...rest] = process.argv.slice(2);
  if (!path || rest.length > 0)
    throw Error("usage: node usage-requests-budget.mjs <the usage journey's recording>");
  const operations = recorded(path);
  const total = (field) => operations.reduce((sum, one) => sum + one[field].length, 0);
  const detail = operations.map(({ operation, received, expected }) => {
    const extra = extras(received, expected);
    const named = extra.length > 0 ? ` (extra: ${extra.join(", ")})` : "";
    return `${operation}: received ${received.length}, expected ${expected.length}${named}`;
  });
  report(total("received") - total("expected"), detail.join("\n"));
} catch (error) {
  console.error(`usage-requests-budget: ${error.message}`);
  process.exitCode = 1;
}
