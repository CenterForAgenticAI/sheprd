#!/bin/bash
# Runs on a Mac mini, copied there by runners.sh: applies each action to every
# CI VM the host keeps running through a LaunchAgent. macOS's bash 3.2.

wait_for_guests() {
  local i
  # A failed setup must not be followed by warm, which starts the runner.
  for ((i = 0; i < ${#pids[@]}; i++)); do
    if ! wait "${pids[i]}"; then
      echo "${guests[i]}: $action failed, skipping remaining changes" >&2
      skipped+="${guests[i]} "
      result=1
    fi
  done
}

[[ "${BASH_SOURCE[0]}" == "$0" ]] || return 0
set -euo pipefail
export PATH="/opt/homebrew/bin:$PATH"

here="$(cd "$(dirname "$0")" && pwd)"
uid="$(id -u)"
# The warm build runs detached inside the VM and logs there: a `tart exec`
# session can drop mid-build, and the guest agent then kills what it ran,
# before the build could restart the runner.
guest_log='$HOME/sheprd-ci-warm.log'

vms() {
  local plist
  for plist in "$HOME"/Library/LaunchAgents/com.sheprd.tartvm.*.plist; do
    [[ -f "$plist" ]] || continue
    plist="${plist##*/com.sheprd.tartvm.}"
    echo "${plist%.plist}"
  done
}

# darwin or linux, from `tart get`'s second line.
os_of() { tart get "$1" | awk 'NR == 2 { print $1 }'; }

# Anchored, so it never matches the pgrep itself.
warming() { tart exec "$1" pgrep -f '^/bin/bash /tmp/guest-warm.sh' >/dev/null 2>&1; }

warm_log() { tart exec "$1" /bin/bash -c "cat $guest_log 2>/dev/null" 2>/dev/null || true; }

# Waits for the VM's guest agent, which `tart exec` needs. An agent that died
# (a guest short of memory loses it) stays dead while the VM runs, so a VM
# that does not answer within a minute is restarted once through its agent.
wait_up() {
  local attempt
  for attempt in $(seq 1 100); do
    tart exec "$1" /usr/bin/true 2>/dev/null && return 0
    if [[ "$attempt" == 20 ]]; then
      echo "$1: guest agent not answering; restarting the VM"
      launchctl kickstart -k "gui/$uid/com.sheprd.tartvm.$1"
    fi
    sleep 3
  done
  echo "$1: not answering" >&2
  return 1
}

copy_in() {
  local file
  for file in guest-setup.sh guest-warm.sh guest-job-started.sh guest-cache.sh sccache-wrap.sh; do
    tart exec -i "$1" /bin/bash -c "cat > /tmp/$file" < "$here/$file" || return 1
  done
}

resize() {
  local vm="$1" cpu memory disk label="com.sheprd.tartvm.$1"
  if [[ "$(os_of "$vm")" == darwin ]]; then
    cpu="${MACOS_CPU:-5}" memory="${MACOS_MEMORY_MB:-14336}" disk="${MACOS_DISK_GB:-140}"
  else
    cpu="${LINUX_CPU:-4}" memory="${LINUX_MEMORY_MB:-8192}" disk="${LINUX_DISK_GB:-100}"
  fi
  if tart get "$vm" | awk -v c="$cpu" -v m="$memory" -v d="$disk" 'NR == 2 && $2 == c && $3 == m && $4 == d { found = 1 } END { exit !found }'; then
    echo "$vm: already $cpu cpu, $memory MB, $disk GB"
    return 0
  fi
  launchctl bootout "gui/$uid/$label" 2>/dev/null || true
  local _
  for _ in $(seq 1 60); do
    tart list | grep -q " $vm .*stopped" && break
    sleep 2
  done
  # A disk only grows; the guest grows its file system on the next boot.
  tart set "$vm" --cpu "$cpu" --memory "$memory" --disk-size "$disk"
  launchctl bootstrap "gui/$uid" "$HOME/Library/LaunchAgents/$label.plist"
  wait_up "$vm"
  echo "$vm: $cpu cpu, $memory MB, $disk GB"
}

setup() {
  wait_up "$1"
  copy_in "$1"
  tart exec "$1" /bin/bash /tmp/guest-setup.sh </dev/null 2>&1 | tail -1 | awk -v vm="$1" '{print vm ": " $0}'
}

# The cache's settings, keys included: the host's own file, else those of the
# first VM that has them, so the keys never leave the host.
cache_settings() {
  local vm file="$HOME/.config/sccache-runners.env"
  if [[ -r "$file" ]]; then
    cat "$file"
    return
  fi
  for vm in $(vms); do
    # Over stdin: the VM may not have the script yet.
    tart exec -i "$vm" /bin/bash -c 'f="$(mktemp)" && cat >"$f" && /bin/bash "$f" export; s=$?; rm -f "$f"; exit "$s"' \
      <"$here/guest-cache.sh" 2>/dev/null && return 0
  done
  return 1
}

cache() {
  if [[ ! -s "$settings" ]]; then
    echo "$1: no cache settings on this host, builds go without the cache"
    return 1
  fi
  wait_up "$1" || return 1
  copy_in "$1" || return 1
  tart exec -i "$1" /bin/bash /tmp/guest-cache.sh apply <"$settings" 2>&1 | sed "s/^/$1: /"
}

warm() {
  local vm="$1"
  wait_up "$vm"
  copy_in "$vm"
  # Started detached inside the VM, so neither this session nor the guest
  # agent's ends it; the guest script restarts the runner when it ends.
  # setsid on Linux leaves the agent's session; macOS's agent lets nohup be.
  tart exec "$vm" /bin/bash -c "
    if command -v setsid >/dev/null; then detach='setsid -f'; else detach=nohup; fi
    \$detach /bin/bash /tmp/guest-warm.sh </dev/null >$guest_log 2>&1 &"
  echo "$vm: warming, log ~/sheprd-ci-warm.log in the VM"
}

status() {
  local vm="$1" size runner last log cache
  size="$(tart get "$vm" | awk 'NR == 2 { print $2 " cpu, " $3 " MB, " $4 " GB, " $NF }')"
  # Reading a log must not end the script under `set -e`: none may exist yet.
  log="$(warm_log "$vm")"
  if warming "$vm"; then
    last="warming: $(grep -E '^[0-9]+m exit=' <<<"$log" | tail -1 || true)"
  elif [[ -n "$log" ]]; then
    last="$(grep -E '^(main at|[0-9]+m exit=[1-9]|target/|the runner)' <<<"$log" | tr '\n' ' ' || true)"
  else
    last="never warmed"
  fi
  # Asks the service manager, not svc.sh, whose status quotes old log lines.
  # svc.sh stop unloads the macOS agent, so an unlisted runner is stopped.
  runner="$(tart exec "$vm" /bin/bash -c '
    if [[ "$(uname -s)" == Darwin ]]; then
      # A shared guest also lists the runner of the other repository.
      label="$(basename "$(cat ~/actions-runner/.service)" .plist)"
      launchctl list | awk -v label="$label" "\$3 == label { print (\$1 == \"-\") ? \"stopped\" : \"running\"; found = 1 } END { if (!found) print \"stopped\" }"
    else
      systemctl is-active "$(cat ~/actions-runner/.service)" 2>/dev/null | sed "s/^inactive$/stopped/; s/^active$/running/"
    fi' 2>/dev/null || echo unreachable)"
  # The runner reads its .env, and so the job hook, only when it starts.
  hook="$(tart exec "$vm" /bin/bash -c '
    cd ~/actions-runner 2>/dev/null && grep -q "^ACTIONS_RUNNER_HOOK_JOB_STARTED=" .env 2>/dev/null ||
      { echo "NO job hook"; exit 0; }
    pid="$(pgrep -f "^$PWD/bin[^/]*/Runner\.Listener" | head -1)"
    [[ -n "$pid" ]] || { echo "job hook set"; exit 0; }
    if [[ "$(uname -s)" == Darwin ]]; then
      started="$(date -j -f "%a %b %d %T %Y" "$(ps -o lstart= -p "$pid")" +%s)" changed="$(stat -f %m .env)"
    else
      started="$(date -d "$(ps -o lstart= -p "$pid")" +%s)" changed="$(stat -c %Y .env)"
    fi
    if (( started >= changed )); then state="job hook on"; else state="job hook NOT on: restart the runner"; fi
    last="$(grep -l "job-started\.sh" _diag/Worker_*.log 2>/dev/null | tail -1)"
    last="${last##*Worker_}"
    echo "$state${last:+, last ran ${last%.log}}"' 2>/dev/null || echo "job hook unknown")"
  # A runner without the cache still builds, only slower, so say so here.
  cache="$(tart exec "$vm" /bin/bash -c '
    without="" found=""
    for runner in ~/actions-runner*; do
      [[ -f "$runner/.runner" ]] || continue
      found=1
      grep -qs "^RUSTC_WRAPPER=.*/sccache$" "$runner/.env" || without+=" ${runner##*/}"
    done
    if [[ -n "$found" && -z "$without" ]]; then echo "cache on"; else echo "NO cache:$without"; fi' \
    2>/dev/null || echo "cache unknown")"
  echo "$vm: $size; runner $runner; $hook; $cache; $last"
}

# A VM skipped because it was warming stays skipped for the later actions
# too: its build may end meanwhile, and `setup warm` would then warm it again.
skipped=" "
result=0
for action in "$@"; do
  pids=()
  guests=()
  if [[ "$action" == cache ]]; then
    settings="$(umask 077; mktemp)"
    trap 'rm -f "$settings"' EXIT
    cache_settings >"$settings" || : >"$settings"
  fi
  for vm in $(vms); do
    if [[ "$action" != status && "$action" != wait ]]; then
      [[ "$skipped" == *" $vm "* ]] && continue
      if warming "$vm"; then
        echo "$vm: a warm build is running; skipped"
        skipped+="$vm "
        continue
      fi
    fi
    case "$action" in
      resize | setup)
        "$action" "$vm" &
        pids+=("$!")
        guests+=("$vm")
        ;;
      # A VM whose cache fails still builds, so it is warmed all the same.
      cache) cache "$vm" || { echo "$vm: cache failed" >&2; result=1; } ;;
      warm) warm "$vm" ;;
      status) status "$vm" ;;
      wait) while warming "$vm"; do sleep 30; done ;;
      *) echo "unknown action: $action" >&2; exit 64 ;;
    esac
  done
  wait_for_guests
  [[ "$action" == wait ]] && for vm in $(vms); do status "$vm"; done
done
exit "$result"
