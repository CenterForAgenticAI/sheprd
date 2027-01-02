"""Managed remote work CLI. Only the caller's core is contacted; never retry a mutation."""
import json
import os
import secrets
import selectors
import shutil
import signal
import subprocess
import sys
import threading
import time
import unicodedata
import uuid

# One argument of the label command holds it all; Linux allows 128 KiB.
MAX_REQUEST = 120000
MAX_REPLY = 16384
MAX_TAB_IDS = 64
# A request waits this long for its answer; a worktree created without the
# dialog answers once Git is done, as the full CLI waits for it.
WAIT = 30
CREATE_WAIT = 120
# The app answers a move it must decide about within 40 seconds.
DECIDE_WAIT = 45
CHAT_CREATE_WAIT = 600
# A new space, then a brief copied to this host, then the way back.
CHAT_WAIT = 150
# Standard input is this program; the shim moves the caller's here.
CALLER_STDIN = 3
MAX_BRIEF = 96 * 1024
BACKENDS = ("herdr", "herdr-core", "tmux", "t3code")
EXIT = {"usage": 2, "invalid_url": 2, "not_found": 5, "workspace_not_found": 5,
        "no_window": 5, "window_busy": 6, "busy": 6, "tab_limit": 6,
        "timeout": 7, "unsupported": 8}


def printable(text):
    return "".join(char for char in str(text) if char in "\n\t" or unicodedata.category(char) not in ("Cc", "Cf"))


class Unsupported(ValueError):
    pass


def percent(text):
    digits = text[:-1] if text.endswith("%") else text
    if not digits.isascii() or not digits.isdigit() or int(digits) > 100:
        raise ValueError("PERCENT is a whole number from 0 to 100")
    return int(digits)


def progress(args):
    """The operation for progress [PERCENT|busy|done|failed [PERCENT]|clear|status] [--label TEXT]."""
    label, rest, iterator = None, [], iter(args)
    for arg in iterator:
        if arg == "--label" or arg.startswith("--label="):
            label = next(iterator, "") if arg == "--label" else arg.split("=", 1)[1]
            if not label:
                raise ValueError("--label needs text")
        else:
            rest.append(arg)
    verb = rest.pop(0) if rest else None
    if verb in (None, "status", "clear"):
        if label is not None:
            raise ValueError("--label needs PERCENT, busy, done, or failed")
        if rest:
            raise ValueError("Unexpected arguments: " + " ".join(rest))
        if verb == "clear":
            return {"op": "set_progress", "progress": None}
        return {"op": "progress_status"}
    if verb == "busy":
        state = {"kind": "busy"}
    elif verb == "done":
        state = {"kind": "done"}
    elif verb == "failed":
        state = {"kind": "failed"}
        if rest:
            state["percent"] = percent(rest.pop(0))
    elif verb[:1].isdigit():
        state = {"kind": "running", "percent": percent(verb)}
    else:
        raise ValueError("Use progress PERCENT|busy|done|failed [PERCENT]|clear [--label TEXT]")
    if rest:
        raise ValueError("Unexpected arguments: " + " ".join(rest))
    report = {"state": state}
    if label is not None:
        report["label"] = label
    return {"op": "set_progress", "progress": report}


def rename(args):
    """The operation for space rename LABEL|--prefix TEXT|--remove-prefix TEXT."""
    namings, iterator = [], iter(args)
    for arg in iterator:
        flag, joined, value = arg.partition("=")
        if flag in ("--prefix", "--remove-prefix"):
            namings.append((flag[2:].replace("-", "_"), value if joined else next(iterator, "")))
        elif arg.startswith("-"):
            raise ValueError("Unknown option: " + arg)
        else:
            namings.append(("label", arg))
    if len(namings) != 1:
        raise ValueError("Use space rename LABEL|--prefix TEXT|--remove-prefix TEXT")
    kind, text = namings[0]
    if not text.strip() or len(text.encode()) > 256 or any(unicodedata.category(char) == "Cc" for char in text):
        raise ValueError("The name needs 1 to 256 bytes, not blank, without control characters")
    return {"op": "space_rename", "naming": {kind: text}}


