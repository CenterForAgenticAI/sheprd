#!/bin/bash
# Gives a Mac's runners the LAN compile cache (docs/self-hosted-runners.md,
# "The compile cache on a Mac"). Run it on the Mac, as the user the runners
# or Tart VMs run as:
#
#   install.sh forward [HOST:PORT]        runners on the Mac itself
#   install.sh tunnel VM... [HOST:PORT]   runners in the Mac's Tart VMs
#
# HOST:PORT is the cache, garage.localdomain:3900 by default. Either way the
# runners then reach it at 127.0.0.1:3900, which their SCCACHE_ENDPOINT
# names. Running it again updates the scripts and restarts the agents.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
mode=${1:-}
shift || true
target=garage.localdomain:3900
vms=()
for arg in "$@"; do
  if [[ $arg == *:* ]]; then target=$arg; else vms+=("$arg"); fi
done

agents=$HOME/Library/LaunchAgents
mkdir -p "$HOME/.local/bin" "$agents" "$HOME/Library/Logs"

# plist LABEL PROGRAM ARG...: writes and (re)loads a login agent kept alive.
plist() {
  local label=$1 file="$agents/$1.plist" domain attempt
  domain="gui/$(id -u)"
  shift
  /usr/bin/python3 - "$file" "$label" "$@" <<'PYTHON'
import os
import plistlib
import sys
import tempfile

file, label, *args = sys.argv[1:]
agent = dict(Label=label, ProgramArguments=args, RunAtLoad=True, KeepAlive=True,
             StandardErrorPath=os.path.expanduser(f"~/Library/Logs/{label}.log"))
with tempfile.NamedTemporaryFile(dir=os.path.dirname(file), delete=False) as tmp:
    plistlib.dump(agent, tmp)
os.replace(tmp.name, file)
PYTHON
  launchctl bootout "$domain/$label" 2>/dev/null || true
  # bootout can return while the previous instance is still exiting.
  for attempt in {1..10}; do
    if launchctl bootstrap "$domain" "$file"; then
      echo "loaded $label"
      return 0
    fi
    if (( attempt < 10 )); then sleep 1; fi
  done
  echo "failed to load $label after 10 attempts" >&2
  return 1
}

# Obtain the key over Tart's guest channel, independent of the VM's LAN address.
pin_host() {
  local vm=$1 key type data file="$HOME/.ssh/tart-host-$1" tmp
  key=$(tart exec "$vm" /bin/cat /etc/ssh/ssh_host_ed25519_key.pub)
  read -r type data _ <<< "$key"
  if [[ $type != ssh-ed25519 || -z $data ]] ||
      ! ssh-keygen -lf - <<< "$type $data" >/dev/null; then
    echo "invalid SSH host key for $vm" >&2
    return 1
  fi
  tmp=$(mktemp "$file.XXXXXX")
  printf 'tart-%s %s %s\n' "$vm" "$type" "$data" > "$tmp"
  mv -f "$tmp" "$file"
}

case $mode in
  forward)
    install -m 755 "$here/sccache-lan-forward" "$HOME/.local/bin/sccache-lan-forward"
    plist com.moonframe.sccache-forward /usr/bin/python3 \
      "$HOME/.local/bin/sccache-lan-forward" 3900 "${target%:*}" "${target##*:}"
    ;;
  tunnel)
    [[ ${#vms[@]} -gt 0 ]] || { echo "usage: $0 tunnel VM... [HOST:PORT]" >&2; exit 2; }
    mkdir -p "$HOME/.ssh"
    chmod 700 "$HOME/.ssh"
    for vm in "${vms[@]}"; do
      [[ $vm =~ ^[a-zA-Z0-9][a-zA-Z0-9._-]*$ ]] || { echo "invalid VM name: $vm" >&2; exit 2; }
      pin_host "$vm"
    done
    install -m 755 "$here/tart-cache-tunnel" "$HOME/.local/bin/tart-cache-tunnel"
    [[ -f $HOME/.ssh/tart_tunnel ]] ||
      ssh-keygen -q -t ed25519 -N '' -C tart-cache-tunnel -f "$HOME/.ssh/tart_tunnel"
    for vm in "${vms[@]}"; do
      plist "com.moonframe.tart-cache-tunnel.$vm" /bin/bash \
        "$HOME/.local/bin/tart-cache-tunnel" "$vm" "$target"
    done
    echo "Each VM's admin user must accept this key (~/.ssh/authorized_keys):"
    cat "$HOME/.ssh/tart_tunnel.pub"
    ;;
  *)
    sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac
