"""Validate coverage tool exports and layout; emit NUL-delimited environment assignments.

Exit 0 on success, 1 for invalid input files, and 2 for invalid arguments.
"""
from pathlib import Path
import argparse
import json
import re
import shlex
import sys


def assignments(exports: str, layout: str) -> list[str]:
    values = []
    for line in exports.splitlines():
        try:
            words = shlex.split(line)
        except ValueError as error:
            raise ValueError(f'malformed export quoting: {error}') from error
        if len(words) != 2 or words[0] != 'export':
            raise ValueError(f'not an export assignment: {line!r}')
        key, separator, value = words[1].partition('=')
        if not separator or not re.fullmatch(r'[A-Za-z_][A-Za-z0-9_]*', key) or '\0' in value:
            raise ValueError(f'invalid export assignment: {line!r}')
        values.append(words[1])
    if not values:
        raise ValueError('no coverage environment was returned')
    document = json.loads(layout)
    target = document['target_directory']
    if not isinstance(target, str) or not Path(target).is_absolute() or '\0' in target:
        raise ValueError('the coverage builder returned no absolute target directory')
    values.append('CARGO_TARGET_DIR=' + target)
    return values


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--exports', type=Path, required=True)
    parser.add_argument('--layout', type=Path, required=True)
    args = parser.parse_args()
    try:
        values = assignments(args.exports.read_text(encoding='utf-8'), args.layout.read_text(encoding='utf-8'))
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f'coverage-budget-environment: refused the output of cargo llvm-cov show-env --sh ({args.exports}) '
              f'and cargo metadata ({args.layout}): {error}', file=sys.stderr)
        print('coverage-budget-environment: next: restore the pinned coverage tools with just bootstrap, then rerun.', file=sys.stderr)
        return 1
    sys.stdout.buffer.write(b'\0'.join(value.encode() for value in values) + b'\0')
    return 0


if __name__ == '__main__':
    sys.exit(main())