def chat_new(args):
    """The operation for chat new [AGENT] [--pane ID | --new-space NAME] [--prompt TEXT | --prompt-file PATH] [--no-push]."""
    values, agents, no_push, iterator = {}, [], False, iter(args)
    for arg in iterator:
        flag, joined, value = arg.partition("=")
        if flag in ("--pane", "--new-space", "--prompt", "--prompt-file"):
            value = value if joined else next(iterator, "")
            if not value.strip():
                raise ValueError(flag + " needs a value")
            if flag in values:
                raise ValueError(flag + " may only be given once")
            values[flag] = value
        elif flag == "--host":
            raise Unsupported("--host works only from a terminal on the computer running Sheprd")
        elif arg == "--no-push":
            no_push = True
        elif arg.startswith("-"):
            raise ValueError("Unknown option: " + arg)
        else:
            agents.append(arg)
    if len(agents) > 1:
        raise ValueError("Give one agent")
    if "--pane" in values and "--new-space" in values:
        raise ValueError("Use --pane or --new-space, not both")
    if "--prompt" in values and "--prompt-file" in values:
        raise ValueError("Use --prompt or --prompt-file, not both")
    prompt = values.get("--prompt")
    if "--prompt-file" in values:
        path = values["--prompt-file"]
        try:
            with open(CALLER_STDIN if path == "-" else path, "rb") as file:
                prompt = file.read(MAX_BRIEF + 1).decode()
        except (OSError, UnicodeDecodeError) as error:
            raise ValueError("Could not read the brief: " + str(error)) from error
    if prompt is not None and (not prompt.strip() or len(prompt.encode()) > MAX_BRIEF):
        raise ValueError("A brief is text of at most 96 KB")
    if no_push and prompt is None:
        raise ValueError("--no-push needs --prompt or --prompt-file")
    chat = {"op": "new_space", "label": values["--new-space"]} if "--new-space" in values else {"op": "new"}
    for key, value in (("agent", agents[0] if agents else None), ("pane", values.get("--pane")), ("prompt", prompt)):
        if value is not None:
            chat[key] = value
    if no_push:
        chat["no_push"] = True
    return {"op": "chat", "chat": chat}


def describe_progress(info):
    report = info["progress"]
    if report is None:
        return info["workspace"] + " shows no progress"
    state = report["state"]
    kind = state["kind"]
    if kind == "running":
        amount = "%d%%" % state["percent"]
    elif kind == "failed" and state.get("percent") is not None:
        amount = "failed at %d%%" % state["percent"]
    else:
        amount = kind
    label = report.get("label")
    return info["workspace"] + ": " + amount + (", " + label if label else "")


