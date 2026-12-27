#!/usr/bin/env bash
# Splits the symbols off BINARY, a release build for TARGET linked with
# strip="none", into OUT_DIR, so what ships stays small and crash reports can
# still be read (symbolicate.py): NAME-TARGET.dSYM on macOS,
# NAME-TARGET.debug on Linux, and on Windows, where an executable carries no
# symbols, the linker's NAME-TARGET.pdb. BINARY is left stripped.
set -euo pipefail
source "$(dirname -- "$0")/common.sh"
[[ $# == 3 ]] || fail 'Usage: bash split-symbols.sh BINARY TARGET OUT_DIR'
binary=$1
target=$2
[[ -f $binary ]] || fail "No executable: $binary"
name=$(basename -- "$binary" .exe)
mkdir -p -- "$3"
symbols=$3/$name-$target
case $target in
*-apple-*) symbols=$symbols.dSYM ;;
*-windows-*) symbols=$symbols.pdb ;;
*) symbols=$symbols.debug ;;
esac
new_output "$symbols"

# Already stripped, there is nothing left to keep.
named() {
    nm "$binary" 2>/dev/null | grep -c 'sheprd_diagnostics.*crash.*trace' || true
}
if [[ $target != *-windows-* && $(named) == 0 ]]; then
    fail "$binary has no symbols: link it with strip=\"none\""
fi

case $target in
*-windows-*)
    # The linker names it after the crate, with underscores.
    cp -- "$(dirname -- "$binary")/${name//-/_}.pdb" "$symbols"
    ;;
*-apple-*)
    dsymutil "$binary" -o "$symbols"
    strip -o "$binary.stripped" "$binary"
    mv -f -- "$binary.stripped" "$binary"
    ;;
*)
    objcopy --only-keep-debug "$binary" "$symbols"
    strip -o "$binary.stripped" "$binary"
    mv -f -- "$binary.stripped" "$binary"
    ;;
esac
printf '%s\n' "$symbols"
