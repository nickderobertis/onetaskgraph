"""Drive the coverage environment reader through files and its subprocess interface."""
from pathlib import Path
import json
import subprocess
import sys
import tempfile
import unittest


PYTHON = str(Path(sys.executable).resolve())
READER = Path(__file__).with_name('coverage-budget-environment.py').resolve()


class CoverageEnvironmentTest(unittest.TestCase):
    def test_values_survive_quoting_and_the_builder_owns_the_target(self):
        with tempfile.TemporaryDirectory(prefix='coverage-environment-') as directory:
            root = Path(directory)
            target = str(root / 'coverage output')
            exports = root / 'exports'
            layout = root / 'layout'
            exports.write_text("export RUSTFLAGS='-C instrument-coverage'\nexport CARGO_TARGET_DIR=old\nexport EMPTY=''\nexport LITERAL='$(never-run) `never-run`'\n", encoding='utf-8')
            layout.write_text(json.dumps({'target_directory': target}), encoding='utf-8')
            result = subprocess.run([PYTHON, str(READER), '--exports', str(exports), '--layout', str(layout)], capture_output=True, check=False)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stderr, b'')
            self.assertEqual(result.stdout.split(b'\0'), [
                b'RUSTFLAGS=-C instrument-coverage', b'CARGO_TARGET_DIR=old', b'EMPTY=',
                b'LITERAL=$(never-run) `never-run`', ('CARGO_TARGET_DIR=' + target).encode(), b'',
            ])

    def test_bad_exports_and_layouts_refuse_without_partial_output(self):
        with tempfile.TemporaryDirectory(prefix='coverage-environment-invalid-') as directory:
            root = Path(directory)
            valid_layout = json.dumps({'target_directory': str(root / 'coverage')})
            for exports_text, layout_text in [
                ('export INCOMPLETE', valid_layout),
                ('export BAD;echo executed', valid_layout),
                ("export BROKEN='", valid_layout),
                ('export 3BAD=value', valid_layout),
                ('export BAD=nul\0value', valid_layout),
                ('', valid_layout),
                ('export GOOD=value', 'not json'),
                ('export GOOD=value', '{}'),
                ('export GOOD=value', '[]'),
                ('export GOOD=value', '{"target_directory": 4}'),
                ('export GOOD=value', '{"target_directory": "relative"}'),
                ('export GOOD=value', json.dumps({'target_directory': str(root) + '\0invalid'})),
                (None, valid_layout),
                ('export GOOD=value', None),
            ]:
                with self.subTest(exports=exports_text, layout=layout_text):
                    exports = root / 'exports'
                    layout = root / 'layout'
                    for path, content in [(exports, exports_text), (layout, layout_text)]:
                        if content is None:
                            path.unlink(missing_ok=True)
                        else:
                            path.write_text(content, encoding='utf-8')
                    result = subprocess.run([PYTHON, str(READER), '--exports', str(exports), '--layout', str(layout)], capture_output=True, check=False)
                    self.assertEqual(result.returncode, 1)
                    self.assertEqual(result.stdout, b'')
                    self.assertIn(b'cargo llvm-cov show-env', result.stderr)
                    self.assertIn(b'next:', result.stderr)


if __name__ == '__main__':
    unittest.main()
