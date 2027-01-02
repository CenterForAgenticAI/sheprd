"""Nix builds cover bundle inputs and approved contributor pull requests."""

import fnmatch
import itertools
from pathlib import Path
import re
import tomllib
import unittest

import test_ci_changes as changes
import test_ci_policy as policy


ROOT = Path(__file__).resolve().parents[3]
WORKFLOW = (ROOT / ".github/workflows/nix.yml").read_text()
SCOPE, BUILD = WORKFLOW.split("\n  scope:\n", 1)[1].split("\n  build:\n", 1)
JOBS = {"scope": SCOPE, "build": BUILD}


def eligible(**fields):
    context = policy.CiPolicy().context(**{"inputs.ref": "", "needs.scope.outputs.covered": "", **fields})
    return all(policy.condition_matches(job, context, JOBS) for job in JOBS)


class NixPush(changes.GitFixture):
    def test_only_one_matrix_for_a_lockfile_and_flake_update(self):
        self.assertIn("    needs: scope\n", JOBS["build"])
        self.assertIn("bash scripts/ci-changes.sh >> \"$GITHUB_OUTPUT\"", WORKFLOW)
        self.assertIn("covered: ${{ steps.changes.outputs.code }}", WORKFLOW)
        push = {"github.event_name": "push", "github.ref": "refs/heads/main",
                "github.actor": "penso", "github.triggering_actor": "penso"}
        self.commit_path("flake.nix")
        self.assertTrue(eligible(**push, **{"needs.scope.outputs.covered": self.outputs("push")["code"]}))
        self.commit_path("Cargo.lock")
        push["needs.scope.outputs.covered"] = self.outputs("push")["code"]
        self.assertFalse(eligible(**push))
        self.assertTrue(eligible(**push, **{"inputs.ref": self.git("rev-parse", "HEAD").strip()}))


