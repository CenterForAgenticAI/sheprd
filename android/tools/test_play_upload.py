#!/usr/bin/env python3
"""Offline tests for play_upload.py; no network or Play credentials needed."""
from pathlib import Path
import base64
import json
import subprocess
import sys
import io
import tempfile
import unittest
import urllib.error
import urllib.parse
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import play_upload  # noqa: E402


class FakePlay(play_upload.Play):
    def __init__(self, track=None, tracks=None, bundles=None, fail_on=None, fail_once_on=None):
        super().__init__("org.sheprd.remote", "token")
        self.track = track or {}
        self.tracks = tracks or {}
        self.bundles = bundles or []
        self.fail_on = fail_on
        self.fail_once_on = dict(fail_once_on or {})
        self.calls = []

    def request(self, method, url, body=None, content_type="application/json", timeout=60):
        path = url.split("/applications/", 1)[1]
        self.calls.append((method, path))
        for needle, message in list(self.fail_once_on.items()):
            if needle in path:
                del self.fail_once_on[needle]
                raise play_upload.PlayError(message)
        if self.fail_on and self.fail_on in path:
            raise play_upload.PlayError("boom")
        if method == "POST" and path.endswith("/edits"):
            return {"id": "e1"}
        if method == "GET" and "/tracks/" in path:
            track_name = path.rsplit("/tracks/", 1)[1]
            return self.tracks.get(track_name, self.track)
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

    def test_promotes_internal_version_code_to_alpha_without_uploading(self):
        play = FakePlay(tracks={
            "internal": {"releases": [{"status": "completed", "versionCodes": ["42"]}]},
            "alpha": {"releases": [{"status": "completed", "versionCodes": ["41"]}]},
        })
        result = play_upload.promote(play, 42, "internal", "alpha", "20261209.42", "commit abc")
        self.assertIn("promoted versionCode 42 from internal to the alpha track", result)
        self.assertFalse(any("uploadType=media" in path for _, path in play.calls))
        self.assertEqual(play.calls, [
            ("POST", "org.sheprd.remote/edits"),
            ("GET", "org.sheprd.remote/edits/e1/tracks/alpha"),
            ("GET", "org.sheprd.remote/edits/e1/tracks/internal"),
            ("PUT", "org.sheprd.remote/edits/e1/tracks/alpha"),
            ("POST", "org.sheprd.remote/edits/e1:commit"),
        ])
        self.assertEqual(play.put_body["releases"][0]["versionCodes"], ["42"])

    def test_promote_refuses_version_code_missing_from_source_track(self):
        play = FakePlay(tracks={
            "internal": {"releases": [{"status": "completed", "versionCodes": ["41"]}]},
            "alpha": {"releases": [{"status": "completed", "versionCodes": ["40"]}]},
        })
        with self.assertRaisesRegex(play_upload.PlayError, "not on the internal track"):
            play_upload.promote(play, 42, "internal", "alpha", "20261209.42", "commit abc")
        self.assertEqual(play.calls[-1], ("DELETE", "org.sheprd.remote/edits/e1"))

    def test_promote_skips_when_target_track_is_already_at_or_ahead(self):
        play = FakePlay(tracks={
            "internal": {"releases": [{"status": "completed", "versionCodes": ["42"]}]},
            "alpha": {"releases": [{"status": "completed", "versionCodes": ["42"]}]},
        })
        result = play_upload.promote(play, 42, "internal", "alpha", "20261209.42", "commit abc")
        self.assertIn("nothing to promote", result)
        self.assertEqual(play.calls[-1], ("DELETE", "org.sheprd.remote/edits/e1"))

    def test_commit_retries_with_changes_not_sent_for_review_when_required(self):
        play = FakePlay(
            tracks={
                "internal": {"releases": [{"status": "completed", "versionCodes": ["42"]}]},
                "alpha": {"releases": [{"status": "completed", "versionCodes": ["41"]}]},
            },
            fail_once_on={
                ":commit": "POST ...:commit failed: HTTP 400: Please set changesNotSentForReview to true",
            },
        )
        result = play_upload.promote(play, 42, "internal", "alpha", "20261209.42", "commit abc")
        self.assertIn("changesNotSentForReview=true", result)
        self.assertEqual(play.calls[-2:], [
            ("POST", "org.sheprd.remote/edits/e1:commit"),
            ("POST", "org.sheprd.remote/edits/e1:commit?changesNotSentForReview=true"),
        ])

    def test_cli_rejects_promote_from_same_track_or_both_sources(self):
        with self.assertRaises(SystemExit):
            play_upload.main([
                "--package", "p", "--promote-from", "alpha", "--track", "alpha",
                "--version-code", "42", "--release-name", "r",
            ])
        with self.assertRaises(SystemExit):
            play_upload.main([
                "--package", "p", "--aab", __file__, "--promote-from", "internal",
                "--version-code", "42", "--release-name", "r",
            ])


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


