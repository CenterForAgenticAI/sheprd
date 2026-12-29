"""Embedded by the broker CLI. Only pack runs on the host, with no guest input."""

import base64
import errno
import gzip
import os
import re
import shutil
import stat
import struct
import subprocess
import sys
import tempfile

GIT = "/usr/bin/git"
MIB = 1024 * 1024
MAX_FILES = 20000
MAX_FILE = 16 * MIB
MAX_TREE = 256 * MIB
MAX_PATCH = 768 * 1024
BASE = "refs/sheprd/import"
# No archive paths, links or permissions to restore. Each record holds the
# UTF-8 name length, executable bit, data length, name and exact file bytes.
HEADER = struct.Struct(">HBI")
DIRECTORY = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
READ = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
PRIVATE = {
    ".git", ".gitmodules", ".netrc", ".npmrc", ".pypirc", ".git-credentials",
    ".ssh", ".aws", ".gnupg", ".kube", ".docker", ".config", ".vault",
    "id_rsa", "id_dsa", "id_ed25519", "id_ecdsa", "auth.json", ".authinfo",
    ".password", ".token", "credentials", "secrets", "secret",
}
SECRET = re.compile(
    rb"-----BEGIN [A-Z ]*PRIVATE KEY-----|(?:gh[pousr]_|github_pat_|sk-proj-|sk-ant-|xox[baprs]-)[\w-]{12,}"
    rb"|AKIA[A-Z0-9]{16}|Authorization:\s*Bearer\s+[\w.-]{12,}"
    rb"|(?m:^[ \t]*[\"']?(?:[\w-]+_)?(?:api[_-]?key|password|secret|token|secret_access_key)"
    rb"[\"']?[ \t]*[:=][ \t]*[\"']?[a-z0-9_./+-]{8,})",
    re.I,
)