class NixWorkflowTests(unittest.TestCase):
    def test_dependency_build_keeps_the_real_local_dependencies_of_external_crates(self):
        packages = tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]
        local = {p["name"]: p for p in packages if "source" not in p}
        pending = [p for p in packages if "source" in p]
        required = set()
        while pending:
            for dependency in pending.pop().get("dependencies", []):
                name = dependency.split()[0]
                if name in local and name not in required:
                    required.add(name)
                    pending.append(local[name])
        flake = (ROOT / "flake.nix").read_text()
        patches = re.search(r"patches = \[([^]]+)\];", flake)[1]
        self.assertEqual(set(re.findall(r'"([^"]+)"', patches)), required)
        self.assertIn('map (name: ./crates + "/${name}") patches', flake)
        self.assertIn('map (name: ./crates + "/${name}/Cargo.toml") stubs', flake)
        self.assertLess(flake.index("cargo clean --offline"), flake.index("tar -cf - target"))

    def test_only_hosted_linux_releases_transfer_trusted_dependencies(self):
        release = (ROOT / ".github/workflows/release.yml").read_text().split("\n  nix:\n")[1].split("\n  macos-build:")[0]
        for job in (release, BUILD):
            self.assertIn("actions: read", job)
            self.assertNotIn("secrets.", job)
        selection = BUILD.split("id: deps\n")[1].split("nix flake check")[0]
        self.assertIn("if: inputs.ref != '' && runner.os == 'Linux' && runner.environment == 'github-hosted'", selection)
        self.assertIn("nix eval --raw .#sheprd-deps.outPath", selection)
        self.assertIn('NIX_DEPS="$store" python3 scripts/release/release_cache.py', selection)
        self.assertEqual(selection.count("if: steps.deps.outputs.artifact != ''"), 2)
        self.assertIn("artifact-ids: ${{ steps.deps.outputs.artifact }}", selection)
        self.assertIn("run-id: ${{ steps.deps.outputs.run }}", selection)
        self.assertIn("digest-mismatch: error", selection)
        self.assertIn('test "$restored" = "$STORE"', selection)
        self.assertNotIn("continue-on-error", selection)
        export = BUILD.split("id: export\n")[1]
        self.assertIn("github.event_name == 'push' && github.ref == 'refs/heads/main' && github.run_attempt == 1", export)
        self.assertIn('nix-store --query --references "$STORE"', export)
        self.assertIn('nix-store --export "$STORE"', export)
        self.assertIn("if: steps.export.outcome == 'success'", export)

    def test_only_manual_releases_keep_sibling_builds_after_a_failure(self):
        expression = re.search(r"^      fail-fast: \$\{\{ (.+) \}\}$", BUILD, re.M)[1]
        for event, ref, expected in (
            ("pull_request", "", True),
            ("push", "", True),
            ("workflow_dispatch", "", True),
            ("push", "a" * 40, True),
            ("workflow_dispatch", "a" * 40, False),
        ):
            with self.subTest(event=event, ref=ref):
                context = {"github.event_name": event, "inputs.ref": ref}
                self.assertEqual(policy.evaluate_condition(expression, context), expected)

    def test_optimized_cli_feature_gates_match_default_builds(self):
        manifest = tomllib.loads((ROOT / "crates/sheprd-gpui/Cargo.toml").read_text())
        suite = ROOT / "crates/sheprd-gpui/tests/cli.rs"
        script = (ROOT / ".cargo/test-built-cli.sh").read_text()
        gates = set()
        for source in [suite, *suite.with_suffix("").rglob("*.rs")]:
            gates.update(re.findall(r'feature\s*=\s*"([^"]+)"', source.read_text()))
        enabled = set(re.findall(r"""--cfg 'feature="([^"]+)"'""", script))
        self.assertEqual(enabled, gates.intersection(manifest["features"]["default"]))
        self.assertIn('"$suite" --list', script)
        self.assertIn("moonframes_agent_servers_are_reached_through_this_executable", script)
        self.assertIn("native_test_flag_is_rejected_in_normal_builds", script)

    def test_cli_suite_targets_the_built_executable_without_rebuilding_it(self):
        flake = (ROOT / "flake.nix").read_text()
        phase = flake.split("checkPhase = ''", 1)[1].split("'';", 1)[0]
        self.assertIn("./.cargo/test-built-cli.sh", flake)
        self.assertIn('bash .cargo/test-built-cli.sh "$(rustc --print host-tuple)"', phase)
        script = (ROOT / ".cargo/test-built-cli.sh").read_text()
        self.assertIn('CARGO_BIN_EXE_sheprd="$release/sheprd"', script)
        self.assertIn('rustc --edition=2024 --test --target "$target" crates/sheprd-gpui/tests/cli.rs', script)
        self.assertNotRegex(phase + script, r"\bcargo\s+(?:test|build)\b")

    @staticmethod
    def patterns(event):
        section = re.search(rf"^  {event}:\n((?:    .*\n)+)", WORKFLOW, re.M)[1]
        return re.findall(r"^      - (.+)$", section, re.M)

    def test_bundle_input_changes_trigger_main_builds(self):
        inputs = [
            "flake.nix", "flake.lock", "Cargo.lock", "rust-toolchain.toml",
            "LICENSE", "NOTICE", "crates/sheprd-gpui/SOUND-NOTICE.md",
            "scripts/release/herdr-core.json",
            ".github/workflows/nix.yml",
        ]
        for directory in ("assets/macos", "assets/icons", "macos/sheprd-nearby"):
            inputs.extend(path.relative_to(ROOT).as_posix() for path in (ROOT / directory).rglob("*")
                          if path.is_file())
        patterns = self.patterns("push")
        for path in inputs:
            with self.subTest(path=path):
                self.assertTrue(any(fnmatch.fnmatchcase(path, pattern) for pattern in patterns))

    def test_pull_requests_build_only_for_the_flake_and_toolchain(self):
        # Three cold flake builds are too slow for every lockfile bump; main
        # and every release build the rest.
        self.assertEqual(self.patterns("pull_request"),
                         ["flake.nix", "flake.lock", "rust-toolchain.toml", ".github/workflows/nix.yml"])

    def test_contributor_pull_requests_run_in_the_upstream_repository(self):
        for repository, actor in itertools.product(
                ("sheprd-labs/sheprd", "penso/herdr-gpui", "other/sheprd"),
                ("contributor", "penso")):
            context = {
                "github.repository": repository,
                "github.triggering_actor": actor,
            }
            self.assertEqual(eligible(**context), repository != "other/sheprd")

    def test_non_pr_builds_keep_the_owner_main_boundary(self):
        for event, ref, actor, triggering_actor in itertools.product(
                ("push", "workflow_dispatch", "pull_request_target", "workflow_run"),
                ("refs/heads/main", f"refs/heads/release/{'a' * 40}", "refs/heads/topic"),
                ("penso", "contributor"), ("penso", "contributor")):
            context = {
                "github.event_name": event, "github.ref": ref,
                "github.actor": actor, "github.triggering_actor": triggering_actor,
            }
            expected = (event in ("push", "workflow_dispatch")
                        and (ref == "refs/heads/main" or ref.startswith("refs/heads/release/"))
                        and actor == triggering_actor == "penso")
            self.assertEqual(eligible(**context), expected)

    def test_pr_builds_have_no_persisted_credentials_or_secrets(self):
        self.assertIn("\npermissions: {}\n", WORKFLOW)
        self.assertIn("\n      contents: read\n", JOBS["build"])
        self.assertIn("persist-credentials: false", JOBS["build"])
        for forbidden in ("secrets.", "secrets[", "secrets:", "environment:", "id-token:"):
            self.assertNotIn(forbidden, JOBS["build"])

    def test_flake_fileset_includes_embedded_linux_guest_agent_files(self):
        seed = (ROOT / "crates/sheprd-machine-host/src/install/seed.rs").read_text()
        flake = (ROOT / "flake.nix").read_text()
        embedded = re.findall(r'include_(?:bytes|str)!\("[^"]*(linux/sheprd-machine-agent/[^"]+)"\)', seed)
        self.assertTrue(embedded)
        tools = (ROOT / "crates/sheprd-machine-host/src/backend/firecracker/tools.rs").read_text()
        sandbox = re.findall(r'agent_file!\("([^"]+)"\)', tools)
        self.assertIn("sandbox/init", sandbox)
        embedded += [f"linux/sheprd-machine-agent/{path}" for path in sandbox]
        for path in embedded:
            with self.subTest(path=path):
                self.assertRegex(flake, rf"(?m)^\s*\./{re.escape(path)}$")

    def test_sandbox_resolver_uses_the_separate_glibc_getent_output(self):
        flake = (ROOT / "flake.nix").read_text()
        self.assertIn('SHEPRD_SANDBOX_HOST_GETENT = "${pkgs.glibc.getent}/bin/getent";', flake)
        self.assertIn('"$SHEPRD_SANDBOX_HOST_GETENT" --version', flake)

    def test_flake_fileset_includes_the_release_files_it_installs(self):
        flake = (ROOT / "flake.nix").read_text()
        installed = set(re.findall(r"(?<!\./)\bscripts/release/[\w.-]+", flake))
        self.assertIn("scripts/release/org.sheprd.SheprdVM.desktop", installed)
        for path in sorted(installed):
            with self.subTest(path=path):
                self.assertRegex(flake, rf"(?m)^\s*\./{re.escape(path)}$")

    def test_flake_output_hashes_match_cargo_lock_git_dependencies(self):
        lock = tomllib.loads((ROOT / "Cargo.lock").read_text())
        git_packages = {}
        for package in lock["package"]:
            source = package.get("source", "")
            if source.startswith("git+"):
                git_packages[f"{package['name']}-{package['version']}"] = source
        self.assertTrue(git_packages)
        moonframe = next(
            package for package in lock["package"] if package["name"] == "moonframe"
        )
        moonkit = next(
            package for package in lock["package"] if package["name"] == "moonkit-luau"
        )
        flake = (ROOT / "flake.nix").read_text()
        hash_rev = re.search(r'moonframeHashRev\s*=\s*"([0-9a-f]{40})";', flake)
        self.assertIsNotNone(hash_rev, "flake.nix must record moonframeHashRev for moonframeHash")
        self.assertEqual(
            hash_rev[1],
            moonframe["source"].rsplit("#", 1)[1],
            "flake.nix moonframeHash/moonframeHashRev is out of date with Cargo.lock",
        )
        moonkit_rev = re.search(r'moonkitHashRev\s*=\s*"([0-9a-f]{40})";', flake)
        self.assertIsNotNone(moonkit_rev, "flake.nix must record moonkitHashRev for moonkitHash")
        self.assertEqual(
            moonkit_rev[1],
            moonkit["source"].rsplit("#", 1)[1],
            "flake.nix moonkitHash/moonkitHashRev is out of date with Cargo.lock",
        )
        raw_keys = re.findall(r'outputHashes\."([^"]+)"\s*=', flake)
        self.assertTrue(raw_keys)
        resolved = [
            key.replace("${moonframePackage.version}", moonframe["version"]).replace(
                "${moonkitPackage.version}", moonkit["version"]
            )
            for key in raw_keys
        ]
        for key in resolved:
            self.assertIn(
                key,
                git_packages,
                f"flake.nix outputHashes entry {key!r} has no matching git dependency in Cargo.lock",
            )
        covered_revs = {git_packages[key].rsplit("#", 1)[1] for key in resolved}
        required_revs = {source.rsplit("#", 1)[1] for source in git_packages.values()}
        self.assertEqual(
            covered_revs,
            required_revs,
            "flake.nix outputHashes must cover every distinct git revision in Cargo.lock",
        )
