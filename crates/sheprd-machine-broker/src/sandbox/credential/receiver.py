"""Run by the broker's guest exec, with public arguments only."""

import os
import resource
import socket
import sys


def receive():
    # Discard output before any sensitive bytes enter this process. The guest
    # agent keeps both streams, including tracebacks, even for failed commands.
    null = os.open("/dev/null", os.O_WRONLY)
    os.dup2(null, 1)
    os.dup2(null, 2)
    os.close(null)
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))

    port, tag, *command = sys.argv[1:]
    if not command or not command[0].startswith("/"):
        os._exit(125)
    reader, writer = os.pipe()
    with socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM) as stream:
        stream.settimeout(8)
        stream.connect((socket.VMADDR_CID_HOST, int(port)))
        stream.sendall(tag.encode("ascii"))
        # Exactly one length-prefixed frame. Never run on a partial write.
        with stream.makefile("rb", buffering=0) as source:
            size = int.from_bytes(read_exact(source, 2), "big")
            if not 1 <= size <= 4096:
                os._exit(125)
            data = read_exact(source, size)
            if os.write(writer, data) != size:
                os._exit(125)
            os.close(writer)
            os.dup2(reader, 0)
            os.close(reader)
            stream.sendall(b"OK")
            if read_exact(source, 2) != b"GO":
                os._exit(125)
    os.execv(command[0], command)


def read_exact(source, size):
    buf = bytearray(size)
    view = memoryview(buf)
    while view:
        n = source.readinto(view)
        if not n:
            os._exit(125)
        view = view[n:]
    return buf


try:
    receive()
except Exception:
    os._exit(125)
