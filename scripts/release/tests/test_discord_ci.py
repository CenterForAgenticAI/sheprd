"""Tests for .github/workflows/discord-ci.yml without GitHub or Discord calls."""

import contextlib
import io
import json
import os
from pathlib import Path
import re
import textwrap
import unittest
from unittest import mock
from urllib import error as urlerror

ROOT = Path(__file__).resolve().parents[3]
WORKFLOW = ROOT / ".github/workflows/discord-ci.yml"
WORKFLOW_TEXT = WORKFLOW.read_text(encoding="utf-8")
SCRIPT = textwrap.dedent(
    WORKFLOW_TEXT.split("          python3 - <<'PY'\n", 1)[1].rsplit("\n          PY", 1)[0]
)
WEBHOOK = "https://discord.com/api/webhooks/1234567890/secret-token-value"


def make_run(run_id=101, **overrides):
    base = {
        "id": run_id,
        "name": "CI",
        "run_number": 42,
        "run_attempt": 1,
        "event": "push",
        "status": "completed",
        "conclusion": "success",
        "head_branch": "main",
        "head_sha": "abcdef1234567890abcdef1234567890abcdef12",
        "head_commit": {"message": "feat: add discord alerts\n\ndetailed body"},
        "display_title": "feat: add discord alerts",
        "actor": {"login": "penso"},
        "triggering_actor": {"login": "penso"},
        "run_started_at": "2027-01-01T10:00:00Z",
        "updated_at": "2027-01-01T10:04:05Z",
        "html_url": f"https://github.com/sheprd-labs/sheprd/actions/runs/{run_id}",
    }
    base.update(overrides)
    return base


def make_job(job_id=500, name="Format, lint, and test (ubuntu-24.04)", conclusion="success", steps=None):
    return {
        "id": job_id,
        "name": name,
        "conclusion": conclusion,
        "html_url": f"https://github.com/sheprd-labs/sheprd/actions/runs/101/job/{job_id}",
        "steps": [] if steps is None else steps,
    }


class FakeResponse:
    def __init__(self, status=204):
        self.status = status

    def __enter__(self):
        return self

    def __exit__(self, *_):
        return False


