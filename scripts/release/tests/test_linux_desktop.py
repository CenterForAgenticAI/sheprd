"""Validate the Linux desktop entry and its URL scheme handler registration."""
import configparser
from pathlib import Path
import shutil
import subprocess
import unittest


ROOT = Path(__file__).resolve().parents[3]
DESKTOP = ROOT / "scripts/release/org.sheprd.Sheprd.desktop"
VM_DESKTOP = ROOT / "scripts/release/org.sheprd.SheprdVM.desktop"
SMOKE = ROOT / "scripts/release/smoke-linux-packages.sh"


class LinuxDesktopEntryTests(unittest.TestCase):
    def test_desktop_entry_registers_sheprd_and_herdr_gpui_url_schemes(self):
        parser = configparser.ConfigParser(interpolation=None)
        parser.optionxform = str
        parser.read_string(DESKTOP.read_text(encoding="utf-8"))
        self.assertEqual(parser.sections(), ["Desktop Entry"])
        entry = parser["Desktop Entry"]
        self.assertEqual(entry["Type"], "Application")
        self.assertEqual(entry["Name"], "Sheprd")
        self.assertEqual(entry["Exec"], "sheprd %u")
        self.assertEqual(entry["Icon"], "sheprd")
        self.assertEqual(entry["Terminal"], "false")
        self.assertEqual(entry["StartupWMClass"], "org.sheprd.Sheprd")
        mime_type = entry["MimeType"]
        self.assertTrue(mime_type.endswith(";"), mime_type)
        schemes = [part for part in mime_type.split(";") if part]
        self.assertEqual(
            schemes,
            ["x-scheme-handler/sheprd", "x-scheme-handler/herdr-gpui"],
        )

    def test_vm_app_entry_names_its_program_and_windows(self):
        parser = configparser.ConfigParser(interpolation=None)
        parser.optionxform = str
        parser.read_string(VM_DESKTOP.read_text(encoding="utf-8"))
        entry = parser["Desktop Entry"]
        self.assertEqual((entry["Name"], entry["Exec"], entry["Icon"]),
                         ("Sheprd VM", "sheprd-vm-menubar", "sheprd"))
        # The desktop finds the entry of a window by the app's own name for it.
        self.assertEqual(entry["StartupWMClass"], VM_DESKTOP.stem)
        windows = (ROOT / "crates/sheprd-vm-menubar/src/app/windows.rs").read_text(encoding="utf-8")
        self.assertIn(f'const APP_ID: &str = "{VM_DESKTOP.stem}";', windows)

    def test_smoke_script_checks_desktop_entry_scheme_registration(self):
        text = SMOKE.read_text(encoding="utf-8")
        self.assertIn('grep -Fxq "Exec=sheprd %u"', text)
        self.assertIn(
            'grep -Fxq "MimeType=x-scheme-handler/sheprd;x-scheme-handler/herdr-gpui;"',
            text,
        )

    @unittest.skipUnless(
        shutil.which("desktop-file-validate"),
        "desktop-file-validate is not installed",
    )
    def test_desktop_entry_passes_desktop_file_validate(self):
        result = subprocess.run(
            ["desktop-file-validate", str(DESKTOP), str(VM_DESKTOP)],
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
