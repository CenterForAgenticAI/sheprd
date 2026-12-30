# Give one sandbox command a scoped token

Use a **trusted local Linux Firecracker sandbox** and an executable that reads
one token from stdin. The broker claims the named sandbox, starts it if needed,
and releases the lease after the command. The sandbox stays running. This
command leaves the sandbox's network policy unchanged.

```text
sheprd-machine-broker sandbox credential NAME --scoped-stdin --ttl SECONDS [--socket PATH] -- /absolute/command [ARG...]
```

For a smoke test, replace `box` with the name of a clean sandbox. This example
generates a dummy value and checks that the guest can read it. Neither side
needs a real credential.

```sh
python3 -c 'print("x" * 16)' |
  sheprd-machine-broker sandbox credential box --scoped-stdin --ttl 30 -- \
    /usr/bin/python3 -ISB -c 'import sys; sys.exit(len(sys.stdin.buffer.read()) != 16)'
```

For actual use, pipe the output of a trusted short-lived token issuer directly
into the broker. Close the pipe after one token. Do not use shell tracing, a
temporary file, a command-line value, an environment variable or a host key.
The CLI accepts only a pipe on stdin, with 1 to 4096 printable non-space ASCII
bytes and an optional trailing LF. The guest gets the bytes without the LF,
then EOF. The executable and all arguments after `--` are public. The guest
executes that path directly without shell expansion.

**The issuer controls scope and expiry.** By passing `--scoped-stdin`, you
confirm that the token is limited to the intended operation and resource, and
expires at the issuer within the requested lifetime. Use a single-use token
when available. Sheprd cannot verify, narrow or revoke opaque tokens and does
not fetch credentials from the host or vault.

- `--ttl` accepts 1–300 seconds. The CLI counts startup against the budget,
  refuses late delivery, and requests the remaining time as the guest exec
  timeout. The receiver handshake and stdin read share a five-second limit.
  Broker I/O, scheduling delays and termination grace can extend elapsed time.
- The command's stdout and stderr go to `/dev/null` in the guest before
  delivery. The CLI reports progress on stderr and returns the command's
  exit code. A signal or timeout normally gives 124, receiver failure can give
  125, and CLI failures give 1. A failed exchange can have executed the
  command. Check the issuer before retrying.
- Use the same local machine store and runtime directory as the selected
  broker. Desktop VMs, remote hosts, other host platforms and guests without
  Python 3 and working vsock are unsupported. There is no fallback transport.

## Delivery and trust boundaries

Only a fixed Python receiver, public rendezvous information and the requested
command enter the broker exec request. The CLI accepts one connection on a
random Firecracker vsock port in the VM's private runtime directory, verifies
the local peer user and matches the receiver's tag. It checks the active
driver lease before sending the token and again before authorizing exec. The
tag correlates the two connections and is visible to the guest. The host
disables CLI core dumps, locks the input buffer in memory and wipes it on
drop. Delivery fails if that memory cannot be locked. The receiver disables
core files and passes the token through an anonymous pipe. The broker audit
records ordinary lease and exec operations without a credential payload.

Trust the host account, broker, guest image, **all processes in the guest**
and the command. A privileged guest process can observe or copy the token.
The command can retain it, pass it to children, write it to disk or disclose
it over an allowed network. VM memory, snapshots and host diagnostics outside
the CLI can also expose data. Use a fresh sandbox for sensitive work and
discard it afterwards. Lease checks and writes are separate operations.
Preemption, disconnect or timeout cannot recall bytes already delivered or
guarantee termination of descendants. The issuer's access limits and expiry
remain essential.
