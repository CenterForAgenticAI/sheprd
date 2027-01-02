"""Only successful owner releases supply reusable compiler outputs."""

import importlib.util
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
SPEC = importlib.util.spec_from_file_location("release_cache", ROOT / "scripts/release/release_cache.py")
cache = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(cache)
RELEASE = (ROOT / ".github/workflows/release.yml").read_text()
ACTION = (ROOT / ".github/actions/release-cache/action.yml").read_text()
SECTIONS = re.split(r"^  ([a-z-]+):\n", RELEASE.split("\njobs:\n", 1)[1], flags=re.M)
JOBS = dict(zip(SECTIONS[1::2], SECTIONS[2::2]))


class ReleaseCache(unittest.TestCase):
    def setUp(self):
        self.run_data = {
            "id": 11, "event": "push", "head_branch": "main", "head_sha": "a" * 40,
            "path": ".github/workflows/release.yml", "status": "completed",
            "conclusion": "success", "run_attempt": 1,
            "actor": {"login": "penso"}, "triggering_actor": {"login": "penso"},
            "repository": {"full_name": "sheprd-labs/sheprd"},
            "head_repository": {"full_name": "sheprd-labs/sheprd"},
        }
        self.artifact = {
            "id": 77, "name": "compiler-cache", "expired": False,
            "size_in_bytes": 500, "digest": "sha256:" + "b" * 64,
            "workflow_run": {"id": 11, "head_sha": "a" * 40},
        }

    def test_rejects_every_untrusted_source(self):
        self.assertTrue(cache.trusted(self.run_data))
        for field, value in (
            ("id", "11"), ("event", "pull_request"), ("event", "workflow_dispatch"),
            ("head_branch", "release/a"), ("head_sha", "bad"), ("run_attempt", 2),
            ("status", "in_progress"), ("conclusion", "failure"), ("conclusion", "cancelled"),
            ("path", ".github/workflows/ci.yml"), ("actor", {"login": "other"}),
            ("triggering_actor", {"login": "other"}), ("repository", {"full_name": "fork/sheprd"}),
            ("head_repository", {"full_name": "fork/sheprd"}),
        ):
            with self.subTest(field=field, value=value):
                self.assertFalse(cache.trusted({**self.run_data, field: value}))

    def test_artifact_must_be_unique_authenticated_and_from_that_run(self):
        def select(*entries):
            return cache.artifact_id(entries, "compiler-cache", self.run_data)

        self.assertEqual(select(self.artifact), 77)
        self.assertIsNone(select())
        self.assertIsNone(select(self.artifact, self.artifact))
        for field, value in (
            ("id", -1), ("name", "other-target"), ("expired", True), ("size_in_bytes", 0),
            ("size_in_bytes", 4 * 1024**3), ("digest", "sha256:"), ("digest", ""),
            ("workflow_run", {"id": 12, "head_sha": "a" * 40}),
            ("workflow_run", {"id": 11, "head_sha": "c" * 40}),
        ):
            with self.subTest(field=field, value=value):
                self.assertIsNone(select({**self.artifact, field: value}))

    def test_cache_is_partitioned_by_build_inputs_but_survives_a_new_version(self):
        env = {"ImageOS": "macos15", "ImageVersion": "123", "RUNNER_ARCH": "ARM64",
               "HERDR_RELEASE_VERSION": "20261231.618", "MACOSX_DEPLOYMENT_TARGET": "14.2"}
        target = "aarch64-apple-darwin"
        name = cache.cache_name(target, env, "rust", "sccache")
        self.assertTrue(name.startswith("release-sccache-v1-aarch64-apple-darwin-"))
        self.assertEqual(name, cache.cache_name(target, {**env, "HERDR_RELEASE_VERSION": "20270101.1000"},
                                                "rust", "sccache"))
        self.assertIsNone(cache.cache_name(target, {}, "rust", "sccache"))
        self.assertNotEqual(name, cache.cache_name("x86_64-apple-darwin", env, "rust", "sccache"))
        self.assertNotEqual(name, cache.cache_name(target, env, "new rust", "sccache"))
        self.assertNotEqual(name, cache.cache_name(target, env, "rust", "new sccache"))
        for key in ("ImageOS", "ImageVersion", "RUNNER_ARCH", "MACOSX_DEPLOYMENT_TARGET",
                    "HERDR_UPDATE_PUBLIC_KEY", "HERDR_WINDOWS_SIGNER", "RUSTFLAGS"):
            with self.subTest(key=key):
                self.assertNotEqual(name, cache.cache_name(target, {**env, key: "other"}, "rust", "sccache"))

    def test_nix_cache_accepts_only_the_exact_dependency_output(self):
        key = "djpvw0y3vqylb96vjd3py0wjyld22ylx"
        store = f"/nix/store/{key}-sheprd-dependencies"
        self.assertEqual(cache.nix_cache_name(store), f"release-nix-v1-{key}")
        self.assertNotEqual(cache.nix_cache_name(store), cache.nix_cache_name(store.replace(key, "1" * 32)))
        for path in (store + ".drv", store + "\nrun=1", store.replace(key, "z" * 31),
                     store.replace("-dependencies", ""), store.replace("/nix/", "/tmp/")):
            with self.subTest(path=path), self.assertRaises(ValueError):
                cache.nix_cache_name(path)

    def test_missing_gh_builds_cold_without_selecting_an_artifact(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "outputs"
            key = "djpvw0y3vqylb96vjd3py0wjyld22ylx"
            result = subprocess.run(
                [sys.executable, cache.__file__], check=True, capture_output=True, text=True,
                env={"PATH": directory, "GITHUB_OUTPUT": str(output), "GITHUB_SHA": "a" * 40,
                     "NIX_DEPS": f"/nix/store/{key}-sheprd-dependencies"},
            )
            self.assertIn("Building cold", result.stdout)
            self.assertEqual(output.read_text(), f"name=release-nix-v1-{key}\n")

    def test_compiler_only_in_unprivileged_release_builds(self):
        expected = {"macos-build", "linux", "linux-host", "windows"}
        for name, job in JOBS.items():
            with self.subTest(job=name):
                enabled = name in expected
                self.assertEqual(job.count("uses: ./.github/actions/release-cache"), 2 if enabled else 0)
                self.assertEqual("RUSTC_WRAPPER: sccache" in job, enabled)
                self.assertEqual("RUSTFLAGS: --cfg sheprd_linked_release" in job, enabled)
                if enabled:
                    self.assertIn("actions: read", job)
                    self.assertNotIn("environment:", job)
                    self.assertNotIn("secrets.", job)
                    self.assertIn("SCCACHE_CACHE_SIZE: 2G", job)
                    first = job.index("build-host.sh" if name == "linux-host" else "cargo build")
                    self.assertLess(job.index("mode: restore"), first)
                    self.assertLess(first, job.index("mode: save"))

    def test_shared_mac_bypasses_the_pr_daemon_and_bucket(self):
        job = JOBS["macos-build"]
        setup = job.split("mode: restore", 1)[0]
        self.assertIn("clean: true", setup)
        self.assertIn('mktemp -d "$RUNNER_TEMP/cache.XXXXXXXX"', setup)
        self.assertIn('echo "SCCACHE_SERVER_UDS=$cache/server.sock"', setup)
        self.assertIn('echo "SCCACHE_CONF=$cache/config.toml"', setup)
        self.assertIn('echo "SCCACHE_BUCKET="', setup)
        self.assertIn('echo "ImageOS=shared-macos-$os"', setup)
        self.assertIn('echo "ImageVersion=$xcode-$sdk"', setup)

    def test_download_is_pinned_and_never_uses_a_branch_cache(self):
        self.assertIn("run-id: ${{ steps.source.outputs.run }}", ACTION)
        self.assertIn("artifact-ids: ${{ steps.source.outputs.artifact }}", ACTION)
        self.assertIn("digest-mismatch: error", ACTION)
        self.assertIn("github.event_name == 'push' && github.ref == 'refs/heads/main'", ACTION)
        self.assertIn("github.run_attempt == 1", ACTION)
        self.assertIn("retention-days: 2", ACTION)
        self.assertNotIn("actions/cache", ACTION)
        self.assertNotIn("restore-keys", ACTION)
        self.assertNotIn("continue-on-error", ACTION.split("inputs.mode == 'save'")[0])
        self.assertEqual(ACTION.count("path: ${{ env.SCCACHE_DIR }}"), 2)
