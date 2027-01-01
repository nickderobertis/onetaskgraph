"""Propagate the existing affected-selection decision and collect available telemetry."""
import asyncio
from dataclasses import dataclass
from enum import StrEnum
import os
import re
from typing import NewType
from pathlib import Path
import shlex
import shutil
import sys
import uuid

LIVE_LABEL = "live-session"
HOST_LABEL = "host"
# The budgets of seconds a person waits for one command, and the label they carry. This step
# times them itself, just before they are judged, and only where ci-job.sh says it may: beside
# the suites they were taken from other work's waits for a core, which the limits leave no room for.
TIMED_LABEL = "timed"
BudgetId = NewType("BudgetId", str)  # an id of budgets.yaml, which onebudgetspec validates
TIMED_BUDGETS = (BudgetId("plan-approval-seconds"), BudgetId("plan-read-seconds"))
TIMES_COMMANDS = "ONETASKGRAPH_TIMES_COMMANDS"  # `1` in test-linux alone (scripts/ci-job.sh)
TIMED_BINARY = "ONETASKGRAPH_TIMED_BINARY"  # the binary those journeys spawn (tests/seconds)
# Every text this step decodes, in the encoding its producer is made to write on every
# platform. Left to the default, Windows pipes carry the ANSI code page, where the selection
# helper's em dash is byte 0x97 and refuses to decode as UTF-8.
SELECTION_ENCODING = "utf-8"  # live-lane-selection.sh reconfigures both its streams to this
OBJECT_NAME_ENCODING = "ascii"  # `git rev-parse` prints a hexadecimal object name
SessionId = NewType("SessionId", str)
# Repeats of this step within one job (the gate's own recipe checks drive `just check` and
# `just gate` again) each take a fresh sibling of the job's location rather than refusing.
MAX_INVOCATIONS = 100
# What the `budgets` target saves and declares as its output. A caller exercising this step
# (the lane-wiring fixture) moves it into its own sandbox, so a fixture run never replaces
# the results a replayed `budgets` restored, which the CI report job reads.
RESULTS_FILE = "target/budget-results/onetaskgraph-github-projects-e2e-budget-results.json"
# The live-session budget's own, saved by onetaskgraph-github-projects-e2e-live:budgets: that
# project is what the lane's inputs select, so an engine-only diff neither measures nor saves it.
LIVE_RESULTS_FILE = "target/budget-results/onetaskgraph-github-projects-e2e-live-budget-results.json"


class Selection(StrEnum):
    RUN = "run"
    NOT_SELECTED = "not-selected"


class Scope(StrEnum):
    """Which budgets of the suite's file one `budgets` invocation judges."""
    ALL = "all"  # every budget, the live session's when it can be read
    OFFLINE = "offline"  # the stand-in journeys' (onetaskgraph-github-projects-e2e:budgets)
    LIVE = "live"  # the live session's (onetaskgraph-github-projects-e2e-live:budgets)


def session_id(value: str) -> SessionId:
    if not re.fullmatch(r"[A-Za-z0-9_-]{1,256}", value):
        raise ValueError("session identity must be a safe path component")
    return SessionId(value)


def fresh_directory(requested: Path) -> Path:
    """The requested location, or the first unused `<name>.<n>` beside it when an earlier
    invocation of this job already holds it. Each is created exclusively, so no earlier
    invocation's records are ever reused, overwritten or mixed into this one's bill."""
    requested.parent.mkdir(parents=True, exist_ok=True)
    for ordinal in range(1, MAX_INVOCATIONS + 1):
        candidate = requested if ordinal == 1 else requested.with_name(f"{requested.name}.{ordinal}")
        try:
            candidate.mkdir()
        except FileExistsError:
            continue
        if candidate != requested:
            print(f"github-live-session telemetry: {requested} holds an earlier invocation's "
                  f"records; this invocation records in {candidate}", file=sys.stderr, flush=True)
        return candidate
    raise ValueError(f"{MAX_INVOCATIONS} invocations already recorded beside {requested}; "
                     "remove the stale ones under target/debug/telemetry, then rerun")


@dataclass(frozen=True)
class ProcessResult:
    status: int
    stdout: str
    stderr: str