def parse(arguments):
    args, window, as_json = [], None, False
    iterator = iter(arguments)
    for arg in iterator:
        if arg == "--json":
            as_json = True
        elif arg == "--window" or arg.startswith("--window="):
            value = next(iterator, "") if arg == "--window" else arg.split("=", 1)[1]
            if not value.isascii() or not value.isdigit() or int(value) > 2**64 - 1:
                raise ValueError("--window needs a window ID")
            window = int(value)
        else:
            args.append(arg)
    if not args:
        raise ValueError("Give a work command")
    family, args = args[0], args[1:]
    if (family == "scripts" and (not args or args[0] == "list")) or (family == "checkpoint" and (not args or args[0] in ("list", "create", "diff"))):
        raise Unsupported("This command needs the full Sheprd CLI binary on the host")
    if family == "worktree":
        verb = args.pop(0) if args else "status"
        agent, prompt = None, None
        base, backend, cwd, yes = None, None, None, False
        if verb == "create":
            rest, iterator = [], iter(args)
            for arg in iterator:
                if arg == "--base" or arg.startswith("--base="):
                    base = next(iterator, "") if arg == "--base" else arg.split("=", 1)[1]
                    if not base:
                        raise ValueError("--base needs a branch or HEAD")
                elif arg == "--cwd" or arg.startswith("--cwd="):
                    cwd = next(iterator, "") if arg == "--cwd" else arg.split("=", 1)[1]
                    if not cwd:
                        raise ValueError("--cwd needs a folder")
                    cwd = os.path.abspath(cwd)
                elif arg == "--backend" or arg.startswith("--backend="):
                    backend = next(iterator, "") if arg == "--backend" else arg.split("=", 1)[1]
                    if backend not in BACKENDS:
                        raise ValueError("--backend needs one of " + ", ".join(BACKENDS))
                elif arg == "--agent" or arg.startswith("--agent="):
                    agent = next(iterator, "") if arg == "--agent" else arg.split("=", 1)[1]
                    if not agent:
                        raise ValueError("--agent needs a chat agent")
                elif arg == "--prompt" or arg.startswith("--prompt="):
                    prompt = next(iterator, "") if arg == "--prompt" else arg.split("=", 1)[1]
                    if not prompt.strip() or len(prompt.encode()) > 16384:
                        raise ValueError("--prompt needs text up to 16 KiB")
                elif arg == "--host" or arg.startswith("--host="):
                    # Another host is named only from a terminal on the desktop.
                    raise Unsupported("--host works only from a terminal on the computer running Sheprd; a terminal on an SSH host creates on its own host")
                elif arg == "--yes":
                    yes = True
                elif arg.startswith("-"):
                    raise ValueError("Unknown option: " + arg)
                else:
                    rest.append(arg)
            args = rest
        if verb == "create" and len(args) <= 1:
            operation = {"op": "kept_create", "branch": args[0] if args else None}
            if agent is not None:
                operation["agent"] = agent
            if prompt is not None:
                if agent is None:
                    raise ValueError("--prompt needs --agent")
                operation["prompt"] = prompt
            if base is not None:
                operation["base"] = base
            if cwd is not None:
                operation["cwd"] = cwd
            if backend is not None:
                operation["backend"] = backend
            if yes:
                operation["yes"] = True
            args = []
        elif verb in ("list", "open", "delete"):
            operation = {"op": "kept_" + verb}
        elif verb in ("mute", "unmute"):
            operation = {"op": "mute", "muted": verb == "mute"}
        elif verb in ("protect", "unprotect"):
            operation = {"op": "protect", "protected": verb == "protect"}
        elif verb == "protection":
            operation = {"op": "protect_status"}
        elif verb == "status":
            operation = {"op": "mute_status"}
        else:
            raise ValueError("Unknown worktree command")
    elif family == "notes":
        verb = args.pop(0) if args else "list"
        if verb == "set" and args:
            operation = {"op": "set_note", "text": " ".join(args)}
            args = []
        elif verb == "clear":
            operation = {"op": "set_note", "text": ""}
        elif verb in ("list", "get"):
            operation = {"op": "notes" if verb == "list" else "note"}
        else:
            raise ValueError("Use notes list|get|set TEXT|clear")
    elif family == "space":
        verb = args.pop(0) if args else None
        if verb != "rename":
            raise Unsupported("Only space rename works from an SSH host; run the other space commands on the computer running Sheprd")
        operation, args = rename(args), []
    elif family == "chat":
        if not args or args[0] != "new":
            raise Unsupported("Only chat new works through the remote shim; run the other chat commands on the computer running Sheprd")
        operation, args = chat_new(args[1:]), []
    elif family == "progress":
        operation, args = progress(args), []
    elif family == "signing":
        verb = args.pop(0) if args else "status"
        if verb not in ("create", "open"):
            raise Unsupported("Only signing create and signing open work from an SSH host, and open Settings for the person; run the others on the computer running Sheprd")
        operation = {"op": "signing_open"}
    elif family == "scripts" and args and args[0] in ("run", "setup", "archive"):
        operation = {"op": "script", "kind": args.pop(0)}
    elif family == "checkpoint" and args and args.pop(0) == "restore" and len(args) <= 1:
        checkpoint = args.pop(0) if args else None
        if checkpoint is not None and (not checkpoint.isascii() or not checkpoint.isdigit() or len(checkpoint) > 32):
            raise ValueError("Invalid checkpoint ID")
        operation = {"op": "restore", "id": checkpoint}
    elif family == "teleport":
        operation, args = teleport(args), []
    elif family == "fan-out":
        words, agents = [], []
        iterator = iter(args)
        for arg in iterator:
            if arg == "--agent" or arg.startswith("--agent="):
                value = next(iterator, "") if arg == "--agent" else arg.split("=", 1)[1]
                kind, _, count = value.partition(":")
                count = count or "1"
                if not kind or not count.isascii() or not count.isdigit() or not 1 <= int(count) <= 8:
                    raise ValueError("--agent needs KIND[:COUNT], with count 1..8")
                agents.append([kind.lower(), int(count)])
            elif arg.startswith("--"):
                raise ValueError("Unknown option: " + arg)
            else:
                words.append(arg)
        if not words:
            raise ValueError("Give a fan-out prompt")
        operation = {"op": "fan_out", "prompt": " ".join(words), "agents": agents}
        args = []
    elif family == "tab":
        has_workspace = "--workspace" in args
        if has_workspace:
            args = [arg for arg in args if arg != "--workspace"]
        verb = args.pop(0) if args else "list"
        if has_workspace and verb != "list":
            raise ValueError("Unknown option: --workspace")
        if verb == "list":
            operation = {"op": "tabs"}
        elif verb == "close-finished":
            ids, dry_run = [], False
            for arg in args:
                if arg == "--dry-run":
                    dry_run = True
                elif arg.startswith("-"):
                    raise ValueError("Unknown option: " + arg)
                else:
                    if not arg.isascii() or not arg.isdigit() or int(arg) > 2**64 - 1:
                        raise ValueError("Invalid tab ID: " + arg)
                    ids.append(int(arg))
                    if len(ids) > MAX_TAB_IDS:
                        raise ValueError(f"At most {MAX_TAB_IDS} tab IDs may be given at once")
            operation = {"op": "close_finished_tabs", "ids": ids or None, "dry_run": dry_run}
            args = []
        elif verb in ("focus", "close"):
            raise Unsupported("Arbitrary tab focus/close is not available through the remote shim; use tab list or tab close-finished")
        else:
            raise ValueError("Use tab [list] or tab close-finished [ID...] [--dry-run]")
    else:
        raise ValueError("Remote work supports tab, notes, progress, worktree, scripts setup/run, checkpoint restore, teleport, fan-out, and signing create/open")
    if args:
        raise ValueError("Unexpected arguments: " + " ".join(args))
    request = json.dumps({"version": 1, "window": window, "operation": operation}, ensure_ascii=False)
    if len(request.encode()) > MAX_REQUEST:
        raise ValueError(f"Remote work request exceeds {MAX_REQUEST} bytes")
    return request, as_json


