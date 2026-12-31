# Preview a local Firecracker sandbox

On Linux, run a TCP service in a named sandbox, then forward its port in the
foreground. For example, to serve a directory containing only preview files
from an existing sandbox called `box`, run

```sh
sheprd-machine-broker sandbox run box -- sh -c '
  mkdir -p /tmp/preview
  echo "Hello from box" > /tmp/preview/index.html
  python3 -m http.server 8000 --directory /tmp/preview --bind 127.0.0.1 </dev/null >/dev/null 2>&1 &
'
sheprd-machine-broker sandbox forward box 8000
```

Open the printed URL in a browser. The command does not open a window.
The shell redirects the server's output so the guest command finishes
and gives up its driver lease before forwarding starts.

```text
sheprd-machine-broker sandbox forward NAME GUEST_PORT [--local-port PORT] [--socket PATH] [--json]
```

- The OS chooses a free local TCP port by default or when given `--local-port 0`.
  Use `--local-port 9000` for a fixed port. A busy port fails the command.
- Both ends use IPv4 `127.0.0.1`. Only a numeric guest port from 1 to 65535
  is accepted. For HTTPS or other TCP protocols, use the appropriate client
  and scheme with the printed local port. A URL means the forward is ready.
  The app must listen in the guest when a client connects.
- `--socket` selects a local broker. Run the CLI under the same account
  with the same state and runtime directories as that broker.
- `--json` prints one line on stdout when ready, for example
  `{"machine":"box","guest_port":8000,"local_port":9000,"url":"http://127.0.0.1:9000/"}`.
  The command keeps running until stopped or disconnected.

Press **Ctrl-C** to close the listener and active connections and release the
lease. The sandbox and its app keep running. To shut them down afterwards,
run `sheprd-machine-broker sandbox stop box`.

## Access and limits

The command claims the sandbox exclusively, starting it if needed. It refuses
desktop VMs and never takes over a busy machine. It checks the driver lease
before passing a new connection through and at 100 ms intervals while running,
renewing every five seconds. Traffic pauses during checks. Losing the lease,
a failed check, or losing the helper ends the preview. After a hard process
kill the broker lease expires within 15 seconds and the guest helper exits on
control disconnect or five seconds without a heartbeat.

The helper accepts vsock connections from the host only. Each stream goes
directly to the selected guest loopback port. Forwarding grants no outbound
network access, exposes no host files, and records no browser traffic in the
broker audit log. Both ends limit the preview to 16 concurrent connections,
32 KiB of application buffering per direction per connection, and two minutes
of inactivity per stream.

**Any local process that can reach the listener can use the preview.** TCP
forwarding adds no authentication or HTTP filtering. Only preview content
you trust in your browser. Use a separate browser profile to avoid sharing
cookies with other loopback services. Stop the forward when done.
