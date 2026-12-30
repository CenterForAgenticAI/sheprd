"""The Mac sharing helper is Swift, which no Cargo check builds: a break would
otherwise first show in the release build. Never opens the app."""

from pathlib import Path
import os
import platform
import plistlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
SOURCE = ROOT / "macos/sheprd-host-sharing"


@unittest.skipUnless(platform.system() == "Darwin", "macOS only")
class HostSharingTests(unittest.TestCase):
    def test_the_app_compiles_as_released(self):
        sources = [*sorted(SOURCE.glob("*.swift")), ROOT / "macos/sheprd-machine-agent/Input.swift"]
        subprocess.run(["xcrun", "swiftc", "-typecheck", "-swift-version", "5",
                        "-target", "arm64-apple-macos14.2", *sources], check=True)

    def test_policy(self):
        with tempfile.TemporaryDirectory() as folder:
            binary = Path(folder) / "policy"
            sources = [SOURCE / f"{name}.swift" for name in ("Policy", "AppRules", "Bundled", "tests/main")]
            subprocess.run(["xcrun", "swiftc", *sources, "-o", binary], check=True)
            subprocess.run([binary], check=True, timeout=30)

    def test_the_broker_runs_only_when_trusted_and_without_the_apps_permissions(self):
        with tempfile.TemporaryDirectory() as folder:
            for test, sources in {"BrokerTest": ["Broker"], "PhonePipeTest": ["Broker", "Phone"]}.items():
                with self.subTest(test=test):
                    binary = Path(folder) / test
                    files = [SOURCE / f"{name}.swift" for name in (*sources, f"tests/{test}")]
                    subprocess.run(["xcrun", "swiftc", "-parse-as-library", *files, "-o", binary], check=True)
                    subprocess.run([binary], check=True, timeout=60)

    def test_the_standalone_build_has_an_id_of_its_own(self):
        with tempfile.TemporaryDirectory() as folder:
            broker = Path(folder) / "broker"
            shutil.copyfile("/usr/bin/true", broker)
            broker.chmod(0o755)
            app = Path(folder) / "Sharing.app"
            subprocess.run(["bash", ROOT / "scripts/build-host-sharing.sh", app], check=True,
                           env={**os.environ, "SHEPRD_BROKER_BIN": str(broker)})
            info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
            released = plistlib.loads((SOURCE / "Info.plist").read_bytes())
            self.assertEqual(released["CFBundleIdentifier"], "so.pen.sheprd.host-sharing")
            self.assertEqual(info["CFBundleIdentifier"], "so.pen.sheprd.host-sharing.dev")


if __name__ == "__main__":
    unittest.main()
