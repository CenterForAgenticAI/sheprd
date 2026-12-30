"""Sandbox-only HTTP proxy transport. All authorization lives on the host."""

import select
import socket
import threading
import time

HOST_CID = 2
PROXY_PORT = 7471
SLOTS = 16
SESSION_SECONDS = 600
IDLE_SECONDS = 30
MAX_BYTES = 1 << 30


def _relay(client: socket.socket, host: socket.socket) -> None:
    deadline = time.monotonic() + SESSION_SECONDS
    left = MAX_BYTES
    readers = [client, host]
    while readers and left and (remaining := deadline - time.monotonic()) > 0:
        ready, _, _ = select.select(readers, [], [], min(IDLE_SECONDS, remaining))
        if not ready:
            return
        for src in ready:
            dst = host if src is client else client
            chunk = src.recv(min(32768, left))
            if not chunk:
                readers.remove(src)
                dst.shutdown(socket.SHUT_WR)
                continue
            dst.settimeout(min(IDLE_SECONDS, max(0.0, deadline - time.monotonic())))
            dst.sendall(chunk)
            left -= len(chunk)
            if not left:
                return


def _forward(client: socket.socket, slots: threading.BoundedSemaphore) -> None:
    try:
        with client, socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM) as host:
            client.settimeout(IDLE_SECONDS)
            host.settimeout(5)
            host.connect((HOST_CID, PROXY_PORT))
            host.settimeout(IDLE_SECONDS)
            _relay(client, host)
    except OSError:
        # No host listener while offline. Never attempt direct TCP as a fallback.
        pass
    finally:
        slots.release()


def _listen(listener: socket.socket) -> None:
    slots = threading.BoundedSemaphore(SLOTS)
    with listener:
        while True:
            try:
                client, _ = listener.accept()
            except OSError:
                return
            if not slots.acquire(blocking=False):
                client.close()
                continue
            try:
                threading.Thread(target=_forward, args=(client, slots), daemon=True).start()
            except RuntimeError:
                client.close()
                slots.release()


def start() -> dict[str, str]:
    """Reserve a private guest loopback port before advertising it to exec."""
    listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        listener.bind(("127.0.0.1", 0))
        listener.listen(SLOTS)
        proxy = f"http://127.0.0.1:{listener.getsockname()[1]}"
        threading.Thread(target=_listen, args=(listener,), daemon=True).start()
    except (OSError, RuntimeError):
        listener.close()
        raise
    bypass = "localhost,127.0.0.1,::1"
    return {
        "http_proxy": proxy,
        "https_proxy": proxy,
        "HTTP_PROXY": proxy,
        "HTTPS_PROXY": proxy,
        "no_proxy": bypass,
        "NO_PROXY": bypass,
    }
