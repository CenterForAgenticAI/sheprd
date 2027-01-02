programs='sheprd-acp sheprd-remote-control sheprd-automate sheprd-nearby sheprd-notify sheprd-machine-broker herdr-core sheprd'
ready_or_repaired() {
    if has_sheprd; then return 0; fi
    managed="$HOME/.local/share/sheprd/desktop/bin"
    [ -f "$managed/sheprd" ] && [ -x "$managed/sheprd" ] || return 1
    mkdir -p "$HOME/.local/bin" || exit 1
    for tool in $programs; do
        entry="$HOME/.local/bin/$tool"
        if [ -f "$managed/$tool" ] && [ -x "$managed/$tool" ] &&
           [ ! -e "$entry" ] && [ ! -L "$entry" ] && ! command -v "$tool" >/dev/null 2>&1; then
            ln -s "$managed/$tool" "$entry" || exit 1
        fi
    done
    if ! has_sheprd; then
        echo "Cannot replace existing $HOME/.local/bin/sheprd" >&2
        exit 1
    fi
}
