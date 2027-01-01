"""Which CI runs .github/workflows/rerun-lost-jobs.yml reruns."""

import contextlib
import io
import json
import os
from pathlib import Path
import re
import textwrap
import unittest
from unittest import mock

WORKFLOW = Path(__file__).resolve().parents[3] / ".github/workflows/rerun-lost-jobs.yml"
SCRIPT = textwrap.dedent(
    WORKFLOW.read_text(encoding="utf-8").split("python3 - <<'PY'\n", 1)[1].rsplit("          PY", 1)[0])
LOST = "The job was not acquired by Runner of type self-hosted even after multiple attempts"
DISCONNECTED = "The self-hosted runner lost communication with the server. Verify the machine is running."


def run(number=1, **changes):
    return {"id": number, "run_number": number, "workflow_id": 7, "event": "pull_request",
            "head_branch": "fix", "head_repository": {"id": 1}, "head_sha": f"sha{number}", "status": "completed",
            "conclusion": "failure", "run_attempt": 1, "created_at": f"2026-12-26T00:00:0{number}Z", "html_url": f"run/{number}", **changes}


def job(**changes):
    return {"id": 50, "name": "Relay agent", "conclusion": "cancelled", "steps": [],
            "labels": ["self-hosted", "Linux"], **changes}


class RerunLostJobsTest(unittest.TestCase):
    def reruns(self, runs, jobs, message=LOST, state="open", ended="", listed=None, asked=None):
        done, asked = [], [] if asked is None else asked

        def gh(command, text):
            path = command[2].removeprefix("repos/o/r/")
            if path.endswith("/rerun-failed-jobs"):
                done.append(int(path.split("/")[2]))
                return ""
            if path.startswith("actions/runs?"):
                asked.append(path)
                return json.dumps([{"workflow_runs": listed if listed is not None else runs}])
            if re.fullmatch(r"actions/runs/\d+", path):
                return json.dumps(next(run for run in runs if run["id"] == int(path.split("/")[2])))
            if "/jobs?" in path:
                return json.dumps([{"jobs": jobs}])
            if path.endswith("/annotations"):
                return json.dumps([{"message": message}])
            sha = path.split("/")[1]
            return json.dumps([{"state": state, "head": {"sha": sha}}])

        with mock.patch("subprocess.check_output", gh), \
                mock.patch.dict(os.environ, {"GITHUB_REPOSITORY": "o/r", "ENDED": ended}), \
                contextlib.redirect_stdout(io.StringIO()) as output, self.assertRaises(SystemExit) as end:
            exec(compile(SCRIPT, str(WORKFLOW), "exec"), {})
        self.assertFalse(end.exception.code)
        self.output = output.getvalue()
        return done

    def test_a_job_no_runner_took_is_rerun(self):
        self.assertEqual(self.reruns([run()], [job()]), [1])
        self.assertEqual(self.reruns([run(conclusion="cancelled")], [job()], ended="1"), [1])

    def test_disconnected_runner_requires_a_failed_job_with_no_steps(self):
        failed = job(conclusion="failure")
        for ended in ("", "1"):
            with self.subTest(ended=ended):
                self.assertEqual(self.reruns([run()], [failed], DISCONNECTED, ended=ended), [1])
                self.assertEqual(self.reruns([run(event="push")], [failed], DISCONNECTED, ended=ended), [])
        for changes in ({"conclusion": "cancelled"}, {"steps": [{"name": "Set up job"}]},
                        {"steps": None}, {"labels": ["ubuntu-24.04"]}):
            with self.subTest(changes=changes):
                self.assertEqual(self.reruns([run()], [{**failed, **changes}], DISCONNECTED), [])
        self.assertEqual(self.reruns([run()], [failed], "Process completed with exit code 1."), [])

    def test_owner_only_runs_require_a_manual_retry_in_both_scans(self):
        for event in ("push", "workflow_dispatch"):
            for ended in ("", "1"):
                with self.subTest(event=event, ended=ended):
                    candidate = run(event=event, conclusion="cancelled")
                    self.assertEqual(self.reruns([candidate], [job()], ended=ended), [])
                    self.assertIn("::warning::Owner must rerun lost jobs in run/1", self.output)

    def test_other_failures_are_left_alone(self):
        self.assertEqual(self.reruns([run()], [job(conclusion="failure")]), [])
        self.assertEqual(self.reruns([run()], [job(steps=[{"name": "Set up job"}])]), [])
        self.assertEqual(self.reruns([run()], [job(labels=["ubuntu-24.04"])]), [])
        self.assertEqual(self.reruns([run()], [job()], message="Canceled for a newer run"), [])

    def test_it_waits_for_the_run_to_end_and_gives_up_after_three_attempts(self):
        self.assertEqual(self.reruns([run(status="in_progress", conclusion=None)], [job()]), [])
        self.assertEqual(self.reruns([run(run_attempt=2)], [job()]), [1])
        self.assertEqual(self.reruns([run(run_attempt=3)], [job()]), [])

    def test_only_the_newest_run_of_an_open_pull_request_is_rerun(self):
        self.assertEqual(self.reruns([run(2), run(1)], [job()]), [2])
        self.assertEqual(self.reruns([run()], [job()], state="closed"), [])

    def test_after_a_run_only_that_one_is_rerun(self):
        runs = [run(1), run(2, head_branch="other")]
        self.assertEqual(self.reruns(runs, [job()]), [1, 2])
        self.assertEqual(self.reruns(runs, [job()], ended="2"), [2])
        # The others still say whether a newer one replaced it.
        self.assertEqual(self.reruns([run(2), run(1)], [job()], ended="1"), [])

    def test_a_run_that_ended_is_found_however_old(self):
        asked = []
        old = run(1, head_branch="fix/a&b")
        self.assertEqual(self.reruns([old], [job()], ended="1", listed=[], asked=asked), [1])
        # What may have replaced it: its branch's runs since its own creation.
        self.assertEqual(asked, ["actions/runs?created=%3E%3D2026-12-26T00:00:01Z&branch=fix%2Fa%26b&per_page=100"])

    def test_it_follows_every_workflow_on_our_own_runners(self):
        followed = re.search(r"workflows: \[(.*)\]", WORKFLOW.read_text(encoding="utf-8"))[1].split(", ")
        ours = [path.read_text(encoding="utf-8") for path in WORKFLOW.parent.glob("*.yml")]
        self.assertEqual(sorted(followed), sorted(
            re.match(r"name: (.*)", text)[1] for text in ours if re.search(r"runs-on: .*vars\.CI_", text)))

    def test_a_fork_with_the_same_branch_name_does_not_replace_a_run(self):
        for fork in ({"id": 2}, None):
            newer = run(2, head_repository=fork, conclusion="success")
            self.assertEqual(self.reruns([newer, run(1)], [job()]), [1])


if __name__ == "__main__":
    unittest.main()
