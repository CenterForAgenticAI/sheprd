#!/usr/bin/env bash
# Install the pinned cargo-deny release into DESTINATION after checking its
# SHA-256, and print its path. Keep the version the one cargo-deny-action runs
# in .github/workflows/supply-chain.yml, so pull requests and main agree.
set -euo pipefail
[[ $# == 1 ]] || { echo 'Usage: bash install-cargo-deny.sh DESTINATION_DIR' >&2; exit 2; }
version=0.22.2
name=cargo-deny-$version-x86_64-unknown-linux-musl
sha=9f831cfb5d03a5093c0810091a7bd3b5e4724a1288cbe5718d8ce8cef2590adf
[[ "$(uname -s)-$(uname -m)" == Linux-x86_64 ]] || { echo 'Only x86_64 Linux has a pinned cargo-deny' >&2; exit 1; }
mkdir -p -- "$1"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
curl -fsSL --proto '=https' --tlsv1.2 -o "$tmp/cargo-deny.tar.gz" \
    "https://github.com/EmbarkStudios/cargo-deny/releases/download/$version/$name.tar.gz"
printf '%s  %s\n' "$sha" "$tmp/cargo-deny.tar.gz" | sha256sum --check --quiet >&2
tar -xzf "$tmp/cargo-deny.tar.gz" -C "$tmp" "$name/cargo-deny"
install -m 0755 "$tmp/$name/cargo-deny" "$1/cargo-deny"
printf '%s\n' "$1/cargo-deny"
