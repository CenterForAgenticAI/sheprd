#!/usr/bin/env bash
# Builds SheprdHostSharing, the Swift app that shares this Mac with agents
# (macos/sheprd-host-sharing), for one Rust target triple, beside that
# target's release binaries: target/TARGET/release/SheprdHostSharing.
set -euo pipefail
source "$(dirname -- "$0")/common.sh"
[[ $# == 1 ]] || fail 'Usage: bash build-host-sharing.sh TARGET'
[[ $(uname -s) == Darwin ]] || fail 'macOS required'
case $1 in
    aarch64-apple-darwin) arch=arm64 ;;
    x86_64-apple-darwin) arch=x86_64 ;;
    *) fail "Unsupported target: $1" ;;
esac
cd -- "$release_root"
out=target/$1/release
mkdir -p "$out"
xcrun swiftc -O -swift-version 5 -target "$arch-apple-macos${MACOSX_DEPLOYMENT_TARGET:-14.2}" \
    macos/sheprd-host-sharing/*.swift macos/sheprd-machine-agent/Input.swift -o "$out/SheprdHostSharing"
printf '%s\n' "$out/SheprdHostSharing"
