#!/usr/bin/env python3
"""Land the pull request an agent wrote to turn a failed main green again.

The `fix-main-ci` automation (.herdr/automations/fix-main-ci.luau) runs this
around its agent. `needed` says whether main still needs a fix, so an agent
starts only then. `land` opens the pull request, waits for its checks, and
merges it when the change can only affect tests. Any other change is left for
a person, however green it is: an agent could otherwise fix CI by weakening it.

This guards against an agent's mistakes, not against a hostile one, which has
the same GitHub sign-in as this script.
"""

import argparse
from datetime import datetime, timedelta, timezone
import difflib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

REPOSITORY = "sheprd-labs/sheprd"
WORKFLOWS = {"CI": "ci.yml", "iOS": "ios.yml", "Android": "android.yml"}
LABEL = "main-fix"
# Without it a pull request skips platforms that main runs (scripts/ci-scope.py).
FULL_CI = "full-ci"
REQUIRED_CHECK = "Format, lint, and test"
# What `agent` names a branch when the script gives no worktree name.
BRANCH = re.compile(r"automate/fix-main-ci-(\d+)-\d+")
MARKER = re.compile(r"<!-- main-fix: ([A-Za-z, ]+) -->")

MAX_FILES = 10
MAX_LINES = 400
POLL_SECONDS = 60
# Workflows start a few seconds apart: one green read may not have them all.
GREEN_READS = 3
# How long a merged fix may take to show on main: one run going, then its own.
# After that no run is coming, as when it changed nothing the workflow builds.
FIX_SHOWS_WITHIN = timedelta(hours=4)

TEST_FILE = re.compile(
    r"crates/(?:[^/]+/)+(?:(?:\w+_)?tests/(?:[^/]+/)*\w+|(?:\w+_)?tests)\.rs"
    r"|ios/SheprdRemoteCore/Tests/(?:[^/]+/)*\w+\.swift"
    r"|ios/SheprdRemote(?:UI)?Tests/(?:[^/]+/)*\w+\.swift"
    r"|android/[^/]+/src/(?:test|androidTest)\w*/(?:[^/]+/)*\w+\.kt"
)
# Rust, Swift and Kotlin alike, and nothing is dropped but white space.
TOKEN = re.compile(
    r"""//[^\n]*|/\*.*?\*/|\b[bc]?r(?P<hashes>\#*)".*?"(?P=hashes)|\"{3}.*?\"{3}"""
    r"""|"(?:\\.|[^"\\])*"|'(?:\\[^\n']+|\\'|[^\\'\n])'|`[^`\n]+`|\w+|\n|[^\S\n]+|.""",
    re.DOTALL,
)
CHECK = re.compile(
    r"\w*assert\w*|panic|unreachable|matches|expect(?:_err)?|unwrap(?:_err)?|require|XCT\w+|fail\w*", re.IGNORECASE)
# Ways to keep a test's name and assertions but not run them.
WEAKENING = re.compile(
    r"#!?\[\s*(?:ignore|cfg|cfg_attr|should_panic|path|allow|expect)\b|\bcfg!\s*\(|\bcatch_unwind\b"
    r"|\bXCTSkip\w*|\bXCTExpectFailure\b|\bwithKnownIssue\b|\.disabled\(|\.enabled\(|^\s*#if\b"
    r"|@Ignore\b|@Disabled\b|\bassum(?:e|ing)\w*\s*[({]|\bretr(?:y|ies)\b"
    r"|\breturn\b|/\*|\bprocess::exit\b|\bexit\(",
    re.IGNORECASE,
)

# Lines that decide which checks run: conditions, loops, and match arms.
BRANCH_LINE = re.compile(r"\b(?:if|else|match|when|switch|case|default|guard|while|for)\b|=>|->")
MODIFIERS = ("private", "internal", "protected", "public", "override", "suspend", "inline", "data", "companion")
BRANCHES = {"rs": ("if", "match", "while", "for"), "swift": ("if", "guard", "switch", "while", "for"),
            "kt": ("if", "when", "while", "for")}


class Stop(Exception):
    """Something the agent or a person has to put right."""