def teleport(args):
    if args in (["status"], ["cancel"]):
        return {"op": "teleport_" + args[0]}
    host, flags = None, set()
    iterator = iter(args)
    for arg in iterator:
        if arg == "--to" or arg.startswith("--to="):
            if host is not None:
                raise ValueError("--to may only be specified once")
            host = next(iterator, "") if arg == "--to" else arg.split("=", 1)[1]
            if not host or host.startswith("-"):
                raise ValueError("--to requires a value")
        elif arg in ("--when-idle", "--yes", "--dry-run"):
            flags.add(arg)
        else:
            raise ValueError("Unexpected argument: " + arg)
    if host is None:
        raise ValueError("--to requires a value")
    if host != "auto" and not flags:
        return {"op": "teleport", "host": host}
    if "--when-idle" in flags and "--yes" not in flags:
        raise ValueError("teleport --when-idle requires --yes")
    operation = {"op": "teleport_auto"}
    if host != "auto":
        operation["host"] = host
    for flag in flags:
        operation[flag[2:].replace("-", "_")] = True
    return operation


def describe_decision(decision):
    if decision.get("to"):
        return f"Would move from {decision['from']} to {decision['to']}: {decision['reason']}"
    return f"Would stay on {decision['from']}: {decision['reason']}"


def describe_move(move):
    if move is None:
        return "This worktree has no automatic move"
    origin, to = move["from"], move.get("to") or "a less busy host"
    text = move["worktree"] + ": " + {
        "queued": f"queued to move from {origin} to {to}",
        "deciding": f"deciding whether to move from {origin}",
        "moving": f"moving from {origin} to {to}",
        "moved": f"moved from {origin} to {to}",
        "stayed": f"stayed on {origin}",
    }[move["state"]]
    if move.get("detail"):
        text += ": " + move["detail"]
    if move.get("expires_in_seconds") is not None:
        text += f" (dropped in {-(-move['expires_in_seconds'] // 60)} min)"
    return text


