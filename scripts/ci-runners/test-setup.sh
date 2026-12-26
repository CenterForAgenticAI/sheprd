#!/bin/bash
# macOS unit tests for Xcode discovery and setup failures. Only temporary bundle metadata is
# written. No service, toolchain selection or license state changes.
set -euo pipefail
cd "$(dirname "$0")"
# shellcheck source=guest-setup.sh
source ./guest-setup.sh

apps="$(mktemp -d)"
trap 'rm -rf "$apps"' EXIT
bundle() {
  local contents="$apps/$1.app/Contents"
  mkdir -p "$contents/Developer/usr/bin"
  ln -s /usr/bin/xcodebuild "$contents/Developer/usr/bin/xcodebuild"
  plutil -create xml1 "$contents/Info.plist"
  plutil -insert CFBundleShortVersionString -string "$2" "$contents/Info.plist"
}

if find_xcode "" "$apps"/Xcode*.app/Contents/Developer; then
  echo "found Xcode in an empty directory" >&2
  exit 1
fi
bundle Xcode_26.4 26.4
bundle "Xcode Broken" unknown
old="$apps/Xcode_26.4.app/Contents/Developer"
if find_xcode "$old" "$apps"/Xcode*.app/Contents/Developer; then
  echo "accepted an old or invalid Xcode" >&2
  exit 1
fi
bundle Xcode 27.0
current="$apps/Xcode.app/Contents/Developer"
[[ "$(find_xcode "$old" "$apps"/Xcode*.app/Contents/Developer)" == "$current" ]]
bundle "Xcode Preview" 28
preview="$apps/Xcode Preview.app/Contents/Developer"
[[ "$(find_xcode "$preview" "$current")" == "$preview" ]]
[[ "$(find_xcode "$current" "$preview")" == "$current" ]]
echo "Xcode discovery passed"

# Exercise host.sh's per-VM waits with real background exit statuses.
# shellcheck source=host.sh
source ./host.sh
action=setup
skipped=" "
result=0
guests=(first second third)
pids=()
for code in 1 0 2; do
  (exit "$code") &
  pids+=("$!")
done
wait_for_guests 2>"$apps/errors"
[[ "$result" == 1 && "$skipped" == " first third " ]]
[[ "$(wc -l <"$apps/errors")" -eq 2 ]]
echo "Per-VM failure handling passed"
