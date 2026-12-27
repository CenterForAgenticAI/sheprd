#!/bin/bash
# The runner's job-started hook (ACTIONS_RUNNER_HOOK_JOB_STARTED), installed
# by guest-setup.sh as ~/actions-runner/job-started.sh: fails every job that
# does not run members' code, before its first step.
#
# A pull request runs its own copy of the workflows, so a fork can point
# `runs-on` at these runners whatever ci.yml says; this script lives on the
# runner, out of a pull request's reach (docs/self-hosted-runners.md).
#
# Allowed: a push, the merge queue, a manual or scheduled run (each needs
# write access or runs the default branch), and a pull request from a branch
# of the same repository opened by its owner, a member, or a collaborator,
# not by a bot.
#
# It decides from the event payload the runner writes into its own work
# folder before the job starts, not from the job's environment: the event is
# whatever the payload's shape says it is, a payload with a pull request in
# it gets the pull request rules whatever GITHUB_EVENT_NAME claims, and
# GITHUB_EVENT_NAME, GITHUB_EVENT_PATH and GITHUB_REPOSITORY must agree with
# it. The repository must be one listed in job-started.repositories beside
# this script (one per line, written by `setup`): a runner group's settings
# could let another repository's jobs reach these runners.
#
# The merge queue may carry an outside contributor's pull request: neither
# its event nor its workflow files, which include the pull request's own
# changes, can tell the hook whose code it is. Only someone with write
# access can queue one, and doing so is merging it: its code would run here
# on the push to main moments later anyway. Review an outsider's pull
# request before it enters the queue, as before merging it.
set -euo pipefail

refuse() {
  echo "::error::This self-hosted runner only runs members' code; refused $1." >&2
  exit 1
}

runner="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# .runner is JSON with a byte order mark, which jq rejects; the work folder
# is `_work` unless the runner was configured otherwise.
work="$( (LC_ALL=C sed -n 's/.*"workFolder": *"\([^"]*\)".*/\1/p' "$runner/.runner" 2>/dev/null || true) | head -1)"
work="${work:-_work}"
[[ "$work" == /* ]] || work="$runner/$work"
payload="$work/_temp/_github_workflow/event.json"

trusted="$runner/job-started.repositories"
[[ -r "$payload" ]] || refuse "a job with no event to check"
[[ "${GITHUB_EVENT_PATH:-$payload}" -ef "$payload" ]] ||
  refuse "a job whose GITHUB_EVENT_PATH is not the runner's event"
command -v jq >/dev/null || refuse "the job: jq is missing on the runner"

# One line: the event kind and the payload's repository, or `refuse REASON`.
verdict="$(jq -r '
  .repository.full_name as $repo
  | .pull_request as $pr
  | if ($repo // "") == "" then "refuse an event with no repository"
    elif $pr != null then
      if ($pr.head.repo.full_name // "") != $repo then
        "refuse a pull request from \($pr.head.repo.full_name // "a deleted repository")"
      elif $pr.user.type != "User" then "refuse a pull request a \($pr.user.type) opened"
      elif ($pr.author_association | IN("OWNER", "MEMBER", "COLLABORATOR") | not) then
        "refuse a pull request by a \($pr.author_association)"
      else "pull_request \($repo)" end
    elif .merge_group != null then "merge_group \($repo)"
    elif .schedule != null then "schedule \($repo)"
    elif .pusher != null and .ref != null then "push \($repo)"
    elif .workflow != null and .ref != null then "workflow_dispatch \($repo)"
    else "refuse an event of no allowed kind" end' "$payload")" ||
  refuse "an event it could not read"

kind="${verdict%% *}"
detail="${verdict#* }"
[[ "$kind" != refuse ]] || refuse "$detail"
[[ "${GITHUB_EVENT_NAME:-}" == "$kind" ]] ||
  refuse "a ${GITHUB_EVENT_NAME:-nameless} event whose payload is a $kind"
[[ "${GITHUB_REPOSITORY:-}" == "$detail" ]] ||
  refuse "a job whose GITHUB_REPOSITORY is not the event's repository"
grep -qxF "$detail" "$trusted" 2>/dev/null ||
  refuse "a job of $detail, a repository this runner does not serve"

# Shared Macs keep both repositories' listeners connected. A setup refresh
# must preserve the job slot installed by macos/install-job-slot.sh.
if [[ -f "$runner/.shared-mac-slot" ]]; then
  /usr/bin/python3 -IS "$runner/../.local/bin/mf-job-slot.py"
fi
