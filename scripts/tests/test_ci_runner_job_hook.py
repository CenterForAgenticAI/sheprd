#!/usr/bin/env python3
"""scripts/ci-runners/guest-job-started.sh: the self-hosted runners' job-started
hook runs members' code and fails every other job, whatever runs-on a pull
request's own copy of the workflow names, and whatever the job's environment
claims about its event."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

HOOK = Path(__file__).resolve().parents[1] / "ci-runners" / "guest-job-started.sh"
REPO = "sheprd-labs/sheprd"
REPOSITORY = {"full_name": REPO}


def pull_request(head=REPO, association="MEMBER", user="User"):
    return {"action": "synchronize", "repository": REPOSITORY, "pull_request": {
        "head": {"repo": {"full_name": head} if head else None},
        "user": {"login": "someone", "type": user},
        "author_association": association,
    }}


PUSH = {"ref": "refs/heads/main", "pusher": {"name": "penso"}, "repository": REPOSITORY}
MERGE_GROUP = {"action": "checks_requested", "merge_group": {"head_ref": "refs/heads/gh-readonly-queue/main/pr-1"},
               "repository": REPOSITORY}
DISPATCH = {"ref": "refs/heads/main", "workflow": ".github/workflows/ci.yml", "inputs": None,
            "repository": REPOSITORY}
SCHEDULE = {"schedule": "17 6 * * 1", "workflow": ".github/workflows/ci.yml", "repository": REPOSITORY}


class JobStartedHook(unittest.TestCase):
    def setUp(self):
        # A runner's folder: the hook beside .runner (with the byte order
        # mark the runner writes), the event in the work folder.
        self.runner = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.runner)
        shutil.copy(HOOK, self.runner / "job-started.sh")
        (self.runner / "job-started.repositories").write_text(REPO + "\n")
        (self.runner / ".runner").write_bytes(b"\xef\xbb\xbf" + json.dumps(
            {"agentName": "test", "workFolder": "_work"}, indent=2).encode())
        self.event = self.runner / "_work/_temp/_github_workflow/event.json"
        self.event.parent.mkdir(parents=True)

    def run_hook(self, event, payload, repository=REPO, path=None):
        if payload is not None:
            self.event.write_text(payload if isinstance(payload, str) else json.dumps(payload))
        env = {key: value for key, value in os.environ.items() if not key.startswith("GITHUB_")}
        env.update(GITHUB_EVENT_NAME=event, GITHUB_EVENT_PATH=str(path or self.event),
                   GITHUB_REPOSITORY=repository)
        return subprocess.run(["bash", str(self.runner / "job-started.sh")], env=env,
                              capture_output=True, text=True)

    def assert_runs(self, event, payload):
        result = self.run_hook(event, payload)
        self.assertEqual(result.returncode, 0, result.stderr)

    def assert_refused(self, event, payload, reason, **kwargs):
        result = self.run_hook(event, payload, **kwargs)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("only runs members' code", result.stderr)
        self.assertIn(reason, result.stderr)

    def test_members_code_runs(self):
        for event, payload in (("push", PUSH), ("workflow_dispatch", DISPATCH), ("schedule", SCHEDULE)):
            self.assert_runs(event, payload)
        for association in ("OWNER", "MEMBER", "COLLABORATOR"):
            self.assert_runs("pull_request", pull_request(association=association))

    def test_a_forks_pull_request_is_refused(self):
        self.assert_refused("pull_request", pull_request(head="attacker/sheprd"), "attacker/sheprd")
        # A member's fork is still a fork: its branch is not in this repository.
        self.assert_refused("pull_request", pull_request(head="attacker/sheprd", association="OWNER"),
                            "attacker/sheprd")
        self.assert_refused("pull_request", pull_request(head=None), "a deleted repository")

    def test_bots_and_outside_authors_are_refused(self):
        self.assert_refused("pull_request", pull_request(user="Bot"), "a Bot opened")
        for association in ("CONTRIBUTOR", "FIRST_TIME_CONTRIBUTOR", "FIRST_TIMER", "NONE"):
            self.assert_refused("pull_request", pull_request(association=association), association)

    def test_the_event_name_cannot_vouch_for_a_pull_request(self):
        # A fork's job claiming another event still carries its pull request.
        for event in ("push", "workflow_dispatch", "schedule"):
            self.assert_refused(event, pull_request(head="attacker/sheprd"), "attacker/sheprd")
        # And a member's pull request is not a push.
        self.assert_refused("push", pull_request(), "a push event whose payload is a pull_request")
        self.assert_refused("schedule", PUSH, "a schedule event whose payload is a push")

    def test_other_events_are_refused(self):
        for event in ("pull_request_target", "pull_request_review"):
            self.assert_refused(event, pull_request(), f"a {event} event whose payload is a pull_request")
        self.assert_refused("issue_comment", {"issue": {"number": 1}, "comment": {}, "repository": REPOSITORY},
                            "no allowed kind")
        # The repository has no merge queue.
        self.assert_refused("merge_group", MERGE_GROUP, "no allowed kind")
        self.assert_refused("workflow_run", {"workflow_run": {}, "repository": REPOSITORY}, "no allowed kind")

    def test_the_environment_cannot_point_elsewhere(self):
        elsewhere = self.runner / "push.json"
        elsewhere.write_text(json.dumps(PUSH))
        self.assert_refused("push", pull_request(head="attacker/sheprd"), "not the runner's event",
                            path=elsewhere)
        self.assert_refused("push", PUSH, "not the event's repository", repository="attacker/sheprd")

    def test_only_the_repositories_listed_on_the_runner_run(self):
        other = {**PUSH, "repository": {"full_name": "sheprd-labs/other"}}
        self.assert_refused("push", other, "a repository this runner does not serve",
                            repository="sheprd-labs/other")
        # A listed name must match a whole line, not a prefix of one.
        prefix = {**PUSH, "repository": {"full_name": "sheprd-labs/she"}}
        self.assert_refused("push", prefix, "does not serve", repository="sheprd-labs/she")
        (self.runner / "job-started.repositories").unlink()
        self.assert_refused("push", PUSH, "does not serve")

    def test_missing_or_odd_input_is_refused(self):
        self.assert_refused("push", None, "no event to check")
        self.assert_refused("push", {"ref": "refs/heads/main", "pusher": {}}, "no repository")
        self.assert_refused("push", "not json", "could not read")
        self.assert_refused("", PUSH, "a nameless event whose payload is a push")

    def test_a_runner_without_its_settings_reads_the_default_work_folder(self):
        (self.runner / ".runner").unlink()
        self.assert_runs("push", PUSH)

    def test_a_work_folder_elsewhere_is_followed(self):
        work = self.runner / "elsewhere"
        (self.runner / ".runner").write_text(json.dumps({"workFolder": str(work)}))
        moved = work / "_temp/_github_workflow/event.json"
        moved.parent.mkdir(parents=True)
        moved.write_text(json.dumps(PUSH))
        result = self.run_hook("push", None, path=moved)
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