def format_tabs(tabs, omitted):
    if not tabs:
        text = "No tabs in this workspace"
    else:
        lines = []
        for tab in tabs:
            line = f"{tab['id']}\t{tab['kind']}\t{tab['title']}"
            if tab.get("location"):
                line += f"\t{tab['location']}"
            details = [f"workspace {tab['workspace']}"]
            if tab.get("opened_by"):
                details.append(f"opened by {tab['opened_by']}")
            if tab.get("caller"):
                details.append("caller")
            if tab.get("mirror"):
                details.append("mirror")
            panes = tab.get("panes") or []
            if panes:
                parts = []
                for pane in panes:
                    item = f"{pane['id']}={pane['agent_status']}/{pane['lifecycle']}"
                    if pane.get("agent"):
                        item += f" [{pane['agent']}]"
                    parts.append(item)
                details.append("panes: " + ", ".join(parts))
            elig = tab.get("close_finished")
            if isinstance(elig, dict):
                if elig.get("eligible"):
                    details.append("close-finished: eligible")
                elif elig.get("reason"):
                    details.append(f"close-finished: {elig['reason']}")
            line += "\t(" + ", ".join(details) + ")"
            lines.append(line)
        text = "\n".join(lines)
    if omitted:
        text += f"\n({omitted} more tabs omitted)"
    return text


def format_close_finished(summary):
    closed = summary.get("closed") or []
    skipped = summary.get("skipped") or []
    dry_run = bool(summary.get("dry_run"))
    workspace = summary.get("workspace", "")
    if dry_run:
        lines = [f"Dry run: would close {len(closed)} finished tab(s), skip {len(skipped)} tab(s) in workspace {workspace}"]
    elif not closed:
        lines = [f"No finished tabs closed ({len(skipped)} skipped) in workspace {workspace}"]
    else:
        lines = [f"Closed {len(closed)} finished tab(s), skipped {len(skipped)} tab(s) in workspace {workspace}"]
    verb = "would close" if dry_run else "closed"
    for tab in closed:
        line = f"  {verb}\t{tab['id']}\t{tab['title']}"
        panes = tab.get("panes") or []
        if panes:
            line += f"\t[{','.join(panes)}]"
        lines.append(line)
    for tab in skipped:
        line = f"  skipped\t{tab['id']}"
        if tab.get("title") is not None:
            line += f"\t{tab['title']}"
        line += f"\t{tab['reason']}\t{tab['detail']}"
        lines.append(line)
    omitted = summary.get("omitted", 0)
    if omitted:
        lines.append(f"  ({omitted} more entries omitted)")
    return "\n".join(lines)


