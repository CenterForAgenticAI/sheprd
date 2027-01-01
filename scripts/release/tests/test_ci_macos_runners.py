"""Which macOS legs each run gets, and whether our own Macs run them.

Members' code (main, and pull requests from branches of
this repository opened by its owner, members, or collaborators) runs on the
self-hosted Macs CI_MACOS_RUNNER names; a fork's or a bot's pull request
never does. These evaluate the workflow's own expressions with
GitHub's semantics, where `a && b || c` yields a value rather than a boolean.
"""

import ast
import json
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[3]
WORKFLOW = (ROOT / ".github/workflows/ci.yml").read_text()
SECTIONS = re.split(r"^  ([a-z0-9-]+):\n", WORKFLOW.split("\njobs:\n", 1)[1], flags=re.M)
JOBS = dict(zip(SECTIONS[1::2], SECTIONS[2::2]))
LABELS = '["self-hosted", "macOS", "ARM64", "tart"]'
LINUX_LABELS = '["self-hosted", "Linux", "ARM64"]'
X86_LABELS = '["self-hosted", "Linux", "X64", "mf-linux"]'
PR_LABELS = '["self-hosted", "Linux"]'
HOSTED = "macos-15"


def evaluate(text, context):
    """A GitHub expression, `${{ ... }}`, over `context`. Only the subset the
    workflow uses is understood; anything else fails the test."""
    body = re.fullmatch(r"\$\{\{ (.+) \}\}", text)[1]
    body = body.replace("&&", " and ").replace("||", " or ").replace("!=", " != ")

    def value(node):
        if isinstance(node, ast.Constant) and isinstance(node.value, str):
            return node.value
        if isinstance(node, ast.Attribute):
            return context.get(ast.unparse(node), "")
        if isinstance(node, ast.BoolOp):
            result = None
            for operand in node.values:
                result = value(operand)
                if isinstance(node.op, ast.And) and not result:
                    return result
                if isinstance(node.op, ast.Or) and result:
                    return result
            return result
        if isinstance(node, ast.Compare) and len(node.ops) == 1:
            left, right = value(node.left), value(node.comparators[0])
            if isinstance(node.ops[0], ast.Eq):
                return left == right
            if isinstance(node.ops[0], ast.NotEq):
                return left != right
        if (isinstance(node, ast.Call) and isinstance(node.func, ast.Name)
                and node.func.id == "contains" and len(node.args) == 2):
            return value(node.args[1]) in value(node.args[0])
        if (isinstance(node, ast.Call) and isinstance(node.func, ast.Name)
                and node.func.id in ("fromJSON", "toJSON") and len(node.args) == 1):
            argument = value(node.args[0])
            return json.loads(argument) if node.func.id == "fromJSON" else json.dumps(argument)
        raise AssertionError(f"Unsupported CI expression: {ast.dump(node)}")

    return value(ast.parse(body, mode="eval").body)


def context(event, fork=False, association="OWNER", full="true", every="false", labels=LABELS, linux=LINUX_LABELS,
            x86=X86_LABELS, pr=""):
    return {
        "github.event_name": event,
        "github.repository": "sheprd-labs/sheprd",
        "github.event.pull_request.head.repo.full_name":
            ("contributor/sheprd" if fork else "sheprd-labs/sheprd") if event == "pull_request" else "",
        "github.event.pull_request.author_association": association if event == "pull_request" else "",
        "needs.commits.outputs.full": full,
        "needs.commits.outputs.every_leg": every if event == "pull_request" else "true",
        "vars.CI_MACOS_RUNNER": labels,
        "vars.CI_LINUX_ARM_RUNNER": linux,
        "vars.CI_LINUX_RUNNER": x86,
        "vars.CI_LINUX_PR_RUNNER": pr,
    }


def runs_on(job, values, runner=HOSTED):
    text = re.search(r"^    runs-on: (.+)$", JOBS[job], re.M)[1]
    if not text.startswith("${{"):
        return text
    return evaluate(text, {**values, "matrix.runner": runner})


