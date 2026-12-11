#!/usr/bin/env python3
"""Upload or promote a signed Play App Bundle on Google Play testing tracks.

Calls the Google Play Developer API (androidpublisher v3) directly with
Python's standard library; the service-account JWT is signed by the `openssl`
CLI so no third-party package or action ever sees the key.

    PLAY_SERVICE_ACCOUNT_JSON='{...}' play_upload.py \
        --package org.sheprd.remote --aab app.aab --version-code 123 \
        --track internal --release-name 20261208.123 --notes "commit abc"

    PLAY_SERVICE_ACCOUNT_JSON='{...}' play_upload.py \
        --package org.sheprd.remote --promote-from internal --version-code 123 \
        --track alpha --release-name 20261208.123 --notes "commit abc"

Uploads and promotions are idempotent: when the target track already serves
this versionCode, or a newer one, it exits successfully without changing
anything, and when Play already holds the bundle (a re-run of the same workflow
run), it is assigned to the track without being uploaded again.
"""
from __future__ import annotations

import argparse
import base64
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

API = "https://androidpublisher.googleapis.com/androidpublisher/v3/applications"
UPLOAD_API = "https://androidpublisher.googleapis.com/upload/androidpublisher/v3/applications"
TOKEN_URL = "https://oauth2.googleapis.com/token"
SCOPE = "https://www.googleapis.com/auth/androidpublisher"
# Play rejects versionCodes above this value.
MAX_VERSION_CODE = 2_100_000_000
# Play limits release notes to 500 characters per language.
MAX_NOTES = 500


class PlayError(RuntimeError):
    pass


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def jwt_signing_input(client_email: str, token_uri: str, now: int) -> bytes:
    header = {"alg": "RS256", "typ": "JWT"}
    claims = {
        "iss": client_email,
        "scope": SCOPE,
        "aud": token_uri,
        "iat": now,
        "exp": now + 3600,
    }
    return ".".join(
        b64url(json.dumps(part, separators=(",", ":")).encode()) for part in (header, claims)
    ).encode("ascii")


def sign_rs256(private_key_pem: str, data: bytes) -> bytes:
    # The key only ever lives in a 0600 file inside a private temp directory.
    with tempfile.TemporaryDirectory() as work:
        key_path = Path(work) / "key.pem"
        fd = os.open(key_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "w") as key_file:
            key_file.write(private_key_pem)
        result = subprocess.run(
            ["openssl", "dgst", "-sha256", "-sign", str(key_path)],
            input=data,
            capture_output=True,
            check=False,
        )
    if result.returncode != 0:
        raise PlayError("openssl could not sign the service-account JWT")
    return result.stdout


def build_track(version_code: int, release_name: str, notes: str) -> dict:
    release: dict = {
        "name": release_name[:50],
        "versionCodes": [str(version_code)],
        "status": "completed",
    }
    if notes.strip():
        release["releaseNotes"] = [{"language": "en-US", "text": notes.strip()[:MAX_NOTES]}]
    return {"releases": [release]}


def track_version_codes(track: dict) -> list[int]:
    return [
        int(code)
        for release in track.get("releases", [])
        if release.get("status") in ("completed", "inProgress", "halted")
        for code in release.get("versionCodes", [])
    ]


class Play:
    def __init__(self, package: str, token: str):
        self.package = urllib.parse.quote(package, safe="")
        self.token = token

    def request(self, method: str, url: str, body: bytes | None = None,
                content_type: str = "application/json", timeout: int = 60) -> dict:
        request = urllib.request.Request(url, data=body, method=method)
        request.add_header("Authorization", f"Bearer {self.token}")
        if body is not None:
            request.add_header("Content-Type", content_type)
        try:
            with urllib.request.urlopen(request, timeout=timeout) as response:
                raw = response.read()
        except urllib.error.HTTPError as error:
            detail = error.read().decode("utf-8", "replace")[:2000]
            raise PlayError(f"{method} {url.split('?')[0]} failed: HTTP {error.code}: {detail}") from error
        return json.loads(raw) if raw else {}

    def edit_url(self, edit_id: str, suffix: str = "") -> str:
        return f"{API}/{self.package}/edits/{urllib.parse.quote(edit_id, safe='')}{suffix}"

    def json_call(self, method: str, url: str, payload: dict | None = None) -> dict:
        body = None if payload is None else json.dumps(payload).encode()
        return self.request(method, url, body)


def access_token(account: dict) -> str:
    token_uri = account.get("token_uri") or TOKEN_URL
    signing_input = jwt_signing_input(account["client_email"], token_uri, int(time.time()))
    assertion = signing_input + b"." + b64url(sign_rs256(account["private_key"], signing_input)).encode()
    form = urllib.parse.urlencode({
        "grant_type": "urn:ietf:params:oauth:grant-type:jwt-bearer",
        "assertion": assertion.decode("ascii"),
    }).encode()
    request = urllib.request.Request(token_uri, data=form, method="POST")
    request.add_header("Content-Type", "application/x-www-form-urlencoded")
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return json.loads(response.read())["access_token"]
    except urllib.error.HTTPError as error:
        detail = error.read().decode("utf-8", "replace")[:500]
        raise PlayError(f"service-account token request failed: HTTP {error.code}: {detail}") from error


