"""scripts/ci-test-runner.sh runs a large test binary in parts, missing no test."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "ci-test-runner.sh"

# Lists `$TESTS` tests as libtest does, and logs each run's arguments. The run
# holding `$FAILS` fails, as does listing when `$LIST_FAILS` is set.
BINARY = """#!/usr/bin/env bash
if [[ "${1:-}" == --list ]]; then
  [[ -z "${LIST_FAILS:-}" ]] || exit 3
  for ((n = 0; n < TESTS; n++)); do echo "module::test_$n: test"; done
  echo "module::speed: benchmark"
  exit 0
fi
echo "$*" >> "$LOG"
for argument in "$@"; do [[ "$argument" != "${FAILS:-}" ]] || exit 101; done
"""


class TestRunner(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)

    def run_tests(self, *arguments, name="sheprd_gpui-0123abcd", tests=10, **env):
        binary = self.root / name
        binary.write_text(BINARY)
        binary.chmod(0o755)
        log = self.root / "log"
        log.unlink(missing_ok=True)
        done = subprocess.run(
            ["bash", str(SCRIPT), str(binary), *arguments], text=True, capture_output=True,
            env={**os.environ, "LOG": str(log), "TESTS": str(tests),
                 "SHEPRD_CI_TESTS_PER_PROCESS": "4", **env},
        )
        runs = [line.split() for line in log.read_text().splitlines()] if log.exists() else []
        return done, runs

    def test_a_large_binary_runs_every_test_once_in_parts(self):
        done, runs = self.run_tests()
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(len(runs), 3)
        for run in runs:
            self.assertEqual(run[0], "--exact")
            self.assertLessEqual(len(run) - 1, 4)
        self.assertEqual(sorted(name for run in runs for name in run[1:]),
                         sorted(f"module::test_{n}" for n in range(10)))

    def test_a_failure_is_reported_after_the_other_parts_ran(self):
        done, runs = self.run_tests(FAILS="module::test_0")
        self.assertEqual(done.returncode, 101)
        self.assertEqual(len(runs), 3)
        self.assertIn("Part 1 of 3 failed", done.stderr)

    def test_a_binary_that_cannot_list_its_tests_fails(self):
        done, runs = self.run_tests(LIST_FAILS="1")
        self.assertEqual(done.returncode, 3)
        self.assertEqual(runs, [])

    def test_anything_else_runs_unchanged(self):
        for arguments, options in (
            ((), {"tests": 4}),
            (("some_filter", "--nocapture"), {}),
            ((), {"name": "sheprd_chat-0123abcd"}),
            (("--check",), {"name": "sheprd"}),
        ):
            with self.subTest(arguments=arguments, options=options):
                done, runs = self.run_tests(*arguments, **options)
                self.assertEqual(done.returncode, 0, done.stderr)
                self.assertEqual(runs, [list(arguments)])


if __name__ == "__main__":
    unittest.main()
