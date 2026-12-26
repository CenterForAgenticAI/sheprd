"""How the x86_64 runner VMs share themselves between repositories."""

from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

LIBVIRT = Path(__file__).resolve().parents[2] / "ci-runners/libvirt"
MOON, SHEPRD = "moonframehq/moonframe", "sheprd-labs/sheprd"
REPOS = [MOON, SHEPRD]


def load(name):
    loader = SourceFileLoader(name.replace("-", "_"), str(LIBVIRT / name))
    module = module_from_spec(spec_from_loader(loader.name, loader))
    written, sys.dont_write_bytecode = sys.dont_write_bytecode, True
    try:
        loader.exec_module(module)
    finally:
        sys.dont_write_bytecode = written
    return module


class TurnsTest(unittest.TestCase):
    def setUp(self):
        self.exclusive = load("mf-runner-exclusive")
        self.turns = self.exclusive.Turns()

    def after_a_job(self, repo, waiting):
        self.turns.step(0, REPOS, {repo}, waiting)
        return self.turns.step(1, REPOS, set(), waiting)

    def test_a_job_stops_the_other_runner_only(self):
        self.assertEqual(self.turns.step(0, REPOS, {MOON}, set()), ([], [SHEPRD]))
        self.assertEqual(self.turns.step(0, REPOS, set(REPOS), set()), ([], []))

    def test_repositories_with_jobs_waiting_alternate(self):
        self.assertEqual(self.after_a_job(MOON, set(REPOS)), ([SHEPRD], []))
        self.assertEqual(self.after_a_job(SHEPRD, set(REPOS)), ([MOON], []))

    def test_a_backlog_of_one_repository_never_starts_the_other(self):
        for _ in range(3):
            self.assertEqual(self.after_a_job(MOON, {MOON}), ([MOON], []))

    def test_a_turn_without_a_job_ends_with_all_listening(self):
        self.after_a_job(MOON, {SHEPRD})
        late = 1 + self.exclusive.TURN_SECONDS
        self.assertEqual(self.turns.step(late - 1, REPOS, set(), set()), ([SHEPRD], []))
        self.assertEqual(self.turns.step(late, REPOS, set(), set()), (REPOS, []))

    def test_with_nothing_waiting_all_listen(self):
        self.assertEqual(self.after_a_job(MOON, set()), (REPOS, []))

    def test_a_waiting_repository_without_a_runner_here_is_ignored(self):
        self.assertEqual(self.after_a_job(MOON, {"other/repo"}), (REPOS, []))


@unittest.skipIf(os.name == "nt", "the runner VMs run Linux")
class OnceTest(unittest.TestCase):
    def start(self, listener):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        (root / "bin").mkdir()
        fake = root / "bin/Runner.Listener"
        fake.write_text(f"#!{sys.executable}\nimport signal, sys, time\n{listener}")
        fake.chmod(0o755)
        process = subprocess.Popen(["bash", LIBVIRT / "mf-runner-once"], cwd=root,
                                   stdout=subprocess.PIPE, text=True)
        self.addCleanup(process.stdout.close)
        self.addCleanup(process.kill)
        return process

    def test_it_takes_one_job_and_exits(self):
        process = self.start("print(*sys.argv[1:])\n")
        self.assertEqual(process.wait(10), 0)
        self.assertEqual(process.stdout.read(), "run --startuptype service --once\n")

    def test_stopping_it_interrupts_the_listener_and_waits_for_it(self):
        # Like .NET, a listener that inherits an ignored SIGINT keeps ignoring it.
        process = self.start(
            "assert signal.getsignal(signal.SIGINT) != signal.SIG_IGN\n"
            "print('listening', flush=True)\n"
            "try:\n    time.sleep(20)\n"
            "except KeyboardInterrupt:\n    time.sleep(0.5); print('session deleted')\n")
        self.assertEqual(process.stdout.readline(), "listening\n")
        started = time.monotonic()
        process.send_signal(signal.SIGTERM)
        self.assertEqual(process.wait(10), 0)
        self.assertLess(time.monotonic() - started, 5)
        self.assertEqual(process.stdout.read(), "session deleted\n")


@unittest.skipIf(os.name == "nt", "the runner VMs run Linux")
class SyncTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.vm = Path(directory.name) / "vm"
        home = Path(directory.name) / "home"
        config = home / ".config/mf-runner-scaler"
        config.mkdir(parents=True)
        (config / "config.json").write_text('{"repos": [], "labels": [], "vms": []}')
        (config / "token").write_text("none")
        files = home / ".local/share/mf-runners"
        files.mkdir(parents=True)
        for file in LIBVIRT.glob("mf-runner-*"):
            shutil.copy(file, files)
        for path in ("run", "var/tmp", "usr/local/sbin", "etc/systemd/system"):
            (self.vm / path).mkdir(parents=True)
        (self.vm / "etc/systemd/system/actions.runner.a-b.vm.service").touch()
        with mock.patch.dict(os.environ, {"HOME": str(home)}):
            self.scaler = load("mf-runner-scaler")

    def sync(self, systemctl="true"):
        script = self.scaler.sync_script()
        for path in ("/run/", "/var/tmp/", "/usr/local/", "/etc/systemd/"):
            script = script.replace(path, f"{self.vm}{path}")
        result = subprocess.run(["bash", "-c", f"systemctl() {{ {systemctl}; }}\n{script}"],
                                capture_output=True, text=True)
        return result.returncode, result.stdout.strip()

    def test_it_updates_once(self):
        self.assertEqual(self.sync(), (0, "updated"))
        units = self.vm / "etc/systemd/system"
        self.assertTrue((units / "actions.runner.a-b.vm.service.d/once.conf").is_file())
        self.assertEqual(self.sync("false"), (0, "current"))

    def test_an_update_whose_restart_failed_is_tried_again(self):
        code, out = self.sync('[ "$1" != restart ]')
        self.assertNotEqual((code, out), (0, "updated"))
        self.assertNotEqual(code, 0)
        self.assertEqual(self.sync(), (0, "updated"))
        self.assertEqual(self.sync(), (0, "current"))


if __name__ == "__main__":
    unittest.main()
