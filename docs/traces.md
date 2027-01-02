# Traces

Open **Traces** in the activity bar, or run `sheprd ui panel traces`, to
browse Claude Code, Codex, Pi, omp, OpenCode, and Antigravity session history from this computer and
its connected hosts, including histories forwarded by those hosts.
The page shows session totals, messages per UTC day, agent, host, label, and date filters,
and a search over session titles, folders, branches, models, and computer names.
Select a session to read its prompts, replies, thinking, tool calls, and results.

Choose **All hosts**, one computer, or an existing device label such as **work**
or **personal**. The same source selection applies to the session table, totals,
and daily chart, alongside the agent and date filters. Label matching is
case-insensitive. Computers with the same name are distinguished by their stable
IDs, and hosts remain selectable while offline.

The labels are the device tags assigned in Sheprd's device menu; there is no
separate set of Traces labels. The index keeps their latest known values and
replicates updates and clears, so an indirectly learned host retains its labels
too. A route is bound to a host ID by its authenticated replication handshake,
never by comparing host names. Filtered charts are read on a worker, one query
per window at a time, with only the latest selection pending.

The app indexes native JSONL session files on a background thread and follows
changes as agents write. It reads Claude's `~/.claude/projects`, Codex's
`~/.codex/sessions` and `~/.codex/archived_sessions`, Pi's
`~/.pi/agent/sessions`, and omp's `~/.omp/agent/sessions`.
`CLAUDE_CONFIG_DIR` and `CODEX_HOME` replace their default base directories;
Codex's active and archived sessions are both included. `PI_CODING_AGENT_DIR`
overrides Pi/omp's agent directory, and omp also honors `PI_CONFIG_DIR` beneath
the home directory when no direct agent-directory override is set. Relative
direct overrides resolve from the app/helper's working directory; empty values
use defaults. The desktop reads its resolved login environment on the worker.
When Pi and omp share an override directory, it is indexed once using their
shared Pi-compatible format, rather than duplicating its sessions.

OpenCode and Antigravity keep their sessions in databases, which Sheprd opens
read only: `opencode.db` in `~/.local/share/opencode` (or under
`XDG_DATA_HOME`), and `conversation_summaries.db` in
`~/.gemini/antigravity-cli`, with each conversation's transcript beside it.
They are checked every 30 seconds rather than followed, and a session already
indexed is read again once it has been quiet for a minute. Of a very long
session, the newest 64 MB are read. Their tokens count in Traces,
not in [Usage](usage.md).

