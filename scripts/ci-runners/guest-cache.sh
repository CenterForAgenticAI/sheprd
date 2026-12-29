#!/bin/bash
# Runs inside a CI VM as its runner user, copied there by host.sh with
# guest-setup.sh and sccache-wrap.sh: gives the VM's runners the shared
# compile cache (docs/self-hosted-runners.md, "The compile cache").
#
#   guest-cache.sh apply    install sccache, the wrapper and the settings read
#                           from stdin, and point each runner at them
#   guest-cache.sh export   print a configured VM's settings, keys included
#
# Settings are NAME=value lines: the cache's AWS_* keys, SCCACHE_ENDPOINT,
# SCCACHE_BUCKET and other SCCACHE_* options. Nothing prints them but export.
# Safe to run again: a runner that already has them is not restarted.

wrapper="$HOME/.local/lib/sccache-wrap/sccache"
keys="$HOME/.config/sccache-aws.env"
version=v0.23.0

# The repository a runner directory serves, as OWNER/NAME. An organization's
# runner is registered without one, and serves what its job hook allows.
repository() {
  local url allowed
  url="$(sed -n 's|.*"gitHubUrl": *"https://github.com/\([^"]*\)".*|\1|p' "$1/.runner")"
  url="${url%/}"
  if [[ "$url" == */* ]]; then
    echo "$url"
    return
  fi
  allowed="$(grep -v '^[[:space:]]*$' "$1/job-started.repositories" 2>/dev/null)"
  [[ -n "$allowed" && "$allowed" != *$'\n'* ]] || return 1
  echo "$allowed"
}

# Where a repository's entries go in the shared cache.
prefix_for() {
  case "$1" in
    sheprd-labs/sheprd) echo /sheprd/ ;;
    moonframehq/moonframe) echo moonframe ;;
    *) return 1 ;;
  esac
}

export_settings() {
  local env
  [[ -r "$keys" ]] || return 1
  for env in "$HOME"/actions-runner*/.env; do
    grep -qs '^RUSTC_WRAPPER=.*sccache' "$env" && grep -q '^SCCACHE_BUCKET=' "$env" || continue
    # awk ends each file's last line, which cat would join to the next.
    awk 1 "$keys"
    grep '^SCCACHE_' "$env" | grep -vE '^SCCACHE_(ENDPOINT|S3_KEY_PREFIX)='
    return 0
  done
  return 1
}

install_sccache() {
  local arch sum name tmp status=0
  # The two places sccache-wrap.sh looks.
  [[ -x "$HOME/.local/bin/sccache" || -x /opt/homebrew/bin/sccache ]] && return 0
  if [[ "$(uname -s)" == Darwin ]]; then
    HOMEBREW_NO_AUTO_UPDATE=1 /opt/homebrew/bin/brew install --quiet sccache </dev/null >/dev/null
    return
  fi
  arch="$(uname -m)"
  case "$arch" in
    x86_64) sum=14a7dbbc66390341a5107c442d01e2c79b384d9730eaa5e480c7fbb75133fecb ;;
    aarch64) sum=1fbb6f1e11cd2ffff123b448c45d4b436f79f308a7134a9f1bfb3f1138109007 ;;
    *) echo "no sccache for $arch" >&2; return 1 ;;
  esac
  name="sccache-$version-$arch-unknown-linux-musl"
  tmp="$(mktemp -d)" || return 1
  { curl --proto '=https' -fsSL -m 120 -o "$tmp/sccache.tar.gz" \
      "https://github.com/mozilla/sccache/releases/download/$version/$name.tar.gz" &&
    echo "$sum  $tmp/sccache.tar.gz" | sha256sum -c --quiet - &&
    tar -xzf "$tmp/sccache.tar.gz" -C "$tmp" "$name/sccache" &&
    mkdir -p "$HOME/.local/bin" &&
    install -m 755 "$tmp/$name/sccache" "$HOME/.local/bin/sccache"; } || status=1
  rm -rf "$tmp"
  return "$status"
}

# Compiles C twice through the wrapper with a runner's settings, on an sccache
# server of its own: the second must come from the cache. The wrapper alone
# would hide a cache that is down, as it then runs the compiler itself.
cache_works() {
  local tmp stats status=0
  tmp="$(mktemp -d)" || return 1
  (
    cd "$tmp" || exit 1
    while IFS= read -r line; do
      case "$line" in SCCACHE_*=*) export "${line?}" ;; esac
    done <"$1"
    export TMPDIR="$tmp" SCCACHE_SERVER_PORT=14229 SCCACHE_IDLE_TIMEOUT=60
    echo 'int runner_cache_probe(void) { return 1; }' >probe.c
    "$wrapper" cc -c probe.c -o probe.o && rm probe.o &&
      "$wrapper" cc -c probe.c -o probe.o && [[ -s probe.o ]] &&
      # Read whole first: sccache fails when grep -q closes a pipe on it.
      stats="$("$wrapper" --show-stats)" &&
      grep -qE '^Cache hits \(C/C\+\+\) +[1-9]' <<<"$stats"
    status=$?
    "$wrapper" --stop-server >/dev/null 2>&1
    exit "$status"
  ) >"$tmp/log" 2>&1 || status=1
  [[ "$status" == 0 ]] || tail -3 "$tmp/log" >&2
  rm -rf "$tmp"
  return "$status"
}

