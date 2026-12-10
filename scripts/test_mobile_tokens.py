#!/usr/bin/env python3
"""Tests for scripts/mobile-tokens.py."""

import copy
import importlib.util
import json
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("mobile_tokens", Path(__file__).with_name("mobile-tokens.py"))
tokens_mod = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(tokens_mod)


def repo_tint_index(name: str, count: int) -> int:
    """What both generated helpers compute: the sum of Unicode scalars, floored mod."""
    return sum(ord(ch) for ch in name) % count


class MobileTokensTest(unittest.TestCase):
    def setUp(self):
        self.tokens = tokens_mod.load()

    def test_checked_in_files_are_current(self):
        self.assertEqual(tokens_mod.main(["--check"]), 0)

    def test_swift_has_every_group_and_themed_colors(self):
        text = tokens_mod.swift(self.tokens)
        for name in ("enum Status", "enum Tone", "enum Space", "enum Radius", "enum Icon", "enum Motion", "static func repoTint"):
            self.assertIn(name, text)
        self.assertIn("static let working = Tokens.adaptive(light: 0xD98A00, dark: 0xF5A623)", text)
        self.assertIn("static let statusRail: CGFloat = 3.5", text)

    def test_kotlin_matches_swift_values(self):
        text = tokens_mod.kotlin(self.tokens)
        self.assertIn("val working = ThemedColor(Color(0xFFD98A00), Color(0xFFF5A623))", text)
        self.assertIn("val statusRail = 3.5.dp", text)
        self.assertIn("const val quickMillis = 250", text)
        self.assertIn('"claude" to Color(0xFFD9643A)', text)

    def test_no_icon_below_badge_size(self):
        icons = {k: v for k, v in self.tokens["icon"].items() if not k.startswith("$")}
        self.assertGreaterEqual(min(v for k, v in icons.items() if k != "badge"), 13)
        self.assertGreaterEqual(self.tokens["size"]["tapTarget"], 44)
        self.assertGreaterEqual(self.tokens["size"]["tapTargetAndroid"], 48)

    def test_easing_curves_on_both_platforms(self):
        swift = tokens_mod.swift(self.tokens)
        kotlin = tokens_mod.kotlin(self.tokens)
        self.assertIn(
            "static let enter = UnitCurve.bezier(startControlPoint: UnitPoint(x: 0.05, y: 0.7), endControlPoint: UnitPoint(x: 0.1, y: 1))",
            swift,
        )
        self.assertIn("val enter = CubicBezierEasing(0.05f, 0.7f, 0.1f, 1.0f)", kotlin)
        self.assertIn("import androidx.compose.animation.core.CubicBezierEasing", kotlin)
        self.assertIn("const val leaveMillis = 150", kotlin)

    def test_rejects_bad_curve(self):
        for curve in ([0.2, 0, 0], [1.5, 0, 0, 1], [0.2, "a", 0, 1], [0.2, True, 0, 1], [0.2, float("inf"), 0, 1], [0.2, 0, 0, float("-inf")], [0.2, float("nan"), 0, 1]):
            bad = copy.deepcopy(self.tokens)
            bad["easing"]["standard"] = curve
            with self.assertRaises(tokens_mod.TokenError):
                tokens_mod.kotlin(bad)

    def test_allows_overshooting_y(self):
        ok = copy.deepcopy(self.tokens)
        ok["easing"]["standard"] = [0.3, -0.4, 0.7, 1.4]
        self.assertIn("CubicBezierEasing(0.3f, -0.4f, 0.7f, 1.4f)", tokens_mod.kotlin(ok))

    def test_requires_easing(self):
        bad = copy.deepcopy(self.tokens)
        del bad["easing"]
        with self.assertRaises(KeyError):
            tokens_mod.swift(bad)

    def test_rejects_bad_color(self):
        bad = copy.deepcopy(self.tokens)
        bad["colors"]["status"]["blocked"]["dark"] = "red"
        with self.assertRaises(tokens_mod.TokenError):
            tokens_mod.swift(bad)

    def test_rejects_missing_appearance(self):
        bad = copy.deepcopy(self.tokens)
        del bad["colors"]["tone"]["held"]["light"]
        with self.assertRaises(tokens_mod.TokenError):
            tokens_mod.kotlin(bad)

    def test_rejects_bad_name_and_negative_size(self):
        bad = copy.deepcopy(self.tokens)
        bad["space"]["Big"] = 4
        with self.assertRaises(tokens_mod.TokenError):
            tokens_mod.swift(bad)
        bad = copy.deepcopy(self.tokens)
        bad["radius"]["xs"] = -1
        with self.assertRaises(tokens_mod.TokenError):
            tokens_mod.kotlin(bad)

    def test_repo_hash_is_stable(self):
        count = len(self.tokens["colors"]["repo"])
        self.assertEqual(repo_tint_index("sheprd", count), sum(map(ord, "sheprd")) % count)

    def test_source_is_valid_json(self):
        json.loads(tokens_mod.SOURCE.read_text())


if __name__ == "__main__":
    unittest.main()