def commit_edit(play: Play, edit_id: str) -> bool:
    """Commit a Play edit, falling back to changesNotSentForReview when Play requires it.

    Returns True when changes were sent for review normally, False when staged
    with changesNotSentForReview=true.
    """
    try:
        play.json_call("POST", play.edit_url(edit_id, ":commit"))
        return True
    except PlayError as error:
        if "HTTP 400:" not in str(error) or "changesNotSentForReview" not in str(error):
            raise
        play.json_call("POST", play.edit_url(edit_id, ":commit?changesNotSentForReview=true"))
        return False


def track_path(track: str) -> str:
    return f"/tracks/{urllib.parse.quote(track, safe='')}"


def upload(play: Play, aab: Path, version_code: int, track: str, name: str, notes: str) -> str:
    edit_id = play.json_call("POST", f"{API}/{play.package}/edits", {})["id"]
    committed = False
    try:
        current = play.json_call("GET", play.edit_url(edit_id, track_path(track)))
        served = track_version_codes(current)
        if served and max(served) >= version_code:
            return (f"{track} track already serves versionCode {max(served)} "
                    f">= {version_code}; nothing to upload")

        bundles = play.json_call("GET", play.edit_url(edit_id, "/bundles")).get("bundles", [])
        if any(int(bundle.get("versionCode", 0)) == version_code for bundle in bundles):
            print(f"versionCode {version_code} is already in Play; assigning it to {track}")
        else:
            uploaded = play.request(
                "POST",
                f"{UPLOAD_API}/{play.package}/edits/{urllib.parse.quote(edit_id, safe='')}"
                "/bundles?uploadType=media",
                aab.read_bytes(),
                content_type="application/octet-stream",
                timeout=600,
            )
            if int(uploaded.get("versionCode", 0)) != version_code:
                raise PlayError(
                    f"Play read versionCode {uploaded.get('versionCode')} from the bundle, "
                    f"expected {version_code}"
                )

        play.json_call("PUT", play.edit_url(edit_id, track_path(track)),
                       build_track(version_code, name, notes))
        sent_for_review = commit_edit(play, edit_id)
        committed = True
        suffix = "" if sent_for_review else " (staged with changesNotSentForReview=true)"
        return f"released versionCode {version_code} to the {track} track{suffix}"
    finally:
        if not committed:
            try:
                play.request("DELETE", play.edit_url(edit_id))
            except (PlayError, urllib.error.URLError):
                pass


def promote(play: Play, version_code: int, source_track: str, track: str, name: str, notes: str) -> str:
    edit_id = play.json_call("POST", f"{API}/{play.package}/edits", {})["id"]
    committed = False
    try:
        current = play.json_call("GET", play.edit_url(edit_id, track_path(track)))
        served = track_version_codes(current)
        if served and max(served) >= version_code:
            return (f"{track} track already serves versionCode {max(served)} "
                    f">= {version_code}; nothing to promote")

        source = play.json_call("GET", play.edit_url(edit_id, track_path(source_track)))
        if version_code not in track_version_codes(source):
            raise PlayError(
                f"versionCode {version_code} is not on the {source_track} track"
            )

        play.json_call("PUT", play.edit_url(edit_id, track_path(track)),
                       build_track(version_code, name, notes))
        sent_for_review = commit_edit(play, edit_id)
        committed = True
        suffix = "" if sent_for_review else " (staged with changesNotSentForReview=true)"
        return f"promoted versionCode {version_code} from {source_track} to the {track} track{suffix}"
    finally:
        if not committed:
            try:
                play.request("DELETE", play.edit_url(edit_id))
            except (PlayError, urllib.error.URLError):
                pass


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--package", required=True)
    source_group = parser.add_mutually_exclusive_group(required=True)
    source_group.add_argument("--aab", type=Path)
    source_group.add_argument("--promote-from")
    parser.add_argument("--version-code", required=True, type=int)
    parser.add_argument("--track", default="internal")
    parser.add_argument("--release-name", required=True)
    parser.add_argument("--notes", default="")
    args = parser.parse_args(argv)

    if not 1 <= args.version_code <= MAX_VERSION_CODE:
        parser.error(f"--version-code must be between 1 and {MAX_VERSION_CODE}")
    if args.aab is not None and not args.aab.is_file():
        parser.error(f"{args.aab} does not exist")
    if args.promote_from is not None and args.promote_from == args.track:
        parser.error("--promote-from must differ from --track")
    raw_account = os.environ.get("PLAY_SERVICE_ACCOUNT_JSON", "")
    if not raw_account.strip():
        parser.error("PLAY_SERVICE_ACCOUNT_JSON is not set")
    try:
        account = json.loads(raw_account)
        account["client_email"], account["private_key"]
    except (ValueError, KeyError, TypeError):
        print("::error::PLAY_SERVICE_ACCOUNT_JSON is not a service-account JSON key", file=sys.stderr)
        return 1

    try:
        play = Play(args.package, access_token(account))
        if args.promote_from is not None:
            print(promote(play, args.version_code, args.promote_from, args.track, args.release_name, args.notes))
        else:
            print(upload(play, args.aab, args.version_code, args.track, args.release_name, args.notes))
    except (PlayError, urllib.error.URLError) as error:
        print(f"::error::Google Play upload failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
