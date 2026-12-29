#!/bin/bash
# The self-hosted runners' RUSTC_WRAPPER: sccache on the shared cache, or the
# compiler itself when the cache does not answer, so that a cache that is
# down or moved slows a job instead of failing it
# (docs/self-hosted-runners.md). guest-cache.sh installs it as
# ~/.local/lib/sccache-wrap/sccache: the cc crate sends C and C++ through
# RUSTC_WRAPPER only when the file is named sccache. Keep it apart from the
# real one, ~/.local/bin/sccache. Moonframe's runners in the same VM share the
# installed copy, so keep it the same as its scripts/ci-sccache-wrap.sh.
#
# ~/.config/sccache-aws.env holds the cache's keys, which jobs' own
# environment leaves out, and its SCCACHE_ENDPOINT. It is read on every call,
# so a new address needs no runner restart.
settings="${SCCACHE_WRAP_SETTINGS:-$HOME/.config/sccache-aws.env}"
down="${TMPDIR:-/tmp}/sccache-wrap-down-$(id -u)"

sccache="$HOME/.local/bin/sccache"
[[ -x "$sccache" ]] || sccache=/opt/homebrew/bin/sccache

# sccache's own commands, such as --show-stats, have no compiler to run.
compiling=true
[[ "${1:-}" != -* && $# -gt 0 ]] || compiling=false

if $compiling; then
  [[ -x "$sccache" && -r "$settings" ]] || exec "$@"
  # Found down within the last minute or so: do not wait for it again. macOS's
  # find rounds an age up to whole minutes, so -1 would match nothing there.
  [[ -z "$(find "$down" -mmin -2 2>/dev/null)" ]] || exec "$@"
fi

set -a
# shellcheck source=/dev/null
. "$settings"
set +a
# A server that will not start or dies: compile locally too.
export SCCACHE_IGNORE_SERVER_IO_ERROR=1

# Any HTTP answer will do; without keys Garage says 403.
if $compiling && ! curl -s -o /dev/null --connect-timeout 1 -m 3 "$SCCACHE_ENDPOINT"; then
  touch "$down"
  echo "sccache-wrap: no answer from $SCCACHE_ENDPOINT, compiling without the cache" >&2
  # The keys stay out of the compiler's environment.
  exec env -u AWS_ACCESS_KEY_ID -u AWS_SECRET_ACCESS_KEY "$@"
fi
exec "$sccache" "$@"
