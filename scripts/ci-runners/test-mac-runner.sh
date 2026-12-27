#!/bin/bash
# Opt-in macOS test. Run on a logged-in development Mac without a CI runner.
# Uses a private LaunchAgent and real processes, never the user's runner.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=guest-setup.sh
source "$here/guest-setup.sh"

domain="gui/$(id -u)"
label=org.sheprd.test.runner-provisioning
target="$domain/$label"
launchctl print "$domain" >/dev/null
if launchctl print "$target" >/dev/null 2>&1 || pgrep -f '[b]in/Runner[.](Worker|Listener)' >/dev/null; then
  echo "run on a Mac without an active runner or test agent" >&2
  exit 1
fi
sandbox="$(mktemp -d)"
trap 'rm -rf "$sandbox"' EXIT
child=
stop_child() {
  if [[ -n "$child" ]]; then
    kill "$child" 2>/dev/null || true
    wait "$child" 2>/dev/null || true
    child=
  fi
}
cleanup() {
  stop_child
  launchctl bootout "$target" 2>/dev/null || true
  launchctl enable "$target" || echo "could not reset the test agent" >&2
  rm -rf "$sandbox"
}
mkdir "$sandbox/actions-runner"
cd "$sandbox/actions-runner"
plist="$PWD/$label.plist"
cat >"$plist" <<PLIST
<plist version="1.0"><dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key><array><string>/bin/sleep</string><string>60</string></array>
  <key>RunAtLoad</key><true/>
</dict></plist>
PLIST
echo "$plist" >.service
launchctl bootstrap "$domain" "$plist"
trap cleanup EXIT

# Check both the current login and whether the service can load next login.
assert_offline() {
  if launchctl print "$target" >/dev/null 2>&1; then
    echo "unexpectedly loaded $target" >&2
    return 1
  fi
  launchctl print-disabled "$domain" | grep -F "\"$label\" => disabled" >/dev/null
}

# Run a finite process with the command line the runner probes look for, in
# this runner's directory or the one given.
start_process() {
  (exec -a "${2:-$PWD/bin}/Runner.$1" /bin/sleep 30) &
  child=$!
  for _ in 1 2 3 4 5; do
    if pgrep -f "Runner[.]$1" | grep -Fx "$child" >/dev/null; then return 0; fi
    sleep 0.1
  done
  return 1
}

start_process Worker
if provision_mac_runner assert_offline 2>busy.log; then exit 1; fi
grep -F 'runner busy' busy.log
launchctl print "$target" >/dev/null
stop_child

# A lingering listener prevents preparation even after the agent unloads.
start_process Listener
if provision_mac_runner assert_offline 2>timeout.log; then exit 1; fi
grep -F 'runner did not stop' timeout.log
assert_offline
stop_child

# So does one from an updated runner's versioned directory.
start_process Listener "$PWD/bin.2.338.2"
if provision_mac_runner assert_offline 2>timeout.log; then exit 1; fi
grep -F 'runner did not stop' timeout.log
assert_offline
stop_child

# On a shared Mac even a versioned worker from the other repository blocks
# setup. Its listener alone can stay online while preparation holds the slot.
mkdir -p "$sandbox/.local/state/mf-job-slot"
touch .shared-mac-slot
start_process Worker "$PWD-moonframe/bin.2.338.2"
if HOME="$sandbox" provision_mac_runner assert_offline 2>other.log; then exit 1; fi
grep -F 'runner busy' other.log
stop_child

assert_exclusive() {
  assert_offline || return 1
  /usr/bin/python3 -IS -c '
import fcntl, os, sys
with open(os.path.expanduser("~/.local/state/mf-job-slot/lock"), "a") as lock:
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        sys.exit(0)
    sys.exit("setup did not lock the job queue")'
}
start_process Listener "$PWD-moonframe/bin"
HOME="$sandbox" provision_mac_runner assert_exclusive
unlink .shared-mac-slot
kill -0 "$child"
launchctl print "$target" >/dev/null
stop_child

# No Xcode in the sandbox. Failed discovery must leave the service disabled.
if provision_mac_runner find_xcode "$sandbox"/Xcode*.app/Contents/Developer 2>failed.log; then exit 1; fi
grep -F 'Xcode setup failed' failed.log
assert_offline
if HOME="$sandbox" /bin/bash "$here/guest-warm.sh" >warm.log 2>&1; then exit 1; fi
grep -F 'runner is offline' warm.log
assert_offline

# Recovery must still be offline during preparation, then load the agent.
provision_mac_runner assert_offline
launchctl print "$target" >/dev/null
echo "Mac runner lifecycle passed"
