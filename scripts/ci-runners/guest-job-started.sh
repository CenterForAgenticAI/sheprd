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

event="${GITHUB_EVENT_NAME:-}"
payload="${GITHUB_EVENT_PATH:-}"
[[ -n "$event" && -r "$payload" ]] || refuse "a job with no event to check"
command -v jq >/dev/null || refuse "the job: jq is missing on the runner"

case "$event" in
  push | merge_group | workflow_dispatch | schedule) exit 0 ;;
  pull_request) ;;
  *) refuse "the $event event" ;;
esac

verdict="$(jq -r --arg repo "${GITHUB_REPOSITORY:-}" '
  .pull_request as $pr
  | if $pr == null then "a pull_request event with no pull request"
    elif ($pr.head.repo.full_name // "") != $repo or $repo == "" then
      "a pull request from \($pr.head.repo.full_name // "a deleted repository")"
    elif $pr.user.type != "User" then "a pull request a \($pr.user.type) opened"
    elif ($pr.author_association | IN("OWNER", "MEMBER", "COLLABORATOR") | not) then
      "a pull request by a \($pr.author_association)"
    else "ok" end' "$payload")" || refuse "an event it could not read"
[[ "$verdict" == ok ]] || refuse "$verdict"
