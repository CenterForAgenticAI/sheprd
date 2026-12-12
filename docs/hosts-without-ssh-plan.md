# Plan: Hosts without SSH

A computer added over Bluetooth, or shared through the fleet, is reached
today only through its SSH server: the relay tunnel ends in the host's
`sheprd-remote-control` daemon, which splices a desktop's session to
`127.0.0.1:22` (`crate::ssh_access`, `relay/serve.rs`). When the host's
SSH server is off (Remote Login turned off by hand, or every day by a
management policy), the other computer sees "the host is unreachable" and
can do nothing there.

Phones never use SSH. They reach the same daemon through the same relays and
use its HTTPS API: chats, terminal tabs, workspaces, changes, uploads,
search, usage, and the live socket (`docs/remote-control-plan.md`,
`docs/ios-app-plan.md`). This plan grows that API in two steps:

1. Add to the API what desktops still do over SSH, as typed operations a
   phone can use too.
2. Let a desktop use the API as its fallback when SSH does not answer.

SSH stays the way desktops reach a host, for desktops paired before this
and for new ones. Nothing changes for a desktop that reaches SSH. The API is
only the way in when SSH is not available, and the desktop goes back to SSH
as soon as SSH answers again.

Read `AGENTS.md` first; its rules apply throughout.

## Policy first

A management policy that turns SSH off every day is a security control.
Terminals over the API give the same access to the computer that SSH did, so
this mode must not be a quiet way around such a policy:

- It is off until the person at the host turns it on (Settings > Remote
  control > **Let paired computers in without SSH**), and the setting says
  plainly that it gives terminal access like SSH does.
- The host's status bar shows when another computer is connected this way,
  and Settings lists which ones, each with Revoke.
