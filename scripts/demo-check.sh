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
watcher=""
command -v lsof >/dev/null || { echo "demo-check: lsof is required to check network sockets" >&2; exit 2; }

# Commands about demos run against the private state folder; commands for
# the demo app run in its own profile's environment. Desktop transport
# variables are forwarded so `demo start` can pass them to the GUI on Linux.
outside() {
  local env_args=(
    HOME="$root"
    XDG_STATE_HOME="$root"
    SHEPRD_DEMO_HOME="$root/d"
    PATH=/usr/bin:/bin
  )
  local name
  for name in DISPLAY XAUTHORITY WAYLAND_DISPLAY XDG_RUNTIME_DIR XDG_SESSION_TYPE XDG_CURRENT_DESKTOP DBUS_SESSION_BUS_ADDRESS; do
    if [[ -n "${!name:-}" ]]; then
      env_args+=("$name=${!name}")
    fi
  done
  env -i "${env_args[@]}" "$binary" "$@"
}
inside() {
  env -i HOME="$profile/home" XDG_STATE_HOME="$profile/state" \
    XDG_CONFIG_HOME="$profile/config" PATH=/usr/bin:/bin "$binary" "$@"
}

cleanup() {
  [[ -n "$watcher" ]] && kill "$watcher" 2>/dev/null || true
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

# Sampled all through the tour, not only at its end, so a short-lived
# process or a connection that closed again is still seen. A sample every
# 0.2 seconds can miss what lasts less; nothing should appear at all.
seen="$root/seen"
: >"$seen"
(
  while kill -0 "$pid" 2>/dev/null; do
    pgrep -P "$pid" -l 2>/dev/null | sed 's/^/process: /' >>"$seen" || true
    lsof -nP -a -p "$pid" -i 2>/dev/null | tail -n +2 | sed 's/^/socket: /' >>"$seen" || true
    sleep 0.2
  done
) &
watcher=$!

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

kill "$watcher" 2>/dev/null || true
wait "$watcher" 2>/dev/null || true
watcher=""
failed=0
if [[ -s "$seen" ]]; then
  echo "demo-check: FAIL: the demo started processes or opened network sockets:" >&2
  sort -u "$seen" >&2
  failed=1
fi
entries=$(wc -l <"$profile/journal.jsonl" | tr -d ' ')
echo "demo-check: journal has $entries entries"
[[ $failed -eq 0 ]] && echo "demo-check: PASS: no process, no network socket"
exit "$failed"
