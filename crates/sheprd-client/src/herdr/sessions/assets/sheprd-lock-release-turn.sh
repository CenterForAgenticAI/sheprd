#!/bin/sh
# Sheprd's automatic turn-end file lock release hook; fail-open outside Sheprd.
[ -n "${HERDR_PANE_ID:-}" ] || [ -n "${HC_TERMINAL_ID:-}" ] || exit 0
case "${SHEPRD_BINARY:-}" in
  /*) program=$SHEPRD_BINARY ;;
  *) program=sheprd ;;
esac
command -v "$program" >/dev/null 2>&1 || exit 0
exec "$program" lock hook release-turn
