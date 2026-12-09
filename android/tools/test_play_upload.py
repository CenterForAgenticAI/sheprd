#!/usr/bin/env python3
"""Offline tests for play_upload.py; no network or Play credentials needed."""
from pathlib import Path
import base64
import json
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import play_upload  # noqa: E402


class FakePlay(play_upload.Play):
    def __init__(self, track=None, bundles=None, fail_on=None):
        super().__init__("org.sheprd.remote", "token")
        self.track = track or {}
        self.bundles = bundles or []
        self.fail_on = fail_on
        self.calls = []

    def request(self, method, url, body=None, content_type="application/json", timeout=60):
        path = url.split("/applications/", 1)[1]
        self.calls.append((method, path))
        if self.fail_on and self.fail_on in path:
            raise play_upload.PlayError("boom")
        if method == "POST" and path.endswith("/edits"):
            return {"id": "e1"}
        if method == "GET" and "/tracks/" in path:
            return self.track
        if method == "GET" and path.endswith("/bundles"):
            return {"bundles": self.bundles}
        if method == "POST" and "uploadType=media" in path:
            return {"versionCode": 42}
        if method == "PUT":
            self.put_body = json.loads(body)
        return {}


class UploadTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.aab = Path(work.name) / "app.aab"
        self.aab.write_bytes(b"bundle")

    def run_upload(self, play):
        return play_upload.upload(play, self.aab, 42, "internal", "20261208.42", "commit abc")

    def test_uploads_assigns_track_and_commits(self):
        play = FakePlay(track={"releases": [{"status": "completed", "versionCodes": ["41"]}]})
        self.assertIn("released versionCode 42", self.run_upload(play))
        methods = [call[0] for call in play.calls]
        self.assertEqual(methods, ["POST", "GET", "GET", "POST", "PUT", "POST"])
        self.assertTrue(play.calls[-1][1].endswith("/edits/e1:commit"))
        release = play.put_body["releases"][0]
        self.assertEqual(release["versionCodes"], ["42"])
        self.assertEqual(release["status"], "completed")

    def test_rerun_reuses_bundle_already_in_play(self):
        play = FakePlay(bundles=[{"versionCode": 42}])
        self.run_upload(play)
        self.assertFalse(any("uploadType=media" in path for _, path in play.calls))
        self.assertEqual(play.calls[-1][0], "POST")

    def test_never_replaces_a_newer_track_release(self):
        play = FakePlay(track={"releases": [{"status": "completed", "versionCodes": ["43"]}]})
        self.assertIn("nothing to upload", self.run_upload(play))
        self.assertFalse(any(method == "PUT" for method, _ in play.calls))
        self.assertEqual(play.calls[-1][0], "DELETE")

    def test_failed_upload_discards_the_edit(self):
        play = FakePlay(fail_on="uploadType=media")
        with self.assertRaises(play_upload.PlayError):
            self.run_upload(play)
        self.assertEqual(play.calls[-1], ("DELETE", "org.sheprd.remote/edits/e1"))


class HelperTests(unittest.TestCase):
    def test_release_notes_fit_play_limit(self):
        track = play_upload.build_track(7, "x" * 80, "n" * 900)
        release = track["releases"][0]
        self.assertEqual(len(release["name"]), 50)
        self.assertEqual(len(release["releaseNotes"][0]["text"]), play_upload.MAX_NOTES)

    def test_rejects_out_of_range_version_code(self):
        with self.assertRaises(SystemExit):
            play_upload.main(["--package", "p", "--aab", __file__, "--version-code", "0",
                              "--release-name", "r"])

    def test_jwt_signature_verifies_with_openssl(self):
        with tempfile.TemporaryDirectory() as work:
            key = Path(work) / "key.pem"
            pub = Path(work) / "pub.pem"
            subprocess.run(["openssl", "genpkey", "-algorithm", "RSA", "-pkeyopt",
                            "rsa_keygen_bits:2048", "-out", str(key)],
                           check=True, capture_output=True)
            subprocess.run(["openssl", "pkey", "-in", str(key), "-pubout", "-out", str(pub)],
                           check=True, capture_output=True)
            data = play_upload.jwt_signing_input("sa@example.iam.gserviceaccount.com",
                                                 play_upload.TOKEN_URL, 1_000)
            signature = Path(work) / "sig"
            signature.write_bytes(play_upload.sign_rs256(key.read_text(), data))
            verified = subprocess.run(
                ["openssl", "dgst", "-sha256", "-verify", str(pub), "-signature", str(signature)],
                input=data, capture_output=True, check=False)
            self.assertEqual(verified.returncode, 0, verified.stderr)
        claims_part = data.split(b".")[1]
        claims = json.loads(base64.urlsafe_b64decode(claims_part + b"=" * (-len(claims_part) % 4)))
        self.assertEqual(claims["scope"], play_upload.SCOPE)
        self.assertEqual(claims["exp"] - claims["iat"], 3600)


if __name__ == "__main__":
    unittest.main()