def output(response, as_json):
    if not isinstance(response, dict):
        raise ValueError("Unexpected remote work response")
    status = response.get("status")
    if status == "error":
        status = EXIT.get(response["code"], 1)
        code = {2:"usage", 5:"not_found", 6:"busy", 7:"timeout", 8:"unsupported"}.get(status, "refused")
        result = {"error": {"code": code, "message": response["message"]}}
        print(json.dumps(result) if as_json else printable(response["message"]),
              file=sys.stdout if as_json else sys.stderr, flush=True)
        return status
    if status == "done":
        result = {"message": response["message"]}
        text = response["message"]
    elif status == "tab":
        reply = response["reply"]
        kind = reply["kind"]
        if kind == "tabs":
            omitted = reply.get("omitted", 0)
            result = {"tabs": reply["tabs"], "omitted": omitted}
            text = format_tabs(reply["tabs"], omitted)
        elif kind == "closed_finished":
            result = {key: value for key, value in reply.items() if key != "kind"}
            text = format_close_finished(result)
        else:
            raise ValueError("Unexpected tab reply")
    elif status == "chat":
        reply = response["reply"]
        if reply["kind"] == "started":
            result = {"agent": reply["agent"], "started": True}
            text = "Starting a " + reply["agent"] + " chat"
        elif reply["kind"] == "space":
            result = reply["space"]
            text = result["workspace"] + "\t" + result["label"]
        else:
            raise ValueError("Unexpected chat reply")
    elif status == "work":
        reply = response["reply"]
        kind = reply["kind"]
        if kind == "mute":
            result = reply["mute"]
            text = result["workspace"] + (" is muted" if result["muted"] else " is not muted")
            if result["host_muted"]:
                text += "; its host is muted"
        elif kind == "protect":
            result = reply["protect"]
            text = result["branch"] + (
                " is protected from merged cleanup"
                if result["protected"]
                else " is not protected from merged cleanup"
            )
        elif kind == "note":
            result = {"note": reply["note"]}
            text = reply["note"]["text"] if reply["note"] else "This checkout has no note"
        elif kind == "progress":
            result = reply["progress"]
            text = describe_progress(result)
        elif kind == "teleport_decision":
            result = reply["decision"]
            text = describe_decision(result)
        elif kind == "teleport_move":
            result = {"move": reply["move"]}
            text = describe_move(reply["move"])
        elif kind == "space_renamed":
            result = reply["space"]
            text = result["workspace"] + "\t" + result["label"]
        elif kind in ("notes", "worktrees"):
            result = {key: value for key, value in reply.items() if key != "kind"}
            text = json.dumps(result, ensure_ascii=False)
        else:
            raise ValueError("Unexpected work reply")
    else:
        raise ValueError("Unexpected remote work response")
    reply = response.get("reply") if status == "work" else None
    # Exit 4 means nothing to show, as the full CLI reports it.
    nothing = reply is not None and (
        (reply["kind"] == "note" and reply["note"] is None)
        or (reply["kind"] == "teleport_move" and reply["move"] is None)
        or (reply["kind"] == "notes" and not reply["notes"] and not reply["omitted"])
    )
    if nothing and reply["kind"] == "notes":
        text = "No worktree notes"
    print(json.dumps(result) if as_json else printable(text), flush=True)
    return 4 if nothing else 0


