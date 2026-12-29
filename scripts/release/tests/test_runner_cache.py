"""The runners' compile cache (scripts/ci-runners/guest-cache.sh, host.sh's
`cache` action and sccache-wrap.sh), on stand-ins for the VMs, the services
and sccache itself."""

import os
from pathlib import Path
import subprocess
import tempfile
import time
import unittest


SCRIPTS = Path(__file__).resolve().parents[2] / "ci-runners"
SECRET = "s3cr3t-key"
SETTINGS = f"""AWS_ACCESS_KEY_ID=id
AWS_SECRET_ACCESS_KEY="{SECRET}"
SCCACHE_ENDPOINT=http://cache.test:3900
SCCACHE_BUCKET=sccache
SCCACHE_REGION=garage
"""
# Compiles by leaving an object file, and has a hit from the second one on.
# Its statistics outgrow a pipe, so it fails if the reader leaves early.
SCCACHE = """
case "$1" in
  --show-stats) [ "$(cat "$HOME/sccache.log" 2>/dev/null | wc -l)" -lt 2 ] || echo "Cache hits (C/C++)      1"
     seq 1 20000 ;;
  --stop-server) ;;
  *) echo "compiled prefix=$SCCACHE_S3_KEY_PREFIX key=${AWS_SECRET_ACCESS_KEY:-none}" >> "$HOME/sccache.log"
     echo object > probe.o ;;
esac
"""


