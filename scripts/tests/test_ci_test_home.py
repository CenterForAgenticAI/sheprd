"""The CI launcher must isolate tests just like Cargo's Python runner."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
CARGO = ROOT / ".cargo"

PROBE = """
import os
from pathlib import Path
import sys

home = Path.home()
assert home.is_absolute() and home == Path(os.environ["SHEPRD_TEST_HOME"])
assert home.parent == Path(os.environ["HERDR_TEST_TMPDIR"])
assert os.environ["WAYLAND_DISPLAY"] == "/original/wayland-1"
assert os.environ["RUSTC_WRAPPER"] == os.environ["RUSTC_WORKSPACE_WRAPPER"] == ""
assert "HC_SOCKET" not in os.environ and "SHEPRD_CHAT_ENDPOINT" not in os.environ
assert "CARGO_TARGET_PROBE_RUNNER" not in os.environ
for name in ("config", "data", "state", "cache", "runtime"):
    key = "XDG_RUNTIME_DIR" if name == "runtime" else f"XDG_{name.upper()}_HOME"
    directory = home / name
    assert directory == Path(os.environ[key])
    assert directory.stat().st_mode & 0o777 == 0o700
    (directory / "file").touch(exist_ok=False)
assert sys.argv[1] == "two words"
print(home)
sys.exit(42)
"""


class TestHome(unittest.TestCase):
    def test_native_launcher_unit_tests(self):
        with tempfile.TemporaryDirectory() as tmp:
            tests = Path(tmp) / "launcher-tests"
            subprocess.run(
                ["rustc", "--edition=2024", "--test", CARGO / "test-home.rs", "-o", tests],
                env={**os.environ, "SHEPRD_RUNNER_VAR": "CARGO_TARGET_PROBE_RUNNER"}, check=True,
            )
            subprocess.run([tests], check=True)

    def test_isolation_arguments_cleanup_and_failure_status(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            homes = root / "test homes"
            homes.mkdir()
            test = root / "example-0123456789abcdef"
            test.symlink_to(sys.executable)
            native = root / "runner"
            override = "CARGO_TARGET_PROBE_RUNNER"
            subprocess.run(
                ["rustc", "--edition=2024", CARGO / "test-home.rs", "-o", native],
                env={**os.environ, "SHEPRD_RUNNER_VAR": override}, check=True,
            )
            for runner in [CARGO / "test-home.py", native]:
                with self.subTest(runner=runner):
                    env = dict(os.environ, HERDR_TEST_TMPDIR=str(homes),
                               XDG_RUNTIME_DIR="/original", WAYLAND_DISPLAY="wayland-1",
                               HC_SOCKET="private", SHEPRD_CHAT_ENDPOINT="private",
                               RUSTC_WRAPPER="host", RUSTC_WORKSPACE_WRAPPER="host")
                    if runner == native:
                        env[override] = str(native)
                    result = subprocess.run(
                        [runner, test, "-c", PROBE, "two words"],
                        env=env, text=True, capture_output=True, umask=0o002,
                    )
                    self.assertEqual(result.returncode, 42, result.stderr)
                    self.assertEqual(list(homes.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
