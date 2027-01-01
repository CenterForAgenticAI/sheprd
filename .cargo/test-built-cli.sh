#!/usr/bin/env bash
# Run the CLI suite against the optimized executable, without rebuilding the
# app with GPUI test support. Both Actions and Nix use ordinary source trees
# with no linked-worktree branch or PR number.
set -euo pipefail
target=${1:?expected a Rust target}
release="$PWD/target/$target/release"
test -x "$release/sheprd"
stage=$(mktemp -d "$PWD/target/cli-tests.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT

if [[ $# == 2 ]]; then
    # A warm CI target contains older builds as well. Cargo reports only
    # this invocation's files, including fresh dependencies it didn't rebuild.
    jq -r --arg dir "$release/" '
        select(.reason == "compiler-artifact") | .filenames[] |
        select(startswith($dir) and endswith(".rlib"))
    ' "$2" | while IFS= read -r lib; do
        ln -s "$lib" "$stage/"
    done
    # The normal Cargo runner gives hashed test executables a private home.
    suite="$stage/cli-${GITHUB_SHA:0:16}"
else
    # The Nix sandbox always has a clean target tree and GNU coreutils.
    find "$release" -name 'lib*-*.rlib' -exec ln -s -t "$stage" {} +
    suite="$stage/cli-tests"
fi

CARGO_BIN_EXE_sheprd="$release/sheprd" \
    HERDR_BUILD_WORKTREE=0 HERDR_BUILD_BRANCH='' HERDR_BUILD_PR='' \
    rustc --edition=2024 --test --target "$target" crates/sheprd-gpui/tests/cli.rs \
      -L "$stage" --extern serde_json --extern tempfile -o "$suite"

if [[ $# == 2 ]]; then
    python3 .cargo/test-home.py "$suite"
else
    "$suite"
fi
