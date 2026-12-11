# Demo mode plan

Status, 2026-12-06:
- Phase 0 (the spike) is done; see "Spike results" at the end.
- Phase 1 is done except Windows. It has the banner, the `Sheprd › Try the Demo`,
  `Help › Try the Demo`, macOS Dock menu, and Command Palette entries, the
  violet icon, `sheprd demo start|stop|status|reset|journal|tick|set|stats`,
  profile cleanup, and `just test-demo`. Port and GPU scanners do not run in
  the demo.
- Phase 2 is done. There are three hosts in `team` (`demo-studio`, `build-box`,
  `gpu-sprite`), eight in `warrior`, and twelve in `stress`, reached through
  socket pairs (`Core::over_stream`) with credit-aware sending and `missed`
  notices.
- Phase 3 is done for this computer's chats (`sheprd-demo`'s `chat` module).
- Phase 4 is done:
  - **GitHub (Pull requests, Issues, Security).** Each demo project is
    initialized as a real Git repository on disk in pure Rust via `gix` (zero
    `git` subprocesses) with an `acme/<project>` remote. `sheprd-github`
    routes GraphQL, REST, profile, and job-log reads through an in-process
    `Transport` hook (`sheprd-demo::github::DemoGitHub`), journaling mutations
    and blocking avatar network fetches.
  - **Beads tasks.** Demo repos carry `.beads/metadata.json`, and
    `sheprd-orchestrator::beads` uses an in-process `DemoProvider`
    (`sheprd-demo::beads::DemoBeads`) with zero `bd` subprocesses.
  - **Traces.** `sheprd-demo::traces::seed` writes Claude Code and Codex JSONL
    transcripts into the profile's `$HOME`; the real `sheprd-traces` indexer
    reads them unchanged.
  - **Memory.** `sheprd-memory::Checkout` falls back to pure-filesystem `.git`
    discovery when `git` is sealed, and demo startup seeds entries through
    `sheprd-memory`'s public API.
  - **Automations.** `automations/fetch.rs` serves stateful in-process demo
    reports (`demo/automations.rs`) and journals mutations.
  - **Sample mod.** Demo startup seeds a sandboxed Luau activity-bar mod
    (`demo-pulse`) into the profile's `gpui-mods/` directory.
  - **Usage, Load, Ports.** Already done in PR #1949.
- Phase 5 is done: native **Demo Journal** tab (`Location::DemoJournal`) with
  live updates, effect-kind filter chips, and click-to-jump; banner button,
  menu item, and Command Palette command (`demo_journal`); `sheprd demo journal
  [--lines N] [--follow] [--kind EFFECT]`; and `Journal::deliveries()` /
  `deliveries_of()` in tests.
- Phase 6 is done: TOML scenario files (`--scenario NAME|PATH`, built-in `tour`
  and `pr-failing-checks`), deterministic `--seed N`, `--hosts N`, `--agents N`,
  `--tps N`, `--clock manual`, `--bare`, `--profile DIR`, `stress` preset (12
  hosts, ~300 agents), credit-aware stream sending + `missed` notice, and
  `sheprd demo tick [N]`, `sheprd demo set AGENT STATE`, and `sheprd demo stats
  [--json]`.
