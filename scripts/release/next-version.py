#!/usr/bin/env python3
"""Derive a release's calendar version from its workflow run.

Versions are `YYYYMMDD.COUNTER`: the UTC date of the released commit and the
release workflow's run number. GitHub gives each run its own number and a rerun keeps both, so two
runs side by side never derive the same version, whichever publishes first.
Existing tag names arrive on stdin, one per line, as either `v20260920.1` or
`refs/tags/v20260920.1`; anything else is ignored so unrelated tags cannot
influence publication. A version already published, or a date older than a
published one, is refused.
"""

import re
import sys

TAG = re.compile(r"(?:refs/tags/)?v([1-9][0-9]{7})\.([1-9][0-9]*)$")
DATE = re.compile(r"[1-9][0-9]{7}$")
COUNTER = re.compile(r"[1-9][0-9]*$")


def published(lines):
    for line in lines:
        match = TAG.fullmatch(line.strip())
        if match:
            yield int(match[1]), int(match[2])


def next_version(today, run, lines):
    if not DATE.fullmatch(today):
        raise ValueError("the date must be an eight-digit YYYYMMDD date")
    if not COUNTER.fullmatch(run) or int(run) > 2**64 - 1:
        raise ValueError("the run number must be a positive unsigned 64-bit integer")
    version = int(today), int(run)
    versions = set(published(lines))
    if version in versions:
        raise ValueError(f"v{today}.{run} is already published; start a new run")
    newest = max(versions, default=version)
    if newest[0] > version[0]:
        raise ValueError(f"v{newest[0]}.{newest[1]} is newer than {today}")
    return f"{today}.{run}"


def main(argv):
    if len(argv) != 3:
        raise SystemExit("Usage: python3 scripts/release/next-version.py YYYYMMDD RUN_NUMBER < tags")
    try:
        print(next_version(argv[1], argv[2], sys.stdin))
    except ValueError as error:
        raise SystemExit(str(error)) from error


if __name__ == "__main__":
    main(sys.argv)
