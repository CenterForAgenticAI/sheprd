#!/usr/bin/env python3
"""Edits Sheprd's announcements, website/site/announcements.json.

Clients show a message only when the file is signed by one of the relay
list's signers (crates/sheprd-announcements), so every change goes through
`just announce`, `just announce-remove`, or `just announce-sign`, which call
this script and then sign the result.

  announcements.py add FILE ID --level L --title T [--body B]
      [--link-label L --link-url URL] [--platform P ...]
      [--min-version V] [--max-version V] [--for-days N]
  announcements.py remove FILE ID
  announcements.py stamp FILE [--days N]

Each client shows only the newest message meant for it, until closed. Every
command stamps the file: a serial no older than the current time and greater
than the last, and an expiry (365 days by default) for the whole file.
"""

import argparse
import json
import re
import sys
import time
import unicodedata

DAY = 24 * 60 * 60
KIND = "sheprd-announcements"
FORMAT = 1
LEVELS = ("info", "warning", "critical")
PLATFORMS = ("macos", "windows", "linux", "ios", "android")
# The limits clients enforce; a longer message would hide the whole file.
MAX_BYTES = 64 * 1024
MAX_MESSAGES = 32
MAX_TITLE = 120
MAX_BODY = 600
MAX_LABEL = 40
ID = re.compile(r"^[A-Za-z0-9._-]{1,64}$")
VERSION = re.compile(r"^v?\d+(\.\d+){0,3}$")
MAX_URL = 512
LABEL = re.compile(r"^[a-z0-9-]+$", re.I)


def load(path):
    try:
        with open(path, encoding="utf-8") as file:
            data = json.load(file)
    except FileNotFoundError:
        return {"kind": KIND, "version": FORMAT, "messages": []}
    if data.get("kind") != KIND or data.get("version") != FORMAT:
        sys.exit(f"{path}: not {KIND} format {FORMAT}")
    return data


def save(path, data):
    ordered = {
        "kind": KIND,
        "version": FORMAT,
        "serial": data["serial"],
        "expires": data["expires"],
        "messages": data["messages"],
    }
    text = json.dumps(ordered, indent=2, ensure_ascii=False) + "\n"
    size = len(text.encode("utf-8"))
    # Clients refuse a larger file, so the working one is left as it was.
    if size > MAX_BYTES:
        sys.exit(f"{path} would be {size} bytes; clients take at most {MAX_BYTES}: remove or shorten a message")
    with open(path, "w", encoding="utf-8") as file:
        file.write(text)


def stamp(data, days):
    now = int(time.time())
    data["serial"] = max(now, int(data.get("serial", 0)) + 1)
    data["expires"] = now + days * DAY


def checked(text, limit, what, lines=False):
    """`text` trimmed, refused as clients refuse it: blank, longer than
    `limit`, or holding a control character (a body may hold line breaks)."""
    text = text.strip()
    if not text or len(text) > limit:
        sys.exit(f"{what} must be 1 to {limit} characters")
    if any(unicodedata.category(c) == "Cc" and not (lines and c == "\n") for c in text):
        allowed = "line breaks but no other" if lines else "no line breaks or other"
        sys.exit(f"{what} may hold {allowed} control characters")
    return text


def allowed_link(url):
    """Whether `url` is https on sheprd.org, a subdomain, or under
    github.com/sheprd-labs, as `allowed_link` in crates/sheprd-announcements
    decides it: a GitHub path may not hold `.` or `..` segments, backslashes,
    or percent escapes, which a browser could resolve outside the organization."""
    if not url.startswith("https://") or len(url) > MAX_URL:
        return False
    if any(c.isspace() or unicodedata.category(c) == "Cc" for c in url):
        return False
    rest = url[len("https://"):]
    end = min((i for i in (rest.find(c) for c in "/?#") if i >= 0), default=len(rest))
    host, path = rest[:end].lower(), rest[end:]
    if host == "sheprd.org":
        return True
    if host == "github.com":
        path = re.split(r"[?#]", path, maxsplit=1)[0]
        if not path.startswith("/sheprd-labs/"):
            return False
        inside = path[len("/sheprd-labs/"):]
        return "\\" not in inside and "%" not in inside and all(
            part not in (".", "..") for part in inside.split("/")
        )
    if host.endswith(".sheprd.org"):
        labels = host[: -len(".sheprd.org")].split(".")
        return all(LABEL.match(label) for label in labels)
    return False


def message(args):
    if not ID.match(args.id):
        sys.exit(f"{args.id}: an id is 1 to 64 of A-Z a-z 0-9 . _ -")
    now = int(time.time())
    entry = {
        "id": args.id,
        "published": now,
        "level": args.level,
        "title": checked(args.title, MAX_TITLE, "the title"),
    }
    if args.body:
        entry["body"] = checked(args.body, MAX_BODY, "the body", lines=True)
    if args.for_days:
        entry["expires"] = now + args.for_days * DAY
    if bool(args.link_label) != bool(args.link_url):
        sys.exit("a link needs both --link-label and --link-url")
    if args.link_url:
        if not allowed_link(args.link_url):
            sys.exit(f"{args.link_url}: links go to https on sheprd.org or github.com/sheprd-labs only")
        entry["link"] = {"label": checked(args.link_label, MAX_LABEL, "the link label"), "url": args.link_url}
    if args.platform:
        entry["platforms"] = sorted(set(args.platform), key=PLATFORMS.index)
    for field in ("min_version", "max_version"):
        value = getattr(args, field)
        if value:
            if not VERSION.match(value):
                sys.exit(f"{value}: a version reads like 20261209.1")
            entry[field] = value
    return entry


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    add = commands.add_parser("add")
    add.add_argument("file")
    add.add_argument("id")
    add.add_argument("--level", choices=LEVELS, default="info")
    add.add_argument("--title", required=True)
    add.add_argument("--body", default="")
    add.add_argument("--link-label")
    add.add_argument("--link-url")
    add.add_argument("--platform", action="append", choices=PLATFORMS)
    add.add_argument("--min-version")
    add.add_argument("--max-version")
    add.add_argument("--for-days", type=int, help="stop showing it after this many days")
    remove = commands.add_parser("remove")
    remove.add_argument("file")
    remove.add_argument("id")
    stamp_only = commands.add_parser("stamp")
    stamp_only.add_argument("file")
    for command in (add, remove, stamp_only):
        command.add_argument("--days", type=int, default=365)
    args = parser.parse_args()

    data = load(args.file)
    messages = data.setdefault("messages", [])
    if args.command == "add":
        if any(entry.get("id") == args.id for entry in messages):
            sys.exit(f"{args.id} is already in {args.file}: a new message needs a new id")
        messages.append(message(args))
        if len(messages) > MAX_MESSAGES:
            messages.pop(0)
            print(f"dropped the oldest message to stay within {MAX_MESSAGES}")
    elif args.command == "remove":
        kept = [entry for entry in messages if entry.get("id") != args.id]
        if len(kept) == len(messages):
            sys.exit(f"{args.id} is not in {args.file}")
        messages[:] = kept
    stamp(data, args.days)
    save(args.file, data)
    print(f"{args.file}: serial {data['serial']}, {len(messages)} messages, expires in {args.days} days")


if __name__ == "__main__":
    main()
