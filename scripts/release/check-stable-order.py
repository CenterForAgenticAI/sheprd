#!/usr/bin/env python3
"""Refuse to publish a stable release at or below the latest stable one.

GitHub serves the last stable release published as the latest, whatever its
version. A rerun keeps its run's lower number, so without this an older build
could replace a newer one for every stable installation.
"""

import re
import sys

TAG = re.compile(r"v([1-9][0-9]{7})\.([1-9][0-9]*)")


def key(tag):
    match = TAG.fullmatch(tag)
    if not match:
        raise ValueError(f"Unexpected release tag: {tag}")
    return int(match[1]), int(match[2])


def check(candidate, latest):
    if key(candidate) <= key(latest):
        raise ValueError(f"{candidate} is not newer than the latest stable {latest}; start a new release")


def main(argv):
    if len(argv) != 3:
        raise SystemExit("Usage: python3 scripts/release/check-stable-order.py CANDIDATE_TAG LATEST_TAG")
    try:
        check(*argv[1:])
    except ValueError as error:
        raise SystemExit(str(error)) from error


if __name__ == "__main__":
    main(sys.argv)
