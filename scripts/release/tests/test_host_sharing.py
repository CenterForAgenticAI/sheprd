"""The Mac sharing helper is Swift, which no Cargo check builds: a break would
otherwise first show in the release build. Never opens the app."""

from pathlib import Path
import platform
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


if __name__ == "__main__":
    unittest.main()
