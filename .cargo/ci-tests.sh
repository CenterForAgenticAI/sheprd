#!/usr/bin/env bash
# SCOPE is --workspace or a list of -p NAME pairs from scripts/ci-scope.py.
set -euo pipefail
read -ra scope <<< "${SCOPE:?}"
args=(--locked "${scope[@]}")
if [[ ${FEATURES:?} == all ]]; then
    args+=(--all-features)
fi

# A scoped job can select crates with no tests or only binary targets.
if [[ $SCOPE == --workspace ]]; then
    cargo nextest run --profile ci "${args[@]}"
else
    cargo nextest run --profile ci --no-tests=pass "${args[@]}"
    # Cargo rejects --doc when the selection has no library targets.
    libraries=$(cargo metadata --locked --no-deps --format-version 1 |
        jq -r '.packages[] | select(any(.targets[]; .doctest)) | .name')
    if ! grep -Fxf <(printf '%s\n' "${scope[@]}") <<< "$libraries" >/dev/null; then
        exit 0
    fi
fi
cargo test --doc "${args[@]}"