Use [Chat History](rich-chat.md#resuming-an-earlier-session) to search this
computer's sessions and resume one by its original conversation ID.
Chat History also indexes Sheprd's saved threads for all built-in agents.
It keeps the title, folder, original session ID and up to 64 KiB of recent
visible prompts and replies per chat. These redacted excerpts and the list
of recent closes stay on this computer. Only records from the separate
agent log importers participate in Traces replication.

The index is private to the host's user account. Connected, authenticated hosts
exchange its redacted session records automatically; previously replicated
sessions remain readable when their source is offline. Nothing is published
to a public server.

## Controlling indexing and sharing

Both switches default to true. Choose one of these commands on each computer:

- `sheprd config set traces.enabled false` stops the background indexer and all
  Traces exchanges. Search, Usage's Cost, Tokens and You pages, and session
  resume lose access to the index. Plan limits and machine metrics still work.
- `sheprd config set traces.replicate false` keeps local indexing, search,
  usage and resume. It stops incoming and outgoing exchanges and stops adding
  records to the replication journal.

The same options live under `[traces]` in `config-gpui.local.toml`. The desktop
reloads changes automatically. Each `sheprd-acp` command reads the settings
when it starts, so restart a standalone `traces watch` after changing them.
With either switch off, `traces exchange` exits successfully without opening
the database or returning any history. An open exchange stream rechecks
these settings before processing each new request.

Neither switch deletes existing history here or on other computers. Use
`sheprd config unset traces.enabled` or `sheprd config unset traces.replicate`
to restore the default. Indexing catches up from the agents' files when it
resumes. **Re-enabling replication shares indexed history, including sessions
that changed while replication was off.**

The watcher parses and redacts new lines as they arrive, then commits small
updates together within five seconds. Large bursts are split into bounded
transactions. On normal quit the desktop wakes the watcher to flush pending
updates. A settings change cancels the old batch. After an interruption, the
next scan continues from the last committed file offsets.

The desktop writer checkpoints the SQLite write-ahead log at about 32 MiB
or five minutes after the first pending write, whichever comes first. It
retries if an active reader holds a snapshot and truncates the log on clean
shutdown when readers permit.
Quiet rescans check whether the database changed before reloading sessions.
The desktop reads the daily message chart only while Traces is open.

## Agents running at once

The first chart shows the highest number of sessions active at the same instant
on each UTC day. A timestamped reply, reasoning event, or tool call counts its
session for the next 15 minutes. Another such event extends the window. This
estimate includes activity across midnight and expires while a session is idle.
Counts reflect indexed traces, including the last history received from offline hosts.
A subagent contributes separately only when Traces indexes it as its own session.

The recent count is broken down by agent type and refreshes about every 30 seconds.
Select the recent count, the peak badge, or a day in the chart to see the
participating sessions and open their transcripts. A selected daily peak keeps
its timestamp if newer trace history moves the peak. Tied peaks use the earliest
instant. The chart follows the host, device label, agent, and date filters.
Search narrows the session list. **Show all sessions** closes the drill-down.
The drill-down reads up to 1,000 participants directly from the index, including
older sessions outside the regular recent-session listing.

## Replication

Every running Sheprd exchanges traces in both directions with the enabled hosts
it is connected to, across all its windows. This uses the same authenticated
host-command transport as other host operations: SSH (including paired desktops
reached through relays), supported cloud machines, and WSL distributions.
Each host needs a compatible `sheprd-acp` (or legacy `herdr-acp`) on its command
path. A missing or older helper is reported on the Traces page; it is not
automatically installed or upgraded. Remote host commands currently require a
POSIX shell; a Windows OpenSSH host without one cannot participate through this
transport.

Replication includes records learned from other hosts. With A connected to B
and C, B's traces reach C through A even if B and C have no direct connection.
Only an existing connection is used: Sheprd never discovers or dials a new host
just because its identity appears in a trace. Four host jobs run at most, one
per machine route, with small batches and durable acknowledgements. A caught-up
host is checked every 30 seconds; catch-up continues at one-second intervals,
and failures retry after 60 seconds. Disconnecting a host cancels its job and
retains data already committed there.

Each database keeps a persistent replica identity and ordered change journal.
Origin/sequence deduplication stops forwarding loops from multiplying events or
totals. File replacements get a new logical generation, so an older peer cannot
resurrect the replaced events. Lost replies replay safely. A rebuilt peer starts
from zero; rebuilding a source index preserves its current native files over
older replicated contents. Schema-1 indexes are migrated and their existing
history is made available for replication.

Schema 5 uses replication protocol 3. An older helper can still exchange data
from its own index, but cannot open a schema-5 file. Version 4 introduced
per-reply [usage](usage.md). Files indexed by an older build are read once more
for their usage, which reaches peers as each source upgrades.

The UI reports waiting, synchronizing, caught-up, and failed states for
connected routes. `sheprd ui traces --json` reads the same prepared status.
An incoming exchange from another process becomes visible on the receiving
app's next local watcher refresh (at most 30 seconds while idle).

### Journal retention and recovery

The journal keeps session metadata, usage and the exact event sequence numbers
in each change. Export reads the redacted text from `events`. A replacement
preserves the previous text for outstanding deliveries before reusing those
sequence numbers. Forwarded records whose text differs from the local index
also keep their original content until pruned.

Each exchange records progress in both directions. The caller commits its
cursor with the imported reply. The server counts the next pull as an
acknowledgement only at a batch boundary it offered to that caller. A new
receiver UUID identifies each handshake. The server tracks up to 256 incoming
streams. Eviction or an expired cursor starts a fresh handshake.

- Writes and exchanges remove the prefix acknowledged by every tracked peer.
  Without a peer, the journal remains available up to the limits below.
- The oldest entries also expire after **30 days** or when serialized journal
  payloads exceed **32 MiB**. Migration dates existing rows from the upgrade.
  These limits exclude the searchable index, SQLite overhead, the WAL and
  one retry page per recovering stream. Session history, generation stamps
  and origin high-water marks survive pruning.
- A new or lagging peer missing the prefix receives current sessions, events
  and usage in pages, then changes made during the scan. A lost reply can
  replay the pending page. Each recovery stream uses a new origin and
  consecutive sequence numbers. Protocol 3 requires consecutive logical
  clock advances, so large histories can need additional metadata-only
  batches before event delivery. Recovery restarts if the tail expires.
- SQLite reclaims up to 64 free pages per incremental vacuum pass. An older
  database needs one full rebuild before it can shrink. The upgrade first
  drops journal entries past the limits above without converting them, then
  rebuilds what remains. The rebuild needs free disk space for two copies of
  the remaining index plus 1 GiB; without it, the index keeps working at its
  current size and the rebuild is tried again on the next writable open.
- An index that already had that upgrade is rebuilt under the same conditions
  when at least 256 MiB and a quarter of the file are empty. A write-ahead log
  over 64 MiB is cut back when the index opens, and after later checkpoints.
- A rebuild by another Sheprd process can hold the index longer than a write
  waits. The app's watcher then keeps trying instead of stopping.
- With `traces.enabled false`, starting Sheprd still upgrades and shrinks an
  existing index. It keeps the history and does not index or share.
  Failed journal conversions roll back and retry on the next writable open.

Event text and titles pass through the diagnostics redactor before storage.
Structured tool data and JSON-encoded arguments are scrubbed recursively before
being shortened; source-file opens reject symlinks and linked directories within
the session roots. Periodic catch-up scans still run while notifications are busy.
Events are limited to 4 KB in the index and shortened to 600 bytes in the view;
the original files remain with the agent. The page reads up to 1,000 recent
sessions, draws up to 200 matching rows, and shows the first 400 events of a
selected session. Search filters session metadata, not the full transcript.
Totals cover the matching sessions' lifetime counts; the chart covers messages
in the selected date range and agent, independently of the text search.

## Finding expensive SQLite queries

On the desktop, run `sheprd logs --lines 5000 | grep 'SQLite query'`.
Filter by `store` to separate Traces (`traces`) from its credit ledger
(`trace_credit`), the library, memory, recent starts, pods, the orchestrator,
and the app cache. The daemon and automation stores use the same events
when their process has an INFO tracing subscriber.

Each connection tracks up to 128 distinct statements per 30-second window
and emits at most eight samples. A tracked query is reported once in that
window when it reaches any of these thresholds.

| Reason | Trigger |
| --- | --- |
| `elapsed` | One execution takes at least 25 ms |
| `scan` | At least 10,000 full-scan steps per execution on average |
| `total` | Executions of the same statement accumulate 100 ms |
| `frequency` | The statement runs 1,000 times |

Group samples from the same build by `store` and `query_id`. The ID hashes
the unexpanded statement. The `sql` field is a short outline limited to
known keywords, schema names and operators. Parameters, quoted values,
comments, row data and database paths are omitted.

`calls`, `total_ms` and `peak_ms` cover the current window **up to the sample**.
`elapsed_ms` is SQLite's wall time for that execution, which can include lock
waits and time spent consuming rows. The `stmt_` counters cover the lifetime
of that prepared statement, including cached reuses. Check `scan_per_run`,
`stmt_sorts`, `stmt_autoindex_rows` and `stmt_vm_steps` alongside `stmt_runs`
before investigating a query plan.

To adjust the single-execution threshold, launch the process with
`SHEPRD_SQL_LOG_MS` set to a nonnegative number of milliseconds. Use `0` for
a short diagnostic run with the same output limits or `off` to disable the
hook entirely. New connections read this setting when they open.

## Host command line

The companion can maintain and query the same index without the GUI:

```sh
sheprd traces [files] [PATH...] [--cwd DIR] [--hours 6] [--json]
sheprd traces list [--cwd DIR | --all] [--agent claude] [--limit 20] [--json]
sheprd traces overlap [--days 30] [--json]
sheprd traces runs [--days 7] [--agent AGENT] [--host HOST_ID] [--remote] [--json]
sheprd-acp traces index --json
sheprd-acp traces watch --json
sheprd-acp traces list --agent claude --limit 50 --json
sheprd-acp traces files [PATH...] [--cwd DIR] [--hours 6] --json
sheprd-acp traces activity --days 30 --json
sheprd-acp traces usage --range 30d --json
sheprd-acp traces overlap --days 30 --json
sheprd-acp traces overlap --at UNIX_MILLISECONDS --agent codex --host HOST_ID --json
sheprd-acp traces peers --json
sheprd ui traces --json
sheprd ui traces --tag work
sheprd ui traces --host HOST_ID
sheprd ui traces --all
```

`sheprd traces files` (and `sheprd-acp traces files`) inspects recent sessions in the current worktree/checkout and extracts edited files from their indexed tool calls, so sibling agents sharing a worktree can see who changed uncommitted files alongside `sheprd lock list --recent`. `index` reads one bounded batch per file; repeat it or use `watch` to catch up
with very large files. `list`, `activity`, and `overlap` read the existing index.
`overlap` covers 1–365 UTC days. Its JSON contains `recent` and `daily` points
with Unix millisecond `at` and session `count`, plus `recent_by_agent`. Pass a point’s `at` to list its sessions.
`runs` tells when each session worked. Its JSON has `since` and `at` (Unix
milliseconds) and `sessions`: the fields `list` gives, `local`, and `runs`, each
with a `start` and an `end` that is `null` while the session is at work. A run
goes from a prompt to the last event before the next one. Twenty silent minutes
end it, or one minute when the last event is a reply. The times come from the
index, so a computer that has not synchronized lately shows its last known work.
One read returns at most the 5,000 sessions updated last; `truncated` is `true`
when more matched, and fewer days, `--agent` or `--host` then reach the others.
Without `--json`, the commands print human-readable summaries.
`watch --json` emits a host record, changed session records, and quiet-rescan
heartbeats as JSON lines. It runs until stopped or its output reader closes.

`peers` reports durable cursor progress and the last acknowledged exchange for
routes this index initiated. `sheprd-acp traces exchange` is the host-command
protocol endpoint: it reads one bounded JSON request from stdin and writes one
reply to stdout. It has no listening socket and relies on its caller's existing
authenticated transport. Requests and replies are capped at 2 MiB; journal
batches are capped at 64 records and 512 KiB of serialized record data.

## Still missing

- Full-text transcript search on the Traces page itself: the sidebar's **Search
  spaces** field queries `events_fts` across synced hosts, while the Traces
  page's own filter still searches session metadata.
- Pagination beyond the displayed session/event limits.
- Session expiry and a delete-everywhere operation with durable
  deletion records. Disconnecting or deleting a source file does not remove
  copies already replicated to another host.
- Per-session replication exclusions, public/link sharing, and additional agent
  formats such as OpenCode and T3.
- Standalone background synchronization when no Sheprd app is running to
  coordinate connected hosts. `watch` indexes files; it does not discover peers.

## Native screenshots

[Wide concurrency chart](screenshots/traces/overlap-wide.png) · [Narrow concurrency chart](screenshots/traces/overlap-narrow.png)

The opt-in fixture uses synthetic data and the real native window, with the
shared test sandbox. With a desktop available, capture dark, light, narrow,
and session-detail views:

```sh
HERDR_TEST_TRACES_CAPTURE=/absolute/existing/directory/traces \
  cargo test --locked -p sheprd-gpui --features integration-test,mockup \
  --test live_gui native_traces -- --ignored --nocapture --test-threads=1
```

This exercises native rendering; it does not verify compositor-delivered
keyboard input or IME.

On Linux, captures use X11 and require Python's Pillow and python-xlib packages.
Unset `WAYLAND_DISPLAY` for the command and supply the desktop's `DISPLAY` and
`XAUTHORITY` if running over SSH. Only the fixture process's window is captured.
