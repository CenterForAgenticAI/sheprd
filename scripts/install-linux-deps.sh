#!/usr/bin/env bash
# The native libraries Sheprd links against on Linux, installed by the system
# package manager. GPUI 0.2.2 defaults enable X11 and Wayland; the app also
# needs GTK3 and WebKitGTK 4.1 for its browser panes, ALSA for Rodio/CPAL
# audio, EGL for the GPU context, and lld as the linker.
#
# Ubuntu 24.04 (x86_64 or ARM64) is what CI and the release builders run.
# openSUSE Tumbleweed builds natively too: the zypper branch below carries the
# same libraries under their RPM names.
set -euo pipefail

# A developer and a CI runner need sudo; root in a container has none installed.
if [[ $EUID -eq 0 ]]; then sudo=(); else sudo=(sudo); fi

if command -v zypper >/dev/null 2>&1; then
  packages=(
    # Cargo builds the git dependencies and the C and C++ sources several
    # crates vendor (SQLite, Luau), so a compiler, make, git and pkg-config
    # come before the library headers.
    gcc gcc-c++ make pkgconf-pkg-config git
    libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel
    freetype2-devel fontconfig-devel dejavu-fonts
    alsa-devel
    gtk3-devel webkitgtk3-devel
    # khronos-egl declares `#[link(name = "EGL")]`, so linking the app needs the
    # development symlinks, not just the runtime library.
    libglvnd-devel
    # clang ships libclang, which bindgen loads for sheprd-share-viewer. lld is
    # what CI links ARM64 Linux builds with (`-C link-arg=-fuse-ld=lld`), where
    # GNU ld runs out of memory linking the workspace's test targets in parallel.
    clang lld
    # python3 and jq: the usage-provider tests exercise each JSON parser, and
    # the manifest tests shell out to the openssl CLI (see README). python3 is
    # a virtual provide here: Tumbleweed ships the interpreter in a versioned
    # package, python313 today.
    python3 jq openssl zstd
  )
  # An installed system is the common case in a warmed build container, so check
  # before resolving: zypper reads the metadata of every enabled repository, and
  # a mirror out of sync would stop an unrelated build. --whatprovides because
  # the list carries virtual provides as well as package names.
  if rpm -q --whatprovides "${packages[@]}" >/dev/null 2>&1; then
    exit 0
  fi
  "${sudo[@]}" zypper --non-interactive install --no-recommends "${packages[@]}"
  exit 0
fi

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
"${sudo[@]}" apt-get -o Acquire::Retries=3 -o Acquire::http::No-Cache=true update
"${sudo[@]}" apt-get -o Acquire::Retries=3 install --no-install-recommends -y "${packages[@]}"
