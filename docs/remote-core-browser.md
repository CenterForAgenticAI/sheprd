# Remote core browser bridge

Remote Herdr 2 browser requests reuse the authenticated core connection already
owned by the desktop. No remote browser server or desktop control socket is
installed. The managed POSIX shim works in SSH, cloud, and WSL core terminals.
Its terminal must be in a driving desktop tab; observer tabs cannot originate
requests. The desktop must stay open and connected.

## Contract and ownership

`core_terminals/requests.rs` discovers fresh request labels and retains the
existing first-snapshot and unshown-terminal fences. The desktop derives the
scope, workspace, and terminal from the connected backend and driving tab. It
ignores a pane claimed by the request. `chat::core_pane::key_on` qualifies the
origin with the host, so `t3` on two machines is never one recipient.
Shared review/note delivery and the desktop control feedback lookup use the
same exact driving-pane lookup for remote core keys, independently of the
selected Herdr 1 session. An unheld remote key cannot fall back to that session
or alias a local `core:t3`. The remote shim continues to use its authenticated
terminal-label route, rather than creating a local caller.

The existing `herdr-gpui-ID` header accepts `open`, `open-background`, and
`reload`. URLs remain split into up to twelve `_N` labels. Reload only targets
pages opened by the same host-qualified origin in that scope. Opening a page
still reports that it was *requested*, not acknowledged as displayed.

Feedback adds `feedback-N` (0–600 seconds) to that header. The remote shim
generates a random 12-hex-digit ID. `remote_browser/feedback.rs` owns at most
eight pending callers and one per recipient. The response label is
`sheprd-reply-ID`, containing JSON `{"notes": STRING_OR_NULL}` within the
existing 240 KiB notes budget. The caller polls only its own terminal with
`herdr-core get --json`, with bounded subprocess deadlines and a 1 MiB read
limit, prints and flushes the reply, then replaces its request value with `ack`.
The desktop removes both labels after acknowledgement. The caller exits 4 for
an empty response, 1 on transport failure, and 130 on interruption.

Cancellation removes the caller's request and response. A disconnected core,
closed owner window, failed reply write, or missing acknowledgement restores
offered notes ahead of newer notes. A reply waits 30 seconds for acknowledgement.
An acknowledgement lost after printing may cause duplicate delivery on retry;
the protocol prefers a duplicate to silently dropping notes. Notes remain
in-memory like the local feedback queue, not durable across app termination.
Requests refused by the pending-call bound expire in the caller without taking
notes. Neither first-connection labels nor requests from unshown terminals are
replayed later.

Other remote CLI domains must use a separate typed namespace and dispatcher.
Browser labels grant no worktree authority. A work request must independently
validate its operations and preserve the app's confirmation requirements.

## Scope and remaining validation

- Supported: remote open of addresses and files, background open, reload,
  and annotation feedback, including bounded wait and returned notes, without
  Herdr 1.
- Annotation screenshots use the file-images host transfer adapter (#1288).
  The batch is limited to 16 MiB before saving/uploading; the original caller,
  backend connection, host configuration and page are revalidated before
  delivering quoted remote paths. Unaccepted copies are removed using the
  original host and unmodified returned paths. WSL maps private local artifacts,
  which remain in the existing age-cleaned annotation directory. Failed
  transfers return textual notes with a native warning, never local file paths.
  SSH/cloud image uploads currently require a Linux/macOS desktop client;
  Windows supports the WSL path and reports unsupported SSH/cloud transfers.
- SSH loopback pages use the existing SSH forward; WSL uses localhost
  integration. Cloud endpoints without an SSH forward require reachable URLs.
- Files: `browser open FILE` sends the file's absolute path (links resolved,
  `%` and spaces escaped) as the address. The window opens a `host_file` tab
  whose page and sibling files load through the preview scheme, each fetched
  on demand by a small script over the endpoint's own connection
  (`teleport::Host::stream`: the shared SSH channel, the cloud connector, or
  `wsl.exe`). The host confines reads to the page's folder: it resolves the
  folder and each file's folder with `cd -P`, refuses a folder that is `/`
  or holds the home directory, a file whose folder resolves outside, a
  symbolic link, and anything but a readable regular file, then opens the
  file once and reads from that handle only after checking, by inode, that
  it is the file the name holds and not a link swapped in meanwhile. Names
  with `..`, hidden components, or control characters never leave the
  window. A file is at most 16 MiB and one load of a page at most 128 MiB:
  each fetch reserves its share before it starts and gives back what it did
  not use. A reload, or a committed top-level navigation (wry's page-load
  start), begins a new budget; each request spends the budget of the load it
  was made under, so what the previous load left queued never spends the new
  one's, and requests from older loads are dropped. Four fetches run at once, 64 more may wait, and the rest are
  answered 503. Responses carry `no-store`, so `browser reload` refetches,
  and web origins are refused as for local pages. SSH and cloud hosts need a
  Linux or macOS desktop; a Windows desktop fetches from WSL only.
- Beside placement, arbitrary local control commands, and selecting another
  caller/window are refused by the shim.

## Where the person is

A page an agent asks for opens in the window the person used last among
those showing its terminal (`remote_browser::presence`).

- A window showing another host's Herdr 2 terminals labels the terminals of
  the workspace it shows with `sheprd-viewer-ID` (its random ID) set to the
  Unix time, when the person pressed a key or clicked in it, at most every
  15 seconds and only while it is the active window; at most 16 terminals.
- A shim request names no window. Each window showing the terminal opens it
  only when its own label is the freshest of those under ten minutes old (the
  smallest name settles a tie); with none that fresh, every window opens it,
  as before. A window that loses leaves the labels for the winner and looks
  again each tick; if the request is still there ten seconds later, the
  winner may have closed or disconnected, so it opens the page itself.
- The full `sheprd` on a computer whose own core runs the caller's terminal
  (the person drives this computer's Herdr 2 from another one) compares,
  by its own clock, when it saw another window's label change with when the
  person last used one of its windows showing the terminal. When the other
  window was used later, or no window here shows the terminal and one
  elsewhere has labelled it, `browser open` writes the request as the shim
  would (a file as its absolute path) on a worker and replies
  `opened_in: elsewhere`; `browser reload` reloads here and also labels a
  reload when any window elsewhere labelled the terminal. A forwarded request
  no window takes is removed after two minutes. `--window ID` keeps the page
  in that window.
- Label values are only compared between windows electing among themselves;
  the forwarding decision never compares clocks of two computers. Input
  inside a page (a web view) does not count as using the window.
- `scripts/tests/test_remote_browser_feedback.py` exercises the actual shim
  against a deterministic core CLI peer: multiline Unicode notes, exact ack,
  empty replies, cancellation/disconnect cleanup, and invalid wait bounds.
- Rust state-machine tests cover host isolation, wait expiry, acknowledgement,
  failed writers, cancellation, and restoring notes before newer batches.
  Request tests cover restart/unshown fences and exact driving-pane lookup.
- Native SSH/cloud/WSL UI checks and default/all-feature/platform builds remain
  CI/manual checks until their results are recorded in the PR. No native desktop
  interaction was performed for this foundation change.
