#!/usr/bin/env bash
# SCOPE is --workspace or a list of -p NAME pairs from scripts/ci-scope.py.
set -euo pipefail
read -ra scope <<< "${SCOPE:?}"
args=(--locked "${scope[@]}")
if [[ ${FEATURES:?} == all ]]; then
    args+=(--all-features)
fi

# Nextest starts the runner once per test. Build the native launcher once
# per CI job and scope the override to nextest, leaving Cargo's runner intact.
runner_dir=$(mktemp -d .cargo/nextest-XXXXXXXX)
trap 'rm -rf "$runner_dir"' EXIT
host=$(rustc --print host-tuple)
runner_var="CARGO_TARGET_$(tr '[:lower:]-' '[:upper:]_' <<< "$host")_RUNNER"
runner="$runner_dir/test-home"
if [[ $host == *-windows-* ]]; then runner+=.exe; fi
SHEPRD_RUNNER_VAR="$runner_var" rustc --edition=2024 .cargo/test-home.rs -o "$runner"
nextest=(cargo nextest run --profile ci)
if [[ $SCOPE != --workspace ]]; then nextest+=(--no-tests=pass); fi
env "$runner_var=./$runner" "${nextest[@]}" "${args[@]}"

# A scoped job can select crates with no tests or only binary targets.
if [[ $SCOPE != --workspace ]]; then
    # Cargo rejects --doc when the selection has no library targets.
    libraries=$(cargo metadata --locked --no-deps --format-version 1 |
        jq -r '.packages[] | select(any(.targets[]; .doctest)) | .name')
    if ! grep -Fxf <(printf '%s\n' "${scope[@]}") <<< "$libraries" >/dev/null; then
        exit 0
    fi
fi
cargo test --doc "${args[@]}"
