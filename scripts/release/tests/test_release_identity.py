"""Exercise the actual release link contract without compiling the GUI."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
CRATES = ROOT / "crates"


@unittest.skipUnless(shutil.which("rustc"), "requires the Rust toolchain")
class ReleaseIdentity(unittest.TestCase):
    def test_shared_library_and_two_distinct_executables(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            library = root / "libidentity.rlib"
            shutil.copy(CRATES / "release_version.rs", root)
            shutil.copy(CRATES / "release_stamp.rs", root)
            (root / "lib.rs").write_text(
                'mod release_version;\npub use release_version::VERSION as APP_VERSION;\n'
                'pub fn from_library() -> &\'static str { APP_VERSION }\n')
            (root / "main.rs").write_text(
                'mod release_stamp;\nfn main() { println!("{} {}", '
                'identity::from_library(), identity::APP_VERSION); }\n')
            rustc = ["rustc", "--edition=2024", "--deny=unsafe_code", "-O"]
            env = os.environ.copy()
            env.pop("HERDR_RELEASE_VERSION", None)
            subprocess.run([*rustc, "--crate-type=rlib", "--crate-name=identity", "lib.rs",
                            "-o", library], cwd=root, env=env, check=True, timeout=30)
            exe = root / ("example.exe" if os.name == "nt" else "example")
            link = [*rustc, "main.rs", "--extern", f"identity={library}", "-o", exe]
            missing = subprocess.run(link, cwd=root, env=env, capture_output=True, timeout=30)
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn(b"HERDR_RELEASE_VERSION", missing.stderr)
            for version in ("20261231.618", "20270101.1000"):
                subprocess.run(link, cwd=root, env=dict(env, HERDR_RELEASE_VERSION=version),
                               check=True, timeout=30)
                result = subprocess.check_output([exe], env=dict(env, HERDR_RELEASE_VERSION="override"),
                                                 text=True, timeout=10)
                self.assertEqual(result.strip(), f"{version} {version}")

    def test_credentials_depend_only_on_release_presence(self):
        with tempfile.TemporaryDirectory() as tmp:
            script = Path(tmp) / ("build.exe" if os.name == "nt" else "build")
            subprocess.run(["rustc", "--edition=2024", CRATES / "sheprd-credentials/build.rs",
                            "-o", script], check=True, timeout=30)
            env = os.environ.copy()
            env.pop("HERDR_RELEASE_VERSION", None)
            env.pop("CARGO_CFG_SHEPRD_LINKED_RELEASE", None)
            dev = subprocess.check_output([script], env=env)
            self.assertNotIn(b"rustc-cfg=sheprd_release_build", dev)
            stamps = [subprocess.check_output([script], env=dict(env, HERDR_RELEASE_VERSION=version))
                      for version in ("20261231.618", "20270101.1000")]
            self.assertEqual(stamps[0], stamps[1])
            self.assertIn(b"rustc-cfg=sheprd_release_build", stamps[0])
            watch = b"rerun-if-env-changed=HERDR_RELEASE_VERSION"
            self.assertIn(watch, dev)
            self.assertIn(watch, stamps[0])
            env["CARGO_CFG_SHEPRD_LINKED_RELEASE"] = ""
            self.assertNotEqual(subprocess.run([script], env=env, capture_output=True).returncode, 0)
            linked = subprocess.check_output([script], env=dict(env, HERDR_RELEASE_VERSION="20270101.1000"))
            self.assertIn(b"rustc-cfg=sheprd_release_build", linked)
            self.assertNotIn(watch, linked)

    def test_release_consumers_have_a_stamp(self):
        for name in ("gpui", "acp", "automate", "machine-broker", "remote-control", "vm-menubar"):
            main = (CRATES / f"sheprd-{name}/src/main.rs").read_text()
            self.assertIn('#[cfg(sheprd_linked_release)]\n#[path = "../../release_stamp.rs"]', main)
        for name in ("updater", "remote-control", "machine-broker"):
            lib = (CRATES / f"sheprd-{name}/src/lib.rs").read_text()
            self.assertIn('#[cfg(sheprd_linked_release)]\n#[path = "../../release_version.rs"]', lib)
        build = (CRATES / "sheprd-gpui/build.rs").read_text()
        self.assertIn('var_os("CARGO_CFG_SHEPRD_LINKED_RELEASE").is_some()', build)
