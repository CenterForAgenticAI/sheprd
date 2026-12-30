"""Contract and packaging tests for the standalone Sheprd VM.app workflow."""

import hashlib
import importlib.util
import json
from pathlib import Path
import platform
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
WORKFLOW = (ROOT / ".github/workflows/vm-menubar.yml").read_text()
SECTIONS = re.split(r"^  ([a-z-]+):\n", WORKFLOW.split("\njobs:\n", 1)[1], flags=re.M)
JOBS = dict(zip(SECTIONS[1::2], SECTIONS[2::2]))


def load(path):
    spec = importlib.util.spec_from_file_location(path.stem.replace("-", "_"), path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


manifest = load(ROOT / "scripts/update-manifest.py")
release_notes = load(ROOT / "scripts/release/vm-release-notes.py")


class VmUpdateTests(unittest.TestCase):
    def test_the_update_archive_and_its_manifest_name_only_sheprd_vm(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            app = root / "Sheprd VM.app"
            program = app / "Contents/MacOS/sheprd-vm-menubar"
            program.parent.mkdir(parents=True)
            program.write_bytes(b"program")
            program.chmod(0o755)
            archive = root / manifest.vm_name("20261230.9")
            with self.assertRaises(ValueError):
                manifest.package_macos(app, archive)
            manifest.package_vm(app, archive)
            listed = json.loads(manifest.create(root, "20261230.9", vm=True))
            self.assertEqual(listed["schema"], 7)
            self.assertEqual(listed["assets"], [{
                "target": "aarch64-apple-darwin",
                "name": "Sheprd-VM-20261230.9-arm64-apple-darwin.app.tar.gz",
                "size": archive.stat().st_size,
                "sha256": hashlib.sha256(archive.read_bytes()).hexdigest(),
            }])
            self.assertTrue((root / "vm-update-manifest.json").is_file())
            with self.assertRaises(ValueError):
                manifest.create(root, "20261230.9", hosts=True, vm=True)

    def test_a_release_ships_what_installed_copies_update_from(self):
        build, publish = JOBS["build"], JOBS["publish"]
        # A pull request's build must never offer to replace itself.
        self.assertIn("STAMP: ${{ github.event_name != 'pull_request' }}", build)
        self.assertIn("HERDR_RELEASE_VERSION=", build)
        self.assertIn("check-key", publish)
        self.assertIn('create dist "$VERSION" --vm', publish)
        self.assertIn("fetch-depth: 0", publish)
        create = publish.split("gh release create", 1)[1]
        for asset in (".app.tar.gz", "vm-update-manifest.json", "vm-update-manifest.sig"):
            self.assertIn(asset, create)

    def test_notes_follow_the_newest_earlier_tag_by_number(self):
        tags = ["vm-menubar-v20261230.12", "vm-menubar-v20261230.9", "v20261230.99", "vm-menubar-vx"]
        self.assertEqual(release_notes.previous(tags, "20261230.13"), "vm-menubar-v20261230.12")
        self.assertEqual(release_notes.previous(tags, "20261230.12"), "vm-menubar-v20261230.9")
        self.assertIsNone(release_notes.previous(tags, "20261230.9"))

    def test_notes_list_what_a_person_notices(self):
        self.assertEqual(
            release_notes.notes([
                "fix(vm): keep it running", "ci(vm): cache", "feat(vm)!: new screen", "words",
                "fix(vm): keep it running", "fix(security): check the key", "test: more",
            ]),
            "### Added\n- **BREAKING:** [vm] New screen\n\n### Fixed\n- [vm] Keep it running\n\n"
            "### Security\n- [security] Check the key",
        )


class VmMenuBarWorkflowTests(unittest.TestCase):
    def test_workflow_enforces_privilege_and_release_boundaries(self):
        self.assertIn("\npermissions: {}\n", WORKFLOW)
        self.assertEqual(list(JOBS), ["build", "publish", "website"])

        build = JOBS["build"]
        self.assertIn("github.event.pull_request.draft != true", build)
        self.assertNotIn("secrets.", build)
        self.assertNotIn("environment:", build)
        self.assertIn("persist-credentials: false", build)
        self.assertIn("save-if: ${{ github.ref == 'refs/heads/main' }}", build)
        self.assertIn("scripts/release/package-vm-menubar.sh --ad-hoc-sign", build)

        publish = JOBS["publish"]
        self.assertIn("    needs: build\n", publish)
        self.assertIn("    environment: release\n", publish)
        self.assertIn("github.repository == 'sheprd-labs/sheprd'", publish)
        self.assertIn("github.ref == 'refs/heads/main'", publish)
        self.assertIn("github.actor == 'penso'", publish)
        self.assertIn("github.triggering_actor == 'penso'", publish)
        self.assertIn("persist-credentials: false", publish)
        self.assertIn("scripts/release/package-vm-menubar.sh", publish)
        self.assertIn("scripts/release/sign-vm-menubar.sh", publish)
        self.assertIn("actions/attest-build-provenance@", publish)
        # Never steal /releases/latest from the main Sheprd desktop release.
        self.assertIn("--latest=false", publish)
        self.assertIn('tag="vm-menubar-v${VERSION}"', publish)
        # The signing job must never execute downloaded binaries.
        self.assertNotIn("--version", publish)
        self.assertNotIn("--help", publish)

    def test_a_release_refreshes_the_website_downloads(self):
        website = JOBS["website"]
        self.assertIn("    needs: publish\n", website)
        self.assertIn("github.repository == 'sheprd-labs/sheprd'", website)
        self.assertIn("github.actor == 'penso'", website)
        self.assertIn("gh workflow run site.yml --ref main", website)
        self.assertNotIn("actions/checkout", website)
        self.assertNotIn("secrets.", website)

    def test_all_actions_are_sha_pinned(self):
        uses = re.findall(r"uses:\s+([^\s#]+)", WORKFLOW)
        self.assertGreaterEqual(len(uses), 5)
        for ref in uses:
            with self.subTest(action=ref):
                self.assertRegex(ref, r"^[^@]+@[0-9a-f]{40}$")

    def test_release_scripts_quote_app_paths_with_spaces(self):
        for name in ("package-vm-menubar.sh", "sign-vm-menubar.sh"):
            script = ROOT / "scripts/release" / name
            text = script.read_text()
            with self.subTest(script=name):
                subprocess.run(["bash", "-n", str(script)], check=True)
                self.assertIn("Sheprd VM.app", text)
                for lineno, line in enumerate(text.splitlines(), 1):
                    if re.match(r"^\s*[A-Za-z_][A-Za-z0-9_]*=", line) and "Sheprd VM.app" in line:
                        self.assertRegex(
                            line,
                            r'^\s*[A-Za-z_][A-Za-z0-9_]*=".*Sheprd VM\.app"$',
                            f"{name}:{lineno} must quote assignment containing spaces",
                        )

    @unittest.skipUnless(platform.system() == "Darwin" and platform.machine() == "arm64", "Apple Silicon macOS only")
    def test_package_script_builds_and_verifies_standalone_bundle(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bins = root / "bins"
            out = root / "out"
            bins.mkdir()
            out.mkdir()
            stub_c = root / "stub.c"
            stub_c.write_text("int main(void) { return 0; }\n")
            stub_bin = root / "stub"
            subprocess.run(["cc", "-arch", "arm64", str(stub_c), "-o", str(stub_bin)], check=True)
            for name in ("sheprd-vm-menubar", "sheprd-machine-broker", "sheprd-vm"):
                dest = bins / name
                dest.write_bytes(stub_bin.read_bytes())
                dest.chmod(0o755)
            disk = bins / "MachineAgent.img"
            disk.write_bytes(b"disk")
            result = subprocess.run(
                [
                    "bash",
                    str(ROOT / "scripts/release/package-vm-menubar.sh"),
                    "--ad-hoc-sign",
                    "20261219.1",
                    str(bins / "sheprd-vm-menubar"),
                    str(bins / "sheprd-machine-broker"),
                    str(bins / "sheprd-vm"),
                    str(disk),
                    str(out),
                ],
                check=True,
                capture_output=True,
                text=True,
            )
            app = Path(result.stdout.strip())
            self.assertEqual(app.resolve(), (out / "Sheprd VM.app").resolve())
            self.assertTrue((app / "Contents/MacOS/sheprd-vm-menubar").is_file())
            self.assertTrue((app / "Contents/MacOS/sheprd-machine-broker").is_file())
            self.assertTrue((app / "Contents/Helpers/SheprdVM.app/Contents/MacOS/sheprd-vm").is_file())
            self.assertTrue((app / "Contents/Resources/LICENSE").is_file())
            self.assertTrue((app / "Contents/Resources/NOTICE").is_file())
            icon = (ROOT / "assets/icons/SheprdVM.icns").read_bytes()
            for bundle in (app, app / "Contents/Helpers/SheprdVM.app"):
                self.assertEqual((bundle / "Contents/Resources/SheprdVM.icns").read_bytes(), icon)
            self.assertEqual((app / "Contents/Resources/MachineAgent.img").read_bytes(), b"disk")

            def plist_get(plist_path: Path, key: str) -> str:
                return subprocess.check_output(
                    ["plutil", "-extract", key, "raw", str(plist_path)],
                    text=True,
                ).strip()

            main_plist = app / "Contents/Info.plist"
            vm_plist = app / "Contents/Helpers/SheprdVM.app/Contents/Info.plist"
            self.assertEqual(plist_get(main_plist, "CFBundleIdentifier"), "so.pen.sheprd.vm-menubar")
            self.assertEqual(plist_get(main_plist, "CFBundleShortVersionString"), "20261219.1")
            self.assertEqual(plist_get(main_plist, "LSUIElement"), "true")
            self.assertEqual(plist_get(vm_plist, "CFBundleIdentifier"), "so.pen.sheprd.vm-menubar.vm")
            self.assertEqual(plist_get(vm_plist, "CFBundleShortVersionString"), "20261219.1")

            for forbidden in ("NSAccessibilityUsageDescription", "NSScreenCaptureUsageDescription"):
                probe = subprocess.run(
                    ["plutil", "-extract", forbidden, "raw", str(main_plist)],
                    capture_output=True,
                )
                self.assertNotEqual(probe.returncode, 0, forbidden)

            subprocess.run(["codesign", "--verify", "--deep", "--strict", str(app)], check=True)


if __name__ == "__main__":
    unittest.main()
