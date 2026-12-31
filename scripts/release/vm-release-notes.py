#!/usr/bin/env python3
"""Print what changed in Sheprd VM since its last release, as Markdown.

The headings and `- [scope] Text` lines are those of the desktop app's notes
(cliff.toml): Sheprd VM reads them back to show what an update brings
(crates/sheprd-updater/src/release/changelog.rs).
"""

import re
import subprocess
import sys

TAG = re.compile(r"vm-menubar-v([1-9][0-9]{7})\.([1-9][0-9]*)")
SUBJECT = re.compile(r"(?P<kind>[a-z]+)(?:\((?P<scope>[^)]*)\))?(?P<breaking>!)?: (?P<text>.+)")
SECTIONS = {"feat": "Added", "perf": "Changed", "refactor": "Changed", "revert": "Changed", "fix": "Fixed"}
ORDER = ("Added", "Changed", "Fixed", "Security")
# What the app is built from, not the scripts that build it.
PATHS = (
    "assets/icons/SheprdVM.icns",
    "assets/macos/SheprdVM*",
    "crates/sheprd-machine-broker",
    "crates/sheprd-machine-broker-client",
    "crates/sheprd-machine-host",
    "crates/sheprd-mcp",
    "crates/sheprd-updater",
    "crates/sheprd-vm",
    "crates/sheprd-vm-menubar",
    "macos/sheprd-machine-agent",
)


def git(*args):
    return subprocess.run(("git", *args), check=True, stdout=subprocess.PIPE, text=True).stdout


def previous(tags, release):
    """The newest tag before `release`, by number: `.9` comes before `.12`."""
    def number(text):
        return tuple(int(part) for part in text.split("."))

    found = [match for match in map(TAG.fullmatch, tags) if match]
    earlier = [match for match in found if number(f"{match[1]}.{match[2]}") < number(release)]
    return max(earlier, key=lambda match: (int(match[1]), int(match[2])))[0] if earlier else None


def notes(subjects):
    """Subjects of other kinds, such as tests and CI, change nothing for the
    person who updates."""
    sections = {}
    for subject in subjects:
        match = SUBJECT.fullmatch(subject.strip())
        if not match:
            continue
        section = "Security" if match["scope"] == "security" else SECTIONS.get(match["kind"])
        if section is None:
            continue
        text = match["text"][0].upper() + match["text"][1:]
        line = f"- {'**BREAKING:** ' if match['breaking'] else ''}{'[' + match['scope'] + '] ' if match['scope'] else ''}{text}"
        lines = sections.setdefault(section, [])
        if line not in lines:
            lines.append(line)
    return "\n\n".join(f"### {name}\n" + "\n".join(sections[name]) for name in ORDER if name in sections)


def main():
    if len(sys.argv) != 2 or not re.fullmatch(r"[1-9][0-9]{7}\.[1-9][0-9]*", sys.argv[1]):
        sys.exit("Usage: vm-release-notes.py YYYYMMDD.COUNTER")
    tag = previous(git("tag", "--list", "vm-menubar-v*", "--merged", "HEAD").split(), sys.argv[1])
    if tag is None:
        return
    root = git("rev-parse", "--show-toplevel").strip()
    paths = [f":(top,glob){path}" if "*" in path else f":(top){path}" for path in PATHS]
    listed = git("-C", root, "log", "--no-merges", "--reverse", "--format=%s", f"{tag}..HEAD", "--", *paths)
    print(notes(listed.splitlines()))


if __name__ == "__main__":
    main()
