"""Real worker processes with isolated home directories, no live SSH connections."""
import json
import os
from pathlib import Path
import subprocess
import shlex
import sys
from tempfile import TemporaryDirectory
import unittest


WORKER = (Path(__file__).resolve().parents[2] /
          "crates/sheprd-gpui/src/settings_window/pages/skills/worker.py")


class Skills(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.local = Path(temp.name) / "source home"
        self.remote = Path(temp.name) / "destination"
        self.remote.mkdir()
        self.path = Path(".agents/skills/my-skill")
        self.src = self.local / self.path
        self.dst = self.remote / self.path
        (self.src / "scripts").mkdir(parents=True)
        (self.src / "SKILL.md").write_text("v1")
        (self.src / "scripts/run").write_bytes(b"\x00\xff")
        (self.src / "scripts/run").chmod(0o700)

    def invoke(self, home, action, fail=False, **keys):
        request = dict(action=action, local=home == self.local, **keys)
        # The running interpreter: a version manager's `python3` shim reads HOME.
        command = "exec " + shlex.join([sys.executable, "-I", "-c", WORKER.read_text()])
        p = subprocess.run(["/bin/sh", "-c", command], text=True, timeout=10,
                           env=dict(os.environ, HOME=str(home)), input=json.dumps(request),
                           capture_output=True)
        if fail:
            self.assertNotEqual(p.returncode, 0)
            return p.stderr
        self.assertEqual(p.returncode, 0, p.stderr)
        return json.loads(p.stdout)

    def scan(self, home):
        return self.invoke(home, "scan")["skills"]

    def plan(self, before=None):
        digest = self.scan(self.local)["my-skill"]["digest"]
        files = self.invoke(self.local, "read", name="my-skill", digest=digest)
        return dict(name="my-skill", digest=digest, files=files, before=before)

    def test_install_update_preserves_bytes_mode_and_backup(self):
        (self.src / ".installed-by-app").write_text("machine specific")
        first = self.plan()
        self.assertEqual(self.scan(self.remote), {})
        self.assertFalse((self.remote / ".agents").exists())
        self.invoke(self.remote, "install", **first)
        self.assertFalse((self.dst / ".installed-by-app").exists())
        self.assertTrue(os.access(self.dst / "scripts/run", os.X_OK))
        self.assertEqual((self.dst / "scripts/run").read_bytes(), b"\x00\xff")
        self.assertEqual(self.scan(self.remote)["my-skill"], dict(digest=first["digest"], paths=[]))
        (self.src / "SKILL.md").write_text("v2")
        self.invoke(self.remote, "install", **self.plan(first["digest"]))
        self.assertEqual((self.dst / "SKILL.md").read_text(), "v2")
        backups = list((self.remote / ".agents/.sheprd-backups").glob("*/my-skill/SKILL.md"))
        self.assertEqual([file.read_text() for file in backups], ["v1"])

    def test_stale_source_destination_or_missing_refused(self):
        first = self.plan()
        self.invoke(self.remote, "install", **first)
        self.invoke(self.remote, "install", fail=True, **first)
        (self.src / "scripts/run").chmod(0o600)
        self.invoke(self.local, "read", name="my-skill", digest=first["digest"], fail=True)
        (self.dst / "SKILL.md").write_text("host edit")
        self.invoke(self.remote, "install", fail=True, **self.plan(first["digest"]))
        self.assertEqual((self.dst / "SKILL.md").read_text(), "host edit")

    def test_invalid_paths_and_hash_leave_no_partial_skill(self):
        for path in ("../outside", "/tmp/invalid", ".env", "sub/.ssh/key", "file.key"):
            plan = self.plan()
            plan["files"][path] = [False, "eA=="]
            self.invoke(self.remote, "install", fail=True, **plan)
            self.assertFalse(self.dst.exists())
        plan = self.plan()
        plan["files"]["SKILL.md"] = [False, "eA=="]
        self.invoke(self.remote, "install", fail=True, **plan)
        self.assertFalse(self.dst.exists())
        plan["name"] = "../outside"
        self.invoke(self.remote, "install", fail=True, **plan)
        self.assertFalse((self.remote / ".agents/outside").exists())

    def test_special_files_and_oversized_skills_are_blocked(self):
        link = self.src / "ref"
        link.symlink_to(self.src / "SKILL.md")
        self.assertIsNone(self.scan(self.local)["my-skill"]["digest"])
        link.unlink()
        link.write_bytes(b"A" * 4194305)
        self.assertIsNone(self.scan(self.local)["my-skill"]["digest"])
        link.unlink()
        os.mkfifo(link)
        self.assertIsNone(self.scan(self.local)["my-skill"]["digest"])

    def test_refuses_linked_destination_root(self):
        (self.remote / ".agents").symlink_to(self.local / ".agents")
        self.invoke(self.remote, "install", fail=True, **self.plan())
        self.assertEqual((self.src / "SKILL.md").read_text(), "v1")

    def test_does_not_execute_scripts_or_follow_a_linked_skill(self):
        script = self.src / "scripts/run"
        script.write_text("#!/bin/sh\ntouch \"$HOME/executed\"\n")
        self.dst.parent.mkdir(parents=True)
        self.dst.symlink_to(self.src)
        self.assertIsNone(self.scan(self.remote)["my-skill"]["digest"])
        self.invoke(self.remote, "install", fail=True, **self.plan())
        self.assertTrue(self.dst.is_symlink())
        self.dst.unlink()
        self.invoke(self.remote, "install", **self.plan())
        for home in (self.remote, self.local):
            self.assertFalse((home / "executed").exists())

    def invoke_with_fault(self, home, setup_code, **keys):
        request = dict(action="install", local=False, **keys)
        harness = (
            "import importlib.util, json, sys\n"
            f"spec = importlib.util.spec_from_file_location('worker', {str(WORKER)!r})\n"
            "worker = importlib.util.module_from_spec(spec)\n"
            "spec.loader.exec_module(worker)\n"
            f"{setup_code}\n"
            "try:\n"
            "    print(json.dumps(worker.main(json.load(sys.stdin))))\n"
            "except (OSError, ValueError, KeyError, TypeError) as error:\n"
            "    sys.exit(str(error))\n"
        )
        command = "exec " + shlex.join([sys.executable, "-I", "-c", harness])
        return subprocess.run(
            ["/bin/sh", "-c", command], text=True, timeout=10,
            env=dict(os.environ, HOME=str(home)), input=json.dumps(request),
            capture_output=True,
        )

    def test_failed_replacement_restores_destination_and_cleans_staging(self):
        first = self.plan()
        self.invoke(self.remote, "install", **first)
        (self.src / "SKILL.md").write_text("v2")
        update = self.plan(first["digest"])

        # 1. Final verification on the moved backup fails after destination.rename(backup).
        p = self.invoke_with_fault(
            self.remote,
            "real_bundle = worker.bundle\n"
            "def fake_bundle(path, *args, **kwargs):\n"
            "    if worker.BACKUPS in path.parents:\n"
            "        return '0' * 64, {}\n"
            "    return real_bundle(path, *args, **kwargs)\n"
            "worker.bundle = fake_bundle\n",
            **update,
        )
        self.assertNotEqual(p.returncode, 0)
        self.assertIn("Destination changed", p.stderr)
        self.assertTrue((self.remote / ".agents/.sheprd-backups").is_dir())
        self.assertEqual((self.dst / "SKILL.md").read_text(), "v1")
        self.assertEqual(list((self.remote / ".agents/skills").glob(".incoming-*")), [])
        self.assertEqual(list((self.remote / ".agents/.sheprd-backups").iterdir()), [])

        # 2. Moving staged replacement into place fails after destination.rename(backup).
        p = self.invoke_with_fault(
            self.remote,
            "real_rename = worker.Path.rename\n"
            "def fake_rename(self, target):\n"
            "    if self.parent.name.startswith('.incoming-'):\n"
            "        raise OSError('simulated rename failure')\n"
            "    return real_rename(self, target)\n"
            "worker.Path.rename = fake_rename\n",
            **update,
        )
        self.assertNotEqual(p.returncode, 0)
        self.assertIn("simulated rename failure", p.stderr)
        self.assertEqual((self.dst / "SKILL.md").read_text(), "v1")
        self.assertEqual(list((self.remote / ".agents/skills").glob(".incoming-*")), [])
        self.assertEqual(list((self.remote / ".agents/.sheprd-backups").iterdir()), [])

    def test_hundred_skills(self):
        for i in range(99):
            path = self.src.parent / f"tool-{i}"
            path.mkdir()
            (path / "SKILL.md").write_text(str(i))
        self.assertEqual(len(self.scan(self.local)), 100)


if __name__ == "__main__":
    unittest.main()
