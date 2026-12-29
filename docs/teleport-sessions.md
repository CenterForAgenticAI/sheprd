# Teleport session continuity audit

This is an implementation acceptance record, not a claim that every agent
resumes across hosts. A handoff starts a new conversation; it is not session
continuity.

## Backend combinations

`sheprd-remote/src/teleport/job/plan.rs` selects the destination generation
independently of how the source session was discovered. `sessions.rs` carries
the native session storage; `job.rs` launches into either generation.

| Source → destination | Session identity today | Acceptance still required |
| --- | --- | --- |
| H1 → H1 | H1 integration reference, matched to the detected agent | Live transfer and return trip |
| H1 → H2 | Same H1 reference and transfer implementation | Live transfer and crash recovery |
| H2 → H1 | Shared owning-host reporters; native Claude fallback | Live transfer and return trip |
| H2 → H2 | Same source discovery as H2 → H1 | Live transfer and crash recovery |

Before a move and again immediately before retirement, resumable sessions of
both generations are re-read. Session reference (including provenance), retained
flags, and working directory must match the review. These are fresh checks,
not an atomic ownership guarantee: another client can change the process or
conversation between checking and stopping it.

The rest of the source is checked at the same points:

- A pane reviewed as an idle shell must still be one, in Herdr 1, Herdr 2 and
  tmux. A Herdr 1 workspace must hold exactly the panes reviewed, since its
  tabs are closed whole. The app leaves open a tab it did not know moved.
- Before commit and before retirement, the checkout's branch, commit, index and
  files, untracked ones included, must be what the bundle carried. Contents are
  compared, not times. The notes the move itself asked agents for are left out.
- Before commit a difference refuses the move. After it the source stays open
  with a warning.
- A pane whose program the host does not report refuses the review, in the
  dialog too: it is never taken for an idle shell.

Not covered: another program started in a pane that ran a command at the review,
jobs in the background of an idle shell, and changes to ignored files.

Discovery consumes `sheprd-client::herdr::sessions::Binding` from
the owning host's `sheprd-acp session-discover TERMINAL AGENT`, using the same
socket/session environment as Teleport's core commands. The complete binding
(core, terminal, PID, birth token, selection sequence, provenance and config
metadata) is retained in the review and compared again before retirement.
Explicitly absent or cleared selections permit handoff; malformed, stale or
failed reads refuse the move. Missing helpers permit handoff, not guessed
session IDs. Hosts without the helper retain the legacy native Claude probe.
Claude's native record is attributed to Sheprd's own validation,
not impersonated as a Herdr 1 integration event.