class RunnerCache(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.stub("uname", 'if [ "$1" = -m ]; then echo x86_64; else echo Linux; fi')
        self.stub("sudo", 'exec "$@"')
        self.stub("systemctl", 'echo "$1" >> "$HOME/systemctl.log"; [ "$1" != is-active ] || [ ! -e "$HOME/offline" ]')
        self.stub("pgrep", '[ -e "$HOME/busy" ]')
        self.stub("curl", '[ ! -e "$HOME/cache-down" ]')
        self.stub("cc", "echo object > probe.o")

    def stub(self, name, body, folder=None):
        path = (folder or self.bin) / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(f"#!/bin/bash\n{body}\n")
        path.chmod(0o755)

    def guest(self, name, *repositories):
        home = self.root / name
        (home / "tmp").mkdir(parents=True)
        self.stub("sccache", SCCACHE, home / ".local/bin")
        for directory, repository in repositories:
            runner = home / directory
            runner.mkdir()
            (runner / ".runner").write_text('{"gitHubUrl": "https://github.com/%s"}' % repository)
            (runner / ".service").write_text("actions.runner.test.service\n")
            (runner / ".env").write_text("LANG=C\nHOOK=/job-started.sh")  # no final newline
        return home

    def env(self, home):
        return {"HOME": str(home), "TMPDIR": str(home / "tmp"), "PATH": f"{self.bin}:/usr/bin:/bin"}

    def run_guest(self, home, action, settings=""):
        return subprocess.run(["/bin/bash", SCRIPTS / "guest-cache.sh", action], input=settings, text=True,
                              env=self.env(home), capture_output=True, timeout=20)

    def services(self, home):
        log = home / "systemctl.log"
        return [line for line in log.read_text().split() if line != "is-active"] if log.exists() else []

    def test_each_runner_gets_its_own_place_in_the_cache_and_no_keys(self):
        home = self.guest("vm", ("actions-runner", "sheprd-labs/sheprd"),
                          ("actions-runner-moonframe", "moonframehq/moonframe"))
        result = self.run_guest(home, "apply", SETTINGS)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn(SECRET, result.stdout + result.stderr)
        wrapper = home / ".local/lib/sccache-wrap/sccache"
        for directory, prefix in (("actions-runner", "/sheprd/"), ("actions-runner-moonframe", "moonframe")):
            lines = (home / directory / ".env").read_text().splitlines()
            self.assertIn("HOOK=/job-started.sh", lines)
            self.assertIn(f"SCCACHE_S3_KEY_PREFIX={prefix}", lines)
            self.assertIn(f"RUSTC_WRAPPER={wrapper}", lines)
            self.assertFalse([line for line in lines if line.startswith("AWS_") or SECRET in line])
        self.assertEqual((home / ".config/sccache-aws.env").stat().st_mode & 0o777, 0o600)
        self.assertEqual(self.services(home), ["stop", "start"] * 2)
        self.assertIn(f"prefix=/sheprd/ key={SECRET}", (home / "sccache.log").read_text())

    def test_running_it_again_restarts_nothing(self):
        home = self.guest("vm", ("actions-runner", "sheprd-labs/sheprd"))
        self.run_guest(home, "apply", SETTINGS)
        before = (home / "actions-runner/.env").read_text()
        result = self.run_guest(home, "apply", self.run_guest(home, "export").stdout)
        self.assertIn("cache already on", result.stdout)
        self.assertEqual((home / "actions-runner/.env").read_text(), before)
        self.assertEqual(self.services(home), ["stop", "start"])

    def test_a_runner_is_left_alone_when_busy_or_the_cache_is_down(self):
        for state, said in (("busy", "runner busy"), ("cache-down", "does not work from here")):
            with self.subTest(state):
                home = self.guest(state, ("actions-runner", "sheprd-labs/sheprd"))
                (home / state).touch()
                result = self.run_guest(home, "apply", SETTINGS)
                self.assertEqual(result.returncode, 1)
                self.assertIn(said, result.stderr)
                self.assertEqual((home / "actions-runner/.env").read_text(), "LANG=C\nHOOK=/job-started.sh")
                self.assertFalse((home / "actions-runner/.env.cache").exists())
                self.assertEqual(self.services(home), [])

    def test_settings_that_do_not_work_are_not_kept(self):
        home = self.guest("vm", ("actions-runner", "sheprd-labs/sheprd"))
        self.stub("curl", 'for url; do :; done; [ "$url" = http://cache.test:3900 ]')
        wrong = SETTINGS.replace("cache.test", "wrong.test")
        self.assertEqual(self.run_guest(home, "apply", wrong).returncode, 1)
        keys = home / ".config/sccache-aws.env"
        self.assertFalse(keys.exists())
        self.assertEqual(self.run_guest(home, "apply", SETTINGS).returncode, 0)
        # A file from before stays, and the failure names it.
        keys.write_text(wrong)
        (home / "sccache.log").unlink()
        (home / "actions-runner/.env").write_text("LANG=C\n")
        result = self.run_guest(home, "apply", SETTINGS)
        self.assertEqual(result.returncode, 1)
        self.assertIn(f"{keys}: delete it", result.stderr)
        self.assertEqual(keys.read_text(), wrong)

    def test_a_runner_that_does_not_start_again_is_reported(self):
        home = self.guest("vm", ("actions-runner", "sheprd-labs/sheprd"))
        self.stub("systemctl", 'case "$1" in is-active) [ ! -e "$HOME/offline" ] ;; '
                               'stop) touch "$HOME/offline" ;; *) exit 1 ;; esac')
        result = self.run_guest(home, "apply", SETTINGS)
        self.assertEqual(result.returncode, 1)
        self.assertIn("runner left offline", result.stderr)
        self.assertIn("cache already on, runner offline", self.run_guest(home, "apply", SETTINGS).stdout)

    def test_a_mac_runner_is_restarted_through_launchd(self):
        self.stub("uname", "echo Darwin")
        self.stub("plutil", "echo runner.test")
        self.stub("launchctl", """
echo "$1" >> "$HOME/launchctl.log"
case "$1" in
  list) if [ -n "$2" ]; then [ ! -e "$HOME/offline" ]; else [ -e "$HOME/offline" ] || echo "1 0 runner.test"; fi ;;
  bootout) touch "$HOME/offline" ;;
  bootstrap) [ ! -e "$HOME/broken" ] && rm "$HOME/offline" ;;
esac""")
        for name, code, said in (("mac", 0, "cache on\n"), ("broken-mac", 1, "runner left offline")):
            with self.subTest(name):
                home = self.guest(name, ("actions-runner", "sheprd-labs/sheprd"))
                if code:
                    (home / "broken").touch()
                result = self.run_guest(home, "apply", SETTINGS)
                self.assertEqual(result.returncode, code, result.stderr)
                self.assertIn(said, result.stdout + result.stderr)
                calls = [call for call in (home / "launchctl.log").read_text().split() if call != "list"]
                self.assertEqual(calls, ["disable", "bootout", "enable", "bootstrap"])

    def test_a_stopped_runner_stays_stopped(self):
        home = self.guest("vm", ("actions-runner", "sheprd-labs/sheprd"))
        (home / "offline").touch()
        self.assertEqual(self.run_guest(home, "apply", SETTINGS).returncode, 0)
        self.assertIn("RUSTC_WRAPPER=", (home / "actions-runner/.env").read_text())
        self.assertEqual(self.services(home), [])

    def test_an_organization_runner_is_known_by_its_job_hook(self):
        home = self.guest("vm", ("actions-runner", "sheprd-labs"))
        result = self.run_guest(home, "apply", SETTINGS)
        self.assertEqual(result.returncode, 1)
        self.assertIn("cannot tell which repository", result.stderr)
        (home / "actions-runner/job-started.repositories").write_text("sheprd-labs/sheprd\n")
        self.assertEqual(self.run_guest(home, "apply", SETTINGS).returncode, 0)
        self.assertIn("SCCACHE_S3_KEY_PREFIX=/sheprd/", (home / "actions-runner/.env").read_text())

    def test_a_warm_build_uses_the_runners_cache_on_its_own_server(self):
        home = self.guest("vm", ("actions-runner", "sheprd-labs/sheprd"))
        self.run_guest(home, "apply", SETTINGS)
        script = ('source "$0/guest-cache.sh"; load_build_env "$HOME/actions-runner/.env"; '
                  'echo "$RUSTC_WRAPPER $CARGO_INCREMENTAL $SCCACHE_S3_KEY_PREFIX $SCCACHE_SERVER_PORT ${HOOK:-}"; '
                  "stop_build_cache")
        result = subprocess.run(["/bin/bash", "-c", script, SCRIPTS], env=self.env(home),
                                capture_output=True, text=True, timeout=20)
        self.assertEqual(result.stdout.strip(), f"{home}/.local/lib/sccache-wrap/sccache 0 /sheprd/ 14230")
        warm = (SCRIPTS / "guest-warm.sh").read_text()
        self.assertLess(warm.index("load_build_env"), warm.index("step cargo"))

    @unittest.skipIf(Path("/opt/homebrew/bin/tart").exists(), "this Mac has a real tart")
    def test_a_host_without_settings_fails(self):
        agents = self.root / "Library/LaunchAgents"
        agents.mkdir(parents=True)
        (agents / "com.sheprd.tartvm.vm.plist").touch()
        (self.root / "tmp").mkdir()
        self.stub("tart", "exit 1")
        result = subprocess.run(["/bin/bash", SCRIPTS / "host.sh", "cache"], env=self.env(self.root),
                                capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 1)
        self.assertIn("no cache settings on this host", result.stdout)

    def test_incomplete_settings_change_nothing(self):
        home = self.guest("vm", ("actions-runner", "sheprd-labs/sheprd"))
        result = self.run_guest(home, "apply", "SCCACHE_BUCKET=sccache\n")
        self.assertEqual(result.returncode, 1)
        self.assertFalse((home / ".config").exists())
        self.assertNotEqual(self.run_guest(home, "export").returncode, 0)

    # host.sh puts Homebrew first on PATH, so a real tart would answer there.
    @unittest.skipIf(Path("/opt/homebrew/bin/tart").exists(), "this Mac has a real tart")
    def test_a_new_vm_takes_the_settings_of_one_beside_it(self):
        old = self.guest("old", ("actions-runner", "sheprd-labs/sheprd"))
        new = self.guest("new", ("actions-runner", "sheprd-labs/sheprd"))
        self.run_guest(old, "apply", SETTINGS)
        (old / "systemctl.log").unlink()
        agents = self.root / "host/Library/LaunchAgents"
        agents.mkdir(parents=True)
        for vm in ("new", "old"):
            (agents / f"com.sheprd.tartvm.{vm}.plist").touch()
        # Each VM is a home folder, with a /tmp of its own.
        tart = f"""
[ "$1" != get ] || {{ printf 'OS\\nlinux 4 8192 100 running\\n'; exit; }}
[ "$1" = exec ] || exit 1
shift; [ "$1" != -i ] || shift
export HOME="{self.root}/$1" TMPDIR="{self.root}/$1/tmp"; shift
[ "$1" != pgrep ] || exit 1
"""
        run = 'exec "${@//\\/tmp\\//$HOME/tmp/}"'
        host = self.root / "host"
        (host / "tmp").mkdir()

        def run_host(action):
            return subprocess.run(["/bin/bash", SCRIPTS / "host.sh", action], env=self.env(host),
                                  capture_output=True, text=True, timeout=30)

        # A script that did not arrive must not leave an older one to run.
        for home in (old, new):
            (home / "tmp/guest-cache.sh").write_text("echo stale script ran\n")
        self.stub("tart", tart + 'case "$*" in *"cat > /tmp/guest-cache.sh"*) exit 1 ;; esac\n' + run)
        result = run_host("cache")
        self.assertEqual(result.returncode, 1)
        self.assertNotIn("stale", result.stdout)

        self.stub("tart", tart + run)
        result = run_host("cache")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("new: sheprd-labs/sheprd: cache on", result.stdout)
        self.assertIn("old: sheprd-labs/sheprd: cache already on", result.stdout)
        self.assertNotIn(SECRET, result.stdout + result.stderr)
        self.assertEqual(self.services(old), [])
        left = [path for path in self.root.rglob("tmp/*") if path.is_file() and SECRET in path.read_text()]
        self.assertEqual(left, [])
        # A runner beside Sheprd's counts too.
        (new / "actions-runner-moonframe").mkdir()
        (new / "actions-runner-moonframe/.runner").touch()
        status = {line.split(":")[0]: line for line in run_host("status").stdout.splitlines()}
        self.assertIn("; cache on;", status["old"])
        self.assertIn("; NO cache: actions-runner-moonframe;", status["new"])

    def test_the_wrapper_runs_the_compiler_while_the_cache_is_down(self):
        home = self.guest("vm")
        (home / ".config").mkdir()
        (home / ".config/sccache-aws.env").write_text(SETTINGS)
        self.stub("cc", 'echo "cc $* key=${AWS_SECRET_ACCESS_KEY:-none}"; exit 3')
        (home / "cache-down").touch()
        result = subprocess.run([SCRIPTS / "sccache-wrap.sh", "cc", "-c"], env=self.env(home),
                                capture_output=True, text=True, timeout=20)
        self.assertEqual(result.returncode, 3)
        self.assertEqual(result.stdout, "cc -c key=none\n")
        self.assertIn("compiling without the cache", result.stderr)
        # Known to be down for a minute, on macOS's find too.
        marker = home / f"tmp/sccache-wrap-down-{os.getuid()}"
        os.utime(marker, (time.time() - 30,) * 2)
        result = subprocess.run([SCRIPTS / "sccache-wrap.sh", "cc", "-c"], env=self.env(home),
                                capture_output=True, text=True, timeout=20)
        self.assertEqual((result.returncode, result.stderr), (3, ""))


if __name__ == "__main__":
    unittest.main()
