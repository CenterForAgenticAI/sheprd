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

# Actions and Nix build sheprd-gpui with its default features. rustc does
# not read Cargo.toml, so make the CLI suite's feature choices explicit.
CARGO_BIN_EXE_sheprd="$release/sheprd" \
    HERDR_BUILD_WORKTREE=0 HERDR_BUILD_BRANCH='' HERDR_BUILD_PR='' \
    rustc --edition=2024 --test --target "$target" crates/sheprd-gpui/tests/cli.rs \
      --cfg 'feature="moonframe"' --check-cfg 'cfg(test)' -Dunexpected_cfgs \
      --check-cfg 'cfg(feature, values("moonframe", "integration-test"))' \
      -L "$stage" --extern serde_json --extern tempfile -o "$suite"

"$suite" --list > "$stage/tests"
for test in moonframes_agent_servers_are_reached_through_this_executable native_test_flag_is_rejected_in_normal_builds; do
    grep -Fxq "$test: test" "$stage/tests" || {
        echo "Missing optimized CLI test: $test" >&2
        exit 1
    }
done

if [[ $# == 2 ]]; then
    python3 .cargo/test-home.py "$suite"
else
    "$suite"
fi