def run(*command, cwd=None):
    result = subprocess.run(command, cwd=cwd, text=True, capture_output=True)
    if result.returncode:
        raise Stop(f"{' '.join(command[:3])} failed: {(result.stderr or result.stdout).strip()[-1500:]}")
    return result.stdout


def gh_json(*args):
    return json.loads(run("gh", *args))


def git(*args, cwd=None):
    return run("git", *args, cwd=cwd)


def git_https(*args, cwd=None):
    """Git over HTTPS as gh's user: nobody is there to tap a hardware key."""
    return git("-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential",
               *args, cwd=cwd)


def fetch_main():
    git_https("fetch", "--quiet", f"https://github.com/{REPOSITORY}.git",
              "+refs/heads/main:refs/remotes/origin/main")


def state_file():
    return Path(git("rev-parse", "--path-format=absolute", "--git-common-dir").strip()) / "main-fix.json"


# What may merge without a person.

def code_lines(text):
    """The lines that do something, without indentation or lines that are comments."""
    lines = (line.strip() for line in text.splitlines())
    return [line for line in lines if line and not line.startswith("//")]


def changed_lines(old, new):
    """The lines `new` removes and adds, in place: a moved line is both."""
    removed, added = [], []
    matcher = difflib.SequenceMatcher(None, old, new, autojunk=False)
    for tag, start, end, new_start, new_end in matcher.get_opcodes():
        if tag != "equal":
            removed += old[start:end]
            added += new[new_start:new_end]
    return removed, added


def closing(tokens, start):
    """The index after the bracket `tokens[start]` opens closes."""
    depth = 0
    for index in range(start, len(tokens)):
        depth += (tokens[index] in "([{") - (tokens[index] in ")]}")
        if depth == 0:
            return index + 1
    raise ValueError("a bracket never closes")


def beginning(tokens, index, ends):
    """Where the statement around `index` starts; one goes on over a line that ends or starts like it."""
    depth = 0
    while index:
        token = tokens[index - 1]
        depth += (token in ")]") - (token in "([")
        if token == "\n" and token in ends:
            goes_on = depth > 0 or index > 1 and tokens[index - 2] in ",&|=+-.?:(["
            if not goes_on and tokens[index] not in (".", "&", "|", "?", "else"):
                break
        elif token in ends:
            break
        index -= 1
    return index


def joined(tokens):
    return " ".join(token for token in tokens if token != "\n")


def condition(tokens, index, language):
    """The branch at `index` with its whole condition, over however many lines."""
    end = index + 1
    if language == "kt":
        end = closing(tokens, end) if tokens[end] == "(" else end
    else:
        while end < len(tokens) and tokens[end] not in ("{", "}", ")", "]", ";"):
            end = closing(tokens, end) if tokens[end] in "([" else end + 1
    return joined(tokens[index:end])


def closing_line(tokens, end, ends):
    """The index where the statement at `end` ends, past any brackets in it."""
    while end < len(tokens) and tokens[end] not in (";", "}"):
        if tokens[end] == "\n" and "\n" in ends:
            after = next((token for token in tokens[end:] if token != "\n"), "")
            if tokens[end - 1] not in "\n=,&|+-.?:" and after not in (".", "?", "&", "|", "else"):
                break
        end = closing(tokens, end) if tokens[end] in "([{" else end + 1
    return end


def is_test(language, name, attributes, signature):
    """Whether the runner calls this function; any other one is a helper."""
    marks = [item.replace(" ", "") for item in attributes]
    if language == "rs":
        return any(re.match(r"#\[(?:\w+::)*(?:test|rstest|test_case)\b", mark) for mark in marks)
    if any(re.match(r"@(?:\w+\.)*(?:Test|ParameterizedTest)\b", mark) for mark in marks):
        return True
    # XCTest calls what takes and returns nothing.
    signature = " ".join(signature)
    return (language == "swift" and name.startswith("test")
            and re.match(r"\( \) (?:async )?(?:throws )?\{", signature) is not None)


