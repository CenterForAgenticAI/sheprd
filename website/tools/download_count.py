"""Count app downloads on GitHub Releases, for the homepage's downloads.json or to print."""

import argparse
import collections
import datetime
import http.client
import json
import os
from pathlib import Path
import re
import urllib.request

from download_redirects import REPO, write_atomic

RELEASES = f"https://api.github.com/repos/{REPO}/releases"
PER_PAGE = 100
# GitHub lists at most 10,000 releases.
MAX_PAGES = 100
LIVE_LIMIT = 4096

# Packages a person installs. Update archives, manifests, signatures and
# checksums are left out: the app fetches those itself, over a million times.
# Releases before the rename are named Herdr-*.
PACKAGE_RE = re.compile(
    r"(?:Sheprd|Herdr)-(?:"
    r"(?P<macOS>[0-9.]+-universal-apple-darwin\.dmg)"
    r"|(?P<Windows>[0-9.]+-(?:x86_64|aarch64)-pc-windows-msvc(?:-setup\.exe|\.zip))"
    r"|(?P<Linux>[0-9.]+-(?:x86_64|aarch64)-unknown-linux-gnu\.(?:deb|rpm|pkg\.tar\.zst|tar\.gz))"
    r"|(?P<Android>android-[0-9.]+(?:-debug)?\.apk))"
)


def count_by_platform(releases):
    counts = collections.Counter({platform: 0 for platform in PACKAGE_RE.groupindex})
    for release in releases:
        if release["draft"]:
            continue
        for asset in release["assets"]:
            if match := PACKAGE_RE.fullmatch(asset["name"]):
                counts[match.lastgroup] += asset["download_count"]
    return counts


def count_downloads(releases):
    return sum(count_by_platform(releases).values())


def report(counts):
    total = sum(counts.values())
    lines = [f"{name:<8} {count:>10,} {count / max(total, 1):>6.1%}" for name, count in counts.most_common()]
    return "\n".join([*lines, f"{'Total':<8} {total:>10,}"])


def fetch_page(page, timeout=30):
    headers = {
        "Accept": "application/vnd.github+json",
        "User-Agent": "sheprd-site-download-count",
        "X-GitHub-Api-Version": "2022-11-28",
    }
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if token:
        headers["Authorization"] = f"Bearer {token}"
    request = urllib.request.Request(f"{RELEASES}?per_page={PER_PAGE}&page={page}", headers=headers)
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return json.load(response)


def fetch_releases(fetch=fetch_page):
    releases = []
    for page in range(1, MAX_PAGES + 1):
        batch = fetch(page)
        releases.extend(batch)
        if len(batch) < PER_PAGE:
            return releases
    raise ValueError(f"More than {MAX_PAGES} pages of releases")


def render(total, updated):
    if type(total) is not int or total <= 0:
        raise ValueError(f"Unexpected download count: {total!r}")
    datetime.date.fromisoformat(updated)
    return json.dumps({"total": total, "updated": updated}) + "\n"


def fetch_live(timeout=15):
    connection = http.client.HTTPSConnection("sheprd.org", timeout=timeout)
    try:
        connection.request("GET", "/downloads.json", headers={"Cache-Control": "no-cache"})
        with connection.getresponse() as response:
            if response.status != 200:
                raise ValueError(f"HTTP {response.status}")
            return response.read(LIVE_LIMIT)
    finally:
        connection.close()


def preserve(output, fetch=fetch_live):
    """Keep the published count, or publish none: the page then shows no count."""
    try:
        live = json.loads(fetch())
        content = render(live["total"], live["updated"])
    except (OSError, http.client.HTTPException, ValueError, KeyError, TypeError) as error:
        print(f"No published download count to keep: {error}")
        output.unlink(missing_ok=True)
        return
    write_atomic(output, content)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, nargs="?", help="Path to write downloads.json; omit to print by platform")
    parser.add_argument("--preserve", action="store_true", help="Keep the count sheprd.org serves now")
    args = parser.parse_args(argv)
    if args.output is None:
        if args.preserve:
            parser.error("--preserve needs an output path")
        print(report(count_by_platform(fetch_releases())))
        return
    if args.preserve:
        preserve(args.output)
        return
    today = datetime.datetime.now(datetime.timezone.utc).date().isoformat()
    write_atomic(args.output, render(count_downloads(fetch_releases()), today))


if __name__ == "__main__":
    main()