# For guest-warm.sh, which builds with the runner stopped: the build settings
# of its .env, so the build fills and uses the cache as a job would. Its
# server is its own: one left for another repository's job would file that
# job's entries under this one's prefix.
load_build_env() {
  local line
  while IFS= read -r line; do
    case "$line" in SCCACHE_*=* | CARGO_INCREMENTAL=* | RUSTC_WRAPPER=*) export "${line?}" ;; esac
  done < <(awk 1 "$1")
  export SCCACHE_SERVER_PORT=14230
}

stop_build_cache() { [[ -z "${RUSTC_WRAPPER:-}" ]] || "$RUSTC_WRAPPER" --stop-server >/dev/null 2>&1; }

swap_env() { mv .env.cache .env; }

# Whether the service manager runs the runner whose directory this is.
online() {
  if [[ "$(uname -s)" == Darwin ]]; then
    launchctl list "$(plutil -extract Label raw "$(cat .service)")" >/dev/null 2>&1
  else
    systemctl is-active --quiet "$(cat .service)"
  fi
}

# Runs in a runner's directory. The runner reads .env only when it starts, so
# a running one is stopped for the change, never while a job runs.
load_env() {
  local unit
  # A runner left offline stays offline.
  if ! online; then
    swap_env
    return
  fi
  if [[ "$(uname -s)" == Darwin ]]; then
    provision_mac_runner swap_env
    return
  fi
  unit="$(cat .service)" || return 1
  if pgrep -f '[b]in([.][^/]+)?/Runner[.]Worker' >/dev/null; then
    echo "runner busy, run cache again when idle" >&2
    return 1
  fi
  sudo systemctl stop "$unit" || return 1
  swap_env || { sudo systemctl start "$unit"; return 1; }
  sudo systemctl start "$unit"
}

# Runs in a runner's directory, with the settings file, its repository and that
# repository's prefix. Returns 2 when the cache did not work.
configure() {
  local settings="$1" prefix="$3" offline=""
  {
    grep -vE '^(SCCACHE_|AWS_|CARGO_INCREMENTAL=|RUSTC_WRAPPER=)' .env | awk 1
    # sccache does not cache incremental builds. The keys stay out of .env,
    # which every job inherits.
    echo CARGO_INCREMENTAL=0
    grep '^SCCACHE_' "$settings" | grep -vE '^SCCACHE_(ENDPOINT|S3_KEY_PREFIX)='
    echo "SCCACHE_S3_KEY_PREFIX=$prefix"
    echo "RUSTC_WRAPPER=$wrapper"
  } >.env.cache
  if cmp -s <(sort .env) <(sort .env.cache); then
    rm .env.cache
    online || offline=", runner offline"
    echo "$2: cache already on$offline"
    return 0
  fi
  if ! cache_works "$PWD/.env.cache"; then
    rm .env.cache
    echo "$2: the cache does not work from here, runner unchanged" >&2
    return 2
  fi
  if ! load_env; then
    rm -f .env.cache
    online || echo "$2: runner left offline: run setup, or start its service" >&2
    return 1
  fi
  online || offline=", runner offline"
  echo "$2: cache on$offline"
}

apply() {
  local settings="$1" here="$2" name dir repo prefix code status=0
  local new_keys=false worked=false failed=false
  for name in AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY SCCACHE_ENDPOINT SCCACHE_BUCKET; do
    grep -q "^$name=." "$settings" || { echo "the cache settings lack $name" >&2; return 1; }
  done
  install_sccache || { echo "could not install sccache" >&2; return 1; }
  # Settings already here win: this VM may reach the cache another way.
  if [[ ! -e "$keys" ]]; then
    mkdir -p "${keys%/*}" || return 1
    grep -E '^(AWS_[A-Z_]+|SCCACHE_ENDPOINT)=' "$settings" >"$keys" || { rm -f "$keys"; return 1; }
    new_keys=true
  fi
  # A rename, as a job may be running the installed wrapper.
  mkdir -p "${wrapper%/*}" && install -m 755 "$here/sccache-wrap.sh" "$wrapper.new" &&
    mv "$wrapper.new" "$wrapper" || return 1
  for dir in "$HOME"/actions-runner*; do
    [[ -f "$dir/.runner" && -f "$dir/.env" && -f "$dir/.service" ]] || continue
    if ! repo="$(repository "$dir")"; then
      echo "${dir##*/}: cannot tell which repository it serves, runner unchanged" >&2
      status=1
      continue
    fi
    prefix="$(prefix_for "$repo")" || { echo "$repo: no place in the cache, skipped"; continue; }
    code=0
    (cd "$dir" && configure "$settings" "$repo" "$prefix") || code=$?
    [[ "$code" == 0 ]] || status=1
    if [[ "$code" == 2 ]]; then failed=true; else worked=true; fi
  done
  if $failed && ! $worked && $new_keys; then
    # Kept, they would win over corrected settings the next time.
    rm -f "$keys"
  elif $failed && ! $new_keys; then
    echo "used the keys and address already in $keys: delete it to take new ones" >&2
  fi
  return "$status"
}

# Tests source the functions without touching the current machine.
[[ "${BASH_SOURCE[0]}" == "$0" ]] || return 0
set -uo pipefail
umask 077
here="$(cd "$(dirname "$0")" && pwd)"
case "${1:-}" in
  export) export_settings ;;
  apply)
    # shellcheck source=guest-setup.sh
    source "$here/guest-setup.sh"
    settings="$(mktemp)" || exit 1
    trap 'rm -f "$settings"' EXIT
    awk 1 >"$settings"
    apply "$settings" "$here"
    ;;
  *) echo "usage: guest-cache.sh apply|export" >&2; exit 64 ;;
esac
