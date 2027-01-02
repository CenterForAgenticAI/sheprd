# Invoked twice. Probe before downloading, then recheck on the connection
# that receives the verified release. No passwords, sudo, or package scripts.
set -eu
umask 077
fail() { printf '%s\n' "$*" >&2; exit 1; }
vacant() {
    if [ -e "$1" ] || [ -L "$1" ]; then
        fail "Already installed or occupied: $1. Nothing was replaced."
    fi
}
case "$HOME" in /*) ;; *) fail 'The SSH account needs an absolute home directory.' ;; esac
case "$(uname -s) $(uname -m)" in
    'Darwin arm64')
        target=aarch64-apple-darwin
        parent="$HOME/Applications"
        dest="$parent/Sheprd VM.app"
        vacant "/Applications/Sheprd VM.app"
        ;;
    'Linux x86_64'|'Linux aarch64')
        target="$(uname -m)-unknown-linux-gnu"
        parent="$HOME/.local/opt"
        dest="$parent/sheprd-vm"
        vacant /usr/bin/sheprd-vm-menubar
        vacant /usr/local/bin/sheprd-vm-menubar
        vacant "$HOME/.local/bin/sheprd-vm-menubar"
        if ! command -v dpkg-deb >/dev/null && ! command -v ar >/dev/null; then
            fail 'This Linux host needs dpkg-deb or ar to extract the VM programs.'
        fi
        ;;
    *) fail 'Sheprd VM requires an Apple silicon Mac or x86-64 or ARM64 Linux.' ;;
esac
vacant "$dest"
if [ -z "$expected" ]; then printf '%s\n' "$target"; exit 0; fi
[ "$expected" = "$target" ] || fail 'The SSH host platform changed. Try again.'
mkdir -p "$parent"
stage=$(mktemp -d "$parent/.sheprd-vm.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
trap 'exit 1' HUP INT TERM
cd "$stage"
cat > release
case "$target" in
    aarch64-apple-darwin)
        printf '%s  release\n' "$digest" | /usr/bin/shasum -a 256 -c - >/dev/null
        /usr/bin/tar -xzf release
        bundle="Sheprd VM.app"
        /usr/bin/codesign --verify --deep --strict "$bundle"
        [ -x "$bundle/Contents/MacOS/sheprd-machine-broker" ] || fail 'Missing VM broker.'
        [ -x "$bundle/Contents/MacOS/sheprd-vm-menubar" ] || fail 'Missing Sheprd VM.'
        ;;
    *)
        printf '%s  release\n' "$digest" | sha256sum -c - >/dev/null
        if command -v dpkg-deb >/dev/null; then
            dpkg-deb -x release files
        else
            mkdir files
            ar p release data.tar.xz | tar -xJf - -C files
        fi
        bundle=sheprd-vm
        mkdir "$bundle"
        for program in sheprd-vm-menubar sheprd-machine-broker; do
            mv "files/usr/bin/$program" "$bundle/"
            "$bundle/$program" --version >/dev/null
        done
        mv files/usr/share/licenses/herdr-gpui "$bundle/licenses"
        ;;
esac
# Serialize the final rename across installers for the same SSH account.
lock="$parent/.sheprd-vm-install.lock"
mkdir "$lock" || fail 'Another install is finishing on this host.'
trap 'rmdir "$lock"; rm -rf -- "$stage"' EXIT
vacant "$dest"
mv -n "$bundle" "$dest"
[ ! -e "$bundle" ] || fail 'The destination is occupied.'
case "$target" in
    aarch64-apple-darwin)
        if [ "$(/usr/bin/stat -f %u /dev/console)" = "$(id -u)" ] &&
           /usr/bin/open -g "$dest" --args --background; then
            printf 'started\n'
        else
            printf 'installed\n'
        fi
        ;;
    *)
        broker="$dest/sheprd-machine-broker"
        unit="$HOME/.config/systemd/user/sheprd-machine-broker.service"
        export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
        if "$broker" status --json >/dev/null 2>&1; then
            printf 'started\n'
        elif [ ! -e "$unit" ] && [ ! -L "$unit" ] &&
           systemctl --user show-environment >/dev/null 2>&1 &&
           ! systemctl --user cat sheprd-machine-broker.service >/dev/null 2>&1 &&
           "$broker" service install >/dev/null; then
            printf 'started\n'
        else
            printf 'installed\n'
        fi
        ;;
esac
