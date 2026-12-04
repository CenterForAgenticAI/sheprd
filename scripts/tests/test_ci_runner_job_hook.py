#!/usr/bin/env python3
"""scripts/ci-runners/guest-job-started.sh: the self-hosted runners' job-started
hook runs members' code and fails every other job, whatever runs-on a pull
request's own copy of the workflow names."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

HOOK = Path(__file__).resolve().parents[1] / "ci-runners" / "guest-job-started.sh"
REPO = "sheprd-labs/sheprd"


def pull_request(head=REPO, association="MEMBER", user="User"):
    return {"pull_request": {
        "head": {"repo": {"full_name": head} if head else None},
        "user": {"login": "someone", "type": user},
        "author_association": association,
    }}


class JobStartedHook(unittest.TestCase):
    def run_hook(self, event, payload, repository=REPO, path=None):
        with tempfile.NamedTemporaryFile("w", suffix=".json") as file:
            json.dump(payload, file)
            file.flush()
            env = {key: value for key, value in os.environ.items() if not key.startswith("GITHUB_")}
            env.update(GITHUB_EVENT_NAME=event, GITHUB_EVENT_PATH=path or file.name,
                       GITHUB_REPOSITORY=repository)
            return subprocess.run(["bash", str(HOOK)], env=env, capture_output=True, text=True)

    def assert_runs(self, event, payload):
        result = self.run_hook(event, payload)
        self.assertEqual(result.returncode, 0, result.stderr)

    def assert_refused(self, event, payload, reason, **kwargs):
        result = self.run_hook(event, payload, **kwargs)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("only runs members' code", result.stderr)
        self.assertIn(reason, result.stderr)

    def test_members_code_runs(self):
        for event in ("push", "merge_group", "workflow_dispatch", "schedule"):
            self.assert_runs(event, {})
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

    def test_other_events_are_refused(self):
        for event in ("pull_request_target", "workflow_run", "issue_comment", "pull_request_review"):
            self.assert_refused(event, pull_request(), f"the {event} event")

    def test_missing_or_odd_input_is_refused(self):
        self.assert_refused("pull_request", {}, "no pull request")
        self.assert_refused("pull_request", pull_request(), "pull request from", repository="")
        self.assert_refused("push", {}, "no event to check", path="/nonexistent/event.json")
        self.assert_refused("", {}, "no event to check")

    def test_an_unreadable_event_is_refused(self):
        with tempfile.NamedTemporaryFile("w", suffix=".json") as file:
            file.write("not json")
            file.flush()
            self.assert_refused("pull_request", {}, "could not read", path=file.name)


if __name__ == "__main__":
    unittest.main()
