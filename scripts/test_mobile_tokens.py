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


def rgb(value: str) -> list[float]:
    return [int(value[i:i + 2], 16) / 255 for i in (1, 3, 5)]


def mix(fg: list[float], bg: list[float], alpha: float) -> list[float]:
    return [f * alpha + b * (1 - alpha) for f, b in zip(fg, bg)]


def contrast(a: list[float], b: list[float]) -> float:
    def luminance(c: list[float]) -> float:
        c = [x / 12.92 if x <= 0.03928 else ((x + 0.055) / 1.055) ** 2.4 for x in c]
        return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]

    hi, lo = sorted((luminance(a), luminance(b)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


class MobileTokensTest(unittest.TestCase):
    def setUp(self):
        self.tokens = tokens_mod.load()

    def test_checked_in_files_are_current(self):
        self.assertEqual(tokens_mod.main(["--check"]), 0)

    def test_swift_has_every_group_and_themed_colors(self):
        text = tokens_mod.swift(self.tokens)
        for name in ("enum Status", "enum Tone", "enum Space", "enum Radius", "enum Icon", "enum Motion", "static func repoTint"):
            self.assertIn(name, text)
        self.assertIn("static let working = Tokens.adaptive(light: 0xB67400, dark: 0xF5A623)", text)
        self.assertIn("enum StatusInk", text)
        self.assertIn("enum ToneInk", text)
        self.assertIn("static let statusRail: CGFloat = 3.5", text)

    def test_kotlin_matches_swift_values(self):
        text = tokens_mod.kotlin(self.tokens)
        self.assertIn("val working = ThemedColor(Color(0xFFB67400), Color(0xFFF5A623))", text)
        self.assertIn("object StatusInk", text)
        self.assertIn("val statusRail = 3.5.dp", text)
        self.assertIn("const val quickMillis = 250", text)
        self.assertIn('"claude" to Color(0xFFD9643A)', text)

    def test_no_icon_below_badge_size(self):
        icons = {k: v for k, v in self.tokens["icon"].items() if not k.startswith("$")}
        self.assertGreaterEqual(min(v for k, v in icons.items() if k != "badge"), 13)
        # Apple's minimum hit region and Material's minimum touch target.
        self.assertGreaterEqual(self.tokens["size"]["tapTargetIOS"], 44)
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

    def test_inks_match_their_fills(self):
        for group in ("status", "tone"):
            fills = {k for k in self.tokens["colors"][group] if not k.startswith("$")}
            inks = {k for k in self.tokens["colors"][group + "Ink"] if not k.startswith("$")}
            self.assertEqual(fills, inks, group)

    def test_colors_meet_contrast_minimums(self):
        """Fills reach 3:1 (non-text, WCAG 1.4.11) and inks 4.5:1 (text, WCAG
        1.4.3), as Apple's and Material's guidelines ask, on every surface
        both apps draw them on, inks also on their own 15% pill tint."""
        surfaces = {
            "light": ["#FFFFFF", "#F2F2F7", "#ECEFF7", "#E3E8F2"],
            "dark": ["#000000", "#1C1C1E", "#1C222E", "#232A38", "#2C2C2E"],
        }
        colors = self.tokens["colors"]
        for group, floor, tinted in (("status", 3.0, False), ("tone", 3.0, False), ("repo", 3.0, False), ("statusInk", 4.5, True), ("toneInk", 4.5, True), ("repoInk", 4.5, True), ("roleInk", 4.5, True)):
            table = colors[group]
            pairs = table.items() if isinstance(table, dict) else enumerate(table)
            for name, pair in pairs:
                if str(name).startswith("$"):
                    continue
                for mode, backgrounds in surfaces.items():
                    color = rgb(pair[mode])
                    for background in map(rgb, backgrounds):
                        grounds = [background] + ([mix(color, background, 0.15)] if tinted else [])
                        for ground in grounds:
                            self.assertGreaterEqual(contrast(color, ground), floor, f"{group}.{name} {mode} on {background}")

    def test_white_reads_on_every_solid(self):
        """Solids are the light inks, so white text on them reaches 4.5:1."""
        colors = self.tokens["colors"]
        inks = [p["light"] for g in ("statusInk", "toneInk") for k, p in colors[g].items() if not k.startswith("$")]
        inks += [p["light"] for p in colors["repoInk"]]
        inks += [color for name, color in colors["role"].items() if not name.startswith("$")]
        for ink in inks:
            self.assertGreaterEqual(contrast(rgb("#FFFFFF"), rgb(ink)), 4.5, ink)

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
