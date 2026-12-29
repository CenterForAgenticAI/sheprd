import tempfile
import unittest
from pathlib import Path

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
