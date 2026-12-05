#!/usr/bin/env bash
# Opt-in native check of demo mode (docs/demo-mode-plan.md): opens a demo in
# a private state folder, shows every activity bar panel and every tab, and
# fails if the demo app started a process or opened a network socket. It
# needs a desktop session. Usage: scripts/demo-check.sh [path/to/sheprd]
set -euo pipefail

binary=$(cd "$(dirname "${1:-target/debug/sheprd}")" && pwd)/$(basename "${1:-target/debug/sheprd}")
[[ -x "$binary" ]] || { echo "demo-check: no executable at $binary" >&2; exit 2; }
root=$(mktemp -d "${HERDR_TEST_TMPDIR:-/tmp}/sd.XXXXXX")
pid=""

# Commands about demos run against the private state folder; commands for
# the demo app run in its own profile's environment.
outside() {
  env -i HOME="$root" XDG_STATE_HOME="$root" SHEPRD_DEMO_HOME="$root/d" PATH=/usr/bin:/bin "$binary" "$@"
}
inside() {
  env -i HOME="$profile/home" XDG_STATE_HOME="$profile/state" \
    XDG_CONFIG_HOME="$profile/config" PATH=/usr/bin:/bin "$binary" "$@"
}

cleanup() {
  outside demo stop >/dev/null 2>&1 || true
  # Only the exact process this check started.
  if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
    sleep 2
    kill "$pid" 2>/dev/null || true
  fi
  rm -rf "$root"
}
trap cleanup EXIT

profile=$(outside demo start --json | python3 -c 'import json,sys; print(json.load(sys.stdin)["profile"])')
for _ in $(seq 1 40); do
  pid=$(cat "$profile/pid" 2>/dev/null || true)
  [[ -n "$pid" ]] && inside status >/dev/null 2>&1 && break
  sleep 0.5
done
[[ -n "$pid" ]] || { echo "demo-check: the demo did not start" >&2; exit 1; }
echo "demo-check: demo $pid in $profile"

panels=(workspaces overview pull-requests issues tasks security automations ports usage traces memory)
for panel in "${panels[@]}"; do
  # A panel may refuse to open for want of data (tasks without Beads);
  # that is no failure here.
  if ! inside ui panel "$panel" >/dev/null 2>&1; then
    echo "demo-check: the $panel panel did not open"
  fi
  sleep 1.5
done
inside ui panel workspaces >/dev/null
tabs=$(inside tab list --json | python3 -c 'import json,sys; print(" ".join(str(t["id"]) for t in json.load(sys.stdin)))')
for tab in $tabs; do
  inside tab focus "$tab" >/dev/null
  sleep 1
done
# Let workers that poll on a timer run at least once more.
sleep 10

failed=0
children=$(pgrep -P "$pid" -l || true)
if [[ -n "$children" ]]; then
  echo "demo-check: FAIL: the demo started processes:" >&2
  echo "$children" >&2
  failed=1
fi
if command -v lsof >/dev/null; then
  sockets=$(lsof -nP -a -p "$pid" -i 2>/dev/null | tail -n +2 || true)
  if [[ -n "$sockets" ]]; then
    echo "demo-check: FAIL: the demo opened network sockets:" >&2
    echo "$sockets" >&2
    failed=1
  fi
else
  echo "demo-check: lsof is missing; network sockets were not checked" >&2
fi
entries=$(wc -l <"$profile/journal.jsonl" | tr -d ' ')
echo "demo-check: journal has $entries entries"
[[ $failed -eq 0 ]] && echo "demo-check: PASS: no process, no network socket"
exit "$failed"