def executable(name: str) -> str:
    if os.name == "nt" and name == "bash":
        # Search PATH ourselves: CreateProcess otherwise prefers System32's WSL
        # launcher. Git Bash is identified by its accompanying MSYS runtime.
        candidates = [Path(directory) / "bash.exe" for directory in os.get_exec_path()]
        git = shutil.which("git.exe")
        if git:
            git_root = Path(git).resolve().parent.parent
            candidates.extend([git_root / "bin/bash.exe", git_root / "usr/bin/bash.exe"])
        for candidate in candidates:
            runtimes = [candidate.parent / "msys-2.0.dll",
                        candidate.parent.parent / "usr/bin/msys-2.0.dll"]
            if candidate.is_file() and any(runtime.is_file() for runtime in runtimes):
                return str(candidate.resolve())
        raise ValueError("Git for Windows Bash executable with MSYS runtime not found on PATH")
    resolved = shutil.which(name)
    if resolved is None:
        raise ValueError(f"executable not found: {name}")
    # Absolute, and by the name it was found under: rustup is `cargo` only when called `cargo`.
    return os.path.abspath(resolved)


def decoded(raw: bytes | None, encoding: str | None) -> str:
    """Strictly decoded: a byte outside the producer's encoding refuses the step."""
    return raw.decode(encoding) if raw is not None and encoding is not None else ""


async def execute(command: list[str], root: Path, *, stdout_encoding: str | None = None,
                  stderr_encoding: str | None = None,
                  environment: dict[str, str] | None = None) -> ProcessResult:
    """Run a command; a stream is captured only when its producer's encoding is named."""
    process = await asyncio.create_subprocess_exec(
        executable(command[0]), *command[1:], cwd=root, env=environment,
        stdout=asyncio.subprocess.PIPE if stdout_encoding else None,
        stderr=asyncio.subprocess.PIPE if stderr_encoding else None,
    )
    stdout, stderr = await process.communicate()
    if process.returncode is None:
        raise RuntimeError("completed process has no exit status")
    return ProcessResult(process.returncode, decoded(stdout, stdout_encoding),
                         decoded(stderr, stderr_encoding))


async def select(policy: str, command: list[str], root: Path) -> int:
    result = await execute(["bash", policy, "--nx-exclusions"], root,
                           stdout_encoding=SELECTION_ENCODING,
                           stderr_encoding=SELECTION_ENCODING)
    # Re-emitted in the encoding it was written in, whatever this platform's stderr uses.
    sys.stderr.flush()
    sys.stderr.buffer.write(result.stderr.encode(SELECTION_ENCODING))
    sys.stderr.buffer.flush()
    exclusions = shlex.split(result.stdout) if result.status == 0 else []
    if len(exclusions) > 1 or any(not value.startswith("--exclude=") for value in exclusions):
        raise ValueError("selection helper returned malformed Nx exclusions")
    excluded = exclusions[0].removeprefix("--exclude=").split(",") if exclusions else []
    environment = os.environ.copy()
    selection = Selection.NOT_SELECTED if "onetaskgraph-github-projects" in excluded else Selection.RUN
    environment["GITHUB_LIVE_SELECTION"] = selection.value
    if selection is Selection.RUN and environment.get("GH_PROJECTS_TOKEN"):
        identity = session_id(environment.get("GITHUB_LIVE_SESSION_ID") or f"local-{uuid.uuid4().hex}")
        directory = Path(environment.get("GITHUB_LIVE_SESSION_DIR") or
                         root / "target/debug/telemetry/github-live-session" / identity)
        directory = await asyncio.to_thread(fresh_directory, directory)
        environment["GITHUB_LIVE_SESSION_ID"] = identity
        environment["GITHUB_LIVE_SESSION_DIR"] = str(await asyncio.to_thread(directory.resolve))
        if not environment.get("GITHUB_LIVE_SOURCE_REVISION"):
            # git's own diagnostics reach stderr directly; only the object name is decoded.
            revision = await execute(["git", "rev-parse", "HEAD"], root,
                                     stdout_encoding=OBJECT_NAME_ENCODING)
            name = revision.stdout.strip()
            if revision.status or not re.fullmatch(r"[0-9a-f]{40,64}", name):
                raise ValueError(f"source revision unavailable: git rev-parse HEAD exited "
                                 f"{revision.status} printing {name!r}")
            environment["GITHUB_LIVE_SOURCE_REVISION"] = name
    return (await execute([*command, *exclusions], root, environment=environment)).status


def timed_budgets(ids: list[BudgetId], scope: Scope) -> list[BudgetId]:
    """The timed budgets this invocation judges: those of `ids`, or all when it names none,
    where the job says it times commands, and none of them elsewhere."""
    times = os.environ.get(TIMES_COMMANDS, "")
    if times not in ("", "1"):
        raise ValueError(f"{TIMES_COMMANDS} is {times!r}; it is 1 or unset")
    if scope is Scope.LIVE or not times:
        return []
    return [budget for budget in TIMED_BUDGETS if not ids or budget in ids]


