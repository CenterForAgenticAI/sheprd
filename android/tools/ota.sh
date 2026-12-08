#!/usr/bin/env bash
# Builds the direct (sideload / OTA) Sheprd Android APK and shares it with
# paired phones via `sheprd phone share`, printing both the encrypted chat link
# (for direct in-app install) and, when a relay serves install links, a 1-hour
# browser install page URL (docs in android/README.md, "Over-the-air builds").
#
# Takes:
#   ANDROID_OTA_VARIANT   "debug" (default) or "release" (uses ANDROID_KEYSTORE_*)
#   ANDROID_VERSION_CODE  monotonically increasing 32-bit int (default: UTC epoch / 10,
#                         matching .github/workflows/android.yml so local and CI builds
#                         order cleanly)
#   ANDROID_VERSION_NAME  version label (default: YYYYMMDD.HHMM-ota)
#   SHEPRD                path to the `sheprd` CLI (default: PATH, else Sheprd.app)
set -euo pipefail
cd "$(dirname "$0")/.."

if [ -z "${JAVA_HOME:-}" ] && ! java -version >/dev/null 2>&1; then
    for candidate in /opt/homebrew/opt/openjdk@21 /usr/local/opt/openjdk@21; do
        if [ -x "$candidate/bin/java" ]; then
            export JAVA_HOME="$candidate"
            export PATH="$JAVA_HOME/bin:$PATH"
            break
        fi
    done
fi

variant="${ANDROID_OTA_VARIANT:-}"
if [ -z "$variant" ]; then
    if [ -n "${ANDROID_KEYSTORE_PATH:-}" ] && [ -n "${ANDROID_KEYSTORE_PASSWORD:-}" ] && \
       [ -n "${ANDROID_KEY_ALIAS:-}" ] && [ -n "${ANDROID_KEY_PASSWORD:-}" ]; then
        variant="release"
    else
        variant="debug"
    fi
fi

version_code="${ANDROID_VERSION_CODE:-$(( $(date -u +%s) / 10 ))}"
build="${BUILD_NUMBER:-$(date -u +%Y%m%d%H%M)}"
version_name="${ANDROID_VERSION_NAME:-$(date -u +%Y%m%d).$(date -u +%H%M)}"
export ANDROID_VERSION_CODE="$version_code"
export ANDROID_VERSION_NAME="$version_name"

case "$variant" in
    debug)
        task=":app:assembleDirectDebug"
        built="app/build/outputs/apk/direct/debug/app-direct-debug.apk"
        suffix="debug"
        ;;
    release)
        if [ -z "${ANDROID_KEYSTORE_PATH:-}" ] || [ -z "${ANDROID_KEYSTORE_PASSWORD:-}" ] || \
           [ -z "${ANDROID_KEY_ALIAS:-}" ] || [ -z "${ANDROID_KEY_PASSWORD:-}" ]; then
            echo "Release OTA requires ANDROID_KEYSTORE_PATH, ANDROID_KEYSTORE_PASSWORD, ANDROID_KEY_ALIAS, and ANDROID_KEY_PASSWORD." >&2
            exit 1
        fi
        task=":app:assembleDirectRelease"
        built="app/build/outputs/apk/direct/release/app-direct-release.apk"
        suffix="release"
        ;;
    *)
        echo "Unknown ANDROID_OTA_VARIANT: $variant (expected debug or release)" >&2
        exit 2
        ;;
esac

echo "Building Sheprd Android ($variant, versionCode $version_code, version $version_name)…"
./gradlew "$task" --console=plain

if [ ! -f "$built" ]; then
    echo "Gradle finished without producing $built." >&2
    exit 1
fi

work="app/build/ota"
rm -rf "$work"
mkdir -p "$work"
# A distinct name per build so each share gets its own chat and relay install link.
named="$work/Sheprd-android-$build-$suffix.apk"
cp "$built" "$named"

echo "Built $named ($(du -h "$named" | cut -f1 | tr -d ' ')). Sharing with paired phones…"
sheprd="${SHEPRD:-$(command -v sheprd || echo /Applications/Sheprd.app/Contents/MacOS/sheprd)}"
"$sheprd" phone share "$named"
