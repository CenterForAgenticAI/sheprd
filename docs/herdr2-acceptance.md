# Herdr 2 parity acceptance matrix

## Audit boundary and status rules

Baseline: **`389a55138`**, round 3, 2026-11-10. This is a source audit of
Sheprd's Herdr 1 and Herdr 2 paths, not a certification of full parity or of a
released build. Pending branches below are **not shipped evidence**. Update a
row only with the implementing commit, its PR, and the actual validation result.
The [session model](session-model.md) describes the ownership boundary: Herdr 1
owns workspaces/layout; Herdr 2 owns terminals and Sheprd keeps workspaces/layout.

- **Implemented**: a baseline code path exists for the stated scope. It does
  not mean native, phone, or remote runtime acceptance passed.
- **Partial**: some scope exists, but named hosts, lifecycle cases, or guarantees
  are missing. **Missing**: no baseline implementation for the stated scope.
- **Blocked**: an acceptance requirement needs a contract not currently available;
  client-side rereads do not close a daemon-side atomicity gap.
- **Pending**: validation has not run or has not supplied attributable evidence.
  A test file listed below is evidence of intended coverage, **not a test run**.

Paths below are repository-relative. `G` means `crates/sheprd-gpui/src`, `C`
means `crates/sheprd-core-client/src`, and `R` means
`crates/sheprd-remote-control/src`. Every feature row requires the applicable
cross-cutting acceptance checks in the QA ledger, as well as its row-specific
checks. No row can be accepted solely from a merged PR or a Greptile score.

## Owners and delivery evidence

Branches use `feat/h2r3-<owner>`; agents use `h2r3-<owner>`. A dash means no PR
has been reported to this ledger, not that no work is underway.

This evidence batch records owner reports received through 2026-11-11. Test
counts below belong to the reported runs/heads, not automatically to a later
merged stack. Current CI/review results are linked from each PR; a pending entry
must be replaced with exact head/job evidence before acceptance. Baseline feature
rows below still describe `389a55138`, independently of unmerged implementation.

