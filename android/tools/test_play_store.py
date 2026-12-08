#!/usr/bin/env python3
"""Check the Google Play listing in android/PlayStore/ and manifest policy rules.

Uses only Python's standard library.
"""
from pathlib import Path
import tomllib
import unittest
import xml.etree.ElementTree as ET

ANDROID = Path(__file__).resolve().parents[1]
ROOT = ANDROID.parent
LISTING = tomllib.loads((ANDROID / "PlayStore/metadata.toml").read_text())
MANIFEST = ANDROID / "app/src/main/AndroidManifest.xml"
ANDROID_NS = "{http://schemas.android.com/apk/res/android}"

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


if __name__ == "__main__":
    unittest.main()
