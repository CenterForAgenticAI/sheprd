"""How the x86_64 runner VMs share themselves between repositories."""

from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
import base64
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock
import urllib.error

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


class PlanTest(unittest.TestCase):
    def plan(self, busy=(), online=(), draining=False):
        return load("mf-runner-exclusive").plan(REPOS, set(busy), set(online), draining)

    def test_both_runners_stay_online_through_a_job_and_after_it(self):
        # One that leaves as its job ends is handed another, which is lost.
        for busy in ([], [MOON], [SHEPRD], REPOS):
            self.assertEqual(self.plan(busy, REPOS), ([], []))

    def test_a_runner_that_is_down_starts_beside_a_busy_one(self):
        self.assertEqual(self.plan(), (REPOS, []))
        self.assertEqual(self.plan([MOON], [MOON]), ([SHEPRD], []))

    def test_draining_stops_only_runners_without_a_job(self):
        self.assertEqual(self.plan([MOON], REPOS, draining=True), ([], [SHEPRD]))
        self.assertEqual(self.plan(REPOS, REPOS, draining=True), ([], []))
        self.assertEqual(self.plan([], [MOON], draining=True), ([], [MOON]))
        self.assertEqual(self.plan(draining=True), ([], []))


@unittest.skipUnless(sys.platform == "linux", "the runner VMs run Linux")
class WaitTest(unittest.TestCase):
    def test_it_returns_as_soon_as_a_job_exits(self):
        wait = load("mf-runner-exclusive").wait
        jobs = [subprocess.Popen(["sleep", seconds]) for seconds in ("0.2", "20")]
        for job in jobs:
            self.addCleanup(job.wait)
            self.addCleanup(job.kill)
        started = time.monotonic()
        wait([job.pid for job in jobs], 10)
        self.assertLess(time.monotonic() - started, 5)
        self.assertIsNotNone(jobs[0].poll())

    def test_it_returns_at_once_for_a_job_already_gone_and_in_time_for_none(self):
        wait = load("mf-runner-exclusive").wait
        gone = subprocess.Popen(["true"])
        gone.wait()
        started = time.monotonic()
        wait([gone.pid], 10)
        wait([], 0.1)
        self.assertLess(time.monotonic() - started, 5)

    def test_only_a_drain_watches_the_jobs_and_not_while_suspending(self):
        # A job that is gone would otherwise keep the loop from ever sleeping.
        exclusive = load("mf-runner-exclusive")
        for draining, suspending, watched in ((True, False, True), (True, True, False),
                                              (False, False, False), (False, True, False)):
            with self.subTest(draining=draining, suspending=suspending), \
                    mock.patch.object(exclusive, "DRAINING", mock.Mock(**{"exists.return_value": draining})), \
                    mock.patch.object(exclusive, "SUSPENDING", mock.Mock(**{"exists.return_value": suspending})), \
                    mock.patch.object(exclusive, "wait") as wait, \
                    mock.patch.object(exclusive.time, "sleep") as sleep:
                exclusive.pause({1: "runner"})
                self.assertEqual((wait.called, sleep.called), (watched, not watched))


