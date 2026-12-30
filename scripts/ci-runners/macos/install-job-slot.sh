#!/bin/bash
# Run as the owner of both runner LaunchAgents, inside the guest for Tart.
# The listener reads the hook from disk on each job. Never restart a runner.
set -euo pipefail
umask 077
here=$(cd "$(dirname "$0")" && pwd)
domain="gui/$(id -u)"
old="$domain/com.moonframe.runner-exclusive"
gate="$HOME/.local/bin/mf-job-slot.py"
state="$HOME/.local/state/mf-job-slot"
dirs=("$HOME/actions-runner-moonframe")
if [[ -f "$HOME/actions-runner-sheprd/.service" ]]; then
  dirs+=("$HOME/actions-runner-sheprd")
else
  dirs+=("$HOME/actions-runner")
fi
launchctl print "$domain" >/dev/null
for dir in "${dirs[@]}"; do
  hook="$dir/job-started.sh"
  plist=$(cat "$dir/.service")
  [[ -f "$plist" && -x "$hook" && ! -L "$hook" ]]
  grep -qxF "ACTIONS_RUNNER_HOOK_JOB_STARTED=$hook" "$dir/.env"
  grep -qxF 'set -euo pipefail' "$hook"
  /bin/bash -n "$hook"
  plutil -lint "$plist"
done

mkdir -p "$HOME/.local/bin" "$state"
backup=$(mktemp -d "$state/backup.XXXXXXXX")
echo "Saving the previous hooks in $backup"
if [[ -e "$gate" ]]; then cp -p "$gate" "$backup/"; fi
install -m 700 "$here/../job-slot.py" "$gate.new"
mv "$gate.new" "$gate"
/usr/bin/python3 -IS "$gate" --seed
for dir in "${dirs[@]}"; do
  hook="$dir/job-started.sh"
  cp -p "$hook" "$backup/${dir##*/}.sh"
  touch "$dir/.shared-mac-slot"
  if ! grep -qF 'mf-job-slot.py' "$hook"; then
    cp -p "$hook" "$hook.new"
    printf '\n# Serialize jobs only after the repository checks above pass.\n/usr/bin/python3 -IS %q\n' "$gate" >>"$hook.new"
    /bin/bash -n "$hook.new"
    mv "$hook.new" "$hook"
  fi
done
# Include workers that started during the upgrade. Only the old switcher
# is retired. launchd remembers disable across logins and reboots.
/usr/bin/python3 -IS "$gate" --seed
launchctl disable "$old"
if launchctl print "$old" >/dev/null 2>&1; then
  launchctl bootout "$old"
fi
if launchctl print "$old" >/dev/null 2>&1; then
  echo "The previous scheduler is still loaded" >&2
  exit 1
fi
for dir in "${dirs[@]}"; do
  plist=$(cat "$dir/.service")
  service="$domain/$(basename "$plist" .plist)"
  if ! launchctl print "$service" >/dev/null 2>&1; then
    launchctl bootstrap "$domain" "$plist"
  fi
  launchctl print "$service" >/dev/null
  echo "Loaded ${service##*/}"
done