def helper(tokens, index):
    """A whole function: its body in braces, or Kotlin's after an equals sign."""
    end = index
    while end < len(tokens) and tokens[end] not in ("{", "=", ";", "}"):
        end = closing(tokens, end) if tokens[end] in "([" else end + 1
    if tokens[end:end + 1] == ["{"]:
        end = closing(tokens, end)
    elif tokens[end:end + 1] == ["="]:
        # To the next line that declares something, or the end of the block:
        # where the expression itself ends takes a parser.
        while end < len(tokens) and tokens[end] != "}":
            declares = tokens[end] in ("fun", "class", "@") or tokens[end] in MODIFIERS
            if tokens[end - 1] == "\n" and declares:
                break
            end = closing(tokens, end) if tokens[end] in "([{" else end + 1
    return joined(tokens[index:end])


def statement(tokens, index, ends):
    """The whole statement around the check at `index`, with what is chained to it."""
    end = index + 1
    while tokens[end] not in "([{":
        end += 1
    end = closing(tokens, end)
    while end < len(tokens) and tokens[end] not in ends and tokens[end] not in ")]":
        end = closing(tokens, end) if tokens[end] in "([" else end + 1
    return joined(tokens[beginning(tokens, index, ends):end])


def units(path, text):
    """What a test file promises, in order: each function with its attributes,
    each other attribute, each condition, each helper and constant whole, as the
    checks of any test may lean on them, and each check with the function and the blocks it is in,
    as the condition of an `if` decides whether its check runs.

    Raises ValueError for text it cannot read.
    """
    tokens = [match[0] for match in TOKEN.finditer(text) if match[0] == "\n" or not match[0].isspace()]
    if '"' in tokens or "`" in tokens:
        raise ValueError("a string or a quoted name never closes")
    # Only Rust ends its statements with something other than a new line.
    language = path.rsplit(".", 1)[1]
    ends = (";", "{", "}") if language == "rs" else (";", "{", "}", "\n")
    found, attributes, function, index = [], [], None, 0
    blocks, closed = [], ""
    while index < len(tokens):
        token = tokens[index]
        following = tokens[index + 1:index + 3] + ["", ""]
        if token == "@" or token == "#" and (following[0] == "[" or following[:2] == ["!", "["]):
            end = index + 1
            while end < len(tokens) and (tokens[end] in "!.:" or tokens[end][0].isalnum()):
                end += 1
            if end < len(tokens) and tokens[end] in "([":
                end = closing(tokens, end)
            attributes.append(" ".join(item for item in tokens[index:end] if item != "\n"))
            index = end
            continue
        if token in ("fn", "func", "fun") and following[0] not in ("(", ""):
            function = following[0]
            found.append(("function", *attributes, function))
            if not is_test(language, function, attributes, tokens[index + 2:index + 7]):
                found.append(("helper", function, helper(tokens, index)))
            attributes = []
        elif token in (";", "{", "}"):
            found += [("attribute", item) for item in attributes]
            attributes = []
        if token == "{":
            header = joined(tokens[beginning(tokens, index, ends):index])
            # An `else` runs on the condition of the block before it.
            blocks.append(f"{closed} {header}" if header.startswith("else") else header)
        elif token == "}":
            if not blocks:
                raise ValueError("a block closes twice")
            closed = blocks.pop()
        if token in ("const", "static") and following[0] not in ("fn", "func", "fun"):
            found.append(("constant", joined(tokens[index:closing_line(tokens, index, ends)])))
        if token in BRANCHES[language] and following[0] != ":" and tokens[index - 1:index] != ["#"]:
            found.append(("condition", function, condition(tokens, index, language)))
        if CHECK.fullmatch(token) and following[0] in ("!", "(", "{", "<"):
            found.append(("check", function, *blocks, statement(tokens, index, ends)))
        index += 1
    if blocks:
        raise ValueError("a block never closes")
    return found + [("attribute", item) for item in attributes]


def broken_promise(path, before, after):
    """The first unit of `before` that `after` lacks or has in another order."""
    rest = iter(units(path, after))
    # `in` reads on from the last match, so order counts.
    return next((unit for unit in units(path, before) if unit not in rest), None)