@unittest.skipUnless(sys.platform == "linux", "macos/test-job-slot.sh covers Macs")
class SlotTest(unittest.TestCase):
    """Real workers: copies of bash, as the slot knows one by its executable."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        self.gate = self.root / ".local/bin/mf-job-slot.py"
        self.gate.parent.mkdir(parents=True)
        shutil.copy(LIBVIRT.parent / "job-slot.py", self.gate)

    def slot(self, *args):
        return subprocess.run([sys.executable, "-IS", self.gate, *args], capture_output=True, text=True)

    def worker(self, repo, name, hook=True):
        binary = self.root / f"actions-runner-{repo}/bin/Runner.Worker"
        if not binary.exists():
            binary.parent.mkdir(parents=True)
            shutil.copy(shutil.which("bash"), binary)
        job = self.root / name
        job.mkdir()
        wait = f"'{sys.executable}' -IS '{self.gate}' > log 2>&1 || exit 1;" if hook else ""
        process = subprocess.Popen(
            [binary, "-c", f"{wait} touch admitted; until [[ -e done ]]; do sleep 0.02; done"], cwd=job)
        self.addCleanup(process.wait)
        self.addCleanup(process.kill)
        return job, process

    def until(self, condition):
        deadline = time.monotonic() + 10
        while not condition():
            self.assertLess(time.monotonic(), deadline, "timed out")
            time.sleep(0.02)

    def admitted(self, job):
        return (job / "admitted").exists()

    def queued(self, job):
        self.until(lambda: "Waiting for" in ((job / "log").read_text() if (job / "log").exists() else ""))

    def test_one_job_runs_at_a_time_in_order_and_past_cancelled_ones(self):
        self.assertEqual(self.slot("--seed").returncode, 0)
        first, _ = self.worker("moonframe", "first")
        self.until(lambda: self.admitted(first))
        cancelled, waiting = self.worker("sheprd", "cancelled")
        self.queued(cancelled)
        second, owner = self.worker("sheprd", "second")
        self.queued(second)
        third, _ = self.worker("moonframe", "third")
        self.queued(third)
        waiting.kill()
        waiting.wait()
        time.sleep(0.2)
        self.assertFalse(any(map(self.admitted, (cancelled, second, third))))
        (first / "done").touch()
        self.until(lambda: self.admitted(second))
        time.sleep(0.2)
        self.assertFalse(self.admitted(third))
        owner.kill()  # a job cancelled while it holds the slot
        owner.wait()
        self.until(lambda: self.admitted(third))

    def test_a_job_that_started_before_the_slot_was_installed_is_waited_for(self):
        old, _ = self.worker("moonframe", "old", hook=False)
        self.until(lambda: self.admitted(old))
        self.assertIn("Registered 1", self.slot("--seed").stdout)
        new, _ = self.worker("sheprd", "new")
        self.queued(new)
        (old / "done").touch()
        self.until(lambda: self.admitted(new))

    def test_it_refuses_to_run_unguarded(self):
        self.assertNotEqual(self.slot().returncode, 0)
        self.slot("--seed")
        self.assertIn("No Actions worker", self.slot().stderr)


@unittest.skipIf(os.name == "nt", "the runner VMs run Linux")
class ScalerTest(unittest.TestCase):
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
        for file in (*LIBVIRT.glob("mf-runner-*"), LIBVIRT.parent / "job-slot.py"):
            shutil.copy(file, files)
        for path in ("run", "var/tmp", "usr/local/sbin", "etc/systemd/system"):
            (self.vm / path).mkdir(parents=True)
        (self.vm / "etc/systemd/system/actions.runner.a-b.vm.service").touch()
        for repo in ("moonframe", "sheprd"):
            self.hook(repo).parent.mkdir(parents=True)
            self.hook(repo).write_text("#!/bin/bash\nset -euo pipefail\n")
            self.hook(repo).chmod(0o755)
            (self.hook(repo).parent / ".env").write_text(
                f"LANG=C\nACTIONS_RUNNER_HOOK_JOB_STARTED={self.hook(repo)}\n")
        with mock.patch.dict(os.environ, {"HOME": str(home)}):
            self.scaler = load("mf-runner-scaler")

    def hook(self, repo):
        return self.vm / f"home/ghrunner/actions-runner-{repo}/job-started.sh"

    def answer(self, *failing, error=404):
        """Stands in for GitHub: records each request's method, path and
        token, and fails the paths that end with one of `failing`."""
        asked = []

        def urlopen(request, timeout):
            path = request.full_url.removeprefix("https://api.github.com/")
            asked.append((request.get_method(), path, request.get_header("Authorization")))
            if path.endswith(failing):
                raise urllib.error.HTTPError(request.full_url, error, "no", {}, None)
            response = io.BytesIO(json.dumps({"id": 7, "token": f"app-{len(asked)}"}).encode())
            response.headers = {}
            return response

        for patch in (mock.patch.object(self.scaler.urllib.request, "urlopen", urlopen),
                      mock.patch.object(self.scaler, "app_jwt", lambda app, now: f"jwt-{app}"),
                      mock.patch.object(self.scaler, "log"),
                      mock.patch.dict(self.scaler.CONFIG, {"apps": {"moonframehq": 12}})):
            patch.start()
            self.addCleanup(patch.stop)
        return asked

    def test_an_owner_with_an_app_is_read_with_its_token_until_it_nears_its_end(self):
        asked = self.answer()
        runs = f"repos/{MOON}/actions/runs"
        self.scaler.api(runs)
        self.scaler.api(runs)
        mint = [("GET", f"repos/{MOON}/installation", "Bearer jwt-12"),
                ("POST", "app/installations/7/access_tokens", "Bearer jwt-12")]
        self.assertEqual(asked, [*mint, ("GET", runs, "Bearer app-2"), ("GET", runs, "Bearer app-2")])
        later = time.time() + 56 * 60
        with mock.patch.object(self.scaler.time, "time", lambda: later):
            self.scaler.api(runs)
        self.assertEqual(asked[4:], [*mint, ("GET", runs, "Bearer app-6")])

    def test_an_owner_without_an_app_is_read_with_the_users_token(self):
        asked = self.answer()
        self.scaler.api(f"repos/{SHEPRD}/actions/runs")
        self.assertEqual(asked, [("GET", f"repos/{SHEPRD}/actions/runs", "Bearer none")])

    def test_an_app_that_fails_leaves_the_users_token_for_a_while(self):
        asked = self.answer("installation")
        for _ in range(2):
            self.scaler.api(f"repos/{MOON}/actions/runs")
        self.assertEqual([token for _, _, token in asked], ["Bearer jwt-12", "Bearer none", "Bearer none"])
        self.scaler.log.assert_called_once()
        self.scaler.tokens.clear()
        with mock.patch.object(self.scaler, "TOKEN", ""), self.assertRaisesRegex(RuntimeError, "App 12"):
            self.scaler.api(f"repos/{MOON}/actions/runs")

    def test_a_refused_app_read_retries_once_even_if_the_user_is_also_refused(self):
        runs = f"repos/{MOON}/actions/runs"
        for code in (401, 403, 404, 429):
            with self.subTest(code=code):
                self.scaler.tokens.clear()
                asked = self.answer("runs", error=code)
                with self.assertRaisesRegex(RuntimeError, str(code)):
                    self.scaler.api(runs)
                self.assertEqual(asked[2:], [("GET", runs, "Bearer app-2"), ("GET", runs, "Bearer none")])
                if code == 401:
                    self.assertEqual(self.scaler.tokens, {})

    def test_rate_limited_installation_falls_back_for_only_its_owner(self):
        self.scaler.CONFIG["apps"] = {"moonframehq": 12, "sheprd-labs": 34}
        now = time.time()
        self.scaler.tokens.update({"moonframehq": ("first", now + 600),
                                   "sheprd-labs": ("second", now + 600)})
        error = urllib.error.HTTPError("https://api.github.com/", 403, "Forbidden", {}, None)
        self.addCleanup(error.close)
        self.assertEqual(self.scaler.fallback("moonframehq", error), self.scaler.TOKEN)
        self.assertEqual(self.scaler.token_for("moonframehq/another"), self.scaler.TOKEN)
        self.assertEqual(self.scaler.token_for(SHEPRD), "second")
        until = self.scaler.tokens["moonframehq"][1]
        self.assertLessEqual(now + 300, until)
        self.assertLessEqual(until, time.time() + 300)
        self.scaler.TOKEN = ""
        with self.assertRaisesRegex(RuntimeError, "403"):
            self.scaler.fallback("moonframehq", error)
        self.assertNotIn("moonframehq", self.scaler.tokens)

    def test_app_rejects_a_shared_private_key_before_signing(self):
        key = self.scaler.CONF_DIR / "app-12.pem"
        key.touch()
        for mode in (0o640, 0o604, 0o666):
            with self.subTest(mode=mode):
                key.chmod(mode)
                with self.assertRaisesRegex(PermissionError, "chmod 600"):
                    self.scaler.app_jwt(12, 1000)

    @unittest.skipUnless(shutil.which("openssl"), "needs openssl")
    def test_the_app_signs_with_its_key(self):
        key = self.scaler.CONF_DIR / "app-12.pem"
        public = key.with_suffix(".pub")
        subprocess.run(["openssl", "genrsa", "-out", key, "2048"], check=True, capture_output=True)
        key.chmod(0o600)
        subprocess.run(["openssl", "rsa", "-in", key, "-pubout", "-out", public], check=True, capture_output=True)
        header, claims, signature = self.scaler.app_jwt(12, 1000).split(".")

        def decode(part):
            return base64.urlsafe_b64decode(part + "=" * (-len(part) % 4))

        self.assertEqual(json.loads(decode(header))["alg"], "RS256")
        self.assertEqual(json.loads(decode(claims)), {"iat": 940, "exp": 1540, "iss": "12"})
        signed = key.with_suffix(".sig")
        signed.write_bytes(decode(signature))
        subprocess.run(["openssl", "dgst", "-sha256", "-verify", public, "-signature", signed],
                       input=f"{header}.{claims}".encode(), check=True, capture_output=True)

    def assign(self, waiting, status, share=1.0):
        with mock.patch.dict(self.scaler.CONFIG, {"share": share}):
            return self.scaler.assign(waiting, status)

    def test_a_job_keeps_one_idle_vm_awake(self):
        self.assertEqual(self.assign({SHEPRD: 1}, {"a": "idle", "b": "idle", "c": "busy"}), ({"a"}, {}))

    def test_an_idle_vm_covers_a_job_of_any_repository(self):
        self.assertEqual(self.assign({MOON: 2, SHEPRD: 1}, {"a": "idle", "b": "idle"}),
                         ({"a", "b"}, {SHEPRD: 1}))

    def test_a_busy_vm_covers_none(self):
        self.assertEqual(self.assign({MOON: 1}, {"a": "busy"}), (set(), {MOON: 1}))

    def test_hosts_split_the_jobs_and_a_silent_vm_counts_as_idle(self):
        self.assertEqual(self.assign({MOON: 4}, {"a": None}, share=0.43), ({"a"}, {MOON: 1}))

    def test_no_jobs_keep_no_vm_awake(self):
        self.assertEqual(self.assign({}, {"a": "idle", "b": "busy"}), (set(), {}))

    def test_an_overflow_host_wakes_vms_only_for_a_backlog(self):
        with mock.patch.dict(self.scaler.CONFIG, {"min_queued": 4}):
            self.assertEqual(self.assign({MOON: 3}, {"a": "idle"}), ({"a"}, {}))
            self.assertEqual(self.assign({MOON: 3}, {}), (set(), {}))
            self.assertEqual(self.assign({MOON: 2, SHEPRD: 2}, {}), (set(), {MOON: 2, SHEPRD: 2}))

    def tick(self, status, available=64, queued=8, maximum=2, state=None, queue_error=None):
        scaler = self.scaler
        scaler.CONFIG.update(vms=["a", "b", "c", "d"], max_awake=maximum,
                             vm_gb=16, reserve_gb=32, idle_minutes=3)
        scaler.virsh = lambda op, vm, **kw: "running" if vm in status else "shut off"
        scaler.mem_available_gb = lambda: available
        scaler.queued_jobs = mock.Mock(return_value={MOON: queued} if queued else {},
                                       side_effect=queue_error)
        scaler.sync = mock.Mock()
        scaler.suspend = mock.Mock()
        scaler.wake = mock.Mock()
        scaler.log = mock.Mock()
        scaler.guest = mock.Mock(side_effect=lambda vm, script, **kw: status[vm])
        scaler.tick({} if state is None else state)

    def test_lower_cap_drains_busy_vms_then_suspends_only_after_their_job(self):
        status = dict.fromkeys("abcd", "busy")
        self.tick(status)
        self.scaler.suspend.assert_not_called()
        for vm in "cd":
            self.scaler.guest.assert_any_call(vm, self.scaler.DRAIN, timeout=10)
        status["c"] = "idle"
        self.tick(status)
        self.scaler.suspend.assert_called_once_with("c")
        self.scaler.wake.assert_not_called()

    def test_memory_pressure_prefers_idle_vms_even_during_a_backlog(self):
        self.tick({"a": "idle", "b": "busy"}, available=31)
        self.scaler.suspend.assert_called_once_with("a")
        self.scaler.wake.assert_not_called()

    def test_a_silent_vm_is_not_suspended_or_restarted_when_draining(self):
        self.tick({"a": "busy", "b": None}, available=12)
        self.scaler.suspend.assert_not_called()
        self.scaler.wake.assert_not_called()

    def test_a_silent_vm_cannot_block_reclaiming_an_idle_vm(self):
        for idle, silent in (("a", "b"), ("b", "a")):
            with self.subTest(idle=idle):
                self.tick({idle: "idle", silent: None}, available=31)
                self.scaler.suspend.assert_called_once_with(idle)
                self.scaler.wake.assert_not_called()

    def test_queue_failure_still_enforces_memory_and_awake_limits(self):
        for limits in ({"available": 31}, {"maximum": 1}):
            with self.subTest(limits=limits):
                self.tick({"a": "busy", "b": "idle"},
                          state={"a": 0, "b": 0}, queue_error=RuntimeError("offline"), **limits)
                self.scaler.suspend.assert_called_once_with("b")
                self.scaler.wake.assert_not_called()
                self.scaler.sync.assert_not_called()
                self.scaler.guest.assert_any_call("b", self.scaler.DRAIN, timeout=10)
                self.assertEqual(self.scaler.guest.call_count, 4)

    def test_queue_failure_drains_busy_workers_without_suspending_them(self):
        self.tick({"a": "busy", "b": None}, maximum=1, queue_error=RuntimeError("offline"))
        self.scaler.guest.assert_any_call("a", self.scaler.DRAIN, timeout=10)
        self.scaler.suspend.assert_not_called()
        self.scaler.wake.assert_not_called()

    def test_queue_failure_leaves_otherwise_healthy_runners_alone(self):
        self.tick({"a": "idle", "b": None}, maximum=4, state={"a": 0}, queue_error=TimeoutError())
        self.scaler.suspend.assert_not_called()
        self.scaler.wake.assert_not_called()
        self.assertEqual(self.scaler.guest.call_count, 3)
        self.scaler.guest.assert_any_call("a", self.scaler.SERVE, timeout=10)

    def test_a_drain_starts_before_github_is_asked(self):
        def asked():
            self.scaler.guest.assert_any_call("b", self.scaler.DRAIN, timeout=10)
            self.scaler.guest.assert_any_call("a", self.scaler.SERVE, timeout=10)
            raise TimeoutError
        self.tick({"a": "busy", "b": "busy"}, maximum=1, queue_error=asked)
        self.scaler.queued_jobs.assert_called_once()

    def test_wakes_charge_full_memory_before_the_kernel_reports_it(self):
        self.tick({}, available=48, maximum=4)
        self.scaler.wake.assert_called_once_with("a", {})

    def test_idle_timeout_when_only_one_runner_has_demand(self):
        self.tick({"a": "idle", "b": "idle"}, queued=1, state={"a": 0, "b": 0})
        self.scaler.suspend.assert_called_once_with("b")

    def sync(self, systemctl="true"):
        script = self.scaler.sync_script()
        for path in ("/run/", "/var/tmp/", "/usr/local/", "/etc/systemd/", "/home/ghrunner"):
            script = script.replace(path, f"{self.vm}{path}")
        stubs = f'systemctl() {{ {systemctl}; }}\nchown() {{ :; }}\nrunuser() {{ shift 3; "$@"; }}\n'
        result = subprocess.run(["bash", "-c", stubs + script],
                                capture_output=True, text=True)
        return result.returncode, result.stdout.strip()

    def test_it_updates_once(self):
        self.assertEqual(self.sync(), (0, "updated"))
        self.assertEqual(self.sync("false"), (0, "current"))

    def test_every_hook_ends_with_the_lines_moonframes_ci_accepts(self):
        # Its scripts/ci-clean-self-hosted.sh fails the job on any others.
        gate = self.vm / "home/ghrunner/.local/bin/mf-job-slot.py"
        for _ in range(2):
            self.assertEqual(self.sync()[0], 0)
            for repo in ("moonframe", "sheprd"):
                self.assertEqual(self.hook(repo).read_text(), (
                    "#!/bin/bash\nset -euo pipefail\n"
                    "\n# Serialize jobs only after the repository checks above pass.\n"
                    f"/usr/bin/python3 -IS {gate}\n"))
                self.assertTrue(os.access(self.hook(repo), os.X_OK))
                self.assertTrue((self.hook(repo).parent / ".shared-mac-slot").exists())

    def test_it_goes_back_to_githubs_own_service(self):
        once = self.vm / "etc/systemd/system/actions.runner.a-b.vm.service.d/once.conf"
        self.sync()
        once.parent.mkdir()
        once.touch()
        self.assertEqual(self.sync(), (0, "updated"))
        self.assertFalse(once.exists())
        self.assertEqual(self.sync(), (0, "current"))

    def test_a_runner_without_a_hook_leaves_the_old_scheduler_in_charge(self):
        (self.hook("sheprd").parent / ".env").write_text("LANG=C\n")
        self.assertNotEqual(self.sync()[0], 0)
        self.assertFalse((self.vm / "usr/local/sbin/mf-runner-exclusive").exists())

    def test_an_update_whose_restart_failed_is_tried_again(self):
        code, out = self.sync('[ "$1" != restart ]')
        self.assertNotEqual((code, out), (0, "updated"))
        self.assertNotEqual(code, 0)
        self.assertEqual(self.sync(), (0, "updated"))
        self.assertEqual(self.sync(), (0, "current"))


if __name__ == "__main__":
    unittest.main()
