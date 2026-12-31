"""Opt-in Linux KVM test. Downloads the pinned base into a private directory."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
from contextlib import contextmanager


@contextmanager
def serving(binary, root, env, **settings):
    """Stop only our own broker before removing any of the VM files."""
    sock = root / f"{time.monotonic_ns()}.sock"
    with subprocess.Popen(
        [binary, "serve", "--socket", sock, "--tokens", root / "tokens"],
        env={**env, **settings},
    ) as server:
        try:
            for _ in range(100):
                if server.poll() is not None:
                    raise RuntimeError("broker quit before startup")
                if sock.is_socket():
                    break
                time.sleep(0.1)
            else:
                raise TimeoutError("broker socket")

            def sandbox(action, *args):
                print(f"Testing sandbox {action}", flush=True)
                return subprocess.run(
                    [binary, "sandbox", action, "--socket", sock, *args],
                    env=env,
                    stdout=subprocess.PIPE,
                    check=True,
                    timeout=1200 if action == "new" else 120,
                ).stdout

            yield sandbox
        finally:
            server.terminate()
            try:
                server.wait(timeout=90)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()
                raise
    if server.returncode:
        raise RuntimeError(f"broker exited with {server.returncode}")


def run(binary, root):
    env = {"HOME": str(root), "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"}
    for kind in ("RUNTIME_DIR", "STATE_HOME", "CONFIG_HOME", "CACHE_HOME", "DATA_HOME"):
        folder = root / kind.lower()
        folder.mkdir(mode=0o700)
        env[f"XDG_{kind}"] = str(folder)
    repo = root / "repo"
    subprocess.run(["git", "init", "-q", repo], env=env, check=True)
    source = repo / "README"
    source.write_bytes(b"initial\n")
    subprocess.run(["git", "add", "README"], cwd=repo, env=env, check=True)
    with serving(binary, root, env) as sandbox:
        sandbox("new", "base")
        sandbox("run", "base", "--", "git", "--version")
        sandbox("network", "base", "restricted", "example.com")
        sandbox("run", "base", "--", "sh", "-ec", 'test -n "$https_proxy"')
        sandbox("stop", "base")
        sandbox("template", "base", "dev")
        sandbox("clone", "dev", "second")

    with serving(binary, root, env, SHEPRD_SANDBOX_SNAPSHOTS="1") as sandbox:
        ids = set()
        for name in ("base", "second"):
            identity = sandbox("run", name, "--", "cat", "/etc/machine-id").strip()
            ids.add(identity)
            if not identity or b"offline" not in sandbox("network", name):
                raise RuntimeError("missing identity or inherited network grant")
            sandbox("stop", name)
        if len(ids) != 2 or not list(root.rglob("boot-template")):
            raise RuntimeError("missing boot cache or duplicate guest identity")

    with serving(
        binary, root, env, SHEPRD_SANDBOX_SNAPSHOTS="1", SHEPRD_SANDBOX_POOL="dev:1"
    ) as sandbox:
        for _ in range(2):
            time.sleep(4)
            patch = sandbox(
                "task", "dev", repo, "--", "sh", "-ec",
                "test ! -e /root/used && touch /root/used && echo edited >> README",
            )
            if b"+edited" not in patch or source.read_bytes() != b"initial\n":
                raise RuntimeError("unexpected patch or host checkout changed")
            subprocess.run(
                ["git", "apply", "--check"], cwd=repo, env=env, input=patch, check=True
            )
        machines = json.loads(sandbox("list", "--json"))["machines"]
        if {m["name"] for m in machines} != {"base", "second"}:
            raise RuntimeError("unexpected visible machines")

    with serving(binary, root, env) as sandbox:
        machines = json.loads(sandbox("list", "--json"))["machines"]
        if {m["name"] for m in machines} != {"base", "second"}:
            raise RuntimeError("leftover disposable clone after broker restart")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("broker", type=Path, help="explicit path to sheprd-machine-broker")
    args = parser.parse_args()
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="fc-", dir=os.getenv("HERDR_TEST_TMPDIR", "/tmp")) as home:
        run(args.broker.resolve(strict=True), Path(home).resolve())
    print("Firecracker integration passed")
