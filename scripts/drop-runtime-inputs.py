"""Take every `runtime` input out of a scratch tree's Nx configuration.

    python3 scripts/drop-runtime-inputs.py <scratch tree>

A runtime input is a command Nx runs to key a task's result: the Cargo closure, the semantic
manifest digests, each tool's version. Nx runs every one of them each time it plans or runs a
task, so the guards that plan this repository's jobs dozens of times over a scratch tree spent
most of their time on keys nothing there is cached under. What a change selects is decided by
the file inputs, which stay, so a guard reading selections reads the same ones.

Exit 0 when done, 1 when the tree cannot be read or written, and 2 for invalid arguments.
"""
import json
from pathlib import Path
import subprocess
import sys


def kept(inputs: list) -> list:
    return [entry for entry in inputs if not (isinstance(entry, dict) and "runtime" in entry)]


def strip(path: Path, targets: str) -> None:
    try:
        rewrite(path, targets)
    except (ValueError, AttributeError, TypeError) as error:
        raise ValueError(f"{path}: {error}") from error


def rewrite(path: Path, targets: str) -> None:
    document = json.loads(path.read_text(encoding="utf-8"))
    named = document.get("namedInputs", {})
    for name, inputs in named.items():
        named[name] = kept(inputs)
    for target in document.get(targets, {}).values():
        if "inputs" in target:
            target["inputs"] = kept(target["inputs"])
    with path.open("w", encoding="utf-8", newline="\n") as handle:
        handle.write(json.dumps(document, indent=2) + "\n")


def main(arguments: list[str]) -> int:
    if len(arguments) != 1:
        print("drop-runtime-inputs: usage: scripts/drop-runtime-inputs.py <scratch tree>", file=sys.stderr)
        return 2
    tree = Path(arguments[0])
    try:
        tracked = subprocess.run(
            ["git", "-C", str(tree), "ls-files", "-z", "--", "*project.json"],
            check=True, stdout=subprocess.PIPE, encoding="utf-8",
        ).stdout.split("\0")
        strip(tree / "nx.json", "targetDefaults")
        for name in filter(None, tracked):
            strip(tree / name, "targets")
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"drop-runtime-inputs: could not rewrite the Nx configuration under {tree}: {error}", file=sys.stderr)
        print("drop-runtime-inputs: next: fix the file named above, or what git says above it, then rerun the guard that called this", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
