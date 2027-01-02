"""Keep one complete, verified set of files across parallel release jobs."""
import fnmatch
import os
from pathlib import Path
import re
import runpy
import subprocess
import tempfile
import textwrap
import unittest

ROOT = Path(__file__).resolve().parents[3]
MANIFEST = runpy.run_path(str(ROOT / "scripts/release/artifact-manifest.py"))
VERSION = "20270101.640"
WORKFLOW = (ROOT / ".github/workflows/release.yml").read_text()
SECTIONS = re.split(r"^  ([a-z-]+):\n", WORKFLOW.split("\njobs:\n", 1)[1], flags=re.M)
JOBS = dict(zip(SECTIONS[1::2], SECTIONS[2::2]))
NOTICES = (ROOT / ".github/actions/release-notices/action.yml").read_text()


class ParallelBuilds(unittest.TestCase):
    def test_linux_hosts_run_beside_the_desktop_and_gate_signing(self):
        host = JOBS["linux-host"]
        matrix = r"- runner: (\S+)\n            target: (\S+)\n            host: (\S+)"
        targets = re.findall(matrix, host)
        self.assertEqual(len(targets), 2)
        self.assertEqual(targets, re.findall(matrix, JOBS["linux"]))
        self.assertIn("    needs: validate\n", host)
        self.assertIn("needs.linux-host.result == 'success'", JOBS["sign"])
        self.assertIn("name: linux-remote-${{ matrix.target }}", host)
        for _, target, musl in targets:
            self.assertEqual(musl, target.removesuffix("gnu") + "musl")
            for job in ("sign", "attest"):
                self.assertIn(f"name: linux-remote-{target}\n          path: dist", JOBS[job])

    def test_notices_are_locked_and_confined_to_one_run(self):
        self.assertIn("name: release-notices\n          path: THIRD-PARTY-NOTICES.txt", JOBS["metadata"])
        for source in (JOBS["metadata"], NOTICES):
            self.assertIn("uses: taiki-e/install-action@", source)
            self.assertIn("tool: cargo-about@0.9.2\n", source)
            self.assertIn("fallback: none\n", source)
            self.assertIn("scripts/release/generate-notices.py", source)
        self.assertIn("pattern: release-notices\n", NOTICES)
        for override in ("run-id:", "repository:", "github-token:", "continue-on-error:", "secrets."):
            self.assertNotIn(override, NOTICES)
        self.assertEqual(NOTICES.count("if: steps.report.outputs.generate == 'true'"), 2)

    def test_missing_report_requires_generation_and_empty_report_fails(self):
        script = textwrap.dedent(NOTICES.split("run: |\n", 1)[1].split("\n    - if:", 1)[0])
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            report = root / "release-notices/THIRD-PARTY-NOTICES.txt"
            report.parent.mkdir()
            copy = root / "target/native/release" / report.name
            copy.parent.mkdir(parents=True)
            output = root / "outputs"
            env = dict(os.environ, RUNNER_TEMP=tmp, TARGET="native", GITHUB_OUTPUT=str(output))
            for content in (None, b"", b"licenses\n"):
                output.write_text("")
                if content is not None:
                    report.write_bytes(content)
                result = subprocess.run(["bash", "-eo", "pipefail", "-c", script], env=env, cwd=root, timeout=5)
                self.assertEqual(result.returncode == 0, content != b"")
                self.assertEqual(output.read_text(), "generate=true\n" if content is None else "")
                self.assertEqual(copy.read_bytes() if copy.exists() else None, content or None)

    def test_only_new_attestation_files_are_reuploaded(self):
        complete = set(MANIFEST["asset_names"](VERSION)) | {"SHA256SUMS"}
        bases = set(MANIFEST["base_names"](VERSION)) | set(MANIFEST["package_aliases"](VERSION))
        section = JOBS["attest"].split("name: release-checksums-and-signatures\n", 1)[1]
        sidecars = set()
        for exclude, pattern in re.findall(r"^            (!?)dist/(\S+)$", section, re.M):
            matches = set(fnmatch.filter(complete, pattern))
            sidecars = sidecars - matches if exclude else sidecars | matches
        self.assertEqual(sidecars, complete - bases)
        publish = JOBS["publish"]
        steps = ['artifact-manifest.py base "$VERSION" dist', "name: release-checksums-and-signatures",
                 'artifact-manifest.py verify "$VERSION" dist', "gh release create",
                 'artifact-manifest.py verify "$VERSION" verified', "gh release edit"]
        positions = [publish.index(step) for step in steps]
        self.assertEqual(positions, sorted(positions))

    def test_publish_fetches_only_the_same_platform_artifacts_as_attest(self):
        choice = "${{ needs.validate.outputs.windows_signed == 'true' && 'windows-signed' || 'windows-package' }}"
        for windows in ("windows-signed", "windows-package"):
            pattern = re.search(r'pattern: "\{(.+)\}"', JOBS["publish"])[1].replace(choice, windows)
            candidates = {"macos-signed", "release-sbom", "release-notes", "release-notices"}
            for arch in ("x86_64", "aarch64"):
                candidates.update(f"{prefix}-{arch}-unknown-linux-gnu" for prefix in
                                  ("linux-package", "linux-remote", "linux-host-agent", "linux-host-chat"))
                candidates.update(f"windows-{kind}-{arch}-pc-windows-msvc" for kind in ("signed", "package"))
            selected = {name for name in candidates if any(fnmatch.fnmatchcase(name, item)
                                                           for item in pattern.split(","))}
            inputs = re.findall(r"^          name: (.+)\n          path: dist$", JOBS["attest"], re.M)
            self.assertEqual(selected, {name.replace(choice, windows) for name in inputs})
