#!/usr/bin/env python3
"""Give each Cargo test executable and its descendants a private Sheprd profile."""

import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path


def test_environment(home):
    env = os.environ.copy()
    # A relative Wayland display belongs to the original desktop runtime.
    display = env.get("WAYLAND_DISPLAY")
    runtime = env.get("XDG_RUNTIME_DIR")
    if display and runtime and os.path.isabs(runtime):
        env["WAYLAND_DISPLAY"] = os.path.join(runtime, display)

    for key in Path(__file__).with_name("test-home-unset").read_text().split():
        env.pop(key, None)

    # Nested Cargo builds cannot use host wrappers that load credentials
    # from HOME. Empty values also override wrappers in Cargo config.
    env["RUSTC_WRAPPER"] = ""
    env["RUSTC_WORKSPACE_WRAPPER"] = ""
    env["HOME"] = env["SHEPRD_TEST_HOME"] = str(home)
    for name in ("config", "data", "state", "cache", "runtime"):
        directory = home / name
        directory.mkdir(mode=0o700)
        key = "XDG_RUNTIME_DIR" if name == "runtime" else f"XDG_{name.upper()}_HOME"
        env[key] = str(directory)
    if os.name == "nt":
        env.update(
            USERPROFILE=str(home),
            APPDATA=str(home / "config"),
            LOCALAPPDATA=str(home / "data"),
        )
    return env


def main(command):
    # cargo run and examples use their plain target names. Test executables
    # carry a hash in both Cargo's deps/ and build/<crate>/<hash>/out/ layouts.
    binary = Path(command[0])
    # Rustdoc uses an unhashed rust_out for doctests.
    if binary.stem != "rust_out" and not re.search(r"-[0-9a-f]{16}$", binary.stem):
        if os.name == "nt":
            return subprocess.call(command)
        os.execv(command[0], command)

    # Credential and socket folders refuse to be group-writable, which the
    # folders tests create would be under the umask 002 of some systems.
    if os.name != "nt":
        os.umask(os.umask(0o022) | 0o022)
    with tempfile.TemporaryDirectory(prefix="sh-", dir=os.getenv("HERDR_TEST_TMPDIR")) as tmp:
        result = subprocess.run(command, env=test_environment(Path(tmp).absolute()))
        return result.returncode if result.returncode >= 0 else 128 - result.returncode


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
