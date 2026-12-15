"""Run independent scratch-tree guards in three bounded lanes, preserving every verdict.

Exit 0 when all guards pass, 1 for manifest or guard failures, and 2 for invalid arguments.
"""
from concurrent.futures import ThreadPoolExecutor, as_completed
from dataclasses import dataclass
from pathlib import Path
import argparse
from functools import cache
import json
import platform
import shlex
import subprocess
import sys
import time

from release_products import bash_executable


@dataclass(frozen=True)
class Guard:
    command: str
    arguments: tuple[str, ...]


@dataclass(frozen=True)
class Result:
    guard: Guard
    status: int
    output: str


def guards(project: Path) -> list[Guard]:
    document = json.loads(project.read_text(encoding='utf-8'))
    commands = document['metadata']['testCommands']
    if not isinstance(commands, list) or not commands:
        raise ValueError('metadata.testCommands must be a nonempty list')
    parsed = []
    for command in commands:
        if not isinstance(command, str) or not command.strip():
            raise ValueError('every test command must be a nonempty string')
        arguments = tuple(shlex.split(command))
        if not arguments or not arguments[0]:
            raise ValueError('a test command has no executable')
        if any('\0' in argument for argument in arguments):
            raise ValueError('test command arguments cannot contain NUL')
        parsed.append(Guard(command, arguments))
    return parsed


@cache
def bash() -> str:
    return bash_executable(platform.system())


def resolve(arguments: tuple[str, ...]) -> tuple[str, ...]:
    # Without a shell, Windows finds System32's WSL launcher before Git Bash for a bare `bash`.
    if arguments[0] == 'bash':
        return (bash(), *arguments[1:])
    return arguments


def run(guard: Guard, root: Path) -> Result:
    try:
        completed = subprocess.run(
            resolve(guard.arguments), cwd=root, capture_output=True, text=True,
            encoding='utf-8', errors='replace', check=False,
        )
        return Result(guard, completed.returncode, completed.stdout + completed.stderr)
    except (OSError, ValueError) as error:
        return Result(guard, 1, str(error))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--project', type=Path, default=Path(__file__).with_name('project.json'))
    arguments = parser.parse_args()
    try:
        project = arguments.project.resolve()
        pending = guards(project)
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f'script-guards: cannot read the test commands: {error}', file=sys.stderr)
        print('script-guards: next: restore metadata.testCommands in scripts/project.json', file=sys.stderr)
        return 1
    started = time.monotonic()
    failed = False
    # Each guard owns its scratch trees; bound their IO and nested schedulers during CI.
    with ThreadPoolExecutor(max_workers=3) as pool:
        futures = [pool.submit(run, guard, project.parent.parent) for guard in pending]
        for future in as_completed(futures):
            result = future.result()
            if result.status:
                failed = True
                print(f'script-guards: {result.guard.command} exited {result.status}', file=sys.stderr)
                print(result.output.rstrip(), file=sys.stderr)
                print(f'script-guards: next: fix the finding above and rerun {result.guard.command}', file=sys.stderr)
    if failed:
        return 1
    print(f'script-guards: {len(pending)} passed in {time.monotonic() - started:.1f}s')
    return 0


if __name__ == '__main__':
    sys.exit(main())
