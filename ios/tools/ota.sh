#!/bin/sh
# Builds Sheprd signed for the team's registered devices and shares it with
# paired phones, to install over the air from anywhere (docs in
# ios/README.md, "Over-the-air builds"). Development signing with the Xcode
# account signed in on this Mac: no App Store Connect key, no YubiKey, no
# upload. `sheprd phone share` prints the chat link, and, when a relay this
# computer listens on serves install links, the page that installs it.
#
# Takes APPLE_TEAM_ID (default the Sheprd team), BUILD_NUMBER (default the
# UTC time, YYYYMMDDHHMM), and SHEPRD (the sheprd command; default the one
# on PATH, else the installed app's).
set -eu
cd "$(dirname "$0")/.."

team=${APPLE_TEAM_ID:-VJAHQVZ96V}
build=${BUILD_NUMBER:-$(date -u +%Y%m%d%H%M)}
work=build/ota
rm -rf "$work"
mkdir -p "$work"

cat > "$work/ExportOptions.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>method</key><string>debugging</string>
<key>teamID</key><string>$team</string>
<key>signingStyle</key><string>automatic</string>
<key>manageAppVersionAndBuildNumber</key><false/>
</dict></plist>
PLIST

echo "Generating the Xcode project…"
xcodegen -q
echo "Archiving Sheprd, build $build (several minutes; xcodebuild prints only errors)…"
xcodebuild archive -project SheprdRemote.xcodeproj -scheme SheprdRemote \
    -destination 'generic/platform=iOS' -archivePath "$work/SheprdRemote.xcarchive" \
    DEVELOPMENT_TEAM="$team" CURRENT_PROJECT_VERSION="$build" \
    -allowProvisioningUpdates -quiet
echo "Archived. Exporting for the team's devices…"
# The export copies with /usr/bin/rsync, which starts the first `rsync` on
# PATH at its other end; Homebrew's rejects Apple's options.
PATH=/usr/bin:/bin:/usr/sbin:/sbin xcodebuild -exportArchive \
    -archivePath "$work/SheprdRemote.xcarchive" \
    -exportOptionsPlist "$work/ExportOptions.plist" -exportPath "$work/export" \
    -allowProvisioningUpdates -quiet
ipa=$(find "$work/export" -maxdepth 1 -name '*.ipa' | head -n 1)
if [ -z "$ipa" ]; then
    echo "The export made no .ipa." >&2
    exit 1
fi
# A name per build, so each share is its own link.
named="$work/Sheprd-$build.ipa"
mv "$ipa" "$named"
echo "Built $named ($(du -h "$named" | cut -f1 | tr -d ' ')). Sharing it with paired phones…"
sheprd=${SHEPRD:-$(command -v sheprd || echo /Applications/Sheprd.app/Contents/MacOS/sheprd)}
"$sheprd" phone share "$named"
