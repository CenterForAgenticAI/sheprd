#!/bin/bash
# Runs inside a CI VM as its runner user, copied there by host.sh: what
# ci.yml's jobs need that the Cirrus Labs base images lack, and the PATH the
# runner service starts jobs with. Safe to run again.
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
  service() { ./svc.sh "$1"; }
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

# Any Mac may take an iOS or Swift job, so each needs Xcode 27 or later, ready
# to build for the simulator. Downloading Xcode takes an Apple account, so a
# VM without it is reported; what an installed one lacks is set up here. An
# Xcode already selected and new enough stays: a job may be building with it.
xcode_major() { DEVELOPER_DIR="${1:-}" xcodebuild -version 2>/dev/null | sed -n 's/^Xcode \([0-9]*\).*/\1/p'; }
prepare_xcode() {
  local app major
  major="$(xcode_major "$(xcode-select -p 2>/dev/null)")"
  if (( ${major:-0} < 27 )); then
    app="$(printf '%s\n' /Applications/Xcode*.app | sort -V | tail -1)"
    major="$(xcode_major "$app/Contents/Developer")"
    (( ${major:-0} >= 27 )) || { echo "no Xcode 27 or later in /Applications: use an image that has it, or copy it from another Mac" >&2; return 1; }
    sudo -n xcode-select -s "$app/Contents/Developer" || return 1
  fi
  xcodebuild -license check >/dev/null 2>&1 || sudo -n xcodebuild -license accept || return 1
  xcodebuild -checkFirstLaunchStatus >/dev/null 2>&1 || sudo -n xcodebuild -runFirstLaunch >/dev/null || return 1
  # The runtime of this Xcode's own SDK: it builds for no older one.
  # Not grep -q: it would end simctl early, which pipefail takes for a failure.
  xcrun simctl list runtimes | grep "^iOS $(xcrun --sdk iphonesimulator --show-sdk-version) " >/dev/null ||
    xcodebuild -downloadPlatform iOS >/dev/null || return 1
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
  if [[ "$(uname -s)" == Darwin ]]; then
    started="$(date -j -f '%a %b %d %T %Y' "$(ps -o lstart= -p "$pid")" +%s)"
    (( started >= $(stat -f %m .env) ))
  else
    started="$(date -d "$(ps -o lstart= -p "$pid")" +%s)"
    (( started >= $(stat -c %Y .env) ))
  fi
}
if pgrep -f '[b]in/Runner\.Worker' >/dev/null; then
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
# Last, so that a Mac without Xcode still has its hook; host.sh shows only the
# last line, so that line says what is missing.
xcode_state=
if [[ "$(uname -s)" == Darwin ]]; then
  prepare_xcode || { echo "Xcode is NOT ready, so iOS and Swift jobs will fail here; $hook_state" >&2; exit 1; }
  xcode_state="$(xcodebuild -version | head -1), "
fi
echo "$xcode_state$("$HOME/.cargo/bin/rustup" --version 2>/dev/null | head -1), $(PATH="$job_path" python3 --version), $(df -h / | tail -1 | awk '{print $4}') free, $hook_state"
