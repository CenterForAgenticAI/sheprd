#!/usr/bin/env python3
"""Check the Google Play listing in android/PlayStore/ and manifest policy rules.

Uses only Python's standard library.
"""
from pathlib import Path
import re
import struct
import tomllib
import unittest
import xml.etree.ElementTree as ET

ANDROID = Path(__file__).resolve().parents[1]
ROOT = ANDROID.parent
LISTING = tomllib.loads((ANDROID / "PlayStore/metadata.toml").read_text())
MANIFEST = ANDROID / "app/src/main/AndroidManifest.xml"
APP_GRADLE = ANDROID / "app/build.gradle.kts"
ANDROID_NS = "{http://schemas.android.com/apk/res/android}"


def png_dimensions(path: Path) -> tuple[int, int]:
    header = path.read_bytes()[:24]
    if len(header) < 24 or header[:8] != b"\x89PNG\r\n\x1a\n" or header[12:16] != b"IHDR":
        raise AssertionError(f"{path} is not a valid PNG file")
    return struct.unpack(">II", header[16:24])

# Google Play Console character limits.
LIMITS = {
    "name": 30,
    "short_description": 80,
    "full_description": 4000,
}


class PlayStoreListingTests(unittest.TestCase):
    def test_fields_fit_play_limits(self):
        for field, limit in LIMITS.items():
            with self.subTest(field=field):
                value = LISTING[field].strip()
                self.assertTrue(value)
                self.assertLessEqual(len(value), limit)

    def test_title_and_short_description_avoid_third_party_marks(self):
        listed = " ".join([LISTING["name"], LISTING["short_description"]]).lower()
        for mark in ("claude", "codex", "herdr", "openai", "anthropic", "gemini"):
            self.assertNotIn(mark, listed)

    def test_urls_are_pages_the_website_publishes(self):
        site = ROOT / "website/site"
        for field in ("website_url", "support_url", "privacy_policy_url"):
            with self.subTest(field=field):
                url = LISTING[field]
                self.assertTrue(url.startswith("https://sheprd.org/"))
                path = url.removeprefix("https://sheprd.org/")
                self.assertTrue((site / path / "index.html").is_file())

    def test_privacy_policy_mentions_android_and_fcm(self):
        privacy_html = (ROOT / "website/site/privacy/index.html").read_text()
        self.assertIn("Android", privacy_html)
        self.assertIn("Firebase Cloud Messaging", privacy_html)
        self.assertIn("Android Keystore", privacy_html)

    def test_review_notes_name_the_demo_button(self):
        notes = (ANDROID / "PlayStore" / LISTING["review"]["notes_file"]).read_text()
        demo = (ANDROID / "app/src/main/kotlin/org/sheprd/remote/ui/components/EmptyStateView.kt").read_text()
        self.assertIn("Explore the Demo", notes)
        self.assertIn('Text("Explore the Demo"', demo)
        self.assertIn("Explore the Demo", LISTING["full_description"])

    def test_manifest_play_policy_guards(self):
        root = ET.fromstring(MANIFEST.read_text())
        permissions = {
            el.attrib.get(f"{ANDROID_NS}name"): el.attrib
            for el in root.findall("uses-permission")
        }
        self.assertNotIn("android.permission.REQUEST_INSTALL_PACKAGES", permissions)
        bt_scan = permissions.get("android.permission.BLUETOOTH_SCAN", {})
        self.assertEqual(bt_scan.get(f"{ANDROID_NS}usesPermissionFlags"), "neverForLocation")

        features = {
            el.attrib.get(f"{ANDROID_NS}name"): el.attrib.get(f"{ANDROID_NS}required")
            for el in root.findall("uses-feature")
        }
        for optional_feature in (
            "android.hardware.camera",
            "android.hardware.camera.autofocus",
            "android.hardware.microphone",
            "android.hardware.bluetooth",
            "android.hardware.bluetooth_le",
        ):
            with self.subTest(feature=optional_feature):
                self.assertEqual(features.get(optional_feature), "false")

    def test_baseline_profile_present(self):
        profile = ANDROID / "app/src/main/baseline-prof.txt"
        self.assertTrue(profile.is_file())
        rules = [
            line.strip()
            for line in profile.read_text().splitlines()
            if line.strip() and not line.strip().startswith("#")
        ]
        self.assertGreaterEqual(len(rules), 10)

    def test_play_target_sdk_and_version_code_policy(self):
        gradle = APP_GRADLE.read_text()
        compile_match = re.search(r"\bcompileSdk\s*=\s*(\d+)", gradle)
        target_match = re.search(r"\btargetSdk\s*=\s*(\d+)", gradle)
        self.assertIsNotNone(compile_match)
        self.assertIsNotNone(target_match)
        self.assertGreaterEqual(int(compile_match.group(1)), 36)
        self.assertGreaterEqual(int(target_match.group(1)), 36)
        self.assertIn("ANDROID_PLAY_VERSION_CODE", gradle)

    def test_store_graphics_and_screenshots_fit_play_requirements(self):
        play_dir = ANDROID / "PlayStore"
        self.assertEqual(png_dimensions(play_dir / "icon-512.png"), (512, 512))
        self.assertEqual(png_dimensions(play_dir / "feature-graphic.png"), (1024, 500))
        shots = sorted((play_dir / "screenshots").glob("*.png"))
        self.assertGreaterEqual(len(shots), 2)
        for shot in shots:
            with self.subTest(screenshot=shot.name):
                w, h = png_dimensions(shot)
                self.assertGreaterEqual(min(w, h), 320)
                self.assertLessEqual(max(w, h), 3840)
                # Google Play requires the longest side to be at most 2x the shortest side.
                self.assertLessEqual(max(w, h), 2 * min(w, h))


if __name__ == "__main__":
    unittest.main()