def file_reasons(path, before, after):
    """Why a changed test file (`before` is None for a new one) needs a person."""
    reasons = []
    removed, added = changed_lines(code_lines(before or ""), code_lines(after))
    if weak := next((line for line in added if WEAKENING.search(line)), None):
        reasons.append(f"{path} may skip or loosen a test: `{weak[:120]}`")
    # A new file has no check whose way could change.
    if before is not None and (branch := next((line for line in removed + added if BRANCH_LINE.search(line)), None)):
        reasons.append(f"{path} may change which checks run: `{branch[:120]}`")
    try:
        if broken := broken_promise(path, before or "", after):
            reasons.append(f"{path} changes, moves or removes a {broken[0]}: `{broken[-1][:120]}`")
    except (ValueError, IndexError):
        reasons.append(f"{path} has code this script cannot read")
    return reasons


def review(checkout, base, head):
    """Why the change from `base` to `head` needs a person; empty when it may merge."""
    # Without rename detection, a moved test is a deletion, which a person reads.
    raw = git("diff", "--raw", "--no-renames", "--abbrev=40", "-z", base, head, cwd=checkout).split("\0")
    entries = list(zip(raw[0::2], raw[1::2]))
    if not entries:
        return ["it changes nothing"]
    reasons = []
    if len(entries) > MAX_FILES:
        reasons.append(f"it changes {len(entries)} files, more than {MAX_FILES}")
    lines = 0
    for row in git("diff", "--numstat", "--no-renames", base, head, cwd=checkout).splitlines():
        added, removed, _ = row.split("\t", 2)
        lines += int(added) + int(removed) if added != "-" else MAX_LINES + 1
    if lines > MAX_LINES:
        reasons.append(f"it changes {lines} lines, more than {MAX_LINES}")
    for meta, path in entries:
        old_mode, new_mode, old_blob, new_blob, status = meta.lstrip(":").split()
        if not TEST_FILE.fullmatch(path):
            reasons.append(f"{path} is not a test file")
        elif status not in ("A", "M"):
            reasons.append(f"{path} is deleted or replaced")
        elif new_mode != "100644" or (status == "M" and old_mode != new_mode):
            reasons.append(f"{path} is not a plain file")
        else:
            before = git("cat-file", "blob", old_blob, cwd=checkout) if status == "M" else None
            reasons += file_reasons(path, before, git("cat-file", "blob", new_blob, cwd=checkout))
    return reasons


# Whether main needs a fix.

def newest_result(runs):
    """The newest run that says whether main works; a cancelled one does not."""
    ended = [item for item in runs if item["conclusion"] in ("success", "failure", "timed_out")]
    return max(ended, key=lambda item: item["createdAt"], default=None)


def broken(runs_by_workflow, fixes, contains, now):
    """The failed runs no recently merged fix is waiting to answer.

    `contains(ancestor, commit)` says whether `commit` has `ancestor`.
    """
    recent = [fix for fix in fixes if fix.get("mergeCommit")
              and now - datetime.fromisoformat(fix["mergedAt"].replace("Z", "+00:00")) < FIX_SHOWS_WITHIN]
    failed = []
    for name, runs in runs_by_workflow.items():
        latest = newest_result(runs)
        if latest is None or latest["conclusion"] == "success":
            continue
        pending = any(
            name in fixed_workflows(fix["body"])
            and not contains(fix["mergeCommit"]["oid"], latest["headSha"])
            for fix in recent
        )
        if not pending:
            failed.append({"workflow": name, "sha": latest["headSha"], "url": latest["url"]})
    return failed


def fixed_workflows(body):
    found = MARKER.search(body or "")
    return [name.strip() for name in found[1].split(",")] if found else []


def contains(ancestor, commit):
    result = subprocess.run(["git", "merge-base", "--is-ancestor", ancestor, commit],
                            capture_output=True, text=True)
    if result.returncode not in (0, 1):
        raise Stop(f"git merge-base failed: {result.stderr.strip()}")
    return result.returncode == 0


def pull_requests(state):
    return gh_json("pr", "list", "--repo", REPOSITORY, "--label", LABEL, "--state", state,
                   "--limit", "20", "--json", "number,url,body,mergeCommit,mergedAt")