| Owner | Scope / dependencies | PR and implementation evidence | Actual validation |
| --- | --- | --- | --- |
| remote-worktrees | Host-aware Git work, scripts, cleanup; foundation for dispatch | [#1286](https://github.com/sheprd-labs/sheprd/pull/1286), reported `3ae76a577`; foundation `af95a7887`, setup `1f191b335`, local-Git guard `85ce4061b`, CLI handoff `7f04d1516`, socket/branch/identity fixes | Owner reports 27 remote-work tests passed, including lost acknowledgement/rejection without kill or replay; four findings fixed/replied/resolved, fresh review and CI/native pending. Parent deliberately does not consume child #1292. Cloud/WSL merged-PR discovery remains shared Origin limitation |
| dispatch | Destination discovery, eligibility, provisioning and backend routing | [#1283](https://github.com/sheprd-labs/sheprd/pull/1283), current `a65739393` (earlier reported `a2038ce75`); prepare `be29310fd`, selector `4d22e007f`, setup `cd588d9e9` consumed as `293713ea3`, closure `fe133197a` as `9f78c25df`, guard `85ce4061b` as `bda61e237`, expiry `1f191b335` as `a2038ce75` | Earlier 10 Git/4 provisioning tests and remote default/all checks passed; latest i18n/size/sorted/diff passed, added headless tests await CI. Current-head Greptile 4/5: previous socket P1 resolved, new P1 `4535467577` open: the first DB update failing after agent start loses the retained session, because the failure journal rereads the DB and finds `created` None. Remote-worktrees and orchestrator coordinate one narrow single-source fix with a transient-DB regression test; the persistence-failure guarantee stays pending until that tested fix is consumed here. Earlier P2 `4535158417` (kept PR update gate): #1292 foundation supplied, consumption pending. CI/native pending, not complete; provider QA unrun/unapproved |
| fanout | Typed H2/mixed-host lanes, receipts, journal recovery and endpoint-scoped controls | Draft [#1281](https://github.com/sheprd-labs/sheprd/pull/1281), reported `1859b569e`; includes dispatch `339593f91`, worktrees `6453273f2`, work-cli `03586cfe7` + `7f04d1516`, orchestrator `7bfdccde5` and main `ad3fd4ca3` | Owner reports fmt/size/sorted passed; 19 work + 2 ownership tests were PRE-STACK, not combined-head proof. Old P1 resolved, fresh review/CI/native pending. No idempotent send after lost acknowledgement: uncertain prompts are not replayed; ambiguous pre-receipt Git creation retained for inspection |
| orchestrator | Repo discovery, remote launch/control and host-scoped UI | Draft [#1289](https://github.com/sheprd-labs/sheprd/pull/1289), reported `7bfdccde5`; consumes #1283, host path `af95a7887`, owned-agent `f50b6016c` + `4e6d74db7` | Owner reports 8 H2 action, ownership-replacement and 4 durable-host tests passed; UI compile/catalog timed out, CI/runtime pending. P1 legacy runs lack receipts: explicit adoption/verification migration needed, never guessed ownership. Positive-owned lost-address recovery, same-run restart and remote orchestrator_sampling remain app work; conditional authority/idempotent send separate upstream contracts |
| agent-sessions | Exact process-bound discovery and desktop/phone conversion | [#1285](https://github.com/sheprd-labs/sheprd/pull/1285), reported `08cbcfd6b`; `ab8189d34` adds all seven carried-agent reporters/installers, Windows paths, libproc microsecond birth and native Claude fallback; `08cbcfd6b` requires `HC_TERMINAL_SOCKET` ownership | Latest owner tests core 7/client 10/ACP 10/JS 9 and clippy passed. Old `3e2a87dd5` 2/5: four findings fixed/resolved, fresh review/CI pending. Native Windows conversion, remote OpenCode service attribution/full flags, routed phone conversion and live QA partial; B01 separate |
| teleport-sessions | Session transfer and arrival; explicit stack on #1285 | [#1278](https://github.com/sheprd-labs/sheprd/pull/1278), reported `472dc5e3a`, integrates foundation `3e2a87dd5`: owning-host Binding/identity/provenance/config confirmation, unmapped roots refused, discovery failures distinguished | Owner reports core 16/job 9/launch 10 tests passed; external-path P1 fixed in `1edb1d742`, replied/resolved, fresh review/CI pending. Producer follow-up, source-preserving copy, resume acknowledgement and durable arrival remain client-owned work. Only conditional atomic stop is confirmed upstream blocker |
| chat-restore | Desktop/phone restart recovery; conversion endpoint environment and stale-label suppression depend on agent-sessions | [#1280](https://github.com/sheprd-labs/sheprd/pull/1280) merged 2026-11-12 (automatic new-terminal recovery, close tombstones, layout remap); 2026-12-05 audit adds tmux same-boot recovery after a stopped server | Code audited 2026-12-05 against main `9cf993f60`; #1280 reported 515 ACP, 294 core_terminals and 123 hub::core tests. Automatic in-place launch still blocked by B02 and avoided by new-terminal recovery; desktop/phone/remote runtime QA pending |
| phone-prs | Standalone phone GitHub reads, sign-in, checks/logs | [#1282](https://github.com/sheprd-labs/sheprd/pull/1282), reported `614a1afe0`: explicit host-local `gh` opt-in, cached/paced/fenced badges/checks/logs and iOS capabilities/errors | Owner reports 11 targeted tests including standalone saved/owned API and badges, 61 changes tests, all-feature clippy and Swift capability test passed. CI/review/live phone/web/SSH/cloud/restart pending. Desktop cloud/WSL PR-origin lookup remains a separate gap |
| link-handlers | Trusted per-host argv adapters and opt-in existing link manifests | [#1279](https://github.com/sheprd-labs/sheprd/pull/1279), reported `9432c4da3`: `link_plugins` host/directory/enable, original ordering, independent platform inheritance, 256 KiB/64-handler bounds, regex and root/action/config/state/cwd environment; no lifecycle hooks imported | Owner reports i18n 5965 messages/static checks and 18 script tests passed; three old findings resolved, fresh review/platform/native pending. Windows Job Object cancellation dependency added. Broader API/popup/lifecycle/persistent-log registry is app-owned follow-up; H1 socket calls require adaptation or scoped compatibility service, never fake core IDs. Phone/web activation absent on both audited routes, not proven H2 regression |
| file-images | Bounded bitmap/screenshot staging, SSH/cloud upload, WSL mapping, FIFO and stale-result cleanup | [#1288](https://github.com/sheprd-labs/sheprd/pull/1288), reported `dcef7b9b9`; foundation `28b687794`, consumer API `ce582426f`, includes main `ad3fd4ca3` | Owner reports 27 upload tests passed/1 existing ignored; fmt, i18n 20 tests/5962 messages, size/sorted/base-diff passed. GPUI/platform/review/native pending. Windows SSH/cloud upload retains shared H1 UploadUnsupported; WSL maps without copying. No desktop driven/captured |
| remote-chats | Remote launch/attach, host identity, splits/focus, guarded conversion, attachments | [#1290](https://github.com/sheprd-labs/sheprd/pull/1290), reported `a483b963f`; includes #1285 `3e2a87dd5`, #1288 `ce582426f`/`28b687794` and main `ad3fd4ca3` | Owner reports 2 WSL client tests and fmt/i18n/sorted/size/commit/diff passed; GPUI/platform/review/real SSH-cloud-WSL QA pending. POSIX shell, reporter and Windows upload limits explicit; recovery coordination pending |
| remote-browser | Host-scoped reload, text/image feedback, wait, ack/cancel/disconnect and shim installation | [#1291](https://github.com/sheprd-labs/sheprd/pull/1291), reported `385827601`, stacked #1288; implementation `1cb915f2b`, remote-chat helper `45ab06844`; screenshot return uses captured-host upload, 16 MiB batch budget, page/connection/caller fences and rejected-copy cleanup | Owner reports 7 actual Python shim/mock-core tests and fmt/diff/syntax passed; earlier 20 i18n unit tests passed but catalog scan timed out. Rust state/image/feedback tests await CI. Old `f2ea4c535` 4/5 findings fixed/resolved, fresh review/native pending. WSL originals preserved; failed copy returns warning/text without desktop paths. Windows remote text works; images retain shared adapter limits |
| phone-layout | Saved/own layout fallback, lock authority and active selection | [#1284](https://github.com/sheprd-labs/sheprd/pull/1284), reported `c03258c47`; startup P1 fixed: lock required before read/writer, retry/exit on timeout rather than unlocked writer | Earlier session 32/arrange 10/own 11/socket 2/web 7 passed; authenticated shared-route split/zoom/tab+workspace rename with stale heartbeat passed. New timeout/no-writer/reopen tests await CI; P1 resolved, fresh review/native pending. Desktop adoption still loses phone-owned grouping/names; saved-tab reopen preserves edits |
| desktop-prs | H2-only SSH kept/shown prefetch/menu/cleanup host-account fencing | [#1292](https://github.com/sheprd-labs/sheprd/pull/1292), reported `7d33089b1`, explicitly stacked on #1286; typed foundation supplied to dispatch for P2 `4535158417`, consumption pending | Owner reports 47 cache tests default/all and fmt/size/sorted/diff passed; i18n scan timed out, CI `42980196559`/review/GPUI/platform/native pending. Separate from phone #1282; cloud/WSL Origin absence shared across generations |
| work-cli | Kept-workspace mute/script/fan-out adapters; separate remote transport follow-up | [#1287](https://github.com/sheprd-labs/sheprd/pull/1287), publication `28db2d2e0` stacked #1286 `cd588d9e9`, adapter `7f04d1516`; later adapter heads consumed by domain stacks are not transport acceptance | Owner reports 5 protocol tests and fmt/size/sorted/diff passed; GUI/default/all/platform/review/native pending. Remote shim work transport not implemented in adapter publication; typed core-label request/reply follow-up consumes browser foundation. Scoped refusal, bounds, cancel/restart/no replay and actual shim tests required; remote fan-out domain integration separate |
| docs | This matrix, website baseline corrections, remote README, managed skill | [#1267](https://github.com/sheprd-labs/sheprd/pull/1267), `feat/h2r3-docs` | Documentation checks recorded in this PR; runtime checks pending |
| ci | Residual translated checkout-error selector, regression coverage and platform cwd | [#1266](https://github.com/sheprd-labs/sheprd/pull/1266), reported `4c7a72daf`; ORIGINAL Fluent/Windows blockers already on main `ad3fd4ca3` via `77521d729`/#1249 | Owner reports current-head Greptile 5/5, no findings, mergeable and quick checks including 5962 Fluent messages passed; CI queued, not green. Do not wait for or duplicate #1266 to obtain the original fixes; feature-specific failures stay with feature owners |

Feature owners keep their implementation docs with their feature PRs. Docs owns
this matrix and baseline corrections in `website/docs/{chat,terminals,worktrees,
teleport,orchestrator}.md`, the remote-control README, and managed skill guidance.
The orchestrator/fanout/worktree owners use their GUI README sections; worktrees
also owns session-model updates. Chat restore uses `docs/rich-chat.md` and the ACP
README; Teleport and handlers use dedicated feature audit docs. Reconcile those
at landing rather than copying unmerged behavior into these baseline claims.

## Desktop, hosts and terminal coverage

| ID | H1 reference capability / H2 scope | Baseline H2 status and source evidence | Responsible owner | Required acceptance / actual result |
| --- | --- | --- | --- | --- |
| D01 | Start without H1; coexist without migration | **Implemented** local fallback and pinned core install: `G/core_terminals/fallback.rs`, `install.rs`, `hosts.rs`; `scripts/release/herdr-core.json` | coordinator; CI packaging | Q01, Q02, Q07 pending |
| D02 | Terminal input, modes, selection, IME, copy, find, history, clear, editor, mirrors | **Implemented** core view modules `G/core_terminals/view/{keys,pointer,paste,history,find,copy_mode}.rs`; tests under `G/core_terminals/tests/` | coordinator | Q01–Q03 pending; tests located, not run by docs |
| D03 | Splits, zoom, resize, move, close, saved layout and multi-window | **Implemented** `G/core_terminals/{split,moves,layout,tabs}.rs`; `tests/{moves,restore,zoom_drawn,shared_names}.rs` | coordinator | Q02–Q04 pending; verify observer cannot steal input and closing app preserves terminals |
| D04 | SSH/cloud/WSL core transport and host setup | **Partial** transport/install exist (`G/core_terminals/{hosts,install}.rs`), but downstream feature rows retain local-only gates; Windows client SSH restrictions remain | dispatch / remote-worktrees | Q01, Q02, Q07 pending per platform/provider; never treat transport connection as all-feature support |
| D05 | Status, sidebar, attention, notification/mute, checkpoint observation | **Implemented** shared sessions plus `G/core_terminals/{session,attention,mutes}.rs`; `crates/sheprd-vcs/src/checkpoint`; remote Git identity remains partial | coordinator / remote-worktrees | Q01–Q04 pending; compare daemon status, no client-local guessed completion |
| D06 | Inline kitty images | **Partial** (2026-12-05) in-band images render in H2 and tmux (`crates/sheprd-terminal/src/graphics.rs`, `G/core_terminals/tests/images.rs`). The driving H2 view now answers `a=q` support checks and `i`-named commands per `q` (`graphics/reply.rs`, `sheprd-core-client` `backend/terminal.rs`; live test `tests/live_graphics.rs` passed against bundled hc 0.1.22, fails without the fix). File/temp/shared-memory media answered `EINVAL`, never read, so programs fall back to direct. **Blocked** by herdr-core: pty pixel size stays 0×0 (resize/facts ignored for `TIOCGWINSZ`), so `kitten icat` refuses; repaint on attach carries no images, so no restore after reopening. tmux answers queries (DA1) itself before Sheprd, so `a=q` detection fails there; unqueried output renders | file-images / coordinator | Emulator reply tests and opt-in live test pass locally; native icat/yazi check pending; upstream core contract needed for pixel winsize and image repaint |
| D07 | Clipboard bitmap paste and live screenshot thumbnail | **Implemented** H2 and tmux (same `CoreTerminalView`): `G/core_terminals/{files.rs,view/paste.rs}` stage bitmaps/thumbnails privately, copy to SSH/cloud hosts, map WSL; `ce582426f` | file-images | Deterministic tests in `G/core_terminals/{files/tests.rs,tests/file_images.rs}`; native checklist in `docs/core-file-images.md` pending |
| D08 | File drops/copies on SSH/cloud/WSL | **Implemented** H2 and tmux: `files::upload` over SSH/cloud with progress chips, cancel and unclaimed cleanup; WSL `wslpath`; `ce582426f`, `3791661f2`, `4c3feea06`. Windows client SSH/cloud upload stays `UploadUnsupported` as in H1 | file-images | Q03, Q04 native/remote runtime pending (`docs/core-file-images.md`) |
| D09 | Terminal links and custom plugin handlers | **Implemented** for H2 and tmux desktop panes: app-owned host-pinned `[[link_handlers]]`/`[[link_plugins]]` run before the built-in opener (`G/window/links/core.rs`, `G/link_handlers/`, `c27c43e5e`, `6b777833d`); OSC 8 targets read from the frame (tmux control mode passes OSC 8 verbatim, checked against tmux 3.7c). H1 plugins needing the H1 API socket/pane IDs need adaptation (`docs/link-handlers.md`) | link-handlers | Q03, Q07 native pending; phone/web activation absent for H1 too |
| D10 | Settings, themes, shortcuts, shared UI settings | **Implemented** app settings plus `G/core_terminals/tests/settings.rs`; H1 daemon-only settings such as scrollback restoration are not core settings | coordinator | Q03, Q07 pending: live apply, restart, keymaps, copy-on-select, scroll amount, right-click modifier, narrow UI |
| D11 | Agent notes from terminal selection | **Implemented** `G/window/annotate/core.rs`, `tests/core_notes.rs`: core reply, clipboard on gone/refused/unreachable | coordinator | Q03/Q04 pending; test inventory inspected, not executed; website's “no notes yet” corrected |
| D12 | Browser/review feedback and remote CLI shim | **Partial** (reaudited 2026-12-05) remote core shim handles open, reload, feedback/wait and ack via terminal labels (`G/core_terminals/requests.rs`, `G/remote_browser/{core,feedback}.rs`, `herdr-gpui.sh`); local core and local tmux use the control socket. Gaps: remote tmux panes have no shim route (the tmux adapter clears `HC_TERMINAL_ID`, `browser_terminal` skips tmux); SSH Herdr 1 `feedback` exits 8; notes for a remote core or tmux plain agent are kept for `feedback`, not typed (`agent_notes/core.rs` accepts only `core:` keys); same-agent check is by agent name (local core) or daemon boot (H1), none for remote core/tmux | remote-browser | Q03/Q06 pending: origin identity, no delivery to another host's same terminal ID, report unsupported reload/feedback |

## Work, agents and automation

| ID | H1 reference capability / H2 scope | Baseline H2 status and source evidence | Responsible owner | Required acceptance / actual result |
| --- | --- | --- | --- | --- |
| W01 | Workspaces and Git worktree create/open/list/delete | **Partial** local and SSH/cloud/WSL kept workspaces for Herdr 2 and tmux: `G/menu/workspace/kept_worktrees.rs` runs Git through `sheprd_remote::work::host_for_kept` on the workspace's host (`861e80a08`); `sheprd worktree create --yes` works from local callers and, through the remote shim, from SSH/cloud/WSL Herdr 2 terminals (h2-remote-worktrees). Remote tmux terminals have no remote work-command transport (the shim speaks herdr-core labels only) | remote-worktrees | Q01/Q04/Q06 pending: native remote-host QA, existing branch, failure cleanup, no wrong local checkout |
| W02 | Setup/run/archive and merged cleanup | **Partial** `G/worktree_scripts/{config,kept}.rs` read and run scripts on SSH/cloud/WSL hosts in the selected backend's tab (tmux included), archive exits fenced per host; `G/merged_cleanup/kept.rs` revalidates on the owning host. Merged-PR discovery for cloud/WSL is the shared GitHub-cache origin limit (`endpoint_pr_origin`), as on Herdr 1 | remote-worktrees | Q04/Q06 pending: exact-content trust, script exit, cancel, dirty/unpushed/merged-head checks, keep branch, native remote QA |
| W03 | Smart Dispatch, ranking, repo discovery/cloning, provisioning | **Implemented (code audit 2026-12-05)** `G/dispatch/hosts.rs::dispatch_keeps` routes this computer and connected remote cores to kept workspaces (`Then::kept`, never H1); `menu/workspace_tests/kept_dispatch/remote.rs` lands a remote dispatch on its host; tmux opens the chosen tab backend | dispatch | Q01/Q04/Q07 pending at runtime: H2-only remote, mixed-generation, load, missing repo, provider setup |
| W04 | Fan-out spread, compare/keep/discard, recovery | **Partial** remote kept lanes and spreading work through `owned_agent` over `core_cli` (`G/fan_out/job.rs`, `presentation/tests.rs`); under tmux lanes run in herdr-core, as tmux has no readiness signal for an agent's command line (blocked contract); unlabelled legacy H2 lanes are removable only locally (`job.rs` `HostUnavailable`) | fanout | Q04/Q06 pending: durable owned IDs before side effects, exactly-once prompt or explicit ambiguity, remove only owned lanes; native tmux lanes blocked |
| W05 | Orchestrator repo listing, dispatch, open/focus, reply/stop/restart/remove | **Partial** listing reads H1 and kept H2/tmux sessions on every host (`G/orchestrator/host/repositories.rs`); H2 runs and their controls work on remote hosts via `owned_agent`; under tmux agents run in herdr-core; chat dispatch refused unless local H1 (`sheprd-orchestrator/src/actions.rs` `ChatElsewhere`) | orchestrator | Q01/Q04/Q06 pending: remote run placement, WSL identity, durable controls; H2 chat dispatch needs chat-aware owned-agent recovery and endpoint messaging |
| W06 | Local native chat launch, attach, multiple chats, transcript | **Implemented** `G/chat/core_pane.rs`, core labels and local chat tests; app restart reattachment is not program-loss recovery | chat-restore | Q02/Q03/Q05 pending; reconnect to still-running ACP separately from reboot/lost process |
| W07 | Remote native H2 chat launch/attach/split/reconnect | **Implemented** (re-audited 2026-12-05) `G/chat/core_pane.rs` host-scoped keys and `remote_spawn`, `G/chat/remote_route.rs`, SSH multiplexing; tmux chats on saved hosts use the same discovery through each host's tmux inventory. `chat new --prompt` copies the brief to the host first (`G/chat/brief/remote.rs`) for Herdr 1 SSH, Herdr 2 and tmux | remote-chats | Rust tests only; Q01–Q05 pending: real SSH/cloud/WSL launch, reconnect without duplicate turns, same t1 on two hosts, desktop open/closed (see `docs/remote-core-chats.md`) |
| W08 | Terminal-to-chat conversion: Claude, Codex, Copilot, OpenCode | **Implemented for H2, partial for tmux** (re-audited 2026-12-05). H2: `C/convert.rs::run` takes all four with process-bound evidence (`C/sessions.rs`, Claude PID record or Sheprd's session integration), locally and on SSH/cloud/WSL through the host's `sheprd-acp session-convert`. tmux: `crates/sheprd-tmux/src/convert.rs` moves Claude locally and on hosts, using the foreground process group, PID and birth checks, and Claude's own PID record for its session and `idle` status. Codex/Copilot/OpenCode in tmux are refused: tmux has no turn-status source for them | agent-sessions | Mock-core and fake-pane tests only; Q02/Q04/Q05 pending: real reporters, custom dirs, remote smoke. tmux non-Claude blocked on a per-pane turn-status reporter; B01 applies to both |
| W09 | Teleport H1/H2 all source/destination combinations, back, remote-only workspaces | **Partial (2026-12-05)** sources and destinations in Herdr 1, Herdr 2 and tmux on this computer and on SSH/cloud hosts; each tab keeps its backend where the destination runs it, else the chosen one, else Herdr 1 (`teleport/job/plan.rs`, `teleport/terminals.rs`, `teleport/tmux.rs`); remote kept destinations follow Smart Dispatch's `dispatch_keeps`. Herdr 2 discovery uses the session reporters (Claude without one); tmux discovers Claude only | teleport-sessions / remote-worktrees / dispatch | Q01/Q04 pending on real hosts for every combination; other agents' sessions in tmux need a tmux reporter contract (hand off meanwhile) |
| W10 | Teleport continuity and durable arrival | **Closed in code (2026-12-05)** `teleport/job.rs`: resume acknowledged from the destination's own session evidence (`job/acknowledge.rs`, tmux included) before the arrival is persisted and the source retired; a failed transfer or unconfirmed resume ends the destination terminals and keeps the source, never restarting fresh; cancellation after the commit point keeps the destination; ambiguous arrivals recovered by `teleport/ui/recovery.rs` | teleport-sessions | Q04 pending on real hosts; B01 applies (no atomic session-bound stop) |
| W11 | Chat process-loss/core-reboot recovery without duplicate agents | **Implemented** (2026-12-05 audit) H2: `C/chat_recovery.rs` + `sweep.rs` run from `CoreBackend` (every connected host) and `R/hub/core.rs`; `crates/sheprd-acp/src/restore/core.rs` claims a generation only after birth-token/process-group proof; close tombstones; `R/hub/core/create.rs` chats `keep:true`. tmux: same-boot recovery once the recorded server PID is gone, guarded by `crates/sheprd-acp/src/restore/tmux.rs` lock + agent record | chat-restore | Q02/Q05 runtime pending. Unit/live-tmux tests only. Gaps: tmux helper loss inside a live server is not recovered; converted H2 chat with unchanged root; Windows tools outside a group; B02 for in-place launch |
| W12 | Automation schedule/manual runs, worktree and agent steps | **Implemented** H2 driver `crates/sheprd-automate/src/herdr_core.rs`, tmux driver `tmux.rs` (chat agents; terminal-mode agent steps refused, no readiness signal); `drive.rs` follows the desktop `terminal_backend` unless `config.toml` sets `terminals`; each step/agent row keeps its backend | coordinator | Q01/Q02/Q04/Q07 pending: no H1 installed, approval hash, schedule restart, script failure, named core, installed core/agent prerequisites; live tmux chat step |
| W13 | Mods state and actions / legacy plugins | **Partial** (2026-12-05) mod state gives each workspace a `keeper` (`herdr`/`sheprd`) and each tab and agent a `backend` (`herdr`/`core`/`tmux`) (`crates/sheprd-mods/src/state.rs`, `G/mods/state.rs`); a mod pane command with a Sheprd workspace in front and no pane to act on shows a warning instead of doing nothing (`G/mods/render.rs`). Open: the outcome is not returned to the mod itself; mod commands are focus-based, so there are no id-targeted effects to route; ids are unique only per host and backend; legacy H1 plugins may require H1 pane IDs/API socket | coordinator / link-handlers | Q03/Q06 pending: native check of the warning; inventory plugin contracts individually |
| W14 | Notes, checkpoint restore, Teleport, mutes, scripts and fan-out CLI | **Partial** `G/control/server/work/{mute,flows,worktrees}.rs` resolve app-kept workspaces (Herdr 2 and local tmux callers via `Tmux::caller_in`) without Herdr 1 state; remote Herdr 2 callers reach the same handlers through `work/remote.rs`, now including `worktree create --yes`. Open: remote tmux callers (no transport); `scripts list`/checkpoint reads need the full binary on remote hosts; fan-out's remote-host limits belong to W04 | work-cli (adapters), remote-worktrees/fanout (domain implementations); docs corrects guidance | Q06 pending: exercise each actual CLI handler on a live host, caller scope, unsupported exit codes and confirmations |
| W15 | Desktop PR lookup/prefetch for SSH kept workspaces | **Implemented** for SSH: `G/menu/pr.rs` prefetches kept checkouts without a Herdr 1 snapshot (`kept_checkout_inputs`, `pr_boot` empty boot) with `Origin::Ssh` and host-scoped Git identity (`pull_request::kept_input`). Cloud/WSL absence in `endpoint_pr_origin` is the shared H1/H2 limitation | desktop-prs | Q01/Q04/Q06 pending: host-correct token/origin, two hosts with same IDs, stale response fences on a live host. Daemon-local P06 is separate |

Teleport's H1 transferable agent set is Claude, Codex, OpenCode, Pi, Omp,
Copilot and Letta (`AgentKind::carries` in `sheprd-client`). Other H1 kinds
already use handoff; do not count that as a new H2 regression. Conversely,
supporting only the four chat-convertible agents is insufficient for Teleport.

## Phone and web coverage

| ID | Capability | Baseline status and evidence | Responsible owner | Required acceptance / actual result |
| --- | --- | --- | --- | --- |
| P01 | Pair/authenticate/revoke; direct SSH/cloud pairing; push | **Implemented** `R/auth`, `R/control`, `R/push/terminals.rs`; direct host enrollment is distinct from desktop relaying | coordinator | Q05/Q07 pending: iOS and web, online/offline, revoke on unreachable host, desktop closed, no credential exposure |
| P02 | Home/repo/branch listing, saved tabs and external core document | **Implemented** `R/hub/core/{projection,saved,spaces,checkouts}.rs`; saved tabs retain membership, malformed document falls back | coordinator | Q02/Q05 pending: empty core, named H1 coexistence, labels and duplicate IDs, bounds/malformed document |
| P03 | Terminal screens/history/input/resize/close | **Implemented** `R/hub/core/{screen,hold,create}.rs`; shared bounded attachments and observer/driver transitions | coordinator | Q03/Q05 pending: two phones, desktop open/closed, observer dimensions, detach/expiry and loss, no input replay |
| P04 | Phone split/zoom/rename while desktop closed | **Partial** (2026-12-05) H2: `R/native/changes.rs::arrange` routes to `R/hub/core/arrange.rs` when Sheprd's saved-tabs lock is free; `R/web/terminal.rs` uses it too. tmux: saved tmux tabs (`tmux:tab:N`, named-session `tmux:local-tab:`) now use the same keeper: a running Sheprd makes the change, a closed one has the daemon edit the saved tab and start a split's shell in tmux (`R/hub/tmux/arrange.rs`, tests there); Show on Mac reaches tmux tabs; tmux chats list in their saved tab. Remaining: a tmux terminal no saved tab holds yet refuses with "open Sheprd once" (no daemon-owned tmux layout); `G/core_terminals/adopt.rs` adopts H2 own-layout terminals as `Panes::single`, losing phone grouping/names; external `herdr-app` tabs are intentionally refused | phone-layout | Q02/Q05 pending: stale heartbeat, saved-file concurrency, active pane, own-layout adoption, daemon restart, native/web routes and external-layout refusal; saved-tab reopen preserves edits |
| P05 | Create shell/chat/workspace/worktree without desktop | **Implemented** `R/hub/core/create.rs::open_worktree_chat` adds Git checkout, labels chat; ambiguous start retains checkout | remote-worktrees / chat-restore | Q04/Q05 pending: branch collision, no-home/invalid cwd, failed versus ambiguous spawn, adopt into desktop without duplicates |
| P06 | Standalone Git diff vs standalone GitHub PR/check/log | **Partial** Git fallback implemented in `R/native/changes/local.rs`; Checks returns empty default and CheckLog returns NoLog; PR badge cache depends on desktop | phone-prs | Q05 pending: no desktop cache, explicit auth, expiry/quota/offline errors, paired SSH/cloud, iOS capability display |
| P07 | Convert terminal agents, recover chat after loss | **Partial** phone conversion shares `C/convert.rs` for H2 and `sheprd_tmux::Tmux::convert` for tmux (`R/hub/convert.rs`, offered by `R/hub/tmux/project.rs`); recovery half **implemented**: phone H2 chats are kept (`keep:true`) and the phone service runs the H2 recovery sweep; tmux chats reopen through the phone service every 30 s with the desktop closed | agent-sessions / chat-restore | Q02/Q05 pending; B01 for conversion; native and web must report refusals honestly; iOS display of tmux offers unverified |
| P08 | Update machine from phone | **Partial** `R/control/app_update.rs` relays to a recent desktop process report; cannot update with app closed | coordinator | Q05/Q07 pending: stale report/new process refusal; distinguish desktop updater from remote host service setup |

## Exact upstream prerequisites

**B01 — atomic process-bound stop/send (blocked).** The baseline
`C/convert.rs::run` reads a terminal, then sends `core.keys(..., ["ctrl+c"])`,
then eventually `core.send`. These are separate requests. The pinned core's
`terminal.keys` has no expected foreground PID/status guard (`C/connection.rs::keys`
serializes only terminal and keys); `terminal.send` (`C/wire.rs::SendText`)
has a status guard, not a process identity guard (agent-sessions and Teleport
owners independently reported this contract). A shell/agent can change after
a client reread and before mutation. Required upstream contract: condition the
mutation atomically on terminal incarnation and foreground process identity
(including a reuse-resistant generation/start identity), plus expected status;
refuse without input on mismatch. Session discovery hooks can prove which
session a process reported, **not** that the process still owns input when
Ctrl+C or a launch line lands. A client-only reread is not acceptance evidence.
Track conversion and Teleport retirement separately until upstream tests prove
the conditional operation. External Herdr/core checkouts remain read-only.

Agent-sessions additionally inspected the installed `herdr-core schema`:
`terminal.keys` parameters are only caller/keys/terminal and have no
`status_mismatch` error; `terminal.send` accepts only an IdleOrWorking `if`
condition and may wait roughly three seconds for quiet before typing. Foreground
records have pid/name/argv/cwd, no process-birth identity; Status has no session.
The acceptance failures to test are a work/selection change after the final read
but before interrupt, and a replacement foreground program before send (including
that quiet interval). Preserve the schema/version artifact with any upstream fix.

**B02 — conditional chat restart (blocked guarantee).** `terminal.send` cannot
atomically fence process identity, cwd and recovery generation; no
`terminal.restart` contract is available in the pinned API according to the
chat-restore audit. Need a daemon-side conditional restart/claim or equivalent
atomic launch contract to prove a recovered idle shell cannot change ownership
before a resume command. Persistence and distinguishing explicit close from
loss are implementable app work; they do not alone establish safe exactly-once
restart. Record exact upstream version/PR and race tests when available.

**Integration prerequisites (implementable, not B01).** The app-owned reporters
and installers reported in pending #1285 must be installed
on the agent's actual host/config root and bind terminal/process/session with
explicit Sheprd provenance. Acceptance needs missing/stale/replaced bindings,
custom configuration directories, process reuse, remote host collisions and
agent restart. Do not reuse H1 integration installation as proof or guess the
latest session. Installation UX/CLI and documentation belong to agent-sessions.

## Runtime and CI QA ledger

Every feature owner must attach command/scenario, implementing head SHA, target
platform/host, expected and observed result, and artifact/log or test name to
the relevant IDs. “CI green” without the job/head is insufficient. All runtime
checks below are **pending** in this documentation audit; no desktop was driven.

| ID | Required scenario set | Rows | Result / accountable owner |
| --- | --- | --- | --- |
| Q01 | H2 only with H1 absent; H1 installed but stopped; both running; explicit socket/session; local, saved SSH, each supported cloud provider, WSL; verify no silent H1 fallback | D01–D05, W01–W09, W12 | Pending; each feature owner, coordinator assembles host coverage |
| Q02 | App quit/reopen, core restart, ACP loss, network reconnect, deliberate close, concurrent windows/phone; retain identity and no duplicate/replayed input | D01–D05, W06–W08, W11–W12, P02/P07 | Pending; distinguish process survival from resume |
| Q03 | Native narrow/long-label UI, focus/IME/popups, select/copy/scroll, image/file bounds, correct pane/host; light/dark when visual behavior changes | D02–D12, W06/W07/W13, P03 | Pending; coordinate shared desktop; headless layout is not native QA |
| Q04 | Cancel before/after each side effect; disconnect/timeout ambiguity; restart recovery; ownership-only cleanup; durable IDs and source retention until acknowledged arrival | D03/D05/D08/D11, W01–W05/W08–W10/W12, P05 | Pending; deterministic tests plus remote runtime |
| Q05 | iOS and web separately, desktop open/closed, local and directly paired SSH/cloud; permissions, refusal display, stale/offline, two clients, auth/cache bounds | W06/W07/W11, P01–P08 | Pending; neither desktop nor Rust tests certify iOS |
| Q06 | CLI help/parse before GUI, `--json`, `--window`, exit codes, correct caller scope, unsupported capability and existing confirmation dialogs | D12, W01/W02/W04/W05/W13/W14 | Pending; relevant executable CLI suites in CI |
| Q07 | macOS/Linux/Windows default and all-feature build/tests; platform-only cfg; service install/upgrade, bundled core/version, dependency presence | D01/D04/D09/D10, W03/W12, P01/P08 | Pending; original baseline fixes are on main `ad3fd4ca3`; #1266 is residual work, not a blanket dependency. Feature owners fix their regressions |
| Q08 | Full PR diff, exact head CI checks green, latest meaningful head Greptile 5/5, zero unresolved findings; no merge | All delivery rows | Pending per PR; review score is not feature/runtime acceptance |

Use repository recipes only with isolated explicit binaries/resources:
`just test-core /absolute/path/to/herdr-core`,
`just test-live /absolute/path/to/herdr`, `just test-gui /absolute/path/to/herdr`,
`just test-sidebar`, `just test-perf`. They are **not run by this docs audit**.
Do not stop a personal daemon or use the shared desktop unannounced. Long builds,
default/all-feature workspace suites and platform gates go to CI. Documentation
changes require path/command/link review and `git diff --check`; their results
belong in the docs PR QA checklist.

Documentation validation on this branch: `git diff --check` passed;
`website/tools/docs.py --check` passed (26 pages); `python -m unittest discover
-s website/tools -p 'test_docs.py'` passed (11 tests). The last two used an
isolated virtualenv with `pip install --require-hashes -r website/requirements.txt`
after the system Python correctly failed with missing `markdown`. No Rust,
native, remote, or iOS runtime suite was run by this audit. CI foundation #1266
was queried at `276bae9bf`: open, Workflow Security passed, Commit messages
queued; this is not a green full-CI result.

## Remaining recommendations and acceptance gate

1. D12 and P04 now have remote-browser and phone-layout owners: finish remote
   browser feedback/reload and verify existing desktop-closed layout routing.
   The stale README refusal is not evidence that all standalone layout is absent.
2. Keep D07/D08 and W07 independent of worktree parity: new owners file-images
   and remote-chats were assigned after source evidence was sent to coordinator.
3. Publish a per-capability unavailable reason to iOS/web and CLI; an empty
   success (notably P06 checks) must not imply the feature was verified.
4. Inventory legacy plugin contracts and all supported Teleport agents before
   calling explicit app-owned handler configuration “plugin parity.”
5. Record native/remote/iOS artifacts against the same commit that is proposed
   for delivery. An unrun case stays pending even after merge or 5/5 review.
6. Reaudit baseline rows when foundations land; preserve outstanding failures
   and upstream blockers rather than replacing the matrix with a completion
   percentage. **100% coverage is not currently established.**
