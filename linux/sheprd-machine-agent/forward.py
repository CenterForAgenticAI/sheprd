"""One sandbox preview. The first host vsock owns every subsequent stream."""

import os
import secrets
import select
import socket
import sys
import threading
import time


MAX_STREAMS = 16
CHUNK = 32 * 1024
IDLE_SECONDS = 120
HEARTBEAT_TIMEOUT = 5
HOST_CID = 2


def relay(left, right):
    """Backpressure in both directions, preserving a TCP write half-close."""
    peers = {left: right, right: left}
    pending = {left: b"", right: b""}
    reading = set(peers)
    for stream in peers:
        stream.setblocking(False)
    while reading or any(pending.values()):
        readers = [s for s in reading if not pending[peers[s]]]
        writers = [s for s in peers if pending[s]]
        readable, writable, _ = select.select(readers, writers, [], IDLE_SECONDS)
        if not readable and not writable:
            return
        for stream in readable:
            data = stream.recv(CHUNK)
            if data:
                pending[peers[stream]] = data
            else:
                reading.remove(stream)
                peers[stream].shutdown(socket.SHUT_WR)
        for stream in writable:
            data = pending[stream]
            sent = stream.send(data)
            if not sent:
                return
            pending[stream] = data[sent:]


def forward(stream, port, cookie, slots):
    try:
        with stream:
            stream.settimeout(2)
            stream.sendall(cookie)
            if stream.recv(1) != b"+":
                return
            with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as app:
                app.settimeout(2)
                app.connect(("127.0.0.1", port))
                relay(stream, app)
    except OSError:
        pass  # The app or browser went away. Other streams are independent.
    finally:
        slots.release()


def accept_host(listener):
    stream, peer = listener.accept()
    if peer[0] == HOST_CID:
        return stream
    stream.close()
    return None


def serve(listener, port, cookie):
    listener.settimeout(HEARTBEAT_TIMEOUT)
    control = accept_host(listener)
    if control is None:
        return
    with control:
        control.settimeout(2)
        control.sendall(cookie)
        slots = threading.BoundedSemaphore(MAX_STREAMS)
        deadline = time.monotonic() + HEARTBEAT_TIMEOUT
        while (remaining := deadline - time.monotonic()) > 0:
            ready, _, _ = select.select([control, listener], [], [], remaining)
            if control in ready:
                if control.recv(1) != b".":
                    return
                control.sendall(b".")
                deadline = time.monotonic() + HEARTBEAT_TIMEOUT
            if listener in ready:
                stream = accept_host(listener)
                if stream is None:
                    continue
                if not slots.acquire(blocking=False):
                    stream.close()
                    continue
                threading.Thread(
                    target=forward, args=(stream, port, cookie, slots), daemon=True
                ).start()


def main(port, vsock_port):
    if not (1 <= port <= 65535 and 65536 <= vsock_port < 2**31):
        raise ValueError("invalid port")
    cookie = secrets.token_hex(16).encode("ascii")
    with socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM) as listener:
        listener.bind((socket.VMADDR_CID_ANY, vsock_port))
        listener.listen(MAX_STREAMS)
        if os.fork():
            # Only the agent gets the cookie. The host verifies it on each
            # stream before sending any bytes from the browser.
            print(cookie.decode("ascii"), flush=True)
            return
        try:
            os.setsid()
            with open(os.devnull, "r+b") as null:
                for fd in (0, 1, 2):
                    os.dup2(null.fileno(), fd)
            serve(listener, port, cookie)
        finally:
            # Closing the control stream must close even blocked app sockets.
            os._exit(0)


if __name__ == "__main__":
    main(int(sys.argv[1]), int(sys.argv[2]))