class DiscordCiWorkflowTest(unittest.TestCase):
    def execute(
        self,
        *,
        run=None,
        runs_list=None,
        jobs=None,
        webhook=WEBHOOK,
        event_name="workflow_run",
        run_id="101",
        urlopen_side_effect=None,
    ):
        posted = []
        api_paths = []
        run_obj = make_run() if run is None else run
        job_list = [make_job()] if jobs is None else jobs

        def fake_gh(command, text):
            self.assertTrue(text)
            self.assertEqual(command[:2], ["gh", "api"])
            path = command[2].removeprefix("repos/sheprd-labs/sheprd/")
            api_paths.append(path)
            if path.startswith("actions/workflows/ci.yml/runs?"):
                return json.dumps({"workflow_runs": runs_list if runs_list is not None else [run_obj]})
            if re.fullmatch(r"actions/runs/\d+", path):
                return json.dumps(run_obj)
            if "/jobs?" in path:
                return json.dumps([{"jobs": job_list}])
            raise AssertionError(f"Unexpected gh api path: {path}")

        def default_urlopen(req, timeout=15):
            posted.append({
                "url": req.full_url,
                "headers": dict(req.header_items()),
                "body": json.loads(req.data.decode("utf-8")),
                "timeout": timeout,
            })
            return FakeResponse(204)

        env = {
            "GITHUB_REPOSITORY": "sheprd-labs/sheprd",
            "DISCORD_CI_WEBHOOK_URL": webhook,
            "EVENT_NAME": event_name,
            "RUN_ID": run_id,
        }
        stdout = io.StringIO()
        stderr = io.StringIO()
        exit_code = 0
        urlopen_mock = urlopen_side_effect if urlopen_side_effect is not None else default_urlopen
        with mock.patch.dict(os.environ, env, clear=False), \
                mock.patch("subprocess.check_output", side_effect=fake_gh), \
                mock.patch("urllib.request.urlopen", side_effect=urlopen_mock), \
                mock.patch("time.sleep") as sleep_mock, \
                contextlib.redirect_stdout(stdout), \
                contextlib.redirect_stderr(stderr):
            try:
                exec(compile(SCRIPT, str(WORKFLOW), "exec"), {})
            except SystemExit as exc:
                exit_code = exc.code
        return exit_code, posted, api_paths, stdout.getvalue(), stderr.getvalue(), sleep_mock

    def test_followed_workflows_exist_with_exact_names(self):
        followed = re.search(r"workflows: \[(.*)\]", WORKFLOW_TEXT)[1].split(", ")
        actual_names = {
            re.match(r"name: (.*)", path.read_text(encoding="utf-8"))[1]
            for path in (ROOT / ".github/workflows").glob("*.yml")
        }
        for name in followed:
            self.assertIn(name, actual_names)
        self.assertEqual(followed, ["Android", "CI", "iOS", "Nix", "Supply chain", "VM Menu Bar"])

    def test_workflow_stays_read_only_and_checkout_free(self):
        self.assertIn("\npermissions: {}\n", WORKFLOW_TEXT)
        self.assertIn("cancel-in-progress: false\n", WORKFLOW_TEXT)
        self.assertNotIn("actions/checkout", WORKFLOW_TEXT)
        self.assertIn("github.event.workflow_run.event != 'pull_request'", WORKFLOW_TEXT)
        self.assertIn("github.event.workflow_run.head_repository.full_name == github.repository", WORKFLOW_TEXT)

    def test_missing_webhook_skips_automatically_but_errors_on_manual_dispatch(self):
        code, posted, _, stdout, stderr, _ = self.execute(webhook="", event_name="workflow_run")
        self.assertEqual(code, 0)
        self.assertEqual(posted, [])
        self.assertIn("skipping Discord notification", stdout)
        self.assertEqual(stderr, "")

        code, posted, _, _, stderr, _ = self.execute(webhook="", event_name="workflow_dispatch")
        self.assertEqual(code, 1)
        self.assertEqual(posted, [])
        self.assertIn("DISCORD_CI_WEBHOOK_URL secret is not set", stderr)

    def test_invalid_webhook_url_fails_without_leaking_secret(self):
        bad_urls = [
            "http://discord.com/api/webhooks/123/secret-token",
            "https://evil.example/api/webhooks/123/secret-token",
            "https://discord.com/api/not-a-webhook",
            "https://discord.com/api/webhooks/abc/secret-token",
        ]
        for bad in bad_urls:
            with self.subTest(bad=bad):
                code, posted, _, _, stderr, _ = self.execute(webhook=bad)
                self.assertEqual(code, 1)
                self.assertEqual(posted, [])
                self.assertNotIn("secret-token", stderr)

    def test_accepts_thread_id_query_param_and_posts_success_embed(self):
        thread_webhook = f"{WEBHOOK}?thread_id=987654321"
        jobs = [make_job(1, "Checks", "success"), make_job(2, "Windows", "skipped")]
        code, posted, paths, _, stderr, _ = self.execute(webhook=thread_webhook, jobs=jobs)
        self.assertEqual(code, 0, stderr)
        self.assertEqual(len(posted), 1)
        self.assertEqual(posted[0]["url"], thread_webhook)
        self.assertEqual(posted[0]["headers"]["User-agent"], "sheprd-ci-notifier/1.0")
        self.assertIn("actions/runs/101/attempts/1/jobs?per_page=100", paths)

        body = posted[0]["body"]
        self.assertEqual(body["allowed_mentions"], {"parse": []})
        embed = body["embeds"][0]
        self.assertEqual(embed["color"], 0x2EA043)
        self.assertEqual(embed["title"], "CI passed on main (#42)")
        self.assertIn("[`abcdef1`](https://github.com/sheprd-labs/sheprd/commit/abcdef1234567890abcdef1234567890abcdef12)",
                      embed["description"])
        self.assertIn("feat: add discord alerts", embed["description"])
        self.assertNotIn("detailed body", embed["description"])
        fields = {f["name"]: f["value"] for f in embed["fields"]}
        self.assertEqual(fields["Branch"], "`main`")
        self.assertEqual(fields["Trigger"], "push · penso")
        self.assertEqual(fields["Duration"], "4m 05s")
        self.assertEqual(fields["Jobs"], "1 passed, 1 skipped")
        self.assertEqual(embed["timestamp"], "2027-01-01T10:04:05Z")

    def test_all_skipped_success_run_is_not_posted(self):
        jobs = [make_job(1, "Checks", "skipped"), make_job(2, "Windows", "skipped")]
        code, posted, _, stdout, _, _ = self.execute(jobs=jobs)
        self.assertEqual(code, 0)
        self.assertEqual(posted, [])
        self.assertIn("all jobs were skipped", stdout)

    def test_failed_run_lists_failed_jobs_steps_and_attempt(self):
        failed_run = make_run(
            name="iOS",
            conclusion="failure",
            run_attempt=2,
            run_started_at="2027-01-01T10:00:00Z",
            updated_at="2027-01-01T11:02:03Z",
        )
        jobs = [
            make_job(1, "Swift [tests]", "failure", steps=[
                {"name": "Checkout", "conclusion": "success"},
                {"name": "Run swift test", "conclusion": "failure"},
            ]),
            make_job(2, "Simulator build", "timed_out", steps=[]),
            make_job(3, "Lint", "success"),
        ]
        code, posted, paths, _, stderr, _ = self.execute(run=failed_run, jobs=jobs)
        self.assertEqual(code, 0, stderr)
        self.assertIn("actions/runs/101/attempts/2/jobs?per_page=100", paths)
        embed = posted[0]["body"]["embeds"][0]
        self.assertEqual(embed["color"], 0xDA3633)
        self.assertEqual(embed["title"], "iOS failed on main (#42) (attempt 2)")
        fields = {f["name"]: f["value"] for f in embed["fields"]}
        self.assertEqual(fields["Duration"], "1h 02m 03s")
        self.assertIn("[Swift (tests)](https://github.com/sheprd-labs/sheprd/actions/runs/101/job/1) — Run swift test",
                      fields["Failed jobs"])
        self.assertIn("[Simulator build](https://github.com/sheprd-labs/sheprd/actions/runs/101/job/2)",
                      fields["Failed jobs"])
        self.assertNotIn("Lint", fields["Failed jobs"])

    def test_many_failed_jobs_respect_discord_field_limit(self):
        failed_run = make_run(conclusion="timed_out")
        jobs = [
            make_job(
                i,
                f"Very long job name number {i} " + ("x" * 90),
                "failure",
                steps=[{"name": f"Long failing step {i} " + ("y" * 90), "conclusion": "failure"}],
            )
            for i in range(15)
        ]
        code, posted, _, _, stderr, _ = self.execute(run=failed_run, jobs=jobs)
        self.assertEqual(code, 0, stderr)
        embed = posted[0]["body"]["embeds"][0]
        self.assertIn("timed out", embed["title"])
        failed_value = next(f["value"] for f in embed["fields"] if f["name"] == "Failed jobs")
        self.assertLessEqual(len(failed_value), 1024)
        self.assertIn("…and ", failed_value)

    def test_cancelled_run_is_skipped(self):
        code, posted, _, stdout, _, _ = self.execute(run=make_run(conclusion="cancelled"))
        self.assertEqual(code, 0)
        self.assertEqual(posted, [])
        self.assertIn("conclusion='cancelled'", stdout)

    def test_manual_dispatch_without_run_id_picks_latest_main_ci_run(self):
        runs = [
            make_run(200, event="pull_request", conclusion="success"),
            make_run(201, event="push", conclusion="cancelled"),
            make_run(202, event="push", conclusion="failure", run_number=99),
        ]
        code, posted, paths, _, stderr, _ = self.execute(
            runs_list=runs,
            jobs=[make_job(1, "Clippy", "failure")],
            event_name="workflow_dispatch",
            run_id="",
        )
        self.assertEqual(code, 0, stderr)
        self.assertIn("actions/workflows/ci.yml/runs?branch=main&status=completed&per_page=10", paths)
        self.assertIn("actions/runs/202/attempts/1/jobs?per_page=100", paths)
        self.assertEqual(posted[0]["body"]["embeds"][0]["title"], "CI failed on main (#99)")

    def test_invalid_run_id_fails(self):
        code, posted, _, _, stderr, _ = self.execute(run_id="not-a-number")
        self.assertEqual(code, 1)
        self.assertEqual(posted, [])
        self.assertIn("Invalid run_id", stderr)

    def test_rate_limit_retries_once(self):
        attempts = []

        def flaky_urlopen(req, timeout=15):
            attempts.append(req.full_url)
            if len(attempts) == 1:
                raise urlerror.HTTPError(
                    req.full_url,
                    429,
                    "Too Many Requests",
                    hdrs={},
                    fp=io.BytesIO(b'{"retry_after": 1.25}'),
                )
            return FakeResponse(204)

        code, _, _, _, stderr, sleep_mock = self.execute(urlopen_side_effect=flaky_urlopen)
        self.assertEqual(code, 0, stderr)
        self.assertEqual(len(attempts), 2)
        sleep_mock.assert_called_once_with(1.25)

    def test_discord_http_error_exits_nonzero_without_leaking_webhook(self):
        def failing_urlopen(req, timeout=15):
            raise urlerror.HTTPError(
                req.full_url,
                500,
                "Internal Server Error",
                hdrs={},
                fp=io.BytesIO(b"upstream failure"),
            )

        code, _, _, _, stderr, _ = self.execute(urlopen_side_effect=failing_urlopen)
        self.assertEqual(code, 1)
        self.assertIn("HTTP 500", stderr)
        self.assertNotIn("secret-token-value", stderr)


if __name__ == "__main__":
    unittest.main()
