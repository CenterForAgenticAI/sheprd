import contextlib
import io
import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

if __package__:
    from . import phone_worktrees as report
else:
    import phone_worktrees as report

PREFIX = "2026-12-29T18:00:01.123456Z  INFO sheprd_remote_control::native::create::creations"


def event(tag, via, result):
    return (f"{PREFIX}::diagnostics: phone_workspace attempt={tag * 16} "
            f"folder={'c' * 16} branch={'d' * 16} via={via} "
            f'backend="herdr-core" stage=CheckingOut elapsed_ms=42 result="{result}" '
            'hint="lfs_missing"')


class ReportTests(unittest.TestCase):
    def test_overlapping_attempts_are_matched_by_tag(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "daemon.log"
            path.write_text("\n".join([
                event("a", "Relay", "started"),
                event("b", "Lan", "started"),
                event("a", "Relay", "failed"),
                event("b", "Lan", "ok"),
                event("e", "Other", "running"),
            ]))
            rows = report.recent(path, 20, False)
            self.assertEqual([r["result"] for r in rows], ["failed", "ok", "running"])
            self.assertEqual(rows[0]["via"], "Relay")
            self.assertEqual(rows[0]["hint"], "lfs_missing")
            self.assertEqual(rows[1]["via"], "Lan")
            self.assertEqual(report.recent(path, 1, True), rows[:1])
            self.assertEqual(report.recent(path, 1, False), rows[-1:])

    def run_with_journalctl(self, script):
        """Runs the report as on Linux, with `script` as journalctl."""
        with tempfile.TemporaryDirectory() as tmp:
            fake = Path(tmp) / "journalctl"
            fake.write_text(f"#!/bin/sh\n{script}\n")
            fake.chmod(0o755)
            out = io.StringIO()
            with (mock.patch.dict(os.environ, {"PATH": f"{tmp}:{os.environ['PATH']}"}),
                  mock.patch.object(report.sys, "platform", "linux"),
                  mock.patch.object(report.sys, "argv", ["phone_worktrees.py", "--json"]),
                  contextlib.redirect_stdout(out), contextlib.redirect_stderr(out)):
                report.main()
            return json.loads(out.getvalue())

    def test_linux_reads_the_service_journal(self):
        rows = self.run_with_journalctl(
            f'case "$*" in *--user-unit={report.UNIT}*--output=cat*) ;; *) exit 1 ;; esac\n'
            f"cat <<'END'\n{event('a', 'Relay', 'failed')}\nEND")
        self.assertEqual([(r["via"], r["hint"]) for r in rows], [("Relay", "lfs_missing")])

    def test_a_failing_journal_is_an_error_not_an_empty_report(self):
        with self.assertRaises(SystemExit) as stopped:
            self.run_with_journalctl("exit 1")
        self.assertEqual(stopped.exception.code, 2)

    def test_never_print_free_text(self):
        line = event("a", "secret", "failed").replace("lfs_missing", "/private/path")
        row = report.parse(line + " token=secret")
        self.assertEqual(row["hint"], "unknown")
        self.assertNotIn("secret", str(row))
        self.assertIsNone(report.parse(line.replace("a" * 16, "private")))
        self.assertIsNone(report.parse(line + " result=ok"))

    def test_legacy_log_does_not_infer_route_or_reason(self):
        row = report.parse(f"{PREFIX}: A phone's new workspace ended ok=false elapsed_ms=123")
        self.assertEqual(row["result"], "failed")
        self.assertEqual(row["via"], "unknown")
        self.assertEqual(row["hint"], "unknown")
        self.assertIsNone(report.parse(f"{PREFIX}: A phone's new workspace failed error=secret"))


if __name__ == "__main__":
    unittest.main()