def git(*args, limit=4096):
    # No inherited Git directory, hooks, external fsmonitor, user filters,
    # trace files, optional index updates or interactive credential prompts.
    env = {"PATH": os.path.dirname(GIT) + ":/bin", "GIT_CONFIG_NOSYSTEM": "1",
           "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_OPTIONAL_LOCKS": "0",
           "GIT_TERMINAL_PROMPT": "0", "GIT_NO_LAZY_FETCH": "1"}
    command = [GIT, "--no-pager", "-c", "core.fsmonitor=false",
               "-c", "core.hooksPath=/dev/null", "-c", "core.autocrlf=false", *args]
    with subprocess.Popen(command, env=env, stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as child:
        data = child.stdout.read(limit + 1)
        if len(data) > limit:
            child.kill()
            sys.exit(11)
        if child.wait():
            sys.exit(12)
        return data


def allowed(path):
    if not path or len(path) > 4096 or b"\\" in path or b":" in path:
        return False
    try:
        name = path.decode("utf-8")
    except UnicodeDecodeError:
        return False
    if not name.isprintable():
        return False
    for part in name.lower().split("/"):
        if (part in ("", ".", "..") or part in PRIVATE or part.endswith((" ", "."))
                or part.startswith((".env", ".secret", "credentials.", "secrets.", "secret."))
                or part.endswith((".pem", ".key", ".p8", ".p12", ".pfx", ".jks",
                                  ".keystore", ".kdbx", ".tfstate", ".env"))):
            return False
    return True


def parent(path, create=False):
    # Walk from a pinned directory descriptor, including for intermediate
    # components replaced by a symlink after Git listed them.
    directory = os.open(".", DIRECTORY)
    try:
        *parts, name = path.split(b"/")
        for part in parts:
            if create:
                try:
                    os.mkdir(part, dir_fd=directory)
                except FileExistsError:
                    pass
            child = os.open(part, DIRECTORY, dir_fd=directory)
            os.close(directory)
            directory = child
        return directory, name
    except BaseException:
        os.close(directory)
        raise


def read_file(path, remaining):
    directory, name = parent(path)
    try:
        if not stat.S_ISREG(os.stat(name, dir_fd=directory, follow_symlinks=False).st_mode):
            return None
        fd = os.open(name, READ, dir_fd=directory)
    finally:
        os.close(directory)
    with os.fdopen(fd, "rb") as source:
        info = os.fstat(fd)
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
            return None
        if info.st_size > min(remaining, MAX_FILE):
            sys.exit(11)
        data = source.read(info.st_size + 1)
        if len(data) != info.st_size:
            sys.exit(13)
        return bool(info.st_mode & 0o100), data


def tracked():
    records = git("ls-files", "--stage", "-z", "--", ".", limit=8 * MIB)
    if records.count(b"\0") > MAX_FILES:
        sys.exit(11)
    total = 0
    for record in records.split(b"\0")[:-1]:
        metadata, path = record.split(b"\t", 1)
        mode, _, stage = metadata.split()
        if stage != b"0":
            sys.exit(14)
        item = None
        if mode in (b"100644", b"100755") and allowed(path):
            try:
                item = read_file(path, MAX_TREE - total)
            except FileNotFoundError:
                # A tracked deletion contributes no bytes to the snapshot.
                continue
            except OSError as error:
                if error.errno not in (errno.ENOTDIR, errno.ELOOP):
                    raise
        if item is not None:
            total += len(item[1])
            if SECRET.search(item[1]):
                item = None
        yield path, item


def pack():
    files = skipped = 0
    with gzip.GzipFile(fileobj=sys.stdout.buffer, mode="wb", compresslevel=1) as stream:
        for path, item in tracked():
            if item is None:
                skipped += 1
                continue
            executable, data = item
            stream.write(HEADER.pack(len(path), executable, len(data)))
            stream.write(path)
            stream.write(data)
            files += 1
    if not files:
        sys.exit(15)
    sys.stdout.buffer.write(struct.pack(">II", files, skipped))


def unpack(stream):
    count = total = 0
    while header := stream.read(HEADER.size):
        length, executable, size = HEADER.unpack(header)
        count += 1
        total += size
        if count > MAX_FILES or total > MAX_TREE or size > MAX_FILE:
            sys.exit(11)
        path = stream.read(length)
        if len(path) != length or not allowed(path) or executable > 1:
            sys.exit(16)
        data = stream.read(size)
        if len(data) != size:
            sys.exit(13)
        directory, name = parent(path, create=True)
        try:
            flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
            fd = os.open(name, flags, 0o755 if executable else 0o644, dir_fd=directory)
            with os.fdopen(fd, "wb") as dest:
                dest.write(data)
        finally:
            os.close(directory)
    if not count:
        sys.exit(15)


def publish(source):
    # Publish only a complete tree. Never merge a repeat import into edits.
    staging = os.path.abspath(tempfile.mkdtemp(dir="."))
    try:
        os.chdir(staging)
        with gzip.GzipFile(fileobj=source) as stream:
            unpack(stream)
        git("init", "-q", "--template=")
        os.makedirs(".git/info", exist_ok=True)
        with open(".git/info/attributes", "x") as attributes:
            attributes.write("* -text -ident -filter -working-tree-encoding\n")
        git("add", "-f", "--", ".")
        git("-c", "user.name=Sheprd", "-c", "user.email=sandbox@localhost",
            "commit", "-qm", "Imported workspace")
        git("update-ref", BASE, "HEAD")
        os.chdir("..")
        if os.path.lexists("workspace"):
            sys.exit(17)
        os.rename(staging, "workspace")
        staging = None
    finally:
        if staging:
            shutil.rmtree(staging)


def receive(token, offset, last, *chunks):
    if not re.fullmatch("[0-9a-f]{32}", token):
        sys.exit(16)
    # The guest mounts /tmp as a fresh tmpfs on each boot. An interrupted
    # upload cannot accumulate stale archives on the persistent disk.
    path = "tmp/.sheprd-import-" + token
    flags = os.O_RDWR | os.O_NOFOLLOW | os.O_NONBLOCK
    if not offset:
        if os.path.lexists("workspace"):
            sys.exit(17)
        flags |= os.O_CREAT | os.O_EXCL
    with os.fdopen(os.open(path, flags, 0o600), "r+b") as source:
        info = os.fstat(source.fileno())
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_size != offset:
            sys.exit(13)
        source.seek(offset)
        for chunk in chunks:
            source.write(base64.b64decode(chunk, validate=True))
        if last:
            os.unlink(path)
            source.seek(0)
            publish(source)


def review():
    if not os.path.isdir("workspace") or os.path.islink("workspace"):
        sys.exit(18)
    os.chdir("workspace")
    if not os.path.isdir(".git") or os.path.islink(".git"):
        sys.exit(18)
    # Include additions only once tracked, and compare the final worktree
    # (including commits and unstaged edits) with the original import.
    for _, item in tracked():
        if item is None:
            sys.exit(16)
    patch = git("diff", "--no-ext-diff", "--no-textconv", "--no-color",
                "--no-renames", "--ignore-submodules=all", BASE, "--", limit=MAX_PATCH)
    sys.stdout.buffer.write(base64.b64encode(patch))


if __name__ == "__main__":
    operation, *args = sys.argv[1:]
    if operation == "pack":
        # The host packer supplies an absolute path. The guest uses Ubuntu Git.
        GIT, = args
        if not os.path.isabs(GIT):
            sys.exit(12)
        pack()
    elif operation == "receive":
        receive(args[0], int(args[1]), args[2] == "last", *args[3:])
    elif operation == "diff":
        review()
    else:
        sys.exit(16)
