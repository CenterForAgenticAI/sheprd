#!/usr/bin/env bash
# Cargo's test runner on Linux CI (CARGO_TARGET_<triple>_RUNNER): runs a test
# binary holding thousands of tests as several processes, one after another.
#
# A test process keeps much of the memory its tests used, and sheprd-gpui's
# library runs over 11,000 of them. Late on, that one process filled the
# self-hosted ARM64 VMs' 8 GB of memory and 8 GB of swap: its last tests took
# minutes each, until the kernel killed it, and the runner with it. Splitting
# it returns the memory in between.
#
# Every test still runs, in one part or another, and a failing part does not
# keep the next from running. Anything else, a smaller test binary, one given
# arguments, or `cargo run`, runs as if this were not here.
set -euo pipefail

most="${SHEPRD_CI_TESTS_PER_PROCESS:-3000}"
[[ "$most" =~ ^[1-9][0-9]*$ ]] || { echo "SHEPRD_CI_TESTS_PER_PROCESS must be a positive whole number" >&2; exit 1; }

binary="$1"
shift
name="${binary##*/}"
# Only libtest's own binaries understand `--list`, and only this one is large.
if [[ $# -gt 0 || "$name" != sheprd_gpui-* ]]; then
  exec "$binary" "$@"
fi

listed="$("$binary" --list --format terse)"
tests=()
while IFS= read -r line; do
  [[ "$line" == *": test" ]] && tests+=("${line%: test}")
done <<< "$listed"
count=${#tests[@]}
if ((count <= most)); then
  exec "$binary"
fi

parts=$(((count + most - 1) / most))
echo "Running $count tests of $name in $parts processes"
failed=0
for ((part = 0; part < parts; part++)); do
  # Every n-th test, so that a module of heavy tests is shared out.
  names=()
  for ((i = part; i < count; i += parts)); do
    names+=("${tests[i]}")
  done
  echo "Part $((part + 1)) of $parts"
  status=0
  "$binary" --exact "${names[@]}" || status=$?
  if ((status != 0)); then
    echo "Part $((part + 1)) of $parts failed with status $status" >&2
    failed=$status
  fi
done
exit "$failed"
