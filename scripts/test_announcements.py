#!/usr/bin/env python3
"""Tests for scripts/announcements.py, which edits Sheprd's signed announcements."""

import json
import os
import subprocess
import sys
import tempfile
import unittest

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "announcements.py")


def run(*args):
    return subprocess.run(
        [sys.executable, SCRIPT, *args], capture_output=True, text=True, check=False
    )


class AnnouncementsTest(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.path = os.path.join(self.directory.name, "announcements.json")

    def tearDown(self):
        self.directory.cleanup()

    def read(self):
        with open(self.path, encoding="utf-8") as file:
            return json.load(file)

    def test_add_creates_a_stamped_file_with_the_message(self):
        result = run(
            "add", self.path, "2026-12-09-old-builds", "--level", "critical",
            "--title", "Old builds", "--body", "Update by hand.",
            "--link-label", "Download", "--link-url", "https://sheprd.org/#download",
            "--platform", "windows", "--max-version", "20261102.2", "--for-days", "30",
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        data = self.read()
        self.assertEqual(data["kind"], "sheprd-announcements")
        self.assertEqual(data["version"], 1)
        self.assertGreater(data["expires"], data["serial"])
        message = data["messages"][0]
        self.assertEqual(message["level"], "critical")
        self.assertEqual(message["platforms"], ["windows"])
        self.assertEqual(message["link"]["url"], "https://sheprd.org/#download")
        self.assertGreater(message["expires"], message["published"])

    def test_every_change_raises_the_serial(self):
        run("add", self.path, "a", "--title", "A")
        first = self.read()["serial"]
        run("stamp", self.path)
        self.assertGreater(self.read()["serial"], first)

    def test_ids_are_never_reused_and_remove_needs_a_known_id(self):
        run("add", self.path, "a", "--title", "A")
        self.assertNotEqual(run("add", self.path, "a", "--title", "Again").returncode, 0)
        self.assertNotEqual(run("remove", self.path, "missing").returncode, 0)
        self.assertEqual(run("remove", self.path, "a").returncode, 0)
        self.assertEqual(self.read()["messages"], [])

    def test_refuses_what_clients_would_refuse(self):
        for args in (
            ["bad id", "--title", "T"],
            ["a", "--title", "x" * 121],
            ["a", "--title", "T", "--link-label", "Go", "--link-url", "https://evil.com/"],
            ["a", "--title", "T", "--link-label", "Go", "--link-url", "http://sheprd.org/"],
            ["a", "--title", "T", "--link-url", "https://sheprd.org/"],
            ["a", "--title", "T", "--max-version", "latest"],
            ["a", "--title", "Two\nlines"],
            ["a", "--title", "T", "--body", "tab\there"],
            ["a", "--title", "T", "--body", "escape \x1b[31m"],
            ["a", "--title", "T", "--link-label", "G\no","--link-url", "https://sheprd.org/x"],
            ["a", "--title", "T", "--link-label", "Go", "--link-url", "https://github.com/sheprd-labs/../evil"],
            ["a", "--title", "T", "--link-label", "Go", "--link-url", "https://github.com/sheprd-labs/%2e%2e/evil"],
            ["a", "--title", "T", "--link-label", "Go", "--link-url", "https://github.com/sheprd-labs/..\\evil"],
            ["a", "--title", "T", "--link-label", "Go", "--link-url", "https://sheprd.org.evil.com/"],
        ):
            result = run("add", self.path, *args)
            self.assertNotEqual(result.returncode, 0, args)
        self.assertFalse(os.path.exists(self.path))

    def test_a_body_keeps_its_line_breaks_and_github_links_inside_the_organization_pass(self):
        result = run(
            "add", self.path, "a", "--title", "T", "--body", "One\nTwo",
            "--link-label", "Releases", "--link-url", "https://github.com/sheprd-labs/sheprd/releases",
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        message = self.read()["messages"][0]
        self.assertEqual(message["body"], "One\nTwo")
        self.assertEqual(message["link"]["url"], "https://github.com/sheprd-labs/sheprd/releases")

    def test_a_file_too_large_for_clients_leaves_the_working_file_alone(self):
        long_title, long_body = "标" * 120, "文" * 600
        # Each message is about 2 KiB of UTF-8, so the file outgrows 64 KiB
        # before it reaches 32 messages.
        for index in range(32):
            before = self.read() if os.path.exists(self.path) else None
            result = run("add", self.path, f"m{index}", "--title", long_title, "--body", long_body)
            if result.returncode != 0:
                break
        else:
            self.fail("every message was taken")
        self.assertIn("bytes", result.stderr)
        self.assertEqual(self.read(), before)
        self.assertLessEqual(os.path.getsize(self.path), 64 * 1024)


if __name__ == "__main__":
    unittest.main()
