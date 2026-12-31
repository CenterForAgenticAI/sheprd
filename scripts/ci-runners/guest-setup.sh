#!/bin/bash
# Runs inside a CI VM as its runner user, copied there by host.sh: what
# ci.yml's jobs need that the Cirrus Labs base images lack, and the PATH the
# runner service starts jobs with. Safe to run again.

# Prefer the selected developer directory, then check each installed copy.
# Read the bundle version even when the license has not been accepted yet.
find_xcode() {
  local developer version
  for developer in "$@"; do
    [[ -n "$developer" && -x "$developer/usr/bin/xcodebuild" ]] || continue
    version="$(plutil -extract CFBundleShortVersionString raw "$developer/../Info.plist" 2>/dev/null)" || continue
    if [[ "$version" =~ ^[0-9]+([.][0-9]+)*$ ]] && (( 10#${version%%.*} >= 27 )); then
      echo "$developer"
      return 0
    fi
  done
  return 1
}

# Hold the same lock job-slot.py takes to enqueue a worker. The shell keeps
# fd 9 open until setup returns, even after Python exits. Bash 3.2 can pass
# its saved copy of fd 9 to a background process despite 9>&-. Unlock the
# shared open file description explicitly, even when setup fails.
with_mac_slot() {
  local status=0
  /usr/bin/python3 -IS -c '
import fcntl, sys
try:
    fcntl.flock(9, fcntl.LOCK_EX | fcntl.LOCK_NB)
except BlockingIOError:
    sys.exit("runner queue busy, run setup again when idle")' || return 1
  "$@" 9>&- || status=$?
  /usr/bin/python3 -IS -c 'import fcntl; fcntl.flock(9, fcntl.LOCK_UN)' || return 1
  return "$status"
} 9>>"$HOME/.local/state/mf-job-slot/lock"

# An admitted worker has already released the queue lock. Check for it
# under the lock, including when a runner update has renamed bin.
mac_runner_idle() {
  local status=0
  pgrep -f '[b]in([.][^/]+)?/Runner[.]Worker' >/dev/null || status=$?
  [[ "$status" == 1 ]]
}

# svc.sh records the LaunchAgent plist path in .service. Disable it across
# logins, then wait for both launchd and this runner's remaining processes.
# Runs in the runner's directory. A shared Mac keeps the other repository's
# listener online, so only its running jobs matter here, not its listener.
stop_mac_runner() {
  local target="$1" services own
  # Runner updates can change bin into bin.<version>.
  # shellcheck disable=SC2001 # The replacement needs the matched character.
  own="^$(sed 's/[][\\.*^$+?(){}|]/\\&/g' <<<"$PWD")/bin([.][^/]+)?/Runner[.](Listener|Worker)" || return 1
  if ! mac_runner_idle; then
    echo "runner busy, run setup again when idle" >&2
    return 1
  fi
  launchctl disable "$target" || return 1
  services="$(launchctl list | awk '{print $3}')" || return 1
  if grep -Fxq "${target##*/}" <<<"$services"; then
    if ! mac_runner_idle; then
      launchctl enable "$target" || return 1
      echo "runner became busy, run setup again when idle" >&2
      return 1
    fi
    launchctl bootout "$target" || return 1
  fi
  for _ in 1 2 3 4 5; do
    services="$(launchctl list | awk '{print $3}')" || return 1
    if ! grep -Fxq "${target##*/}" <<<"$services" && ! pgrep -f "$own" >/dev/null; then
      return 0
    fi
    sleep 1
  done
  echo "runner did not stop, skipping Xcode setup" >&2
  return 1
}

provision_mac_runner() {
  if [[ -f .shared-mac-slot ]]; then
    with_mac_slot prepare_offline_runner "$@"
  else
    prepare_offline_runner "$@"
  fi
}

# Run preparation only while offline. A failed attempt can be retried with
# the agent already unloaded.
prepare_offline_runner() {
  local plist label domain target
  plist="$(cat .service)" || return 1
  label="$(plutil -extract Label raw "$plist")" || return 1
  [[ -n "$label" && "$label" != */* ]] || { echo "invalid runner service label" >&2; return 1; }
  domain="gui/$(id -u)"
  target="$domain/$label"
  stop_mac_runner "$target" || return 1
  "$@" || { echo "Xcode setup failed, runner left disabled. Check Xcode 27 or later and rerun setup" >&2; return 1; }
  launchctl enable "$target" || return 1
  launchctl bootstrap "$domain" "$plist"
}

# Tests source the functions without provisioning the current machine.
[[ "${BASH_SOURCE[0]}" == "$0" ]] || return 0
set -euo pipefail

if [[ "$(uname -s)" == Darwin ]]; then
  export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/opt/homebrew/sbin:$PATH"
  export HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1
  # The update manifest tests read `brew --prefix openssl@3`; the release
  # script tests need Python 3.11 or later, ahead of the system's.
  brew list openssl@3 >/dev/null 2>&1 || brew install --quiet openssl@3 </dev/null
  python3 -c 'import sys; sys.exit(sys.version_info < (3, 11))' 2>/dev/null || brew install --quiet python </dev/null
  command -v jq >/dev/null || brew install --quiet jq </dev/null
  # What the iOS build and Moonframe's `swift` job run beside Xcode.
  for tool in just xcodegen swiftlint; do
    command -v "$tool" >/dev/null || brew install --quiet "$tool" </dev/null
  done
  job_path="$HOME/.cargo/bin:/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
  limit=100
else
  # scripts/install-linux-deps.sh runs in every job and needs it. pip is
  # how zizmor-action fetches zizmor, and the docs check builds a venv.
  sudo -n true || { echo "passwordless sudo is required" >&2; exit 1; }
  export DEBIAN_FRONTEND=noninteractive
  # Grow the root file system into a disk `tart set` enlarged.
  sudo growpart /dev/vda 1 >/dev/null 2>&1 || true
  sudo resize2fs /dev/vda1 >/dev/null 2>&1 || true
  # Ubuntu's cloud image has no swap, and one rustc of the app takes over
  # 5 GB: without it the kernel's OOM killer takes compilers, and the Tart
  # guest agent with them.
  if ! swapon --show=NAME --noheadings | grep -q .; then
    sudo fallocate -l "${SHEPRD_CI_SWAP_GB:-8}G" /swapfile && sudo chmod 600 /swapfile &&
      sudo mkswap /swapfile >/dev/null && sudo swapon /swapfile
    grep -q '^/swapfile ' /etc/fstab || echo '/swapfile none swap sw 0 0' | sudo tee -a /etc/fstab >/dev/null
  fi
  sudo apt-get update -qq
  sudo apt-get install -y -qq --no-install-recommends build-essential git curl ca-certificates python3 python3-pip python3-venv jq >/dev/null
  job_path="$HOME/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
  limit=70
  service() { sudo ./svc.sh "$1"; }
fi

if [[ ! -x "$HOME/.cargo/bin/rustup" ]]; then
  # The toolchain itself comes from rust-toolchain.toml on the first build.
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs |
    sh -s -- -y --no-modify-path --default-toolchain none --profile minimal >/dev/null 2>&1
fi

has_runtime() {
  xcrun simctl list runtimes | awk -v sdk="$1" '
    $1 == "iOS" && $2 == sdk && !/unavailable/ { found = 1 }
    END { exit !found }'
}

prepare_xcode() {
  local selected developer sdk
  unset DEVELOPER_DIR
  selected="$(xcode-select -p 2>/dev/null || true)"
  developer="$(find_xcode "$selected" /Applications/Xcode*.app/Contents/Developer)" || {
    echo "no Xcode 27 or later: install it in /Applications and rerun setup" >&2
    return 1
  }
  if [[ "$developer" != "$selected" ]]; then
    sudo -n xcode-select -s "$developer" || return 1
  fi
  xcodebuild -license check >/dev/null 2>&1 || sudo -n xcodebuild -license accept || return 1
  xcodebuild -checkFirstLaunchStatus >/dev/null 2>&1 || sudo -n xcodebuild -runFirstLaunch >/dev/null || return 1
  sdk="$(xcrun --sdk iphonesimulator --show-sdk-version)" || return 1
  if ! has_runtime "$sdk"; then
    xcodebuild -downloadPlatform iOS >/dev/null || return 1
    has_runtime "$sdk" || return 1
  fi
  xcode_state="$(xcodebuild -version | sed -n '1p'), " || return 1
}

cd "$HOME/actions-runner"
printf '%s\n' "$job_path" >.path
grep -q '^SHEPRD_CI_TARGET_LIMIT_GB=' .env 2>/dev/null || echo "SHEPRD_CI_TARGET_LIMIT_GB=$limit" >>.env
# The hook that fails every job not running members' code: a pull request
# from a fork can name these runners in its own copy of the workflow.
# The repositories whose jobs the hook lets run here, one per line; written
# first, as a job starting meanwhile reads it with the new hook.
printf '%s\n' sheprd-labs/sheprd >job-started.repositories
install -m 0755 /tmp/guest-job-started.sh job-started.sh
hook="ACTIONS_RUNNER_HOOK_JOB_STARTED=$PWD/job-started.sh"
if ! grep -qxF "$hook" .env 2>/dev/null; then
  { grep -v '^ACTIONS_RUNNER_HOOK_JOB_STARTED=' .env 2>/dev/null || true; echo "$hook"; } >.env.new
  mv .env.new .env
fi
# A runner older than job hooks ignores the variable and would run every job:
# its Worker names the variable (in .NET's UTF-16) only once it supports them.
PATH="$job_path" python3 -c '
import sys
worker = open("bin/Runner.Worker.dll", "rb").read()
sys.exit("ACTIONS_RUNNER_HOOK_JOB_STARTED".encode("utf-16-le") not in worker)' ||
  { echo "runner $(./config.sh --version 2>/dev/null) predates job hooks: update it" >&2; exit 1; }
# The installed hook must refuse a fork's pull request and let a member's run,
# with the PATH the runner gives it. It reads the event from its runner's
# work folder, so it runs from a scratch copy: the real one may hold the
# event of a job running now.
try_hook() {
  local dir status=0
  dir="$(mktemp -d)"
  mkdir -p "$dir/_work/_temp/_github_workflow"
  install -m 0755 job-started.sh "$dir/job-started.sh"
  cp job-started.repositories "$dir/"
  printf '{"repository":{"full_name":"sheprd-labs/sheprd"},"pull_request":{"head":{"repo":{"full_name":"%s"}},"user":{"type":"User"},"author_association":"%s"}}' \
    "$1" "$2" >"$dir/_work/_temp/_github_workflow/event.json"
  env PATH="$job_path" GITHUB_EVENT_NAME=pull_request GITHUB_REPOSITORY=sheprd-labs/sheprd \
    GITHUB_EVENT_PATH="$dir/_work/_temp/_github_workflow/event.json" "$dir/job-started.sh" >/dev/null 2>&1 || status=$?
  rm -rf "$dir"
  return "$status"
}
try_hook attacker/sheprd NONE && { echo "the job hook let a fork's pull request run" >&2; exit 1; }
try_hook sheprd-labs/sheprd MEMBER || { echo "the job hook refused a member's pull request" >&2; exit 1; }
# The runner reads .path and .env when it starts; restarting it would kill a
# job it runs, so a busy runner keeps its old settings until the next setup.
# host.sh shows only the last line, so the summary says which it was.
started_after_env() {
  local pid started
  pid="$(pgrep -f 'bin/Runner\.Listener' | head -1)"
  [[ -n "$pid" ]] || return 1
  started="$(date -d "$(ps -o lstart= -p "$pid")" +%s)"
  (( started >= $(stat -c %Y .env) ))
}
xcode_state=
if [[ "$(uname -s)" == Darwin ]]; then
  provision_mac_runner prepare_xcode
  hook_state="job hook on"
elif pgrep -f '[b]in/Runner[.]Worker' >/dev/null; then
  if started_after_env; then
    hook_state="job hook on (runner busy, not restarted)"
  else
    hook_state="job hook NOT on yet: runner busy, run setup again"
  fi
else
  service stop >/dev/null 2>&1 || true
  service start >/dev/null
  hook_state="job hook on"
fi
echo "$xcode_state$("$HOME/.cargo/bin/rustup" --version 2>/dev/null | head -1), $(PATH="$job_path" python3 --version), $(df -h / | tail -1 | awk '{print $4}') free, $hook_state"