class FakeResponse(io.BytesIO):
    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()


def http_error(url, code, body):
    return urllib.error.HTTPError(url, code, "error", {}, io.BytesIO(body))


class HttpTests(unittest.TestCase):
    """Replace urlopen itself so the real request-building code runs."""

    def test_token_request_posts_a_signed_jwt_bearer_assertion(self):
        seen = {}

        def urlopen(request, timeout):
            seen["request"], seen["timeout"] = request, timeout
            return FakeResponse(b'{"access_token": "tok"}')

        account = {"client_email": "sa@example.iam.gserviceaccount.com", "private_key": "k"}
        with mock.patch.object(play_upload, "sign_rs256", return_value=b"sig"), \
                mock.patch("urllib.request.urlopen", urlopen):
            self.assertEqual(play_upload.access_token(account), "tok")
        request = seen["request"]
        self.assertEqual(request.full_url, play_upload.TOKEN_URL)
        self.assertEqual(request.get_method(), "POST")
        self.assertEqual(request.get_header("Content-type"), "application/x-www-form-urlencoded")
        form = urllib.parse.parse_qs(request.data.decode())
        self.assertEqual(form["grant_type"], ["urn:ietf:params:oauth:grant-type:jwt-bearer"])
        header, claims, signature = form["assertion"][0].split(".")
        self.assertTrue(header and claims)
        self.assertEqual(signature, play_upload.b64url(b"sig"))

    def test_token_errors_report_the_status(self):
        def urlopen(request, timeout):
            raise http_error(request.full_url, 400, b'{"error": "invalid_grant"}')

        account = {"client_email": "sa@example.iam.gserviceaccount.com", "private_key": "k"}
        with mock.patch.object(play_upload, "sign_rs256", return_value=b"sig"), \
                mock.patch("urllib.request.urlopen", urlopen):
            with self.assertRaisesRegex(play_upload.PlayError, "HTTP 400: .*invalid_grant"):
                play_upload.access_token(account)

    def test_upload_request_sends_bearer_token_and_bundle_bytes(self):
        seen = {}

        def urlopen(request, timeout):
            seen["request"], seen["timeout"] = request, timeout
            return FakeResponse(b'{"versionCode": 42}')

        play = play_upload.Play("org.sheprd.remote", "tok")
        with mock.patch("urllib.request.urlopen", urlopen):
            result = play.request("POST", "https://example.invalid/bundles?uploadType=media",
                                  b"bundle", content_type="application/octet-stream", timeout=600)
        self.assertEqual(result, {"versionCode": 42})
        request = seen["request"]
        self.assertEqual(request.get_header("Authorization"), "Bearer tok")
        self.assertEqual(request.get_header("Content-type"), "application/octet-stream")
        self.assertEqual(request.data, b"bundle")
        self.assertEqual(seen["timeout"], 600)

    def test_empty_responses_and_requests_without_body(self):
        seen = {}

        def urlopen(request, timeout):
            seen["request"] = request
            return FakeResponse(b"")

        play = play_upload.Play("org.sheprd.remote", "tok")
        with mock.patch("urllib.request.urlopen", urlopen):
            self.assertEqual(play.request("DELETE", "https://example.invalid/edits/e1"), {})
        self.assertIsNone(seen["request"].get_header("Content-type"))

    def test_api_errors_name_the_call_and_status_without_the_token(self):
        def urlopen(request, timeout):
            raise http_error(request.full_url, 403, b"The caller does not have permission")

        play = play_upload.Play("org.sheprd.remote", "secret-token")
        with mock.patch("urllib.request.urlopen", urlopen):
            with self.assertRaises(play_upload.PlayError) as raised:
                play.request("GET", "https://example.invalid/edits/e1/bundles?x=1")
        message = str(raised.exception)
        self.assertIn("GET https://example.invalid/edits/e1/bundles failed: HTTP 403", message)
        self.assertIn("does not have permission", message)
        self.assertNotIn("secret-token", message)


if __name__ == "__main__":
    unittest.main()