- The API never runs arbitrary shell scripts for a client (see
  [Typed operations, not a shell](#typed-operations-not-a-shell)).
- The docs tell users to check their organization's policy before turning
  it on.

## What exists

| Piece | Where | State |
| --- | --- | --- |
| Relay tunnel to the host's daemon, both sides proven, identity pinned | `sheprd-tunnel`, `relay/serve.rs` | Built |
| Purpose byte at the start of a fleet session (`1` SSH, `2` removal, `3` sync, `4` follow) | `sheprd-relay-agent/src/removal.rs`, `relay/serve.rs` | Built |
| Desktops paired over Bluetooth as devices of the daemon (`devices.json`, `ssh` set) | `desktop/claim.rs`, `auth` | Built; the API device key sent with the claim is thrown away (`claim::body`) |
| Phone sign-in: P-256 device key signs a challenge, short bearer tokens | `auth`, `/api/session` | Built |
| Live WebSocket following views | `native::live`, `/api/v2/live` | Built |
| Herdr 2 terminals for phones: screen reads, keys, paste | `hub::core`, `/api/term/*` | Built; screens are polled text, not the core's byte stream |
| Chats for phones: transcripts, prompts, answers | `hub::chat`, `/api/v2/chat/*` | Built |
| Changes, one file's diff, checks (read-only) | `native::changes` | Built |
| A desktop browser tab's loopback page, proxied | `native::browser_page` | Built, limited to the tabs Sheprd sent |

## What desktops still do over SSH

Taken from a scan of `ScriptHost::Ssh`, `ssh::command`, and the SSH bridges;
step 0 of phase 1 confirms the list before work starts.

| Desktop feature | Over SSH today | Phone API today |
| --- | --- | --- |
| Herdr 2 terminals | `core_bridge::ssh`: `herdr-core connect` on stdio | Screen reads and keys only |
| Herdr 1 terminals | Herdr 1 bridge on stdio | Herdr's API socket (pane reads) |
| Chats | `sheprd-acp` attach over the shared SSH master | Transcript API |
| Changes, diff, review, commit, push, checkpoints | `sheprd-vcs` scripts | Changes and diff, read-only |
| Files: open a host file, upload a pasted or dropped file | `browser::host_file`, `upload::deliver` | Uploads (pictures and terminal drops) |
| Listening ports, port forwards | `listening_ports` scans, `ssh -N -L` (`port_forward`) | Loopback pages of known browser tabs |
| Processes | `processes.rs` | None |
| Settings kept in step: favorites, read state, device tags, text shortcuts, Herdr settings | `*/sync.rs` scripts | Favorites, read, tags |
| Agents installed, chat brief and convert | `chat/harnesses.rs`, `chat/brief`, `chat/convert` | `/api/v2/agents`, convert |
| Installing herdr-core, updating Sheprd | `core_install`, `remote_update` | `/api/v2/update` |
| Library, traces replication | `library/service.rs`, `traces/replication.rs` | Library |
| Displays | `display/discovery.rs` | Displays |
| Automations, worktree scripts, link handlers | scripts | None |
| Teleport, tmux backend, orchestrator readers | scripts | None |

## Typed operations, not a shell

The API adds operations, never a "run this script" endpoint. A script endpoint
would be SSH without SSH's audit trail, and a phone has no use for it. Each
operation:

- is a route or a live-socket message with typed, bounded inputs and outputs,
  checked against what the host already lists (a workspace, a checkout, a
  known port), the way `native::browser_page` serves only known tabs;
- runs its blocking work off the async runtime, with deadlines and output
  caps matching the script it replaces (`ScriptLimits`);
- sits behind the device's sign-in, the `Origin` check, and the rate limits
  phones already have;
- is listed in a new `GET /api/v2/capabilities`, so a client of another
  version learns what this host can do and hides the rest.

The implementations reuse the code the scripts call where it can run on the
host itself: `sheprd-vcs` for Git, the port scanner, the settings readers.
The host's daemon then runs the same Rust the desktop ran remotely.

## Phase 1: SSH features in the API, for phones too

Each step ships alone, with a phone screen where it is useful.

0. **Inventory.** Confirm the table above by auditing every SSH caller. Give
   each a target: an operation, a stream (phase 2), or "needs SSH" with the
   reason. Write it into this file.
1. **Changes, writes.** Commit, push, discard a file, checkpoints, through
   `sheprd-vcs` on the host. The phone gets Commit and Push on its changes
   screen.
2. **Files.** List a folder under a workspace, read a file (bounded, text or
   image), and upload any file into a workspace, beside the existing picture
   uploads. The phone can browse and preview a checkout.
3. **Ports.** List each workspace's listening ports (the scanner the
   desktop runs remotely), and proxy HTTP to any of them, generalizing
   `browser_page` from known tabs to listed ports. The phone opens a dev
   server.
4. **Processes and settings.** Processes per workspace. Text shortcuts and
   Herdr settings join favorites, read, and tags.
5. **Agents and setup.** Install the pinned herdr-core (`core_install`
   locally), and chat brief where it is missing.

Automations, worktree scripts, link handlers, Teleport, tmux, and the
orchestrator readers stay SSH-only in this phase. Phase 2 hides them on a
host reached without SSH.

## Phase 2: desktops over the API

### Getting in

- **Keep the device key.** `desktop-pair` keeps the P-256 key it sends with
  the claim (beside `keys.bin`) instead of discarding it. The host already
  stores that key's public half (`claim::body`), so nothing changes there.
  A desktop paired before this holds no private half for the key the host
  stored. It keeps using SSH as it does today and is never asked to pair
  again. On a later SSH connection it quietly registers a fresh key through
  a new route that it calls over that SSH session. The SSH session proves
  which device is calling. From then on its fallback is ready for the day
  SSH goes off. A desktop that never connects over SSH after this ships has
  no fallback until it is paired again. Settings says so for that host.
- **Choose the API in the tunnel.** Today the daemon reads nothing from a
  Bluetooth-paired desktop's session. It dials `127.0.0.1:22` at once
  (`relay/serve.rs`, `desktop`), so with sshd off the dial fails before any
  byte from the desktop is read. Only `fleet_session` reads a first byte.
  The plain desktop path changes to read the first byte too, before it dials
  anything:
  - `5` (API), a new purpose byte, asks for TLS and the API instead of
    `127.0.0.1:22`.
  - Any other byte is SSH: the daemon dials sshd and replays the byte, as
    `fleet_session` does today.

  An SSH client's first byte is `S` (from `SSH-2.0-`), so old desktops keep
  working. This relies on the client speaking first. OpenSSH does, and the
  fleet path already relies on it. The read has a deadline, so a session
  that sends nothing ends rather than holding a task. A fleet member sends
  `5` with the fleet proof, as it does for SSH.
- The daemon admits it only for a device the host allowed in without SSH,
  then serves the API to it as it does a phone (`relay/serve.rs` already
  does this for phones), signed in with the desktop's device key.
- **Check the host's certificate.** Pairing already gives `desktop-pair` the
  SHA-256 of the host's certificate authority, and the claim trusts only
  that authority (`claim::tls_config`). Today the desktop uses that
  fingerprint once and drops it. It now keeps the fingerprint with the
  device key, and its API sessions trust only that authority, through the
  same verifier, inside the tunnel. They never trust the system roots or the
  first certificate they see. A desktop paired before this gets the
  fingerprint when it replaces its key.

### Streams

A desktop needs streams, not screens, so three bounded byte streams join the
API, each a WebSocket on the tunnel's TLS connection. Each is the protocol
the desktop already speaks over SSH stdio:

| Stream | Daemon side | Desktop side |
| --- | --- | --- |
| Herdr 2 | the core's socket (`--core-socket`), as `herdr-core connect` bridges it | the core connection, over the WebSocket (see below) |
| Chats | `sheprd-acp` attach endpoints, multiplexed (`sheprd-chat-protocol`) | the chat link's multiplexer |
| Herdr 1 | `herdr-client.sock`, as the Herdr 1 bridge does | the client worker's stream |

The desktop's clients do not take an arbitrary stream today. `Core::bridged`
takes a `sheprd_client::Bridge`, which is an `ssh` or `wsl.exe` child
(`sheprd-client/src/ssh.rs`). The generic `Core::over` is `pub(crate)`, and
`Core::over_stream` takes a `sheprd_client::Stream`: a Unix socket, or a
named pipe on Windows. All of them block, while the WebSocket is async.

Each stream therefore gets one adapter in `sheprd-client`. The adapter opens
a socket pair and runs a pump task that copies between the WebSocket and one
end of the pair. It hands the other end to the existing constructor
(`over_stream` for Herdr 2). The pump task applies the same write timeout as
a bridge and ends the pair when the WebSocket closes. The chat link and the
Herdr 1 client worker get the same adapter. Step 0 confirms which
constructor each one takes. A public constructor over a new stream type
would be the alternative, but it would widen three crates' APIs for one
transport.

The daemon checks each stream's target as the bridges do (the core's own
socket, a chat endpoint Herdr lists, the client socket), never a path a
client names. Flow control stays the protocol's own; the daemon caps buffers
per stream and streams per device.

