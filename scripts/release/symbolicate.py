#!/usr/bin/env python3
"""Names the functions in a crash report from a macOS or Linux release.

Releases ship stripped, so their reports hold addresses alone. SYMBOLS is the
.dSYM or .debug of the same version and architecture, from the release run's
symbols-* artifacts (README.md, Crash Report Symbols).
"""
import argparse
from bisect import bisect_right
from pathlib import Path
import re
import subprocess
import sys

# The smallest memory page of any release's platform.
PAGE = 4096
# What crates/sheprd-diagnostics/src/crash/trace.rs writes: where `trace` was loaded.
ANCHOR = re.compile(r"^trace at: 0x([0-9a-f]+)$", re.M)
TRACE = re.compile(r"sheprd_diagnostics(\[\w+\])?::crash::trace::trace(::h[0-9a-f]{16})?")
# Stripped, macOS calls every function by the one symbol left, the header's.
FRAME = re.compile(r"^(\s*\d+:\s+0x([0-9a-f]+) - ).*$", re.M)


def functions(symbols):
    """The address and name of each function, in order of address."""
    if symbols.is_dir():
        symbols = next((symbols / "Contents/Resources/DWARF").iterdir())
    listed = subprocess.run(["nm", "-C", str(symbols)], capture_output=True, text=True, check=True).stdout
    found = []
    for line in listed.splitlines():
        address, _, rest = line.partition(" ")
        kind, _, name = rest.partition(" ")
        if address and kind in "tTwW":
            found.append((int(address, 16), name))
    return sorted(found)


def symbolicate(report, table):
    anchor = ANCHOR.search(report)
    if not anchor:
        sys.exit("the report does not say where it was loaded: it is from before releases kept their symbols")
    linked = [address for address, name in table if TRACE.fullmatch(name)]
    if len(linked) != 1:
        sys.exit("these symbols are not of a Sheprd release")
    slide = int(anchor[1], 16) - linked[0]
    # A program is loaded a whole number of pages from where it was linked.
    # Another build has `trace` elsewhere, which almost never leaves one, and
    # its names would look right and be wrong.
    if slide % PAGE:
        sys.exit("these symbols are of another build: use the report's own version and platform")
    addresses = [address for address, _ in table]

    def named(frame):
        # A frame holds where its call returns to, which may be past its end.
        at = int(frame[2], 16) - slide - 1
        index = bisect_right(addresses, at) - 1
        # Past the executable's own code is a system library's.
        if index < 0 or index == len(table) - 1:
            return frame[0]
        return f"{frame[1]}{table[index][1]} + {at + 1 - addresses[index]}"

    return FRAME.sub(named, report)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("report", type=Path)
    parser.add_argument("symbols", type=Path)
    args = parser.parse_args()
    print(symbolicate(args.report.read_text(), functions(args.symbols)), end="")
