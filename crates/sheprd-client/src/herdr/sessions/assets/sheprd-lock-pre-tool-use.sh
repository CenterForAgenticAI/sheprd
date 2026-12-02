#!/bin/sh
# Sheprd's automatic PreToolUse file lock hook; fail-open outside Sheprd.
[ -n "${HERDR_PANE_ID:-}" ] || [ -n "${HC_TERMINAL_ID:-}" ] || exit 0
case "${SHEPRD_BINARY:-}" in
  /*) program=$SHEPRD_BINARY ;;
  *) program=sheprd ;;
esac
command -v "$program" >/dev/null 2>&1 || exit 0
err=$("$program" lock hook pre-tool-use 2>&1)
status=$?
if [ "$status" -eq 2 ]; then
  case "$err" in
    "Unknown option:"*|"Usage:"*) exit 0 ;;
  esac
  printf '%s\n' "$err" >&2
  exit 2
fi
exit 0
