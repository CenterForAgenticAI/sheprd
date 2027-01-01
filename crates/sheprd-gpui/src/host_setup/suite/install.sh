# The caller has checked the signed manifest. Verify the copy before extracting.
set -eu
umask 077
work=$(mktemp -d "$HOME/.sheprd-setup.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
cat > "$work/archive"
if command -v sha256sum >/dev/null 2>&1; then got=$(sha256sum < "$work/archive")
else got=$(shasum -a 256 < "$work/archive"); fi
if [ "${got%% *}" != "$sum" ]; then echo 'Sheprd transfer checksum mismatch' >&2; exit 1; fi
if has_sheprd; then exit 0; fi
case "$format" in
    mac)
        tar -xzf "$work/archive" -C "$work"
        tree="$work/Sheprd.app"
        codesign --verify --deep --strict "$tree"
        dest="$HOME/Applications/Sheprd.app"
        bin=Contents/MacOS
        ;;
    deb|arch)
        if [ "$format" = deb ]; then
            dpkg-deb -x "$work/archive" "$work/root"
        else
            mkdir "$work/root"
            if command -v bsdtar >/dev/null 2>&1; then
                bsdtar -xf "$work/archive" -C "$work/root"
            else
                tar -xf "$work/archive" -C "$work/root"
            fi
        fi
        tree="$work/root/usr"
        dest="$HOME/.local/share/sheprd/desktop"
        bin=bin
        ;;
    *) exit 1 ;;
esac
programs='sheprd sheprd-acp sheprd-remote-control sheprd-automate sheprd-nearby sheprd-notify sheprd-machine-broker herdr-core'
for name in $programs; do
    if [ ! -x "$tree/$bin/$name" ]; then echo "Missing $name in Sheprd package" >&2; exit 1; fi
done
"$tree/$bin/sheprd" --help >/dev/null
"$tree/$bin/sheprd-acp" --help >/dev/null
mkdir -p "$(dirname "$dest")" "$HOME/.local/bin"
# Serialize the final publish across windows and different SSH routes.
lock="$dest.setup-lock"
mkdir "$lock"
trap 'rmdir "$lock"; rm -rf "$work"' EXIT
if has_sheprd; then exit 0; fi
if [ -e "$dest" ] || [ -L "$dest" ]; then echo "Already exists: $dest" >&2; exit 1; fi
mv "$tree" "$dest"
for name in $programs; do
    link="$HOME/.local/bin/$name"
    if [ ! -e "$link" ] && [ ! -L "$link" ] && ! command -v "$name" >/dev/null 2>&1; then
        ln -s "$dest/$bin/$name" "$link"
    fi
done
has_sheprd
