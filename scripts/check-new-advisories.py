#!/usr/bin/env python3
"""Fail when this checkout has a dependency advisory that BASE does not.

`cargo deny check advisories` also fails for advisories filed against
dependencies a pull request never touched. Those are main's to fix, where the
full check runs after each dependency change and every week
(.github/workflows/supply-chain.yml). A pull request answers only for what it
adds: a crate version with an advisory that its base does not have, or one its
deny.toml stops ignoring. Each tree is checked under its own deny.toml.

  check-new-advisories.py BASE [--cargo-deny PATH]
"""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent


class CheckError(Exception):
    pass


def parse(output, status):
    """{(advisory or lint, crate, version): message} of every error reported.

    cargo-deny exits 1 for findings and for its own failures alike, but ends
    with a summary only when it checked; anything unexpected raises, so a
    check that did not happen never passes."""
    found, errors = {}, None
    for line in output.splitlines():
        try:
            record = json.loads(line)
            fields = record["fields"]
            if record["type"] == "summary":
                errors = fields["advisories"]["errors"]
            elif record["type"] == "diagnostic" and fields["severity"] == "error":
                # A yanked crate has a lint code and no advisory.
                name = (fields.get("advisory") or {}).get("id") or fields["code"]
                for graph in fields["graphs"]:
                    crate = graph["Krate"]
                    found[name, crate["name"], crate["version"]] = fields["message"]
        except (ValueError, KeyError, TypeError) as error:
            raise CheckError(f"unexpected cargo-deny output: {line[:500]}") from error
    if errors is None or status not in (0, 1) or bool(errors) != bool(found) or bool(status) != bool(errors):
        raise CheckError(f"cargo-deny did not complete (exit {status}):\n{output[-2000:]}")
    return found


def advisories(tree, cargo_deny):
    result = subprocess.run(
        [cargo_deny, "--format", "json", "--locked", "--manifest-path", str(tree / "Cargo.toml"),
         "check", "advisories"],
        cwd=tree, text=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    return parse(result.stderr, result.returncode)


def base_advisories(base, cargo_deny):
    with tempfile.TemporaryDirectory(prefix="advisories-base-") as directory:
        archive = Path(directory) / "base.tar"
        tree = Path(directory) / "tree"
        tree.mkdir()
        subprocess.run(["git", "archive", "--output", str(archive), f"{base}^{{commit}}"],
                       cwd=ROOT, check=True)
        subprocess.run(["tar", "-xf", str(archive), "-C", str(tree)], check=True)
        return advisories(tree, cargo_deny)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("base", help="commit this checkout is compared with")
    parser.add_argument("--cargo-deny", default="cargo-deny", help="cargo-deny executable")
    args = parser.parse_args()
    try:
        # This checkout first: an advisory published between the two checks is
        # then in the base's, never blamed on the pull request.
        found = advisories(ROOT, args.cargo_deny)
        known = base_advisories(args.base, args.cargo_deny) if found else {}
    except (CheckError, OSError, subprocess.CalledProcessError) as error:
        print(f"Advisory check failed: {error}", file=sys.stderr)
        return 1
    for (name, crate, version), message in sorted(found.items()):
        label = "already in the base" if (name, crate, version) in known else "NEW"
        print(f"{label}: {name} {crate} {version}: {message}")
    new = found.keys() - known.keys()
    if new:
        print(f"{len(new)} new advisory finding(s): use a version without them, or add the ID to "
              "deny.toml with the reason it does not apply.", file=sys.stderr)
        return 1
    print("No new dependency advisories.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
