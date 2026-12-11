"""Calendar version derivation; no network, no repository state."""
import importlib.util
from pathlib import Path
import subprocess
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "next-version.py"
SPEC = importlib.util.spec_from_file_location("next_version", SCRIPT)
NEXT = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(NEXT)


class NextVersionTests(unittest.TestCase):
    def next(self, today, run, tags):
        return NEXT.next_version(today, str(run), tags)

    def test_the_counter_is_the_run_number(self):
        self.assertEqual(self.next("20260920", 120, []), "20260920.120")
        self.assertEqual(self.next("20260920", 120, ["v20260920.2", "v20260919.119"]), "20260920.120")

    def test_a_rerun_beside_a_new_run_keeps_its_own_version(self):
        # Run 120 is rerun after run 130 published, while run 131 starts.
        tags = ["v20260920.130"]
        self.assertEqual(self.next("20260920", 120, tags), "20260920.120")
        self.assertEqual(self.next("20260920", 131, tags), "20260920.131")

    def test_rerunning_a_published_run_is_refused(self):
        for tag in ("v20260920.120", "refs/tags/v20260920.120", " v20260920.120\n"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                self.next("20260920", 120, [tag])

    def test_unrelated_tags_cannot_influence_publication(self):
        unrelated = ["v1.2.3", "20260920.7", "V20260920.7", "v020260920.7", "v20260920.07",
                     "v20260920.0", "v2026092.7", "v20260920.7-rc.1", "refs/heads/v20260920.7",
                     "vv20260920.7", "android-v20260921.7", "", "garbage"]
        self.assertEqual(self.next("20260920", 7, unrelated), "20260920.7")

    def test_rejects_bad_dates_run_numbers_and_future_tags(self):
        for today in ("", "2026092", "202609201", "02260920", "2026-09-20", "20260920.1"):
            with self.subTest(today=today), self.assertRaises(ValueError):
                self.next(today, 1, [])
        for run in ("", "0", "01", "-1", "1.5", "x", 2**64):
            with self.subTest(run=run), self.assertRaises(ValueError):
                self.next("20260920", run, [])
        with self.assertRaises(ValueError):
            self.next("20260920", 7, ["v20260921.1"])

    def test_command_line_reads_tags_from_stdin(self):
        result = subprocess.run(["python3", str(SCRIPT), "20260920", "7"], input="v20260920.1\nv20260919.3\n",
                                capture_output=True, text=True, timeout=10)
        self.assertEqual((result.returncode, result.stdout), (0, "20260920.7\n"))
        for arguments, stdin in (([], ""), (["20260920"], ""), (["20260920", "7", "extra"], ""),
                                 (["bad", "7"], ""), (["20260920", "7"], "v20260920.7\n")):
            with self.subTest(arguments=arguments, stdin=stdin):
                result = subprocess.run(["python3", str(SCRIPT), *arguments], input=stdin,
                                        capture_output=True, text=True, timeout=10)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(result.stdout, "")


if __name__ == "__main__":
    unittest.main()
