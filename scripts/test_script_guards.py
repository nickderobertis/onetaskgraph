"""Drive the bounded guard runner with real subprocesses and scratch manifests."""
from pathlib import Path
import json
import shlex
import subprocess
import sys
import tempfile
import unittest


RUNNER = Path(__file__).with_name('test-guards.py').resolve()
PYTHON_EXECUTABLE = str(Path(sys.executable).resolve())


class ScriptGuardsTest(unittest.TestCase):
    def test_three_guards_start_together_and_a_failure_keeps_the_rest_running(self):
        with tempfile.TemporaryDirectory(prefix='script-guards-') as directory:
            root = Path(directory)
            (root / 'scripts').mkdir()
            child = root / 'guard.py'
            child.write_text('''from pathlib import Path
import sys, time
number = int(sys.argv[1])
Path(f'started-{number}').touch()
assert len(list(Path('.').glob('started-*'))) - len(list(Path('.').glob('finished-*'))) <= 3, 'more than three active guards'
if number < 3:
    deadline = time.monotonic() + 20
    while not all(Path(f'started-{other}').exists() for other in range(3)):
        if time.monotonic() >= deadline:
            raise SystemExit('the first three guards never overlapped')
        time.sleep(0.01)
    # Keep actual subprocess work in flight while another lane could try to start.
    time.sleep(0.1)
else:
    assert any(Path(f'finished-{other}').exists() for other in range(3))
Path(f'finished-{number}').touch()
print(f'guard-{number}-output')
print(f'guard-{number}-diagnostic', file=sys.stderr)
if number == 1:
    print('deliberate guard refusal', file=sys.stderr)
    raise SystemExit(7)
''', encoding='utf-8')
            commands = [shlex.join([PYTHON_EXECUTABLE, str(child), str(n)]) for n in range(5)]
            project = root / 'scripts' / 'project.json'
            project.write_text(json.dumps({'metadata': {'testCommands': commands}}), encoding='utf-8')
            result = subprocess.run(
                [PYTHON_EXECUTABLE, str(RUNNER), '--project', str(project)],
                capture_output=True, text=True, encoding='utf-8', check=False, timeout=30,
            )
            self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
            self.assertIn('exited 7', result.stderr)
            self.assertIn('deliberate guard refusal', result.stderr)
            self.assertIn('next:', result.stderr)
            for number in [0, 2, 3, 4]:
                self.assertNotIn(f'guard-{number}-output', result.stdout + result.stderr)
                self.assertNotIn(f'guard-{number}-diagnostic', result.stdout + result.stderr)
            self.assertEqual(len(list(root.glob('finished-*'))), 5)
            project.write_text(json.dumps({'metadata': {'testCommands': [commands[4]]}}), encoding='utf-8')
            recovered = subprocess.run(
                [PYTHON_EXECUTABLE, str(RUNNER), '--project', str(project)],
                capture_output=True, text=True, encoding='utf-8', check=False, timeout=30,
            )
            self.assertEqual(recovered.returncode, 0, recovered.stderr)
            self.assertIn('1 passed', recovered.stdout)
            self.assertNotIn('guard-4-output', recovered.stdout)
            self.assertEqual(recovered.stderr, '')

    def test_invalid_commands_are_refused_before_any_guard_starts(self):
        with tempfile.TemporaryDirectory(prefix='script-guards-invalid-') as directory:
            root = Path(directory)
            (root / 'scripts').mkdir()
            project = root / 'scripts' / 'project.json'
            command = shlex.join([PYTHON_EXECUTABLE, '-c', "open('started', 'w').close()"])
            for invalid, reason in [
                (42, 'every test command must be a nonempty string'),
                ('python3 invalid\0argument', 'test command arguments cannot contain NUL'),
                ('  ', 'every test command must be a nonempty string'),
                ("'unfinished", 'No closing quotation'),
                ("''", 'a test command has no executable'),
            ]:
                with self.subTest(invalid=invalid):
                    project.write_text(json.dumps({'metadata': {'testCommands': [command, invalid]}}), encoding='utf-8')
                    result = subprocess.run(
                        [PYTHON_EXECUTABLE, str(RUNNER), '--project', str(project)],
                        capture_output=True, text=True, encoding='utf-8', check=False, timeout=30,
                    )
                    self.assertEqual(result.returncode, 1)
                    self.assertIn(reason, result.stderr)
                    self.assertIn('next:', result.stderr)
                    self.assertFalse((root / 'started').exists())

    def test_manifest_failures_and_an_unavailable_executable_are_actionable(self):
        with tempfile.TemporaryDirectory(prefix='script-guards-inputs-') as directory:
            root = Path(directory)
            (root / 'scripts').mkdir()
            project = root / 'scripts' / 'project.json'
            command = [PYTHON_EXECUTABLE, str(RUNNER), '--project', str(project)]
            for contents in [None, 'not json', '{}', '{"metadata":{}}',
                             '{"metadata":{"testCommands":[]}}',
                             '{"metadata":{"testCommands":"wrong"}}']:
                with self.subTest(contents=contents):
                    if contents is None:
                        project.unlink(missing_ok=True)
                    else:
                        project.write_text(contents, encoding='utf-8')
                    result = subprocess.run(command, capture_output=True, text=True, encoding='utf-8', check=False)
                    self.assertEqual(result.returncode, 1)
                    self.assertEqual(result.stdout, '')
                    self.assertIn('cannot read the test commands', result.stderr)
                    self.assertIn('next:', result.stderr)
            project.write_text(json.dumps({'metadata': {'testCommands': [
                shlex.join([str(root / 'missing-executable')]),
                shlex.join([PYTHON_EXECUTABLE, '-c', "open('completed', 'w').close()"]),
            ]}}), encoding='utf-8')
            result = subprocess.run(command, capture_output=True, text=True, encoding='utf-8', check=False)
            self.assertEqual(result.returncode, 1)
            self.assertIn('missing-executable', result.stderr)
            self.assertIn('next:', result.stderr)
            self.assertTrue((root / 'completed').is_file())


if __name__ == '__main__':
    unittest.main()
