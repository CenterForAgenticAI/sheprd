"""What a release keeps to read its crash reports with."""
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
SCRIPTS = ROOT / "scripts/release"
TARGET = "test-apple-darwin" if sys.platform == "darwin" else "test-unknown-linux-gnu"
APP = """
pub mod crash {{ pub mod trace {{ include!("{trace}"); }} pub fn read() -> String {{ trace::trace() }} }}
#[inline(never)]
fn fails() -> String {{ std::hint::black_box(crash::read()) }}
fn main() {{ println!("{{}}", fails()); }}
"""


class SymbolsTests(unittest.TestCase):
    @unittest.skipUnless(sys.platform in ("darwin", "linux") and shutil.which("rustc"), "needs rustc")
    def test_a_stripped_builds_report_can_be_read(self):
        trace = (ROOT / "crates/sheprd-diagnostics/src/crash/trace.rs").read_text()
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            # An included file cannot start with module docs.
            (work / "trace.rs").write_text(re.sub(r"(?m)^//!.*\n", "", trace))
            (work / "app.rs").write_text(APP.format(trace=work / "trace.rs"))
            subprocess.run(["rustc", "--edition=2024", "-O", "--crate-name=sheprd_diagnostics", "app.rs",
                            "-o", "app"], cwd=work, check=True)

            def split(out):
                return subprocess.run(["bash", SCRIPTS / "split-symbols.sh", "app", TARGET, out],
                                      cwd=work, capture_output=True, text=True)

            done = split("symbols")
            self.assertEqual(done.returncode, 0, done.stderr)
            report = subprocess.check_output([work / "app"], text=True)
            self.assertNotIn("fails", report)
            (work / "report.txt").write_text(report)
            read = subprocess.check_output([sys.executable, "-B", SCRIPTS / "symbolicate.py", "report.txt",
                                            done.stdout.strip()], cwd=work, text=True)
            # Another build's symbols put the program at an impossible address.
            moved = re.sub(r"(?<=trace at: 0x)[0-9a-f]+", lambda at: f"{int(at[0], 16) + 16:x}", report)
            (work / "other.txt").write_text(moved)
            other = subprocess.run([sys.executable, "-B", SCRIPTS / "symbolicate.py", "other.txt",
                                    done.stdout.strip()], cwd=work, capture_output=True, text=True)
            self.assertNotEqual(other.returncode, 0)
            self.assertIn("another build", other.stderr)
            self.assertEqual(other.stdout, "")
            again = split("again")
            self.assertNotEqual(again.returncode, 0)
            self.assertIn("has no symbols", again.stderr)
        self.assertRegex(read, r"- sheprd_diagnostics(\[\w+\])?::fails")
        self.assertRegex(read, r"- sheprd_diagnostics(\[\w+\])?::main")

    def test_every_platform_keeps_its_symbols(self):
        workflow = (ROOT / ".github/workflows/release.yml").read_text()
        jobs = dict(re.findall(r"(?ms)^  ([\w-]+):\n(.*?)(?=^  [\w-]+:\n|\Z)", workflow))
        for name in ("macos-build", "linux", "windows"):
            with self.subTest(job=name):
                steps = jobs[name]
                build = steps.index("""--config 'profile.release.package.sheprd-gpui.strip="none"'""")
                split = steps.index("scripts/release/split-symbols.sh")
                # What runs in the smoke test is what ships.
                self.assertLess(build, split)
                self.assertLess(split, steps.index("smoke-cli.py"))
                self.assertIn("name: symbols-${{ matrix.target }}\n", steps)


if __name__ == "__main__":
    unittest.main()
