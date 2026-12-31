"""Exercise the cleanup workflow's actual script without GitHub credentials."""

import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import textwrap
import unittest
from unittest import mock


ROOT = Path(__file__).resolve().parents[3]
WORKFLOW = (ROOT / ".github/workflows/cancel-merged-pr.yml").read_text()
SCRIPT = textwrap.dedent(
    WORKFLOW.split("          python3 - <<'PY'\n", 1)[1].rsplit("\n          PY", 1)[0]
)
BASE = "repos/sheprd-labs/sheprd/actions/runs"


def run(run_id, number=42, event="pull_request", status="in_progress"):
    return {"id": run_id, "event": event, "status": status, "head_sha": f"sha-{run_id}",
            "pull_requests": [] if number is None else [{"number": number}]}


class CancelMergedPr(unittest.TestCase):
    def execute(self, pages=None, failure_status=None, failure_stderr="", failure_output="",
                commits=None, event=None, head_sha="merge-sha", stderr_buf=None):
        cancelled = []
        listed_runs = False
        if stderr_buf is None:
            stderr_buf = io.StringIO()
        default_commits = {"merge-sha": [[{"number": 42, "merged_at": "2026-12-08T07:00:00Z"}]]}
        commit_map = default_commits if commits is None else commits

        def api(command, *, text, stderr=None):
            nonlocal listed_runs
            self.assertTrue(text)
            self.assertEqual(command[:2], ["gh", "api"])
            path = command[2]
            if "/commits/" in path:
                self.assertIsNone(stderr)
                self.assertEqual(command[3:], ["--paginate", "--slurp"])
                sha = path.split("/commits/", 1)[1].split("/", 1)[0]
                return json.dumps(commit_map.get(sha, [[]]))
            if "?" in path:
                self.assertIsNone(stderr)
                listed_runs = True
                self.assertIn("event=pull_request", path)
                self.assertIn("per_page=100", path)
                if "status=" in path:
                    self.assertTrue(path.startswith(f"{BASE}?event=pull_request&status="))
                    self.assertEqual(command[3:], ["--paginate", "--slurp"])
                    status = path.split("status=", 1)[1].split("&", 1)[0]
                    return json.dumps((pages or {}).get(status, [{"workflow_runs": []}]))
                self.assertEqual(path, f"{BASE}?event=pull_request&per_page=100")
                self.assertEqual(command[3:], [])
                return json.dumps((pages or {}).get("recent", {"workflow_runs": []}))
            if path.endswith("/cancel"):
                self.assertEqual(stderr, subprocess.PIPE)
                self.assertEqual(command[3:], ["--method", "POST"])
                cancelled.append(int(path.split("/")[-2]))
                if failure_status or failure_stderr or failure_output:
                    raise subprocess.CalledProcessError(
                        1, command, output=failure_output, stderr=failure_stderr,
                    )
                return ""
            self.assertIsNone(stderr)
            self.assertEqual(path, f"{BASE}/1")
            return json.dumps({"status": failure_status})

        with tempfile.TemporaryDirectory() as temp:
            env = {"GITHUB_REPOSITORY": "sheprd-labs/sheprd", "GITHUB_SHA": head_sha}
            if event is not None:
                event_file = Path(temp) / "event.json"
                event_file.write_text(json.dumps(event))
                env["GITHUB_EVENT_PATH"] = str(event_file)
            else:
                env["GITHUB_EVENT_PATH"] = str(Path(temp) / "missing.json")
            with mock.patch.dict(os.environ, env), \
                    mock.patch("subprocess.check_output", side_effect=api), \
                    mock.patch("sys.stdout", io.StringIO()), \
                    mock.patch("sys.stderr", stderr_buf):
                try:
                    exec(compile(SCRIPT, "cancel-merged-pr.yml", "exec"), {})
                except SystemExit as exit_exc:
                    self.assertEqual(exit_exc.code, 0)
        return cancelled, listed_runs, stderr_buf.getvalue()

    def test_cancels_only_this_pr_across_pages_and_active_states(self):
        pages = {
            "in_progress": [
                {"workflow_runs": [run(1), run(2, number=99), run(3, event="push"),
                                   run(4, number=None), run(5, status="completed")]},
                {"workflow_runs": [run(6)]},
            ],
        }
        for run_id, status in enumerate(("queued", "waiting", "pending", "requested"), 7):
            pages[status] = [{"workflow_runs": [run(run_id, status=status), run(1)]}]
        cancelled, listed, stderr = self.execute(pages)
        self.assertEqual(cancelled, [1, 6, 7, 8, 9, 10])
        self.assertTrue(listed)
        self.assertEqual(stderr, "")

    def test_direct_push_without_merged_pr_skips_run_listing(self):
        cancelled, listed, _ = self.execute(commits={"merge-sha": [[{"number": 42, "merged_at": None}]]})
        self.assertEqual(cancelled, [])
        self.assertFalse(listed)

    def test_multi_commit_push_cancels_all_merged_prs(self):
        event = {"commits": [{"id": "c1"}, {"id": "c2"}], "after": "c2"}
        commits = {
            "c1": [[{"number": 42, "merged_at": "2026-12-08T07:00:00Z"}]],
            "c2": [[{"number": 77, "merged_at": "2026-12-08T07:01:00Z"}]],
        }
        pages = {"queued": [{"workflow_runs": [run(1, number=42), run(2, number=77), run(3, number=99)]}]}
        cancelled, _, _ = self.execute(pages, commits=commits, event=event, head_sha="c2")
        self.assertEqual(cancelled, [1, 2])

    def test_no_matching_runs_is_successful(self):
        cancelled, listed, _ = self.execute()
        self.assertEqual(cancelled, [])
        self.assertTrue(listed)

    def test_recent_unfiltered_page_catches_status_transition_races(self):
        # A run moving between requested/pending/queued between status-filtered
        # queries is still cancelled via the latest unfiltered PR runs page.
        pages = {"recent": {"workflow_runs": [
            run(11, status="queued"), run(12, status="completed"), run(13, number=99, status="queued"),
        ]}}
        cancelled, listed, stderr = self.execute(pages)
        self.assertEqual(cancelled, [11])
        self.assertTrue(listed)
        self.assertEqual(stderr, "")

    def test_missing_pr_association_is_resolved_from_commit_across_pages(self):
        pages = {"queued": [{"workflow_runs": [
            run(1, number=None), run(2, number=None), run(3, number=None),
        ]}]}
        commits = {
            "merge-sha": [[{"number": 42, "merged_at": "2026-12-08T07:00:00Z"}]],
            "sha-1": [[{"number": 99}], [{"number": 42}]],
            "sha-2": [[{"number": 99}]],
        }
        cancelled, _, _ = self.execute(pages, commits=commits)
        self.assertEqual(cancelled, [1])

    def test_completion_race_is_harmless(self):
        pages = {"in_progress": [{"workflow_runs": [run(1)]}]}
        cancelled, _, stderr = self.execute(pages, failure_status="completed",
                                            failure_stderr="gh: already completed (HTTP 409)")
        self.assertEqual(cancelled, [1])
        self.assertEqual(stderr, "")

    def test_unqueued_409_ghost_run_is_skipped(self):
        pages = {"queued": [{"workflow_runs": [run(1)]}]}
        cancelled, _, stderr = self.execute(
            pages,
            failure_stderr="Cannot cancel a workflow run that has not been queued yet. (HTTP 409)",
        )
        self.assertEqual(cancelled, [1])
        self.assertEqual(stderr, "")

    def test_failed_cancellation_of_active_run_is_reported(self):
        pages = {"in_progress": [{"workflow_runs": [run(1)]}]}
        stderr_buf = io.StringIO()
        with self.assertRaises(subprocess.CalledProcessError):
            self.execute(
                pages,
                failure_status="in_progress",
                failure_output='{"message":"Forbidden"}\n',
                failure_stderr="gh: Resource not accessible by integration (HTTP 403)\n",
                stderr_buf=stderr_buf,
            )
        self.assertIn("Forbidden", stderr_buf.getvalue())
        self.assertIn("HTTP 403", stderr_buf.getvalue())

    def test_cleanup_uses_main_push_without_pull_request_target(self):
        self.assertIn("  push:\n    branches: [main]", WORKFLOW)
        self.assertNotIn("  pull_request_target:", WORKFLOW)
        self.assertIn("github.ref == 'refs/heads/main'", WORKFLOW)
        self.assertIn("github.repository == 'sheprd-labs/sheprd'", WORKFLOW)
        self.assertIn("permissions: {}", WORKFLOW)
        self.assertIn("      actions: write", WORKFLOW)
        self.assertNotIn("uses:", WORKFLOW)
        self.assertNotIn("${{", SCRIPT)


if __name__ == "__main__":
    unittest.main()
