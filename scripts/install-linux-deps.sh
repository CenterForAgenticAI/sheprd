#!/usr/bin/env bash
# Ubuntu 24.04, native x86_64 or ARM64. GPUI 0.2.2 defaults enable X11 and Wayland.
set -euo pipefail
# A developer and a CI runner need sudo; root in a container has none installed.
if [[ $EUID -eq 0 ]]; then sudo=(); else sudo=(sudo); fi
packages=(
  build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev
  libfreetype-dev libfontconfig1-dev fonts-dejavu-core libasound2-dev
  python3 jq zstd
)
# Skip apt when every package is already installed (e.g. warmed self-hosted
# runners) so transient Ubuntu mirror sync mismatches do not break CI.
missing=0
for pkg in "${packages[@]}"; do
  if ! dpkg-query -W -f='${Status}\n' "$pkg" 2>/dev/null | grep -qx 'install ok installed'; then
    missing=1
    break
  fi
done
if [[ $missing -eq 0 ]]; then
  exit 0
fi
"${sudo[@]}" apt-get update -o Acquire::Retries=3 -o Acquire::http::No-Cache=true -o Acquire::BrokenProxy=true
"${sudo[@]}" apt-get install --no-install-recommends -y "${packages[@]}"
