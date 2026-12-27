"""Offline tests for website/tools/download_count.py."""

import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "website/tools"))
import download_count


def release(*names, draft=False):
    return {"draft": draft, "assets": [{"name": name, "download_count": 10} for name in names]}


class DownloadCountTests(unittest.TestCase):
    def test_counts_every_installable_package_under_both_names(self):
        names = [
            "Sheprd-20261226.1-universal-apple-darwin.dmg",
            "Herdr-20261020.1-universal-apple-darwin.dmg",
            "Sheprd-20261226.1-x86_64-pc-windows-msvc-setup.exe",
            "Sheprd-20261226.1-aarch64-pc-windows-msvc.zip",
            "Sheprd-20261226.1-x86_64-unknown-linux-gnu.deb",
            "Sheprd-20261226.1-aarch64-unknown-linux-gnu.rpm",
            "Sheprd-20261226.1-x86_64-unknown-linux-gnu.pkg.tar.zst",
            "Sheprd-20261226.1-x86_64-unknown-linux-gnu.tar.gz",
            "Sheprd-android-20261226.1.apk",
            "Sheprd-android-20261226.1-debug.apk",
        ]
        self.assertEqual(download_count.count_downloads([release(*names)]), 10 * len(names))

    def test_reports_downloads_by_platform(self):
        counts = download_count.count_by_platform([release(
            "Sheprd-20261226.1-universal-apple-darwin.dmg", "Herdr-20261020.1-universal-apple-darwin.dmg",
            "Sheprd-20261226.1-x86_64-unknown-linux-gnu.deb", "Sheprd-android-20261226.1.apk")])
        self.assertEqual(counts, {"macOS": 20, "Windows": 0, "Linux": 10, "Android": 10})
        lines = [line.split() for line in download_count.report(counts).splitlines()]
        self.assertEqual(lines[0], ["macOS", "20", "50.0%"])
        self.assertEqual(lines[-1], ["Total", "40"])

    def test_ignores_files_the_app_fetches_and_drafts(self):
        dmg = "Sheprd-20261226.1-universal-apple-darwin.dmg"
        noise = [
            "update-manifest.json", "update-manifest.sig", "SHA256SUMS", dmg + ".sha256", dmg + ".sig",
            "sheprd-20261226.1-macos-universal.app.tar.gz",
            "herdr-gpui-20261020.1-x86_64-unknown-linux-gnu-update.tar.gz",
            "sheprd-acp-20261226.1-linux-musl.tar.gz", "Sheprd-20261226.1.cdx.json",
        ]
        self.assertEqual(download_count.count_downloads([release(*noise), release(dmg, draft=True)]), 0)

    def test_reads_every_page_and_fails_rather_than_undercounting(self):
        pages = {1: [release()] * 100, 2: [release()] * 3}
        self.assertEqual(len(download_count.fetch_releases(pages.get)), 103)
        with self.assertRaises(ValueError):
            download_count.fetch_releases(lambda page: [release()] * 100)

    def test_rejects_an_empty_count(self):
        for total in (0, -1, None, True, "5"):
            with self.subTest(total=total), self.assertRaises(ValueError):
                download_count.render(total, "2026-12-26")

    def test_preserve_keeps_a_valid_live_count_and_drops_anything_else(self):
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "downloads.json"
            download_count.preserve(output, lambda: b'{"total": 54323, "updated": "2026-12-26"}')
            self.assertEqual(json.loads(output.read_text()), {"total": 54323, "updated": "2026-12-26"})
            for body in (b"<html>", b"[]", b"{}", b'{"total": "x", "updated": "2026-12-26"}',
                         b'{"total": 5, "updated": 5}'):
                with self.subTest(body=body):
                    output.write_text("stale")
                    download_count.preserve(output, lambda: body)
                    self.assertFalse(output.exists())

    def test_the_site_refreshes_daily_and_hides_a_missing_count(self):
        workflow = (ROOT / ".github/workflows/site.yml").read_text()
        self.assertRegex(workflow, r'schedule:\n(?: +#.*\n)* +- cron: "\d+ \d+ \* \* \*"')
        self.assertIn("download_count.py redirects/downloads.json", workflow)
        self.assertIn("download_count.py --preserve website/site/downloads.json", workflow)
        page = (ROOT / "website/site/index.html").read_text()
        self.assertIn('<p class="hero-downloads" id="downloads"></p>', page)
        self.assertIn("\n/downloads.json\n", (ROOT / "website/site/_headers").read_text())


if __name__ == "__main__":
    unittest.main()
