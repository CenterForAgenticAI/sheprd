#!/usr/bin/env python3
"""check-new-advisories.py blames a pull request only for what it adds."""
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import sys
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location("advisories", Path(__file__).with_name("check-new-advisories.py"))
CHECK = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CHECK)


def diagnostic(advisory, crate, version, severity="error", code="vulnerability"):
    return json.dumps({"type": "diagnostic", "fields": {
        "severity": severity, "code": code, "message": "bad", "labels": [], "notes": [],
        "advisory": {"id": advisory, "package": crate} if advisory else None,
        "graphs": [{"Krate": {"name": crate, "version": version}}]}})


def summary(errors):
    return json.dumps({"type": "summary", "fields": {"advisories": {"errors": errors}}})


class Parse(unittest.TestCase):
    def test_reads_errors_only(self):
        output = "\n".join([diagnostic("RUSTSEC-1", "a", "1.0.0"), diagnostic(None, "b", "2.0.0", code="yanked"),
                            diagnostic("RUSTSEC-2", "c", "3.0.0", severity="note"), summary(2)])
        self.assertEqual(set(CHECK.parse(output, 1)), {("RUSTSEC-1", "a", "1.0.0"), ("yanked", "b", "2.0.0")})
        self.assertEqual(CHECK.parse(summary(0), 0), {})

    def test_a_check_that_did_not_complete_never_passes(self):
        log = json.dumps({"type": "log", "fields": {"level": "ERROR", "message": "failed to fetch crates"}})
        for output, status in (("", 0), (log, 1), ("not json", 1), (summary(0), 1), (summary(1), 1),
                               (summary(0), 2), (diagnostic("RUSTSEC-1", "a", "1.0.0"), 1),
                               (diagnostic("RUSTSEC-1", "a", "1.0.0") + "\n" + summary(1), 0),
                               ('{"type": "diagnostic", "fields": {"severity": "error"}}', 1)):
            with self.subTest(output=output, status=status), self.assertRaises(CHECK.CheckError):
                CHECK.parse(output, status)


class Compare(unittest.TestCase):
    def run_main(self, found, known):
        with mock.patch.object(CHECK, "advisories", return_value=dict.fromkeys(found, "bad")), \
                mock.patch.object(CHECK, "base_advisories", side_effect=[dict.fromkeys(known, "bad")]) as base, \
                mock.patch.object(sys, "argv", ["check", "BASE"]), \
                contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            return CHECK.main(), base.called

    def test_only_what_the_base_lacks_fails(self):
        old, new = ("RUSTSEC-1", "a", "1.0.0"), ("RUSTSEC-2", "b", "1.0.0")
        self.assertEqual(self.run_main([old], [old]), (0, True))
        self.assertEqual(self.run_main([old, new], [old]), (1, True))
        self.assertEqual(self.run_main([new], [old]), (1, True))
        # Moving to another affected version is the pull request's choice.
        self.assertEqual(self.run_main([("RUSTSEC-1", "a", "1.1.0")], [old]), (1, True))

    def test_a_clean_checkout_skips_the_base(self):
        self.assertEqual(self.run_main([], []), (0, False))

    def test_a_failed_check_fails(self):
        with mock.patch.object(CHECK, "advisories", side_effect=CHECK.CheckError("no")), \
                mock.patch.object(sys, "argv", ["check", "BASE"]), contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(CHECK.main(), 1)


if __name__ == "__main__":
    unittest.main()