def legs(values, runner):
    """The feature sets the checks job runs on `runner`."""
    text = re.search(r"^        exclude: (.+)$", JOBS["checks"], re.M)[1]
    excluded = evaluate(text, values)
    return sorted(features for features in ("default", "all")
                  if not any(rule.get("runner") == runner and rule.get("features", features) == features
                             for rule in excluded))


def macos_legs(values):
    return legs(values, HOSTED)


class MacosRunners(unittest.TestCase):
    def test_release_builds_use_the_same_macs_as_trusted_pull_requests(self):
        release = (ROOT / ".github/workflows/release.yml").read_text()
        sections = re.split(r"^  ([a-z-]+):\n", release.split("\njobs:\n", 1)[1], flags=re.M)
        jobs = dict(zip(sections[1::2], sections[2::2]))
        build = jobs["macos-build"]
        expr = re.search(r"^    runs-on: (.+)$", build, re.M)[1]
        for labels in (LABELS, '["self-hosted","macOS","ARM64","mbp"]', ""):
            expected = runs_on("build-macos", context("pull_request", labels=labels))
            for event in ("push", "workflow_dispatch"):
                with self.subTest(event=event, labels=labels):
                    self.assertEqual(evaluate(expr, context(event, labels=labels)), expected)
        self.assertIn("    needs: validate\n", build)
        self.assertIn("          clean: true\n", build)
        self.assertNotIn("secrets.", build)
        self.assertIn("    environment: release\n", jobs["sign"])
        self.assertIn("    runs-on: macos-15\n", jobs["sign"])

    def test_nix_uses_the_same_member_boundary_as_ci(self):
        nix = (ROOT / ".github/workflows/nix.yml").read_text().split("\n  build:\n", 1)[1]
        expr = re.search(r"^    runs-on: (.+)$", nix, re.M)[1]
        for values in (context("push"), context("workflow_dispatch"), context("push", labels=""),
                       context("pull_request"), context("pull_request", association="MEMBER"),
                       context("pull_request", association="COLLABORATOR"),
                       context("pull_request", fork=True), context("pull_request", association="NONE"),
                       context("pull_request", association="CONTRIBUTOR")):
            for runner in (HOSTED, "ubuntu-24.04", "ubuntu-24.04-arm"):
                with self.subTest(event=values, runner=runner):
                    expected = runs_on("build-macos", values) if runner == HOSTED else runner
                    self.assertEqual(evaluate(expr, {**values, "matrix.runner": runner}), expected)
        self.assertIn("if: runner.environment == 'github-hosted'", nix)
        self.assertIn("run: bash scripts/ci-clean-self-hosted.sh", nix)
        self.assertIn("if [[ ! -x /nix/var/nix/profiles/default/bin/nix ]]", nix)
        self.assertLess(nix.index("shasum -a 256 -c -"), nix.index("sh install-nix --daemon"))

    def test_members_code_runs_on_our_macs(self):
        runs = [context(event) for event in ("push", "workflow_dispatch")]
        runs += [context("pull_request", association=association)
                 for association in ("OWNER", "MEMBER", "COLLABORATOR")]
        for values in runs:
            with self.subTest(values=values):
                self.assertEqual(runs_on("checks", values), json.loads(LABELS))
                self.assertEqual(runs_on("build-macos", values), json.loads(LABELS))

    def test_forks_and_bots_stay_hosted(self):
        # Dependabot's and other apps' branches live here, but their authors
        # are no members: "NONE" or "CONTRIBUTOR".
        for values in (context("pull_request", fork=True),
                       context("pull_request", fork=True, association="MEMBER"),
                       context("pull_request", association="NONE"),
                       context("pull_request", association="CONTRIBUTOR"),
                       context("pull_request", association="FIRST_TIME_CONTRIBUTOR")):
            with self.subTest(values=values):
                self.assertEqual(runs_on("checks", values), HOSTED)
                self.assertEqual(runs_on("build-macos", values), HOSTED)

    def test_only_trusted_android_builds_use_tart(self):
        workflow = (ROOT / ".github/workflows/android.yml").read_text()
        check, rest = workflow.split("\n  device:\n", 1)
        expression = re.search(r"^    runs-on: (.+)$", check, re.M)[1]
        for values in (context("push"), context("workflow_dispatch"), context("pull_request"),
                       context("pull_request", association="MEMBER"),
                       context("pull_request", association="COLLABORATOR")):
            self.assertEqual(evaluate(expression, values), json.loads(LABELS))
        for values in (context("push", labels=""), context("pull_request", fork=True),
                       context("pull_request", association="NONE"),
                       context("pull_request", association="CONTRIBUTOR")):
            self.assertEqual(evaluate(expression, values), "ubuntu-24.04")
        self.assertIn("clean: ${{ runner.environment != 'self-hosted' }}", check)
        self.assertIn("run: bash scripts/ci-clean-self-hosted.sh", check)
        self.assertIn("cache-disabled: ${{ runner.environment == 'self-hosted' }}", check)
        # Before the first step that runs Python.
        self.assertIn('echo /opt/homebrew/bin >> "$GITHUB_PATH"', check.split("python3 - <<", 1)[0])
        gradle_calls = re.findall(r"^\s+python3 -I tools/gradle_ci\.py .+$", check, re.M)
        self.assertEqual(len(gradle_calls), 3)
        self.assertNotIn("./gradlew", check)
        for call in gradle_calls:
            self.assertIn('"${gradle_args[@]}"', call)
        for runner in re.findall(r"^    runs-on: (.+)$", rest, re.M):
            self.assertEqual(runner, "ubuntu-24.04")
        device = rest.split("\n  publish:\n", 1)[0]
        self.assertIn("needs: check", device)
        self.assertIn("name: android-emulator-apks", check)
        self.assertIn("name: android-emulator-apks", device)
        self.assertNotIn("gradle", device)
        self.assertIn("needs: [check, device]", rest)

    def test_the_relay_agent_builds_follow_the_checks(self):
        values = context("pull_request")
        self.assertEqual(runs_on("relay-agent", values), json.loads(LABELS))
        self.assertEqual(runs_on("relay-agent", values, "ubuntu-24.04-arm"), json.loads(LINUX_LABELS))
        self.assertEqual(runs_on("relay-agent", values, "ubuntu-24.04"), json.loads(X86_LABELS))
        self.assertEqual(runs_on("relay-agent", context("pull_request", fork=True)), HOSTED)
        self.assertIn("run: bash scripts/ci-clean-self-hosted.sh", JOBS["relay-agent"])

    def test_an_unset_variable_keeps_every_run_hosted(self):
        for event in ("pull_request", "push"):
            with self.subTest(event=event):
                values = context(event, labels="")
                self.assertEqual(runs_on("checks", values), HOSTED)
                self.assertEqual(runs_on("build-macos", values), HOSTED)

    def test_arm64_linux_follows_the_same_rule(self):
        self.assertEqual(runs_on("checks", context("pull_request"), "ubuntu-24.04-arm"),
                         json.loads(LINUX_LABELS))
        self.assertEqual(runs_on("checks", context("push"), "ubuntu-24.04-arm"), json.loads(LINUX_LABELS))
        for values in (context("pull_request", fork=True), context("pull_request", association="NONE"),
                       context("push", linux="")):
            with self.subTest(values=values):
                self.assertEqual(runs_on("checks", values, "ubuntu-24.04-arm"), "ubuntu-24.04-arm")
        # The variables are kept apart: one never sends the other's leg away.
        self.assertEqual(runs_on("checks", context("push", labels=""), "ubuntu-24.04-arm"),
                         json.loads(LINUX_LABELS))
        self.assertEqual(runs_on("checks", context("push", linux="")), json.loads(LABELS))

    def test_pull_requests_may_use_either_linux_architecture(self):
        arm = "ubuntu-24.04-arm"
        self.assertEqual(runs_on("checks", context("pull_request", pr=PR_LABELS), arm), json.loads(PR_LABELS))
        self.assertEqual(runs_on("checks", context("pull_request", pr=PR_LABELS, linux=""), arm),
                         json.loads(PR_LABELS))
        # Main's legs, and the agent builds, each cover their own architecture.
        self.assertEqual(runs_on("checks", context("push", pr=PR_LABELS), arm), json.loads(LINUX_LABELS))
        self.assertEqual(runs_on("checks", context("push", pr=PR_LABELS), "ubuntu-24.04"), json.loads(X86_LABELS))
        self.assertEqual(runs_on("relay-agent", context("pull_request", pr=PR_LABELS), arm),
                         json.loads(LINUX_LABELS))
        self.assertEqual(runs_on("checks", context("pull_request", pr=PR_LABELS)), json.loads(LABELS))
        for values in (context("pull_request", fork=True, pr=PR_LABELS),
                       context("pull_request", association="NONE", pr=PR_LABELS)):
            with self.subTest(values=values):
                self.assertEqual(runs_on("checks", values, arm), arm)

    def test_lightweight_jobs_stay_on_hosted_ubuntu(self):
        # Short metadata and gate jobs stay on GitHub-hosted Ubuntu so they
        # never queue behind 14-minute Rust builds on the small self-hosted pool.
        for job in ("zizmor", "commits", "source-checks", "website", "checks-passed"):
            with self.subTest(job=job):
                for values in (context("pull_request"), context("push"),
                               context("pull_request", fork=True),
                               context("pull_request", association="NONE"),
                               context("push", linux="")):
                    self.assertEqual(runs_on(job, values), "ubuntu-24.04")
                self.assertNotIn("ci-clean-self-hosted.sh", JOBS[job])

    def test_x86_linux_follows_the_same_rule(self):
        self.assertEqual(runs_on("checks", context("push"), "ubuntu-24.04"), json.loads(X86_LABELS))
        for values in (context("pull_request", fork=True), context("pull_request", association="NONE"),
                       context("push", x86="")):
            with self.subTest(values=values):
                self.assertEqual(runs_on("checks", values, "ubuntu-24.04"), "ubuntu-24.04")
                self.assertEqual(runs_on("relay-agent", values, "ubuntu-24.04"), "ubuntu-24.04")
        # Each variable moves only its own legs.
        self.assertEqual(runs_on("checks", context("push", x86=""), "ubuntu-24.04-arm"),
                         json.loads(LINUX_LABELS))
        self.assertEqual(runs_on("checks", context("push", linux=""), "ubuntu-24.04"), json.loads(X86_LABELS))
        self.assertEqual(runs_on("checks", context("push", x86="")), json.loads(LABELS))

    def test_every_pull_request_checks_macos(self):
        self.assertEqual(macos_legs(context("pull_request", full="false")), ["default"])
        self.assertEqual(macos_legs(context("pull_request", fork=True, full="false")), ["default"])
        # Every platform leaves the all-features leg to main;
        # the full-ci label adds it on our Macs, never on a fork's
        # hosted run, which shares the account's few hosted macOS runners.
        self.assertEqual(macos_legs(context("pull_request")), ["default"])
        self.assertEqual(macos_legs(context("pull_request", every="true")), ["all", "default"])
        self.assertEqual(macos_legs(context("pull_request", fork=True, every="true")), ["default"])
        self.assertEqual(macos_legs(context("push")), ["all", "default"])

    def test_members_check_linux_once_and_others_on_x86_64(self):
        # A members' pull request runs one pair of Linux legs, on our own
        # machines; main runs a pair for each architecture.
        for full in ("false", "true"):
            values = context("pull_request", full=full)
            self.assertEqual(legs(values, "ubuntu-24.04-arm"), ["all", "default"])
            self.assertEqual(legs(values, "ubuntu-24.04"), [])
        # Anyone else's runs x86_64, adding ARM64 only with every platform.
        for values in (context("pull_request", fork=True, full="false"),
                       context("pull_request", association="NONE", full="false")):
            self.assertEqual(legs(values, "ubuntu-24.04"), ["all", "default"])
            self.assertEqual(legs(values, "ubuntu-24.04-arm"), [])
        self.assertEqual(legs(context("pull_request", fork=True), "ubuntu-24.04-arm"), ["all", "default"])
        for runner in ("ubuntu-24.04", "ubuntu-24.04-arm"):
            self.assertEqual(legs(context("push"), runner), ["all", "default"])

    def test_auxiliary_macos_workflows_use_tart_for_trusted_members_only(self):
        # Updater: main, dispatch, and member PRs use our Macs for macos-15;
        # Ubuntu stays hosted, and forks/bots/unset stay hosted.
        updater = (ROOT / ".github/workflows/updater.yml").read_text()
        updater_expr = re.search(r"^    runs-on: (.+)$", updater, re.M)[1]
        for values in (context("push"), context("workflow_dispatch"), context("pull_request"),
                       context("pull_request", association="MEMBER"),
                       context("pull_request", association="COLLABORATOR")):
            self.assertEqual(evaluate(updater_expr, {**values, "matrix.os": HOSTED}), json.loads(LABELS))
            self.assertEqual(evaluate(updater_expr, {**values, "matrix.os": "ubuntu-latest"}), "ubuntu-latest")
        for values in (context("push", labels=""), context("pull_request", fork=True),
                       context("pull_request", fork=True, association="MEMBER"),
                       context("pull_request", association="NONE"),
                       context("pull_request", association="CONTRIBUTOR")):
            self.assertEqual(evaluate(updater_expr, {**values, "matrix.os": HOSTED}), HOSTED)
        self.assertIn("clean: ${{ runner.environment != 'self-hosted' }}", updater)
        self.assertIn("run: bash scripts/ci-clean-self-hosted.sh", updater)

        # Relay distribution (`swift`) and VM Menu Bar (`build`): only member
        # PRs use our Macs; release pushes/dispatches, forks, bots, and unset
        # stay on ephemeral hosted macos-15.
        for filename, job_name in (("relay-release.yml", "swift"), ("vm-menubar.yml", "build")):
            with self.subTest(workflow=filename, job=job_name):
                wf = (ROOT / ".github/workflows" / filename).read_text()
                wf_sections = re.split(r"^  ([a-z0-9-]+):\n", wf.split("\njobs:\n", 1)[1], flags=re.M)
                wf_jobs = dict(zip(wf_sections[1::2], wf_sections[2::2]))
                job = wf_jobs[job_name]
                expr = re.search(r"^    runs-on: (.+)$", job, re.M)[1]
                for association in ("OWNER", "MEMBER", "COLLABORATOR"):
                    self.assertEqual(evaluate(expr, context("pull_request", association=association)),
                                     json.loads(LABELS))
                for values in (context("push"), context("workflow_dispatch"),
                               context("pull_request", labels=""),
                               context("pull_request", fork=True),
                               context("pull_request", fork=True, association="MEMBER"),
                               context("pull_request", association="NONE"),
                               context("pull_request", association="CONTRIBUTOR")):
                    self.assertEqual(evaluate(expr, values), HOSTED)
                self.assertIn("clean: ${{ runner.environment != 'self-hosted' }}", job)
                self.assertIn("run: bash scripts/ci-clean-self-hosted.sh", job)
        relay = (ROOT / ".github/workflows/relay-release.yml").read_text()
        self.assertIn("cancel-in-progress: ${{ github.event_name == 'pull_request' }}", relay)
        vm_menubar = (ROOT / ".github/workflows/vm-menubar.yml").read_text()
        self.assertIn("if: runner.environment != 'self-hosted'\n        with:\n          key: vm-menubar-", vm_menubar)


if __name__ == "__main__":
    unittest.main()
