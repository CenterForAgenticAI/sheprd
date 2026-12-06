#!/usr/bin/env bash
# Ubuntu 24.04, native x86_64 or ARM64. GPUI 0.2.2 defaults enable X11 and Wayland.
set -euo pipefail
packages=(
  build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev
  libfreetype-dev libfontconfig1-dev fonts-dejavu-core libasound2-dev
  libgtk-3-dev libwebkit2gtk-4.1-dev lld
  python3 jq zstd
)
# Warmed self-hosted runners already carry every package; skip apt-get when all
# are installed so a stale Ubuntu mirror sync does not break unrelated jobs.
if command -v dpkg-query >/dev/null 2>&1; then
  installed=$(dpkg-query -W -f='${Status}\n' "${packages[@]}" 2>/dev/null \
    | grep -cx 'install ok installed' || true)
  if [[ $installed -eq ${#packages[@]} ]]; then
    exit 0
  fi
fi
# A developer and a CI runner need sudo; root in a container has none installed.
if [[ $EUID -eq 0 ]]; then sudo=(); else sudo=(sudo); fi
"${sudo[@]}" apt-get -o Acquire::Retries=3 -o Acquire::http::No-Cache=true update
"${sudo[@]}" apt-get -o Acquire::Retries=3 install --no-install-recommends -y "${packages[@]}"
