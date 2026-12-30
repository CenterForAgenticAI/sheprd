#!/bin/bash
# Run on macOS. Real processes, an isolated queue, no launchd or GitHub jobs.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=../guest-setup.sh
source "$here/../guest-setup.sh"
if launchctl print "gui/$(id -u)/com.moonframe.runner-exclusive" >/dev/null 2>&1; then
  echo "The old scheduler would react to the test workers. Stop it first." >&2
  exit 1
fi
root=$(mktemp -d)
pids=()
cleanup() {
  for pid in $(jobs -pr); do kill "$pid" 2>/dev/null || true; done
  rm -rf "$root"
}
trap cleanup EXIT
root=$(cd "$root" && pwd -P)
mkdir -p "$root/.local/bin" "$root/actions-runner/bin" "$root/actions-runner/bin.2.338.2"
cp "$here/../job-slot.py" "$root/.local/bin/"
cd "$root"
# A worker remains alive after its child hook has returned. Give it the
# actual executable basename so ps exercises the same ancestry lookup.
xcrun clang -Wall -Werror -x c - -o actions-runner/bin/Runner.Worker <<'WORKER'
#include <fcntl.h>
#include <stdlib.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc != 2 || chdir(argv[1]) != 0) return 1;
    alarm(30);
    if (close(creat("ready", 0600))) return 1;
    if (access("previous", F_OK) && system("/usr/bin/python3 -IS ../.local/bin/job-slot.py >log")) return 1;
    if (close(creat("admitted", 0600))) return 1;
    while (access("done", F_OK)) usleep(50000);
    return 0;
}
WORKER
cp actions-runner/bin/Runner.Worker actions-runner/bin.2.338.2/

await_file() {
  for ((n=0; n<100; n++)); do
    [[ -e $1 ]] && return
    sleep 0.1
  done
  echo "Timed out waiting for $1" >&2
  exit 1
}
start() {
  mkdir -p "$2"
  "$root/actions-runner/$1/Runner.Worker" "$2" &
  pids+=("$!")
  await_file "$2/ready"
}
waiting() {
  for ((n=0; n<100; n++)); do
    if grep -q 'Waiting for' "$1/log" 2>/dev/null; then return; fi
    sleep 0.1
  done
  echo "Failed to queue $1" >&2
  exit 1
}

mkdir previous
touch previous/previous
start bin.2.338.2 previous
await_file previous/admitted
/usr/bin/python3 -IS .local/bin/job-slot.py --seed
if /usr/bin/python3 -IS .local/bin/job-slot.py 2>/dev/null; then exit 1; fi
start bin cancelled
waiting cancelled
start bin next
waiting next
start bin.2.338.2 last
waiting last
# Cancel a job that is still waiting, while the first one owns the slot.
kill -KILL "${pids[1]}"
wait "${pids[1]}" 2>/dev/null || true
[[ ! -e cancelled/admitted && ! -e next/admitted && ! -e last/admitted ]]
touch previous/done
await_file next/admitted
[[ ! -e last/admitted ]]
# Then cancel the job that owns it.
kill -KILL "${pids[2]}"
wait "${pids[2]}" 2>/dev/null || true
await_file last/admitted
touch last/done
wait "${pids[3]}"
start bin fresh
await_file fresh/admitted
touch fresh/done
wait "${pids[4]}"

# A second setup cannot get in. A job accepted after the idle check must
# wait through preparation, even if preparation ultimately fails.
during_setup() {
  if with_mac_slot true 2>contender.log; then return 1; fi
  grep -q 'runner queue busy' contender.log || return 1
  start bin arriving
  await_file arriving/log
  [[ ! -e arriving/admitted && ! -s arriving/log ]] || return 1
  touch preparation-finished
  return 1
}
if HOME="$root" with_mac_slot during_setup; then exit 1; fi
[[ -e preparation-finished ]]
await_file arriving/admitted
touch arriving/done
wait "${pids[5]}"
echo "Live handoff, FIFO, cancellation, stale owner, ancestry and setup exclusion checks passed."