async def time_commands(root: Path, timed: list[BudgetId]) -> int:
    """Time the commands of `timed` now, with the ordinary build of the binary. What an earlier
    run recorded goes first, so a run that does not happen leaves no figure to judge."""
    directory = Path(os.environ.get("GITHUB_ASSET_TELEMETRY_DIR") or
                     root / "target/debug/telemetry/onetaskgraph-github-projects-e2e")
    recordings = [directory / f"{budget}.json" for budget in timed]
    for recording in recordings:
        recording.unlink(missing_ok=True)
    binary = Path(os.environ.get(TIMED_BINARY) or
                  root / "target/debug" / ("onetaskgraph.exe" if os.name == "nt" else "onetaskgraph"))
    if not binary.is_file():
        print(f"{', '.join(timed)}: nothing was timed, because there is no binary at {binary}; "
              "build it with `bun x nx run onetaskgraph:build`, then rerun", file=sys.stderr, flush=True)
        return 1
    # The harness may be the coverage build's, which that job already holds; the binary is not.
    environment = {**os.environ, TIMED_BINARY: str(binary),
                   "GITHUB_ASSET_TELEMETRY_DIR": str(directory)}
    status = (await execute(["cargo", "test", "--quiet", "-p", "onetaskgraph-github-projects-e2e",
                             "--all-features", "--locked", "--test", "seconds"],
                            root, environment=environment)).status
    missing = [recording.name for recording in recordings if not recording.is_file()]
    if status or missing:
        print(f"{', '.join(timed)}: the timing run exited {status} and left unrecorded: "
              f"{', '.join(missing) or 'nothing'}", file=sys.stderr, flush=True)
        return status or 1
    return 0


async def budgets(root: Path, ids: list[BudgetId], scope: Scope = Scope.ALL) -> int:
    try:
        selected = Selection(os.environ.get("GITHUB_LIVE_SELECTION", Selection.RUN.value))
    except ValueError as error:
        raise ValueError("invalid propagated GitHub live selection") from error
    default_results = LIVE_RESULTS_FILE if scope is Scope.LIVE else RESULTS_FILE
    # Wall-clock figures the host's load moves are the uncached `budgets-host` target's alone.
    arguments = ["bun", "run", "onebudgetspec", "check",
                 "crates/onetaskgraph-github-projects-e2e/budgets.yaml",
                 "--exclude-label", HOST_LABEL,
                 "--save-results", os.environ.get("GITHUB_BUDGET_RESULTS_FILE", default_results)]
    # Delegate ID validation and selection to the same checker. With no operands the
    # gate still measures every budget of its scope; callers can ask about a specific recording.
    arguments.extend(f"--id={budget}" for budget in ids)
    timed = timed_budgets(ids, scope)
    # A failed timing still has every budget judged and reported, and fails the step.
    unrecorded = await time_commands(root, timed) if timed else 0
    if not os.environ.get(TIMES_COMMANDS) and scope is not Scope.LIVE:
        print(f"{', '.join(TIMED_BUDGETS)}: not judged here; test-linux times and judges them "
              f"({TIMES_COMMANDS}=1)", flush=True)
        arguments.extend(["--exclude-label", TIMED_LABEL])
    if scope is Scope.OFFLINE:
        arguments.extend(["--exclude-label", LIVE_LABEL])
        return (await execute(arguments, root)).status or unrecorded
    if scope is Scope.LIVE:
        arguments.extend(["--label", LIVE_LABEL])
    if selected is Selection.NOT_SELECTED or not os.environ.get("GH_PROJECTS_TOKEN"):
        reason = "existing selection policy did not select the lane" if selected is Selection.NOT_SELECTED else "no GitHub credential was supplied"
        print(f"github-live-session-points unavailable: {reason}", flush=True)
        arguments.extend(["--exclude-label", LIVE_LABEL])
    return (await execute(arguments, root)).status or unrecorded


async def main(arguments: list[str]) -> int:
    root = (await asyncio.to_thread(Path(__file__).resolve)).parents[2]
    match arguments:
        case ["select", policy, command, *remaining]:
            return await select(policy, [command, *remaining], root)
        case ["budgets", "--offline", *ids]:
            return await budgets(root, [BudgetId(budget) for budget in ids], Scope.OFFLINE)
        case ["budgets", "--live", *ids]:
            return await budgets(root, [BudgetId(budget) for budget in ids], Scope.LIVE)
        case ["budgets", *ids]:
            return await budgets(root, [BudgetId(budget) for budget in ids])
        case _:
            raise ValueError("expected select POLICY NX_COMMAND... or "
                             "budgets [--offline | --live] [BUDGET_ID...]")


if __name__ == "__main__":
    try:
        status = asyncio.run(main(sys.argv[1:]))
    except (OSError, ValueError) as error:
        print(f"GitHub live collection refused: {error}", file=sys.stderr)
        status = 1
    sys.exit(status)
