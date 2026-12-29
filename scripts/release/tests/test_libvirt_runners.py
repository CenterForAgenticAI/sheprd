"""How the x86_64 runner VMs share themselves between repositories."""

from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
import base64
import io
import json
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


class TurnsTest(unittest.TestCase):
    def setUp(self):
        self.exclusive = load("mf-runner-exclusive")
        self.turns = self.exclusive.Turns()

    def step(self, now=0, busy=(), online=(), waiting=()):
        return self.turns.step(now, REPOS, set(busy), set(online), set(waiting))

    def after_a_job(self, repo, waiting):
        self.step(busy=[repo], online=[repo], waiting=waiting)
        return self.step(1, waiting=waiting)

    def test_a_runner_with_a_job_never_stops(self):
        for busy in ([MOON], [SHEPRD], REPOS):
            for now in (0, 1000):
                self.assertEqual(self.step(now, busy, busy, REPOS), (None, None))

    def test_two_online_runners_go_down_to_one_without_a_job(self):
        # The older version left both online on an idle VM.
        self.assertEqual(self.step(online=REPOS), (None, SHEPRD))
        self.assertEqual(self.step(online=REPOS, waiting=[SHEPRD]), (None, MOON))
        self.assertEqual(self.step(online=REPOS, waiting=REPOS), (None, SHEPRD))
        self.assertEqual(self.step(busy=[SHEPRD], online=REPOS, waiting=REPOS), (None, MOON))
        self.assertEqual(self.step(busy=REPOS, online=REPOS), (None, None))

    def test_repositories_with_jobs_waiting_alternate(self):
        self.assertEqual(self.after_a_job(MOON, REPOS), (SHEPRD, None))
        self.assertEqual(self.after_a_job(SHEPRD, REPOS), (MOON, None))

    def test_a_backlog_of_one_repository_never_starts_the_other(self):
        for _ in range(3):
            self.assertEqual(self.after_a_job(MOON, [MOON]), (MOON, None))

    def test_no_runner_starts_beside_one_that_is_online(self):
        self.assertEqual(self.step(0, online=[MOON], waiting=REPOS), (None, None))

    def test_with_nothing_waiting_none_starts(self):
        self.assertEqual(self.after_a_job(MOON, []), (None, None))
        self.assertEqual(self.step(waiting=["other/repo"]), (None, None))

    def test_a_listening_runner_stops_only_when_quiet_and_another_waits(self):
        quiet = self.exclusive.QUIET_SECONDS
        self.assertEqual(self.step(0, online=[MOON]), (None, None))
        self.assertEqual(self.step(1000, online=[MOON]), (None, None))
        self.assertEqual(self.step(1001, online=[MOON], waiting=[SHEPRD]), (None, None))
        # A job for its own repository starts the wait again.
        self.assertEqual(self.step(1050, online=[MOON], waiting=REPOS), (None, None))
        self.assertEqual(self.step(1051, online=[MOON], waiting=[SHEPRD]), (None, None))
        self.assertEqual(self.step(1050 + quiet, online=[MOON], waiting=[SHEPRD]), (None, None))
        self.assertEqual(self.step(1051 + quiet, online=[MOON], waiting=[SHEPRD]), (None, MOON))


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
        # As systemd does: the shell running the tests may ignore SIGINT.
        process = subprocess.Popen(["bash", LIBVIRT / "mf-runner-once"], cwd=root,
                                   stdout=subprocess.PIPE, text=True,
                                   preexec_fn=lambda: signal.signal(signal.SIGINT, signal.SIG_DFL))
        self.addCleanup(process.wait)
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
            # Says so only once an interrupt is caught.
            "try:\n    print('listening', flush=True); time.sleep(20)\n"
            "except KeyboardInterrupt:\n    time.sleep(0.5); print('session deleted')\n")
        self.assertEqual(process.stdout.readline(), "listening\n")
        started = time.monotonic()
        process.send_signal(signal.SIGTERM)
        self.assertEqual(process.wait(10), 0)
        self.assertLess(time.monotonic() - started, 5)
        self.assertEqual(process.stdout.read(), "session deleted\n")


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
        for file in LIBVIRT.glob("mf-runner-*"):
            shutil.copy(file, files)
        for path in ("run", "var/tmp", "usr/local/sbin", "etc/systemd/system"):
            (self.vm / path).mkdir(parents=True)
        (self.vm / "etc/systemd/system/actions.runner.a-b.vm.service").touch()
        with mock.patch.dict(os.environ, {"HOME": str(home)}):
            self.scaler = load("mf-runner-scaler")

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

    def test_a_job_gets_one_idle_vm(self):
        serve, left = self.assign({SHEPRD: 1}, {"a": "idle", "b": "idle", "c": "busy"})
        self.assertEqual(serve, {"a": [SHEPRD], "b": [], "c": [SHEPRD]})
        self.assertEqual(left, {})

    def test_a_vm_already_listening_for_a_repository_keeps_it(self):
        status = {"a": "idle", "b": "idle actions.runner.sheprd-labs-sheprd.b.service"}
        serve, left = self.assign({MOON: 3, SHEPRD: 1}, status)
        self.assertEqual(serve, {"a": [MOON], "b": [SHEPRD]})
        self.assertEqual(left, {MOON: 2})

    def test_hosts_split_the_jobs_and_a_silent_vm_counts_as_idle(self):
        serve, left = self.assign({MOON: 4}, {"a": None}, share=0.43)
        self.assertEqual((serve, left), ({"a": [MOON]}, {MOON: 1}))

    def test_no_jobs_leave_every_vm_unassigned(self):
        self.assertEqual(self.assign({}, {"a": "idle", "b": "busy"}), ({"a": [], "b": []}, {}))

    def test_an_overflow_host_wakes_vms_only_for_a_backlog(self):
        with mock.patch.dict(self.scaler.CONFIG, {"min_queued": 4}):
            self.assertEqual(self.assign({MOON: 3}, {"a": "idle"}), ({"a": [MOON]}, {}))
            self.assertEqual(self.assign({MOON: 3}, {}), ({}, {}))
            self.assertEqual(self.assign({MOON: 2, SHEPRD: 2}, {}), ({}, {MOON: 2, SHEPRD: 2}))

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
            self.scaler.guest.assert_any_call(vm, self.scaler.tell([]), timeout=10)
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

    def test_draining_keeps_the_listener_for_queued_work(self):
        for keep, drain in (("a", "b"), ("b", "a")):
            with self.subTest(keep=keep):
                self.tick({keep: f"idle actions.runner.moonframehq-moonframe.{keep}.service",
                           drain: f"idle actions.runner.sheprd-labs-sheprd.{drain}.service"},
                          maximum=1, queued=1)
                self.scaler.suspend.assert_called_once_with(drain)
                self.scaler.sync.assert_called_once_with(keep)

    def test_redundant_listeners_do_not_displace_another_repository(self):
        status = {"a": "idle actions.runner.moonframehq-moonframe.a.service",
                  "b": "idle actions.runner.moonframehq-moonframe.b.service",
                  "c": "idle actions.runner.sheprd-labs-sheprd.c.service"}
        self.scaler.CONFIG.update(max_awake=2, reserve_gb=32, vm_gb=16, share=0.5)
        active, drain = self.scaler.partition_runners(status, 64, {MOON: 2, SHEPRD: 1})
        self.assertEqual(set(active), {"a", "c"})
        self.assertEqual(set(drain), {"b"})

    def test_queue_failure_still_enforces_memory_and_awake_limits(self):
        for limits in ({"available": 31}, {"maximum": 1}):
            with self.subTest(limits=limits):
                self.tick({"a": "idle", "b": "idle actions.runner.moonframehq-moonframe.b.service"},
                          state={"a": 0, "b": 0}, queue_error=RuntimeError("offline"), **limits)
                self.scaler.suspend.assert_called_once_with("a")
                self.scaler.wake.assert_not_called()
                self.scaler.sync.assert_not_called()
                self.scaler.guest.assert_any_call("a", self.scaler.tell([]), timeout=10)
                self.assertEqual(self.scaler.guest.call_count, 3)

    def test_queue_failure_drains_busy_workers_without_suspending_them(self):
        self.tick({"a": "busy", "b": None}, maximum=1, queue_error=RuntimeError("offline"))
        self.scaler.guest.assert_any_call("a", self.scaler.tell([]), timeout=10)
        self.scaler.suspend.assert_not_called()
        self.scaler.wake.assert_not_called()

    def test_queue_failure_leaves_otherwise_healthy_runners_alone(self):
        self.tick({"a": "idle", "b": None}, maximum=4, state={"a": 0}, queue_error=TimeoutError())
        self.scaler.suspend.assert_not_called()
        self.scaler.wake.assert_not_called()
        self.assertEqual(self.scaler.guest.call_count, 2)

    def test_wakes_charge_full_memory_before_the_kernel_reports_it(self):
        self.tick({}, available=48, maximum=4)
        self.scaler.wake.assert_called_once_with("a", {}, [MOON])

    def test_idle_timeout_when_only_one_runner_has_demand(self):
        self.tick({"a": "idle", "b": "idle"}, queued=1, state={"a": 0, "b": 0})
        self.scaler.suspend.assert_called_once_with("b")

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