def needed():
    fetch_main()
    if waiting := pull_requests("open"):
        print(f"A fix is already open: {waiting[0]['url']}")
        return 1
    runs = {
        name: gh_json("run", "list", "--repo", REPOSITORY, "--workflow", file, "--branch", "main",
                      "--event", "push", "--limit", "30",
                      "--json", "conclusion,createdAt,headSha,url")
        for name, file in WORKFLOWS.items()
    }
    failed = broken(runs, pull_requests("merged"), contains, datetime.now(timezone.utc))
    if not failed:
        print("Main needs no fix: its newest runs passed, or a merged fix is being checked.")
        return 1
    state_file().write_text(json.dumps(failed))
    for item in failed:
        print(f"{item['workflow']} failed on {item['sha']}: {item['url']}")
    return 0


# Landing a fix.

def agent_checkout():
    """The newest worktree the automation made for its agent."""
    found = []
    path = None
    for line in git("worktree", "list", "--porcelain").splitlines():
        if line.startswith("worktree "):
            path = line.removeprefix("worktree ")
        elif line.startswith("branch refs/heads/"):
            branch = line.removeprefix("branch refs/heads/")
            if match := BRANCH.fullmatch(branch):
                found.append((int(match[1]), path, branch))
    if not found:
        raise Stop("no worktree of the fix-main-ci automation is left")
    # The run that calls this, so an older run's worktree is never landed.
    this_run = os.environ.get("HERDR_AUTOMATION_RUN")
    number, path, branch = max(found)
    if this_run and int(this_run) != number:
        raise Stop(f"this run made no worktree; the newest is {branch}")
    return path, branch


def summarize(rollup):
    """(pending, failed) check names, from the newest attempt of each check."""
    latest = {}
    for check in rollup:
        if check["__typename"] == "StatusContext":
            latest[("", check["context"])] = ("", check["state"])
            continue
        key = (check.get("workflowName") or "", check["name"])
        started = check.get("startedAt") or ""
        outcome = check["conclusion"] if check["status"] == "COMPLETED" else "PENDING"
        if key not in latest or started >= latest[key][0]:
            latest[key] = (started, outcome)
    pending, failed = [], []
    for (_, name), (_, outcome) in latest.items():
        # A cancelled job is run again: a newer run replaces it, or
        # rerun-lost-jobs.yml does when no runner took it.
        if outcome in ("PENDING", "EXPECTED", "CANCELLED", "STALE", "", None):
            pending.append(name)
        elif outcome not in ("SUCCESS", "NEUTRAL", "SKIPPED"):
            failed.append(name)
    if not any(name == REQUIRED_CHECK and outcome == "SUCCESS" for (_, name), (_, outcome) in latest.items()):
        if REQUIRED_CHECK not in failed and REQUIRED_CHECK not in pending:
            pending.append(REQUIRED_CHECK)
    return sorted(pending), sorted(failed)


def read_pull_request(number):
    return gh_json("pr", "view", str(number), "--repo", REPOSITORY, "--json",
                   "headRefOid,isDraft,mergeable,state,statusCheckRollup,url")


