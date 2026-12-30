"""Summarize recent phone workspace attempts on this host without dumping raw logs."""

import argparse
from collections import OrderedDict
from io import BytesIO
import json
import os
from pathlib import Path
import re
import subprocess
import sys

MAX_BYTES = 16 * 1024 * 1024
# The systemd user service logs to the journal, not to a file.
UNIT = "herdr-remote-control.service"
JOURNAL_LINES = 100_000
PREFIX = re.compile(
    r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z)\s+INFO "
    r"sheprd_remote_control::native::create::creations(?:::diagnostics)?: (.*)$",
    re.ASCII,
)
OLD = re.compile(r"A phone's new workspace ended ok=(true|false) elapsed_ms=([0-9]{1,20})")
TAG = re.compile("[0-9a-f]{16}")
# Never copy arbitrary fields from the log, even from a matching line.
VALUES = {
    "via": "Lan Local Relay Remote Tailscale Other",
    "backend": "default herdr herdr-core tmux sheprd t3code",
    "stage": "Fetching CheckingOut Opening StartingChat",
    "result": "started running ok failed",
    "hint": (
        "none unknown timeout busy disconnected backend_unavailable agent_missing "
        "chat_unavailable folder source disk_full lfs_missing filter_failed "
        "branch_in_use permission_denied invalid_ref git_refused"
    ),
}


def daemon_log():
    root = Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local/state")
    app = root / "sheprd/app"
    legacy = root / "herdr/gpui"
    if not app.is_dir() and legacy.is_dir():
        app = legacy
    return app / "remote/daemon.log"


def parse(line):
    match = PREFIX.fullmatch(line)
    if not match:
        return None
    when, body = match.groups()
    old = OLD.fullmatch(body)
    if old:
        # The old format has no common ID with the HTTP log. Concurrent
        # requests make even an adjacent POST unsafe to attribute.
        return dict(time=when, result="ok" if old[1] == "true" else "failed",
                    elapsed_ms=int(old[2]), via="unknown", hint="unknown")
    if not body.startswith("phone_workspace "):
        return None
    fields = {}
    for pair in body.split()[1:]:
        name, sep, value = pair.partition("=")
        if not sep or name in fields:
            return None
        fields[name] = value[1:-1] if value.startswith('"') and value.endswith('"') else value
    if not all(TAG.fullmatch(fields.get(k, "")) for k in ("attempt", "folder")):
        return None
    if not re.fullmatch("[0-9]{1,20}", fields.get("elapsed_ms", "")):
        return None
    row = dict(time=when, attempt=fields["attempt"], folder=fields["folder"],
               elapsed_ms=int(fields["elapsed_ms"]))
    if TAG.fullmatch(fields.get("branch", "")):
        row["branch"] = fields["branch"]
    for key, choices in VALUES.items():
        value = fields.get(key)
        row[key] = value if value in choices.split() else "unknown"
    return row


def journal():
    """The service's latest messages, as the daemon wrote them."""
    command = ["journalctl", f"--user-unit={UNIT}", "--output=cat", "--quiet",
               "--no-pager", f"--lines={JOURNAL_LINES}"]
    with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as child:
        # Lines have no length limit in the journal, so keep only the tail.
        data = b""
        while chunk := child.stdout.read(1024 * 1024):
            data = (data + chunk)[-MAX_BYTES:]
    if child.returncode:
        raise OSError(child.returncode, "journalctl failed")
    return data


def recent(path, limit, failed):
    with path.open("rb") as stream:
        offset = max(0, stream.seek(0, os.SEEK_END) - MAX_BYTES)
        stream.seek(max(0, offset - 1))
        partial = offset and stream.read(1) != b"\n"
        data = stream.read(MAX_BYTES)
    return summarize(data, limit, failed, partial)


def summarize(data, limit, failed, partial=False):
    attempts = OrderedDict()
    for n, line in enumerate(BytesIO(data)):
        if (partial and n == 0) or len(line) > 1024 or b"::creations" not in line:
            continue
        row = parse(line.rstrip(b"\r\n").decode("utf-8", "replace"))
        if row:
            key = row.get("attempt", n)
            attempts[key] = row
            attempts.move_to_end(key)
    return [r for r in attempts.values() if not failed or r["result"] == "failed"][-limit:]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--log", type=Path,
                        help="read a saved daemon log instead of this computer's")
    parser.add_argument("--limit", type=int, default=20, help="last 1–200 attempts")
    parser.add_argument("--failed", action="store_true", help="show only confirmed failures")
    parser.add_argument("--json", action="store_true", help="print a JSON array")
    args = parser.parse_args()
    if not 1 <= args.limit <= 200:
        parser.error("--limit must be 1–200")
    try:
        if args.log is None and sys.platform == "linux":
            rows = summarize(journal(), args.limit, args.failed)
        else:
            rows = recent(args.log or daemon_log(), args.limit, args.failed)
    except OSError as error:
        parser.error(f"cannot read the phone daemon log ({error.strerror})")
    if args.json:
        print(json.dumps(rows, indent=2))
    elif not rows:
        print("No matching attempts in the last 16 MiB of the daemon log.")
    else:
        for row in rows:
            print(row["time"], row["via"], row["result"], f'{row["elapsed_ms"]}ms',
                  *(f"{k}={v}" for k, v in row.items()
                    if k not in ("time", "via", "result", "elapsed_ms")))


if __name__ == "__main__":
    main()
