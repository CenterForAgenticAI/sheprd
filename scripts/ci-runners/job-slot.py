#!/usr/bin/python3
"""Serialize a shared machine's Actions jobs before their first step.

Installed as ~/.local/bin/mf-job-slot.py on Macs (macos/install-job-slot.sh)
and x86_64 Linux VMs (libvirt/mf-runner-scaler). The hook returns to let the job run,
so its process cannot hold the slot. Runner.Worker lasts through post-job
cleanup and exits even when a job was cancelled. Track its PID and start time.
"""

from contextlib import closing
import fcntl
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile


LOCAL = Path(__file__).resolve().parents[1]
STATE = LOCAL / "state" / "mf-job-slot"


def linux_processes():
    parents = {}
    workers = {}
    for process in Path("/proc").glob("[0-9]*"):
        try:
            if process.stat().st_uid != os.getuid():
                continue
            # The name, in parentheses, may itself hold spaces and parentheses.
            fields = (process / "stat").read_text(errors="replace").rpartition(")")[2].split()
            pid = int(process.name)
            parents[pid] = int(fields[1])
            exe = os.readlink(process / "exe").removesuffix(" (deleted)")
        except OSError:  # it ended meanwhile, or is not ours to inspect
            continue
        # Runner updates can change bin into bin.<version> during a job.
        if (exe.endswith("/Runner.Worker")
                and exe.startswith(str(LOCAL.parent / "actions-runner"))):
            workers[pid] = fields[19]  # its start, in clock ticks since boot
    return parents, workers


def processes():
    """Read process identity and ancestry without reading command arguments."""
    if sys.platform == "linux":
        return linux_processes()
    output = subprocess.check_output(
        ["/bin/ps", "-axww", "-o", "pid=,ppid=,uid=,lstart=,comm="],
        env={"LC_ALL": "C", "TZ": "UTC"}, text=True, errors="replace",
    )
    parents = {}
    workers = {}
    for line in output.splitlines():
        fields = line.split(None, 8)
        if len(fields) != 9 or int(fields[2]) != os.getuid():
            continue
        pid = int(fields[0])
        parents[pid] = int(fields[1])
        # Runner updates can change bin into bin.<version> during a job.
        if (fields[8].endswith("/Runner.Worker")
                and fields[8].startswith(str(LOCAL.parent / "actions-runner"))):
            workers[pid] = " ".join(fields[3:8])
    return parents, workers


def caller(parents, workers):
    pid = os.getpid()
    while pid in parents:
        if pid in workers:
            return pid
        pid = parents.pop(pid)
    sys.exit("No Actions worker found above this hook. Refusing to run unguarded.")


def enqueue(seed):
    """Change the FIFO atomically. A cancelled hook cannot leave a partial file."""
    STATE.mkdir(mode=0o700, parents=True, exist_ok=True)
    queue = STATE / "workers.json"
    with (STATE / "lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        parents, workers = processes()
        try:
            entries = json.loads(queue.read_text())
        except FileNotFoundError:
            if not seed:
                sys.exit("Runner slot has not been initialized.")
            entries = []
        live = [(pid, start) for pid, start in entries if workers.get(pid) == start]
        mine = None if seed else caller(parents, workers)
        # During installation include workers already past the old hook.
        for pid in workers if seed else [mine]:
            entry = (pid, workers[pid])
            if entry not in live:
                live.append(entry)
        with tempfile.NamedTemporaryFile(mode="w", dir=STATE, delete=False) as tmp:
            json.dump(live, tmp)
        os.replace(tmp.name, queue)
        return live, mine


def wait_for_exit(pid, start):
    if sys.platform == "linux":
        try:
            process = os.pidfd_open(pid)
        except ProcessLookupError:
            return
        try:
            if processes()[1].get(pid) == start:
                select.select([process], [], [])
        finally:
            os.close(process)
        return
    # Subscribe before rechecking identity, including the race where the
    # preceding worker exited between reading the queue and registering.
    with closing(select.kqueue()) as events:
        watch = select.kevent(pid, filter=select.KQ_FILTER_PROC,
                              flags=select.KQ_EV_ADD | select.KQ_EV_ONESHOT,
                              fflags=select.KQ_NOTE_EXIT)
        try:
            events.control([watch], 0, 0)
        except ProcessLookupError:
            return
        if processes()[1].get(pid) == start:
            events.control(None, 1, None)


def main():
    if sys.argv[1:] == ["--seed"]:
        live, _ = enqueue(True)
        print(f"Registered {len(live)} existing worker(s).")
        return
    if sys.argv[1:]:
        sys.exit("Usage: mf-job-slot.py [--seed]")
    live, mine = enqueue(False)
    ahead = live[:next(i for i, entry in enumerate(live) if entry[0] == mine)]
    if ahead:
        print("Waiting for the preceding Actions job on this machine.", flush=True)
    for worker in ahead:
        wait_for_exit(*worker)
    print("Acquired the shared build slot.")


if __name__ == "__main__":
    main()