def wait_for_checks(number, head, minutes, read=read_pull_request, sleep=time.sleep):
    """Return once every check of `head` passed; raise Stop when it cannot."""
    green = 0
    pending = []
    for _ in range(minutes * 60 // POLL_SECONDS):
        pull = read(number)
        if pull["state"] != "OPEN":
            raise Stop(f"{pull['url']} is {pull['state'].lower()}")
        if pull["headRefOid"] != head:
            raise Stop(f"{pull['url']} got another commit, {pull['headRefOid'][:9]}, while its checks ran")
        if pull["mergeable"] == "CONFLICTING":
            raise Stop(f"{pull['url']} conflicts with main: merge origin/main into the branch")
        pending, failed = summarize(pull["statusCheckRollup"])
        # Wait for the rest, so the agent hears of every failure at once.
        if failed and not pending:
            raise Stop(f"{pull['url']} failed: {', '.join(failed)}. Read their logs with gh.")
        green = 0 if pending or failed or pull["mergeable"] != "MERGEABLE" else green + 1
        if green >= GREEN_READS:
            return
        sleep(POLL_SECONDS)
    raise Stop(f"checks did not finish within {minutes} minutes: {', '.join(pending) or 'merge state unknown'}")


def body(failed, reasons):
    runs = "\n".join(f"- {item['workflow']} on `{item['sha'][:9]}`: {item['url']}" for item in failed)
    if reasons:
        verdict = "**Needs a person to merge it:**\n" + "\n".join(f"- {reason}" for reason in reasons)
    else:
        verdict = ("Merges by itself once every check passes: it changes test files only, and keeps "
                   "every test and every existing check.")
    names = ", ".join(item["workflow"] for item in failed)
    return (f"Fixes these failed runs on main:\n{runs}\n\n{verdict}\n\n"
            f"Opened by the `fix-main-ci` automation.\n\n<!-- main-fix: {names} -->\n")


def open_pull_request(branch, title, text):
    for name, about in ((LABEL, "Opened by the automation that fixes main"),
                        (FULL_CI, "Run every platform on this pull request")):
        # Fails when the label exists, which is all this needs.
        subprocess.run(["gh", "label", "create", name, "--repo", REPOSITORY, "--description", about],
                       capture_output=True)
    existing = gh_json("pr", "list", "--repo", REPOSITORY, "--head", branch, "--state", "open",
                       "--json", "number,isDraft")
    if existing:
        number = existing[0]["number"]
        run("gh", "pr", "edit", str(number), "--repo", REPOSITORY, "--body", text,
            "--add-label", LABEL, "--add-label", FULL_CI)
        # A try that failed halfway left a draft, which runs no checks.
        if existing[0]["isDraft"]:
            run("gh", "pr", "ready", str(number), "--repo", REPOSITORY)
        return number
    # A draft runs nothing, so checks start once, with the labels on.
    url = run("gh", "pr", "create", "--repo", REPOSITORY, "--base", "main", "--head", branch, "--draft",
              "--title", title, "--body", text, "--label", LABEL, "--label", FULL_CI).split()[-1]
    number = int(url.rsplit("/", 1)[1])
    run("gh", "pr", "ready", str(number), "--repo", REPOSITORY)
    return number


def land(minutes):
    path, branch = agent_checkout()
    fetch_main()
    if git("status", "--porcelain", cwd=path).strip():
        raise Stop("the worktree has uncommitted changes: commit the fix, or remove what is not part of it")
    head = git("rev-parse", "HEAD", cwd=path).strip()
    base = git("merge-base", "origin/main", head, cwd=path).strip()
    if head == base:
        print("The agent changed nothing. Its chat says why.")
        return
    failed = json.loads(state_file().read_text())
    reasons = review(path, base, head)
    title = git("log", "-1", "--no-merges", "--format=%s", f"{base}..{head}", cwd=path).strip()
    git_https("push", "--quiet", f"https://github.com/{REPOSITORY}.git", f"{head}:refs/heads/{branch}", cwd=path)
    number = open_pull_request(branch, title, body(failed, reasons))
    url = f"https://github.com/{REPOSITORY}/pull/{number}"
    wait_for_checks(number, head, minutes)
    if reasons:
        print(f"{url} fixes main and passed, and waits for you: {reasons[0]}")
        return
    # Not GitHub's auto-merge, which would also take a later push unread.
    run("gh", "pr", "merge", str(number), "--repo", REPOSITORY, "--merge", "--match-head-commit", head)
    print(f"Merged {url}, a test-only fix for main.")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("needed", help="exit 0 and list the failed runs when main needs a fix")
    landing = commands.add_parser("land", help="open, check, and perhaps merge the agent's fix")
    landing.add_argument("--minutes", type=int, default=240, help="how long to wait for checks")
    check = commands.add_parser("review", help="say whether BASE..HEAD could merge without a person")
    check.add_argument("base")
    check.add_argument("head")
    args = parser.parse_args()
    try:
        if args.command == "needed":
            return needed()
        if args.command == "land":
            land(args.minutes)
            return 0
        reasons = review(None, args.base, args.head)
        print("\n".join(reasons) or "may merge without a person")
        return 1 if reasons else 0
    except Stop as error:
        print(f"{datetime.now(timezone.utc):%H:%M}Z {error}")
        return 1


if __name__ == "__main__":
    sys.exit(main())