### Choosing the way in

Each saved host gets an ordered list of ways in:

1. SSH on the host's address, when it has one.
2. SSH through the relays (today's `r-ID.sheprd.invalid`).
3. The API through the relays, when the host allows it.

A host is tried in that order. SSH always comes first, and the API is used
only when neither SSH way answers. A desktop on the API keeps trying SSH in
the background, on each new connection and every few minutes while it
stays connected. When SSH answers, new sessions go back to SSH; open
terminals and chats stay where they are until they reconnect. A relayed SSH
session the daemon refuses because sshd is off (the
`SshServer` error added in #2208) can tell the desktop so with a one-line
notice before it closes. The daemon writes that line before any SSH banner
could arrive. Sheprd's relay connector reads it, because it sits between the
tunnel and `ssh`; `ssh` itself ignores lines that come before the banner and
would never show it. The connector records that SSH is off on that host and
ends the session. The desktop then uses the API at once instead of
waiting out SSH's timeout. It still retries SSH in the background as above.

The features that call `ScriptHost::Ssh` go through one host-operations seam
in `sheprd-client`: SSH scripts, or the typed operations of phase 1. A
feature with no operation shows that it needs SSH on this host, never a
generic failure. The sidebar names how the host is reached (`via relay
(sfo3), no SSH`).

## Tests

- Integration tests on a loopback relay, as `desktop/tests/flow.rs` does:
  - a desktop allowed in without SSH reaches the API and the three streams
    with no SSH server;
  - one not allowed gets nothing;
  - a revoked one loses its streams at once;
  - a plain Bluetooth-paired desktop still reaches SSH with no purpose byte,
    and one that sends `5` reaches the API with sshd stopped;
  - a session that sends nothing ends at the first-byte deadline;
  - an API session whose host shows another authority's certificate fails.
- The stream adapters: the pump task closes the socket pair when the
  WebSocket ends, and the reverse, and keeps a stalled peer within the write
  timeout.
- The relay connector reads the "SSH is off" notice and records it, and
  `ssh` never sees it.
- Each phase 1 operation: bounds, refused targets (a path outside the
  workspace, an unlisted port), and that its result matches the script it
  replaces on the same checkout.
- The desktop's ladder: SSH off on the fixture host falls back to the API,
  and SSH coming back is preferred again on the next connection. A desktop
  that reaches SSH never opens an API session.
- Upgrading: a desktop paired before this keeps working over SSH unchanged,
  registers its key over SSH on its next connection, and then falls back to
  the API once SSH is turned off.

## Open questions

- Port forwarding beyond HTTP (a database port) needs a TCP stream. Is that
  in scope, given that it is the most SSH-like part?
- Should "Let paired computers in without SSH" be one switch, or chosen per
  device at approval time?
- Teleport moves Git bundles and starts processes on the host. Does it get
  operations, or stay SSH-only?
- Windows hosts have no SSH by default. Is this the way desktops reach them
  at all?