- Phase 7 (onboarding) still waits for PR #1733 (`feat/onboarding-tour`).
- **Presets** (the owner's ask, 2026-12-05): starter, team, and warrior. Every
  preset shows agents in chats (ACP) and agents in their terminals (CLI).
  - **starter:** one computer, two projects, Claude in a chat and OpenCode
    in its terminal.
  - **team:** the three hosts above.
  - **warrior:** eight hosts and about fifty agents. Its extra projects come
    from pools in `scenario/generated.rs`, and half the agents on its own
    computer are chats from `chat/tasks.rs`.
  - Chosen from the Try the Demo submenu, `sheprd demo start|reset
    --preset`, or `sheprd --demo --preset`, and saved in the profile's
    `preset` file. The banner names it.
- **Phones** (the owner's ask, 2026-12-05): `sheprd demo start --phone
  [--lan]` has the demo app run `sheprd-remote-control serve` as its own
  child. It runs in the profile's environment with its state in
  `remote/`, the demo's core and chats, `--name` of the demo's computer,
  `--no-push-relay`, and on loopback with `--no-bonjour` unless `--lan`.
  The daemon stops when the demo quits. `sheprd demo pair
  --simulator|--emulator|--device` prints the link, rehosted for the
  target, and approves the claim as the pairing dialog would.
  - **Verified:** the iOS app on a fresh iPhone 17 Pro simulator (iOS 26.5)
    pairs and shows the demo's needs-you, done, working, and idle rows.
  - **Not verified:** Android, because there is no Android SDK on the
    development Mac.
  - Without `--phone`, the demo still starts no process.
- **Performance finding from warrior** (debug build): the app sits near 100%
  CPU while idle. Each attached herdr-core terminal's worker waits in
  `sheprd_core_client::stream::Route::take` through crossbeam's
  `recv_timeout`, which spins and yields (`Backoff::snooze`, `swtch_pri`)
  before it parks. A few dozen terminals keep every core busy. This still
  needs measuring in a release build, and is worth a fix in the client.

## Goal

Anyone can open a Sheprd that looks busy and real within a few seconds, with
no daemon, account, agent, or token. It serves three people:

- **The owner showing features**: every surface (hosts, workspaces,
  worktrees, chats, agents of every kind, usage, pull requests, devices
  overview, notifications) has something believable to click.
- **The owner checking performance**: a repeatable, seeded load (many hosts,
  hundreds of agents, fast streams) to reproduce slowness and measure frames.
- **New users**: a "Try the demo" step in onboarding, and an offer on the
  empty first-run window, like the iOS app's demo (`ios/SheprdRemote/Demo/`).

## Hard rules

1. **Nothing real is touched.** No real Herdr 1, herdr-core, tmux, SSH host,
   cloud provider, GitHub, usage provider, relay, phone, or agent CLI is
   contacted or started. No token, Keychain entry, or browser cookie is read.
2. **Real sessions keep running.** The demo never connects to the user's
   daemons. A `sheprd` command that a real agent runs must keep reaching the
   real app, never the demo.
3. **Everything that would have happened is recorded.** This works like
   ActionMailer's test delivery method: each would-be effect becomes an entry
   in a readable **demo journal** instead of being sent.
4. **Fake at the wire, not in the views.** UI code stays unchanged. Fakes
   speak the same protocols the real daemons speak, so the demo exercises the
   real rendering, reducers, and scheduling paths. That keeps the performance
   numbers honest and avoids scattering `if demo` checks.

## Decision: a separate demo process in a sandbox profile

The demo runs as a **second app process** (`sheprd --demo`), started from the
menu, from onboarding, or with `sheprd demo start`. The environment is built
the way `crates/test-support/sandbox.rs` builds it: start from an empty
environment, add a small allowlist, and point `HOME`, `XDG_*`, `HERDR_*`
sockets, `TMPDIR`, and the Windows `APPDATA` variables at
`<state_dir>/demo/<run>/`.

Why not a demo window inside the running app:

- Paths come from the environment on every call
  (`sheprd-client/src/local_path.rs`), and globals are shared: usage, the PR
  store, preferences, chats, and the control socket. An in-process demo would
  need dozens of guards and could still write to real state.
- A separate process gets its own control socket and its own
  `window-state.json`, and closing it cannot affect the real windows.

Environment variables are not enough on their own:

- Saved sign-ins use the system keyring whatever `HOME` is
  (`sheprd-credentials/src/lib.rs`). Demo mode forces the `File` store inside
  the sandbox.
- Token variables (`GH_TOKEN`, `GITHUB_TOKEN`, `ANTHROPIC_API_KEY`,
  `OPENAI_API_KEY`, ...) are removed by the empty-environment start.
- One `DemoMode` value, decided at launch and readable app-wide, keeps the
  following from starting: the usage read worker, the GitHub client, the
  updater, nearby Bluetooth, remote control, the automation daemon, the cloud
  providers, SSH, Teleport, port forwarding, code-server, and `system_load`
  sampling. Each one is either swapped for a fake or not started.

The demo window says it is a demo, the same idea as the iOS demo bar:

- It has its own icon: Sheprd's icon with a "Demo" band. On macOS this goes
  through `app_icon::set_host`; on Windows and Linux it is the window icon.
- The app is named "Sheprd Demo", so two Dock or taskbar entries can be told
  apart.
- A persistent banner offers **Reset** and **Exit demo**.
- Notifications are prefixed "Demo".

## Decision: the demo is Herdr 2 (herdr-core) only

Herdr 1 is to be demoted, so the demo never shows it.

- The sandbox config selects `TerminalBackend::Core`.
- `HERDR_SOCKET_PATH` points at a path in the sandbox that does not exist.
  The app then takes the path it already has for an absent Herdr 1 (it
  stops retrying since 4e4541c65), so the demo also exercises the Herdr
  1–free experience.
- The fake is a herdr-core peer at the wire level (JSON-RPC, credit-flowed
  terminal and event streams), not a fake `Backend` trait object. The hub
  and hosts hold a concrete `CoreBackend` (`core_terminals/hub.rs`,
  `hosts.rs`), and a wire fake leaves all of that untouched.

### Where the fake core plugs in

- **This computer.** The fake core listens on the sandbox's `HC_SOCKET`
  (a named pipe on Windows), so `Endpoint::resolve` and `Core::connect` in
  `hub.rs::join` find it with no change. Demo mode forces `Start::Join`:
  the bundled `herdr-core` is never started.
- **Other hosts.** A new `ConnectTarget::Demo { host }` variant, behind a
  `demo` feature. `join_remote` answers it with `Core::bridged` over an
  in-process stream; `sheprd_client::Bridge` needs a constructor that takes
  a stream and no child process. Every other `match` on `ConnectTarget`
  (SSH, Teleport, port forwarding, `system_load`, usage `Host::of`, the
  Herdr 1 connector) is made to decide what a demo host does. The compiler
  points to each one, which is the main guard against a demo host reaching
  a real machine.
- **The login shell's environment.** `login_env::var` is not consulted in
  demo mode, so the user's shell setup cannot point the demo at a real
  socket.

### What the fake core implements

The fake core implements:

- every method `Method::required()` names;
- `terminal.list`, `terminal.attach`, `terminal.read`, `terminal.keys`,
  `terminal.send`, `terminal.run`, `terminal.kill`, `terminal.label`, and
  `terminal.wait`;
- `events.subscribe`, `doc.get`, and `doc.set` (workspaces and spaces live
  in memory).

Each terminal's `TerminalInfo` carries the agent identity and reporter (as
OSC 7501 reports set them) and the `acp` label, so chat discovery finds the
fake chat server.

## Architecture

### New crate: `crates/sheprd-demo` (no GPUI)

A new crate is justified here. The app, the `sheprd demo` CLI, and tests all
need it, and it has to stay free of GPUI.

| Module | Responsibility |
| --- | --- |
| `scenario` | The world: hosts, repositories, worktrees, workspaces, agents (each with an `AgentKind`, a script, and a status timeline), PRs and issues, usage plans. Built in code from a seed and a scale preset. Names are made up, and times are relative to now. |
| `clock` | A seeded, deterministic simulation clock. Each tick changes statuses, streams tokens, finishes turns, raises permission prompts, and spends usage. The same seed gives the same run. |
| `core` | A fake herdr-core for each host: the hello, the methods above, terminal and event streams with credit flow, and `doc.*` in memory. It grows out of the test `MockCore` (`sheprd-core-client/src/tests.rs`) and `core_terminals/testing.rs`. |
| `terminal` | Fake raw terminal output, which `sheprd-terminal` emulates as it would a real program's: agent TUI screens, a test run, a log tail, a shell prompt. Typed keys are echoed and journaled. |
| `chat` | A fake chat server (the `sheprd-chat-protocol` wire) on each agent's endpoint socket inside the sandbox. It streams thinking, tool calls with diffs, plans, and permission requests. A prompt the person types gets a scripted reply at a set token rate. It builds on `sheprd-acp`'s `mockup` script peer and the `chat/preview.rs` transcript builders. |
| `usage` | Canned `sheprd_usage::Report`s for several providers. They drain as simulated agents work, and one sits near its limit so warnings show. |
| `github` | Fake PRs, checks, reviews, and issues for the PR store and the orchestrator, reusing `sheprd-github`'s `fake_graphql`. |
| `journal` | The ActionMailer-style record (next section). |

### Seams in the app (`sheprd-gpui`)

These are the only places that branch on `DemoMode`:

- **Hosts**: `endpoint/catalog.rs::load` returns the scenario's hosts as
  `ConnectTarget::Demo` instead of the saved ones. The core seams are
  described above.
- **Chats**: `chat/discovery.rs` already finds chats through the `acp`
  label. `endpoint_dir()` sits inside the sandbox, so
  `chat/chats/connect.rs` dials the fake chat server unchanged.
- **Usage**: add `Host::Demo` in `sheprd-usage` that `read()` answers from
  the scenario. The real provider registry and worker never run.
- **System load and devices overview**: samples come from the scenario.
- **GitHub and the orchestrator**: the transport is pointed at the fake.
- **Services that never start in demo mode**: those listed above.

### The demo journal

- `Journal` holds a bounded ring of 10,000 entries and appends each one to
  `journal.jsonl` in the sandbox.
- An entry has the time, host, target (workspace, pane, or chat), and a typed
  `Effect`: `DaemonRequest`, `TerminalInput`, `ChatPrompt`,
  `PermissionAnswer`, `GitCommit`, `GitPush`, `PrCreate`, `PrMerge`,
  `AgentStart`, `AgentStop`, `WorktreeCreate`, `UsageRead`, `CloudCreate`,
  and so on, each with a short "would have" sentence.
- **Seeing it:**
  - A **Demo journal** tab, drawn by the app, with live updates, filtering,
    and a click that jumps to the target.
  - `sheprd demo journal [--json] [--follow] [--kind K]`.
- **In tests:** `journal.deliveries()` works like `ActionMailer::Base.deliveries`,
  so tests assert on what the person's actions would have done.

### Command line (CLI contract)

- `sheprd demo start [--preset calm|busy|stress] [--seed N] [--hosts N] [--agents N] [--tps N]`
- `sheprd demo stop`
- `sheprd demo status [--json]`
- `sheprd demo reset`
- `sheprd demo journal [--json] [--follow]`
- `sheprd demo stats [--json]` (frame times, event rate, streams in flight)

These find the demo through its sandbox path, never through the real
control socket. Help text, docs, and tests ship with each command.

## What the default scenario shows

| Area | Content |
| --- | --- |
| Hosts | This computer; `build-box` (SSH); `gpu-sprite` (cloud); one host that drops and reconnects every couple of minutes; on Windows, a WSL host. |
| Projects | Five made-up repositories, each with 2–4 worktrees and branches. |
| Agents | Claude Code, Codex, OpenCode, Pi, Copilot, Cursor, and Gemini, across all states: working (streaming), blocked (permission or question), done (unread), idle, and failed. |
| Chats | Rich transcripts: thinking, tool calls, diffs, plans, code blocks, diagrams, images. Prompts and permission answers are live and move the script forward. |
| Terminals | Agent TUIs, a scrolling test run, a log tail, a shell. |
| Usage | Anthropic, OpenAI, Gemini, Copilot, and Cursor, draining over time, with one close to its limit. |
| GitHub | PRs that are open, draft, failing checks, approved, and merged; issues for the orchestrator. |
| Other | Traces, memory entries, the devices overview, notifications, and the bell. |

Presets:

| Preset | Hosts | Agents | Streaming at once | Status churn |
| --- | --- | --- | --- | --- |
| calm | 3 | 12 | 2 | slow |
| busy | 5 | 40 | 8 | moderate |
| stress | 12 | 300 | 40, at 120 tokens/s | 20 changes/s |

Stress is the slowness test. With a seed, the same load can be replayed after
a fix, and `sheprd demo stats` plus the existing frame-timing output give the
before and after numbers.

## Every activity bar screen has demo data

The owner decided (2026-12-05) that the demo covers every screen in the
activity bar (`ActivityPanel`), not only the workspaces. Each screen gets
made-up data through the seam nearest its source, so the screen's own code
runs unchanged:

| Screen | Real source | Demo source |
| --- | --- | --- |
| Workspaces, Overview | herdr-core terminals and the spaces document | The fake core (done in the spike) |
| Pull requests, Issues, Tasks (orchestrator) | `sheprd-github`'s REST and GraphQL calls, plus the GitLab and Beads readers, for each repository's remote | Projects become real Git repositories in the profile, with a `github.com/acme/...` remote. `sheprd-github` gets one process-wide transport hook, grown from `fake_graphql`, that answers every call from the scenario without opening a socket. The orchestrator's SQLite database fills itself as it would with real data. |
| Security | Dependabot alerts through the same GitHub calls | The same hook |
| Automations | `sheprd-automate --json` reports for each host | A demo report source with scripts, schedules, and past runs |
| Ports, and the port chips on workspaces | `local_ports/scan.rs` (the `listeners` crate) and `listening_ports` (`sh -s` with `lsof` or `ss`) | Listeners and processes from the scenario; neither scanner runs |
| Usage | `sheprd-usage` providers reading sign-ins | `Host::Demo` reports that drain as agents work |
| Traces | `sheprd-traces` indexing Claude Code and Codex session files | Made-up session files in the profile's home; the real indexer reads them |
| Memory | `sheprd-memory` SQLite for each repository | Entries written through its API into the profile's repositories |
| Chats | `sheprd-acp` endpoints | The fake chat server (phase 3) |
| Devices, system load | `system_load` sampling over SSH or locally | Samples from the scenario |
| Mod apps | The person's mods | One sample mod shipped with the demo |

A new activity bar screen is not done until it has demo data. The
tripwire test checks every screen: it opens each `ActivityPanel` in the demo
and expects no real scanner, process, or network call.

## Beyond demos: screenshots, screencasts, and tests

The same profile and scenarios replace today's one-off setups:

- **PR screenshots.** These currently need temporary, uncommitted
  `#[cfg(feature = "mockup")]` hooks that seed one view (see the sidebar,
  status bar, and orchestrator capture recipes in the repository's memory).
  Instead, `sheprd --demo --scenario NAME` opens the state wanted, the demo's
  control socket selects the screen (`sheprd ui`, `tab focus`, an activity
  panel), and a native capture takes the shot.
- **Screencasts.** The `screencast` skill records a demo in a virtual Mac:
  a seeded scenario and a manual clock give the same video every take, with
  nothing private on screen.
- **Behavior tests.** An opt-in integration test starts the demo app on a
  scenario, drives it through the control socket, and checks two things:
  what the app shows (`--json` output) and what it would have done
  (`sheprd demo journal --json`).
- **Performance.** The `stress` preset under `--release`, with a fixed seed,
  gives a load that can be repeated before and after a fix.

What that needs, beyond the phases below:

- **Scenarios as data.** A built-in scenario is a name: `tour`, `stress`,
  or a narrow one such as `pr-failing-checks`. A scenario can also be a
  TOML file that names only what a shot or test needs (hosts, projects,
  agents with scripts, PRs, ports, usage). The built-in ones are written in
  that same format.
- **`--clock manual`.** Nothing moves until `sheprd demo tick [N]` or
  `sheprd demo set AGENT STATE`, so a capture or an assertion sees an exact
  frame.
- **`--bare`.** Hides the demo banner (and keeps the demo icon) for
  screenshots, like the iOS `-hideDemoBar`.
- **`--profile DIR`.** Reuses a profile, so a test can start from state it
  prepared. Tests run in a temporary directory and leave nothing behind.

## Phases (one PR each)

0. **Spike (1–2 days).** A fake herdr-core on the sandbox `HC_SOCKET`, in a
   process started with `--demo`, shows one workspace with a terminal and an
   agent. This proves the wire seam before anything else is built.
1. **Isolation and entry.**
   - `--demo` launch mode, the sandbox environment, `DemoMode`, the forced
     `File` credential store, and service gating.
   - The demo icon and name, the banner, **Help › Try the Demo**,
     **Exit Demo**, and `sheprd demo start|stop|status`.
   - A **tripwire test**: a sandbox `PATH` holding fake `herdr`, `hc`,
     `ssh`, `gh`, `git`, `claude`, `codex`, and other binaries that log any
     call. A demo run that exercises the scenario must leave that log empty.
2. **`sheprd-demo` core.**
   - The scenario, the clock, the fake core, and fake terminals.
   - `ConnectTarget::Demo` and the in-process `Bridge`, for several hosts.
   - Contract tests drive the real `sheprd-core-client` against the fake.
     The `herdr` reference checkout is read-only, but its method behavior is
     what the fake has to match.
3. **Chats.** The fake chat server, rich scripts, and interactive prompts and
   permissions.
4. **Activity bar screens.** Every screen in the table above, plus the
   tripwire test that opens each one. Split into PRs by source: GitHub
   (pull requests, issues, tasks, security), then ports and load, then usage,
   traces, and memory, then automations and the sample mod.
5. **Journal.** The tab, `sheprd demo journal`, and `deliveries()` in tests.
6. **Scenarios and tooling.**
   - Scenario files, `--scenario`, `--seed`, `--clock manual`, `--bare`,
     `--profile`, and `sheprd demo tick|set|stats`.
   - The stress preset and a performance check under `--release`.
   - Switching the screenshot recipes and the `screencast` skill to the
     demo.
7. **Onboarding.** The owner decided (2026-12-05) that this phase waits for
   PR #1733 (`feat/onboarding-tour`) to merge. Until then, the demo is
   reached only from the menu and the command line. The phase adds:
   - a "Try the demo" chapter with an action button. The tour currently
     "starts nothing", so this changes that rule on purpose.
   - an offer of the demo on the empty first-run window when no daemon is
     found.
8. **Later.**
   - A Moonframe window pass.
   - Letting the phone pair with a demo computer.
   - No Herdr 1 fake is planned.

## Risks

- **Protocol drift.** The fakes could fall behind the real daemons. Contract
  tests use the same fixtures and validation as the real client, and the
  fakes live next to the protocol owners' tests.
- **Gate creep.** Each new outbound service has to declare how it behaves in
  demo mode. The tripwire test catches anything missed.
- **Two app instances on macOS.** There will be a second Dock icon, and both
  share one notification bundle. The demo is labeled, and Exit closes it.
  Single-instance locks and the control socket are per sandbox.
- **File size.** The script content is large. It is split into one module
  per area to stay under the 1,000-line limit.
- **Translations.** Banner, menu, and journal strings go through `fl!`. The
  scenario content is data, not UI text.

## Spike results (phase 0)

`sheprd --demo` works on macOS and Linux (Windows says it is not available
yet):

- The launcher makes a profile at `<state_dir>/demo/<time>-<pid>/`, starts
  the app again there with an emptied environment, and exits.
- The demo app checks that `HC_SOCKET` is its profile's own socket, then
  calls `login_env::isolate()` and `sheprd_credentials::seal_keyring()`,
  and starts `sheprd_demo::Server` on that socket.
- The app joins the fake core with no change to its core code. The sidebar
  lists the three projects and agents of five kinds. The tabs draw their
  made-up screens through `sheprd-terminal`, and statuses and screens move
  with the clock.
- Starting a shell records "Would have run a shell in …" in
  `journal.jsonl`, and so does typing. The demo's own control socket
  answers `sheprd tab list` and `sheprd tab focus`.
- Herdr 1 is treated as not installed: `start_local` is false in the demo,
  so the `join_only_absent` path marks it missing and nothing retries or
  reconnects.

The demo does not start these: the updater, the remote control supervisor,
nearby Bluetooth, relay sharing, the fleet, cloud idle checks, usage reads,
or a herdr-core of its own (`join` and `repair`).

Found during the spike, for later phases:

- **First window is empty.** The first run opens a new `~` workspace with a
  shell, as for a new user, and the window shows no tab until one is
  picked. Phase 2 should seed the window's saved state so it opens on the
  first project.
- **Real port list.** The listening-ports scanner still runs `/bin/sh -s`
  with `lsof` on this computer, and its count shows in the activity bar.
  System load is also real. Both go to phase 4.
- **The demo is still personal.** It runs as a personal app: control socket,
  traces, code-server discovery. That is harmless, because they read the
  profile's empty home, but the tripwire test in phase 1 should pin it
  down.
- **Dropped events.** A full outbox (4,096 frames) drops frames. Repaints
  recover on the next frame, but a dropped event would not. The stress
  preset needs credit-aware sending and a `missed` notice instead.
- **No icon or banner yet.** The demo icon and banner are phase 1.
- **Old profiles stay.** Profiles are kept after the demo quits. Phase 1
  adds Reset and cleanup.
