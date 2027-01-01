#!/usr/bin/env python3
"""Require a complete, successful CI run for a release commit.

The run is on the commit's release/<sha> branch, where merges to main cannot
cancel it, or on main itself.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import time

REPO = "sheprd-labs/sheprd"
# Two requests per 30 seconds for a normal pending run, well within the
# workflow token's hourly API budget. Only consecutive API errors count.
POLL_SECONDS = 30
WATCH_RETRIES = 10
WATCH_RETRY_DELAY = 10
# Job names are the API contract with ci.yml. Missing/renamed jobs fail closed.
# Windows packaging is path-selected and also runs in the release workflow,
# the only one that builds Windows ARM64;
# the macOS release builds run before merge only, since the release
# workflow builds those targets itself.
REQUIRED_JOBS = frozenset({
    "Workflow Security", "Commit messages", "Source and script checks", "Format, lint, and test",
    *(f"Format, lint, and test ({runner}, {features})" for runner in
      ("macos-15", "ubuntu-24.04", "ubuntu-24.04-arm") for features in ("default", "all")),
    *(f"Windows {task} (windows-2025, {features})" for task in ("check", "lint")
      for features in ("default", "all")),
    "Windows native GUI (windows-2025)",
    "Windows native performance (windows-2025)",
    *(f"Release ({target})" for target in
      ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu")),
})


class CiError(Exception):
    pass


def gh(*args, **kwargs):
    return subprocess.run(["gh", *args], env={**os.environ, "GH_HOST": "github.com"},
                          text=True, **kwargs)


def api(path, *, paginate=False):
    options = ["--paginate", "--slurp"] if paginate else []
    return json.loads(gh("api", f"repos/{REPO}/{path}", *options,
                         check=True, stdout=subprocess.PIPE).stdout)


def branches(sha):
    return ("main", f"release/{sha}")


def eligible(run, sha):
    return (run["head_sha"] == sha and run["head_branch"] in branches(sha)
            and run["event"] in ("push", "workflow_dispatch")
            and run["actor"]["login"] == "penso"
            and run["triggering_actor"]["login"] == "penso")


def missing_jobs(jobs):
    successful = {job["name"] for job in jobs
                  if job["status"] == "completed" and job["conclusion"] == "success"}
    return REQUIRED_JOBS - successful


def run_jobs(run):
    pages = api(f"actions/runs/{run['id']}/jobs?filter=latest&per_page=100", paginate=True)
    return [job for page in pages for job in page["jobs"]]


def blockers(run, jobs):
    # On a rerun GitHub may still report the previous attempt's failed jobs
    # while their replacements queue. Wait for that run's final result.
    if run.get("run_attempt") != 1:
        return set()
    return {job["name"] for job in jobs
            if job["name"] in REQUIRED_JOBS and job["status"] == "completed"
            and job["conclusion"] in ("failure", "timed_out", "cancelled")}


def candidates(sha, wait):
    runs = api(f"actions/workflows/ci.yml/runs?head_sha={sha}&per_page=50")
    # Check completed successes first, even if a newer run is still pending.
    for run in sorted(runs["workflow_runs"], key=lambda run: run["status"] != "completed"):
        if not eligible(run, sha):
            continue
        if run["status"] == "completed":
            yield run, run_jobs(run) if run["conclusion"] == "success" else []
        elif wait:
            yield run, run_jobs(run)


def ci_state(runs):
    for run, jobs in runs:
        if run["status"] != "completed":
            failed = blockers(run, jobs)
            if failed:
                print(f"CI run {run['id']} already failed: {', '.join(sorted(failed))}",
                      file=sys.stderr)
                continue
            print(f"Waiting for CI: https://github.com/{REPO}/actions/runs/{run['id']}", flush=True)
            return "pending"
        if run["conclusion"] != "success":
            continue
        missing = missing_jobs(jobs)
        if not missing:
            print(f"Full CI passed: https://github.com/{REPO}/actions/runs/{run['id']}")
            return "passed"
        print(f"CI run {run['id']} lacks successful jobs: {', '.join(sorted(missing))}",
              file=sys.stderr)
    return "failed"


def require_ci(sha, wait=False):
    retries = 0
    while True:
        try:
            state = ci_state(candidates(sha, wait))
        except (subprocess.CalledProcessError, json.JSONDecodeError, OSError):
            if not wait or retries >= WATCH_RETRIES:
                raise
            retries += 1
            time.sleep(WATCH_RETRY_DELAY)
            continue
        if state == "passed":
            return
        if state == "failed":
            break
        retries = 0
        time.sleep(POLL_SECONDS)
    raise CiError(f"No full successful CI run for {sha}. Run "
                  f"`gh workflow run ci.yml --repo {REPO} --ref release/{sha}`, "
                  "wait for it, then retry the release.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sha")
    parser.add_argument("--wait", action="store_true")
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9a-f]{40}", args.sha):
        parser.error("sha must be a full lowercase commit SHA")
    try:
        require_ci(args.sha, args.wait)
    except (CiError, OSError, subprocess.CalledProcessError, ValueError, KeyError) as error:
        print(f"CI release gate failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