This integration depends on [#1285](https://github.com/sheprd-labs/sheprd/pull/1285),
foundation through `08cbcfd6b`. It supplies all seven carried agents' reporters:
Claude/Codex/Copilot/Letta hooks, Pi/Omp extensions, and the OpenCode V2 TUI
plugin, plus native Claude discovery. Installing the helper alone
does not install those reporters. See [session evidence](agent-session-evidence.md).

## Agent coverage

The existing transferable subset is `AgentKind::carries` in
`sheprd-client/src/herdr/agent_kind.rs`:

| Agent | Transfer mechanism | Remaining evidence needed |
| --- | --- | --- |
| Claude | Project transcript and subagent archive | Live round trip; legacy hosts lack config evidence |
| Codex | Exact rollout filename suffix, preserving dated path | Installed SessionStart reporter, live round trip |
| OpenCode | Native export/import | Installed TUI reporter, live round trip and remote TUI topology |
| Pi / Omp | Exact session path or full filename ID suffix | Installed extension, PI_CONFIG_DIR semantics, live round trip |
| Copilot | Whole session-state directory | Installed SessionStart reporter, live round trip |
| Letta | Server-side conversation reference | Installed hook and destination server/account identity |

Duplicate Claude, Codex, Pi, or Omp files for one reference are refused rather
than choosing the first file. Pi/Omp ID lookup is limited to the session tree
and matches the whole ID suffix, not a substring. Transfer rejects references
whose agent, reference kind, or provenance is not accepted for that agent.

A Pi session resumes under the pi-family build the source ran: Pi-Bolt and
pig resume by their own names, detected from the pane's command line even
past a wrapper such as `npx`. The destination must have that build installed;
a session-only move refuses without it. Handoffs and afresh starts run the
same build when installed, else the stock `pi` or a fallback agent takes
over.

Other `AgentKind` variants already lack confirmed cross-host storage support
for H1. Preserving H1's *same-host* resume commands does not establish that
their history is available on a different host. Each requires a documented
storage/export contract before being added to the transferable subset.

## Sheprd chats

A chat's terminal reports no agent session: `sheprd-acp` runs the agent itself.
`teleport/chat.rs` reads the chat at the endpoint in its terminal's `acp` label
(Herdr 2), pane token (Herdr 1), or saved report (tmux). It moves the agent's
session as above, for Claude, Codex, Copilot, OpenCode and Pi, and the thread
with `sheprd-acp chat-export` and `chat-import`. The destination chat must
report the same session and thread, idle, before the source stops. The source
chat is then told that it moved (`sheprd-acp chat-moved`), so a chat that
started it hears that instead of a closing.

- The chat's newest entry is compared after the copy, before commit, and before
  retirement, so a turn that started and ended meanwhile refuses the move.
- A thread coming back replaces the copy left there. Its earlier transcript
  stays as `THREAD.replaced` beside the new one, numbered from the second on.
  The import names the thread it expects and refuses any other.
- The agent's own arguments move whole, with checkout paths rewritten, since
  one left out could be what restricts it. The review shows them, and
  arguments that cannot be read exactly refuse the move.
- The thread is imported before the agent's session is written, so a chat open
  there refuses the move with its files untouched.
- MCP servers given to one chat with `--mcp-server` stay behind: their commands
  and secrets are the source's. The review names them.
- A move refused after the copy ends the chat it started there. The copied
  thread and session stay, like the worktree and other agents' sessions, and
  the next move replaces them.
- Custom agent configuration roots are not discovered for chats: both hosts use
  their shell's environment.
- Sessions of agents the chat used before its current one stay behind.
  Switching back to one starts it with a handoff.

Deterministic tests cover the move, a working chat, a chat that went on during
the copy, an outdated destination and an empty chat. Pending: a live move
between two hosts for each agent, and on Herdr 1 and tmux.

## Automatic moves

`sheprd teleport --to auto --when-idle --yes` runs the same `job::review` and
`job::run` as the dialog. `teleport/auto` in the app decides, queues and
follows the move; `teleport/unattended.rs` stands in for the person who would
read the review.

- The queue is one list for the app, in memory: at most one move per worktree,
  30 minutes each, one under way at a time. Quitting drops it. Every open
  window steps it, so closing one does not stop a move. Without `--when-idle`
  the move ends with the command that waits for it: one that timed out or was
  stopped leaves nothing queued.
- When every agent has been idle for two seconds, the hosts' load is sampled
  and the source's chats are asked directly whether they work or run
  background shells. `decide` then runs on the settings, load and history of
  that moment. The move is recorded in the same UI turn, so another
  decision counts it, and starts only once the record is on disk. A failed
  save is tried again each second for 10 seconds; then the move is given up
  and its record taken back. A move that started keeps counting, also when
  its review refuses it.
- Moves are on by default and no host is allowed: `decide` prefers a host the
  person allowed, and only when none will do answers `Stay::NotAnswered` for the
  best one they have not answered for. `consent.rs` then asks on the move's
  card. The answer goes to every window at once and to `auto_move_allowed_hosts` or
  `auto_move_refused_hosts`, and the decision is made again with the load of
  that moment. Without an answer the worktree stays after 5 minutes. The
  question stays on the card, and later moves do not wait for it again. A
  command that waits for its answer never waits for the person's.
- Small ignored files go along (`Files::small`), within the dialog's limits: 64
  files, 1 MiB each, 8 MiB in all, no ignored folders. The dialog's copy fails
  the move when a chosen file cannot go. Nobody chose these, so one that changes
  while it is read, exists on the destination, or is not ignored there is left
  out, and a host without Python 3 only adds a warning to the card. The card
  counts the files; the chat hears that some went along, not their names.
- `unattended::check` refuses what a person decides: a chat whose agent has
  extra arguments, which only the dialog shows, an agent that would resume from
  a terminal, since a process can hide or change the arguments it shows, a
  handoff, a new chat for one with history, a missing program, a command that
  would start again, a GitHub token to copy, GitHub out of reach, several repositories, a match by
  name only, and taking back a checkout this work left on the destination.
  That last one means automatic work returns to a host it left only through
  the dialog.
- The destination's tabs are handed to a window first, then the chat that
  asked is told, once, with `sheprd-acp chat-tell`. Its command ID makes a
  repeated delivery harmless while the chat remembers it, for its last 256
  commands. The chat shows it as an update from Sheprd, not
  as the person's message. When it cannot be delivered the chat waits and the
  card says so; nothing is sent again.
- The chat on the destination is told to go on only when the source was
  retired, or when its last check passed and stopping its programs then
  failed. When somebody went on there, or the check itself failed, as when the
  host dropped out, it is not told: two agents would work on one branch. The
  card says which it was.
- Whom to tell outlives a quit or a crash. `automatic-moves-untold.json` in the
  state folder, readable by the person alone, holds each move's chat and the
  command ID chosen when it was asked for. The arrival is added to it as part
  of the commit: a move that cannot write it fails and stays. The next start
  tells the chat, under the same ID, and takes no move up again: "stayed,
  because Sheprd quit" for one that had not committed, "moved" for one that
  had. If Sheprd ended before it was noted that the source stopped, the chat is
  not told: somebody may have gone on in any file or chat there since, so the
  card asks the person to choose a copy. A host that is away is tried again,
  less and less often, for a day. A secondary app neither reads nor writes the
  file.
- The chat that cancels its own move is not told that it stays. It is told when
  the person, a shell or another chat of the worktree cancels it.
- A refused or failed move tells the source chat why, once, and is not tried
  again.
- What a host script printed is untrusted. The card shows it to the person; the
  chat and every command reply name only the step that failed, and leave out
  folders, branches and other names a host chose.

Deterministic tests cover the queue, the refusals and the one message, with
stand-ins for the hosts. Pending: a live automatic move between two hosts.

## Host and return paths

- Local, saved SSH and cloud hosts execute discovery and transfer on the
  selected host. A disconnected app-kept destination probes Git directly;
  it does not query a nonexistent H1 inventory.
- Teleport back uses `Destination::Reclaim`, checks repository identity, backs
  up the checkout, and chooses the keeper of the original workspace. Session
  transfer is the same in both directions; it is not a special resume shortcut.
- WSL and custom socket hosts are explicitly rejected by `Host::new`.
  Native Windows Teleport is not implemented. These are not covered by macOS
  fixture tests.
- Evidence's configuration roots under the source home or checkout map to the
  corresponding destination home or checkout. Source reads, destination writes,
  retained path-valued flags, and resume commands use those explicit roots.
  Config files and credentials are not copied: an `OPENCODE_CONFIG` file must
  already exist at its mapped destination. Roots outside those locations and
  `PI_CONFIG_DIR` are refused pending a confirmed mapping. Legacy H1 and
  helper-free native Claude transfer scripts still use the host shell
  environment; foreground-only configuration overrides remain to be handled.

## Commit, rollback and durable arrival

`job::run` now copies idle sessions while their source programs remain alive.
Copy or launch failure does not start a fresh substitute. The destination must
report the exact transferred reference through its own trusted evidence; a
queued line or merely detecting the same agent is insufficient. A bounded wait
refuses unacknowledged resumes.

Before retirement, app-kept destination layouts are written to private,
size-bounded, synced receipts under `teleport-arrivals` beside the app's saved
tabs. Once the receipt is committed, cancellation cannot erase the destination.
Retirement failures leave it running, warn, and do not authorize the UI to close
remaining source tabs or mark the source retired.

The app recovers receipts on a worker and adopts existing destination terminals
idempotently, including partial prior adoption. It never relaunches agents or
retires sources during recovery. Receipts are removed only after the correct
host's tabs are saved and synced. A full workspace/tab list retains the receipt
and running destination for retry, rather than killing it.

Before that commit point, rollback ends only newly owned destination terminals
and H1 tabs. Transferred checkout data and imported session files can remain
for inspection; this is source-preserving failure handling, not rollback of
all destination filesystem writes. A crash after persisting but before source
retirement can leave both copies running; recovery deliberately does not guess
which source process is still owned.

## Remaining limits

- Conditional PID/birth/session-bound core stop is an upstream requirement.
  Fresh checks narrow but cannot eliminate replacement between checking and
  retirement. No external Herdr checkout is changed by this work.
- Session/config stores already in concurrent use on the destination need
  additional collision handling; the receipt is not a filesystem transaction.
- Receipts restore destination tabs, but not a Teleport-back mark that the
  app never saved before a crash. Persisting the source/return relationship
  with an acknowledged retirement phase remains follow-up work.
- Config roots outside home/checkout, PI_CONFIG_DIR semantics, legacy H1 config
  metadata, Letta custom server/account scope, WSL/Windows Teleport, and remote
  OpenCode TUI topology remain explicitly unverified or unsupported.
- Installing and exercising every reporter on both hosts remains required.
  Startup argv, newest transcript selection and fabricated provenance are never
  substitutes for missing evidence.

## Validation

Deterministic tests cover mismatched agent/provenance, changed flags/cwd,
duplicate session files, complete Pi ID matching, cancelled server-backed
references, and daemon-free destination discovery. Existing script fixtures
cover Claude, Codex, Copilot and Pi transfer formats. These fixtures do not
prove a real agent resumed the same conversation.

Pending: live H1/H2 four-way transfers and return trips; multiple concurrent
agents with different roots; source replacement during transfer; cancellation
at every phase; destination restart or app crash before arrival persistence;
SSH/cloud execution; platform CI; native UI checks. Overall parity remains
incomplete until the dependencies and lifecycle gaps above are closed.