def tell_chat(response):
    """Has the chat this runs in tell its agent when a worktree it made here is
    deleted, and nothing of the tabs it closed itself, as the full CLI does.
    What was done stands whether or not the chat can be reached."""
    chat = os.environ.get("SHEPRD_CHAT_ENDPOINT", "")
    if len(chat) != 32 or any(char not in "0123456789abcdef" for char in chat):
        return
    try:
        reply = response["reply"]
        commands = []
        if response["status"] == "work" and reply["kind"] == "worktrees":
            commands = [{"command": "watch_worktree", "worktree": {
                "path": tree["path"], "branch": tree.get("branch"), "space": tree.get("workspace")}}
                for tree in reply["worktrees"]]
        elif reply["kind"] == "closed_finished" and not reply.get("dry_run"):
            panes = [pane for tab in reply["closed"] for pane in tab.get("panes") or []]
            if panes:
                commands = [{"command": "agent_closed", "closed": {"panes": panes}}]
        if not commands:
            return
        frames = [{"type": "hello", "client": "cli", "version": 1, "revision": 1, "initial_tail": 1}]
        for command in commands:
            frames.append({"type": "command", "id": str(uuid.uuid4()), "command": command})
        data = b"".join(len(frame).to_bytes(4, "little") + frame
                        for frame in (json.dumps(frame).encode() for frame in frames))
        waiting = {frame["id"] for frame in frames[1:]}
        acp = shutil.which("sheprd-acp") or os.path.expanduser("~/.herdr/bin/sheprd-acp")
        relay = subprocess.Popen([acp, "connect", chat], stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        timer = threading.Timer(5, relay.kill)
        timer.start()
        try:
            relay.stdin.write(data)
            relay.stdin.flush()
            # Closing the input ends the connection, so it stays open until
            # the chat answered every command.
            while waiting:
                size = relay.stdout.read(4)
                if len(size) < 4:
                    break
                message = json.loads(relay.stdout.read(int.from_bytes(size, "little")))
                if message.get("type") == "ack":
                    waiting.discard(message.get("id"))
        finally:
            timer.cancel()
            relay.kill()
            relay.communicate()
    except (OSError, KeyError, TypeError, ValueError, AttributeError):
        pass


def wait_seconds(operation):
    if operation["op"] == "teleport_auto":
        return DECIDE_WAIT
    if operation["op"] == "chat":
        return CHAT_WAIT
    if not operation.get("yes"):
        return WAIT
    return CHAT_CREATE_WAIT if operation.get("agent") else CREATE_WAIT


def run(arguments):
    if "--help" in arguments or "-h" in arguments:
        print("""Remote Herdr 2 work and tab commands [--json] [--window ID]:
  tab [list]                                   (scoped to this workspace and host)
  tab close-finished [ID...] [--dry-run]       (closes only definitively finished tabs)
  worktree [status|mute|unmute|protection|protect|unprotect|list|open|delete]
  worktree create [BRANCH] [--base REF] [--cwd DIR] [--backend NAME] [--agent NAME [--prompt TEXT]] [--yes]
                                               (--yes creates without the dialog;
                                               --cwd picks another repository)
  chat new [AGENT] [--pane ID | --new-space NAME] [--prompt TEXT | --prompt-file PATH] [--no-push]
                                               (a background chat on this host; AGENT may
                                               be left out from a chat's own agent)
  notes [list|get|set TEXT|clear]              (list is restricted to this host)
  progress [PERCENT|busy|done|failed [PERCENT]|clear] [--label TEXT]
                                               (shown on this space's sidebar row)
  space rename LABEL|--prefix TEXT|--remove-prefix TEXT
                                               (this space's name in the sidebar)
  signing create|open                          (opens Settings > Commit signing, where the
                                               person makes or copies the key)
  scripts setup|run                            (unseen scripts ask in Sheprd)
  checkpoint restore [ID]
  teleport --to HOST                           (opens the dialog)
  teleport --to auto|HOST [--when-idle] [--yes] [--dry-run]
                                               (moves by itself once allowed in Settings)
  teleport status|cancel
  fan-out PROMPT [--agent KIND[:COUNT]]...
Dialogs only prepare work; confirm in Sheprd. A request waits at most 30s,
45s for an automatic teleport, 150s for chat new, 120s for worktree create --yes, or 600s with --agent.
After timeout or cancellation check the app before retrying: no retry is sent.
Requires python3 and a window driving this terminal on its saved host.
Checkpoint reads/diffs and scripts list need the full CLI on this host.""")
        return 0
    as_json = "--json" in arguments
    try:
        request, as_json = parse(arguments)
    except Unsupported as error:
        return output({"status": "error", "code": "unsupported", "message": str(error)}, as_json)
    except ValueError as error:
        return output({"status": "error", "code": "usage", "message": str(error)}, as_json)
    terminal = os.environ.get("HC_TERMINAL_ID", "")
    # Do not let a forged machine/name selector retarget hc away from this core.
    if not terminal or "/" in terminal or any(char.isspace() for char in terminal) or terminal.startswith("-"):
        return output({"status": "error", "code": "workspace_not_found", "message": "No local HC_TERMINAL_ID"}, as_json)
    core = shutil.which("herdr-core") or os.path.expanduser("~/.local/bin/herdr-core")
    nonce = secrets.token_hex(16)
    key, reply = "sheprd-work-" + nonce, "sheprd-work-reply-" + nonce
    claim = "sheprd-work-claim-" + nonce
    deadline = time.monotonic() + wait_seconds(json.loads(request)["operation"])

    def call(*args, cleanup=False):
        command = [core, *args]
        until = time.monotonic() + 2 if cleanup else min(deadline, time.monotonic() + 10)
        with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as child:
            try:
                data = bytearray()
                with selectors.DefaultSelector() as ready:
                    ready.register(child.stdout, selectors.EVENT_READ)
                    while True:
                        remaining = until - time.monotonic()
                        if remaining <= 0 or not ready.select(remaining):
                            raise subprocess.TimeoutExpired(command, 10)
                        chunk = os.read(child.stdout.fileno(), 65536)
                        if not chunk:
                            break
                        data.extend(chunk)
                        if len(data) > 1024 * 1024:
                            raise ValueError("Core response exceeds 1 MiB")
                status = child.wait(timeout=max(0.1, until - time.monotonic()))
                if status:
                    raise subprocess.CalledProcessError(status, command)
                return bytes(data)
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=2)

    def interrupted(signum, frame):
        raise KeyboardInterrupt

    for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, interrupted)
    try:
        call("label", terminal, key + "=" + request)
        while time.monotonic() < deadline:
            record = json.loads(call("get", terminal, "--json"))
            labels = record["labels"]
            if reply in labels:
                text = labels[reply]
                if not isinstance(text, str) or len(text.encode()) > MAX_REPLY:
                    raise ValueError("Remote work reply exceeds its limit")
                response = json.loads(text)
                operation = json.loads(request)["operation"]
                if operation.get("yes") or operation["op"] == "close_finished_tabs":
                    tell_chat(response)
                return output(response, as_json)
            if key not in labels or record.get("state") == "finished":
                raise ValueError("Request cancelled or terminal ended; do not retry ambiguous work")
            time.sleep(0.2)
        return output({"status": "error", "code": "timeout", "message": "No matching Sheprd window answered. Check the app before retrying; work may have been prepared."}, as_json)
    except KeyboardInterrupt:
        # Withdraw first: a window that has not claimed yet then never will.
        # A claim already written means the work may run; say so.
        try:
            call("label", terminal, key + "=", cleanup=True)
            if claim in json.loads(call("get", terminal, "--json", cleanup=True))["labels"]:
                print("Sheprd already accepted this request; check the app before retrying.", file=sys.stderr)
        except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
            pass
        return 130
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        return output({"status": "error", "code": "failed", "message": str(error) + "; no retry was sent"}, as_json)
    finally:
        try:
            call("label", terminal, key + "=", reply + "=", claim + "=", cleanup=True)
        except (OSError, ValueError, subprocess.SubprocessError):
            pass


if __name__ == "__main__":
    sys.exit(run(sys.argv[1:]))
