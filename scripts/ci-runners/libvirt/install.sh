#!/bin/bash
# Installs or updates the runner scaler on libvirt hosts, over SSH:
#   scripts/ci-runners/libvirt/install.sh HOST...
# The scaler then updates each VM's own files, without touching a running
# job (mf-runner-scaler, `sync`). A host's config.json and token stay as they are.
set -euo pipefail
cd "$(dirname "$0")"
[[ $# -gt 0 ]] || { echo "usage: $0 HOST..." >&2; exit 2; }
for host; do
  echo "== $host"
  COPYFILE_DISABLE=1 tar --no-xattrs -cf - mf-runner-* -C .. job-slot.py | ssh "$host" '
    set -eu
    test -f ~/.config/mf-runner-scaler/config.json
    new=$(mktemp -d); trap "rm -rf $new" EXIT
    tar -xf - -C "$new"
    mkdir -p ~/.local/share/mf-runners ~/.local/bin ~/.config/systemd/user
    for file in job-slot.py mf-runner-exclusive mf-runner-exclusive.service; do
      install -m 644 "$new/$file" ~/.local/share/mf-runners/
    done
    rm -f ~/.local/share/mf-runners/mf-runner-once ~/.local/share/mf-runners/mf-runner-once.conf
    [ ! -f ~/.local/bin/mf-runner-scaler ] || cp -p ~/.local/bin/mf-runner-scaler ~/.local/share/mf-runners/mf-runner-scaler.previous
    install -m 755 "$new/mf-runner-scaler" ~/.local/bin/
    install -m 644 "$new/mf-runner-scaler.service" ~/.config/systemd/user/
    systemctl --user daemon-reload
    systemctl --user enable -q mf-runner-scaler
    systemctl --user restart mf-runner-scaler
    systemctl --user is-active mf-runner-scaler'
done
