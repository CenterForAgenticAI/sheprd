"""Every desktop merge to main publishes a beta; the newest one wins."""

import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

import test_ci_changes as changes

ROOT = Path(__file__).resolve().parents[3]
RELEASE = (ROOT / ".github/workflows/release.yml").read_text()
CI = (ROOT / ".github/workflows/ci.yml").read_text()


def push_paths(workflow):
    section = re.search(r"^  push:\n((?:    .*\n)+)", workflow, re.M)[1]
    assert "    branches: [main]\n" in section
    return re.findall(r"^      - '(.+)'$", section, re.M)


def starts(path, patterns):
    """GitHub's path filter: the last pattern that matches decides."""
    result = False
    for pattern in patterns:
        negated = pattern.startswith("!")
        expression = re.escape(pattern.removeprefix("!")).replace(r"\*\*/", "(?:.*/)?")
        expression = expression.replace(r"\*\*", ".*").replace(r"\*", "[^/]*")
        if re.fullmatch(expression, path):
            result = not negated
    return result


class Triggers(changes.GitFixture):
    def test_ci_and_the_beta_start_for_the_same_merges(self):
        # ci-gate needs a full CI run of the merged commit. Were the lists to
        # differ, one merge could cancel CI without starting its own beta.
        self.assertEqual(push_paths(RELEASE), push_paths(CI))

    def test_they_start_exactly_when_ci_runs_every_platform(self):
        patterns = push_paths(CI)
        for path in ("crates/sheprd-gpui/src/app.rs", "assets/icon.png", ".cargo/config.toml",
                     "scripts/release/common.sh", ".github/workflows/ci.yml", "Cargo.toml", "Cargo.lock",
                     "rust-toolchain.toml", "rustfmt.toml", ".rustfmt.toml", "clippy.toml", ".clippy.toml",
                     "justfile", "mise.toml", "cliff.toml", "skills/herdr-mods/SKILL.md",
                     "website/site/relays.json", "website/site/relays.json.asc",
                     "README.md", "crates/sheprd-gpui/README.md", "docs/cli.md", "setup.sh",
                     "assets/social-preview-dark.png", "assets/icons/sheprd-icon-badge.svg",
                     ".github/workflows/site.yml", "site/index.html", "website/site/index.html",
                     "ios/App/App.swift", "android/app/build.gradle.kts"):
            with self.subTest(path=path):
                self.base = self.git("rev-parse", "HEAD").strip()
                self.commit_path(path)
                self.assertEqual(self.outputs("push")["code"] == "true", starts(path, patterns))


class Runs(unittest.TestCase):
    def test_a_merge_cancels_only_the_previous_beta(self):
        self.assertIn("  group: ${{ github.event_name == 'push' && 'main-beta' || 'manual-release' }}\n"
                      "  cancel-in-progress: ${{ github.event_name == 'push' }}\n", RELEASE)

    def test_a_merge_is_always_a_beta(self):
        self.assertIn("CHANNEL: ${{ github.event_name == 'push' && 'beta' || inputs.channel }}", RELEASE)
        self.assertIn('[[ "$GITHUB_REF" == refs/heads/main && "$CHANNEL" == beta ]]', RELEASE)


class Notes(unittest.TestCase):
    def test_tags_without_a_stable_release_fold_into_the_notes(self):
        script = re.search(r"          set -euo pipefail\n          mkdir release-notes\n(?:          .*\n)+",
                           RELEASE)[0]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name, body in {
                "gh": "printf 'v20261201.1\\nandroid-v20261202.5\\n'",
                "git": "printf 'v0.1.0\\nv20261201.1\\nv20261202.1\\nv20261203.120\\n'",
                "bash": "printf '%s\\n' \"$@\"; : > release-notes/RELEASE_NOTES.md",
            }.items():
                tool = root / name
                tool.write_text(f"#!/bin/sh\n{body}\n")
                tool.chmod(0o755)
            result = subprocess.run(["/bin/bash", "-c", script], cwd=root, capture_output=True, text=True,
                                    env={**os.environ, "PATH": f"{root}:{os.environ['PATH']}",
                                         "VERSION": "20261204.121"}, timeout=10)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines(),
                         ["scripts/release/generate-changelog.sh", "20261204.121", "release-notes",
                          "v20261202.1", "v20261203.120"])


if __name__ == "__main__":
    unittest.main()
