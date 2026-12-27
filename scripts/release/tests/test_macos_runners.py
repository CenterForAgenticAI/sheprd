"""Exercise Mac cache installation without loading login agents or contacting VMs."""

import os
from pathlib import Path
import plistlib
import subprocess
import tempfile
import unittest


MAC = Path(__file__).resolve().parents[2] / "ci-runners/macos"


class CacheInstallerTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name) / "R&D <runner>"
        self.home.mkdir()
        self.ssh = self.home / ".ssh"
        self.calls = self.home / "calls"
        self.stub("sleep", "exit 0")
        self.stub("launchctl", """
echo "$1" >> "$HOME/calls"
if [ "$1" = bootstrap ]; then
    [ "$(grep -c bootstrap "$HOME/calls")" -gt "${FAILURES:-0}" ]
fi
""")
        self.stub("tart", """
[ "$1 $3 $4" = "exec /bin/cat /etc/ssh/ssh_host_ed25519_key.pub" ] || exit 1
cat "$HOME/$2.pub"
""")

    def stub(self, name, body):
        path = self.home / name
        path.write_text("#!/bin/sh\n" + body + "\n")
        path.chmod(0o755)

    def install(self, *args, failures=0, check=True):
        env = dict(os.environ, HOME=str(self.home), FAILURES=str(failures),
                   PATH=f"{self.home}:/usr/bin:/bin")
        return subprocess.run(["/bin/bash", MAC / "install.sh", *args], env=env,
                              capture_output=True, text=True, check=check, timeout=8)

    def test_reload_retries_and_preserves_xml_characters(self):
        self.install("forward", failures=2)
        self.assertEqual(self.calls.read_text().splitlines(), ["bootout"] + ["bootstrap"] * 3)
        plist = next((self.home / "Library/LaunchAgents").glob("*.plist"))
        args = plistlib.loads(plist.read_bytes())["ProgramArguments"]
        self.assertEqual(args[1], str(self.home / ".local/bin/sccache-lan-forward"))

    def test_permanent_bootstrap_failure_is_bounded(self):
        result = self.install("forward", failures=20, check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.calls.read_text().count("bootstrap"), 10)

    def test_fresh_tunnel_pins_each_guest_and_rejects_invalid_replacement(self):
        for vm in ("one", "two"):
            subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "",
                            "-f", self.home / vm], check=True)
        self.install("tunnel", "one", "two")
        self.assertEqual(self.ssh.stat().st_mode & 0o777, 0o700)
        self.assertTrue((self.ssh / "tart_tunnel.pub").is_file())
        for vm in ("one", "two"):
            key = (self.home / f"{vm}.pub").read_text().split()[:2]
            pin = self.ssh / f"tart-host-{vm}"
            self.assertEqual(pin.read_text().split(), [f"tart-{vm}", *key])
        self.calls.unlink()
        (self.home / "two.pub").write_text("ssh-ed25519 invalid")
        self.assertNotEqual(self.install("tunnel", "two", check=False).returncode, 0)
        self.assertEqual(pin.read_text().split(), ["tart-two", *key])
        self.assertFalse(self.calls.exists())
