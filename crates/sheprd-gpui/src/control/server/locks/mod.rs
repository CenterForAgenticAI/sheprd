//! Control socket handlers and tick lifecycle for path-scoped tab file locks.
//!
//! Path canonicalization always runs on GPUI's background executor so the UI
//! thread never performs blocking filesystem I/O. Lock admission, Wait-For Graph
//! cycle detection, and liveness pruning run serialized on the app thread.

pub(crate) mod engine;
pub(crate) mod history;
pub(crate) mod path;
pub(crate) mod ui;

use self::{
    engine::{
        ClaimOutcome, ClaimRequest, LockTable, OwnerKey, OwnerMeta, ReleaseError, WaiterGuard,
    },
    path::{NormalizedPath, canonicalize_for_lock},
};
use crate::control::protocol::{
    Call, Caller, ErrorCode, Response,
    locks::{CLAIM_PROGRESS_SECONDS, LockEntry, LockOp, LockProvenance, Reply},
};
use crate::control::server::{Watches, in_free_window, main_windows, socket, valid_caller};
use crate::core_terminals::Host;
use gpui::App;
use sheprd_backend::RunState;
use sheprd_client::protocol::AgentStatus;
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

/// Pending force-unlock request awaiting user confirmation in the app window.
#[derive(Clone, Debug)]
pub(crate) struct PendingUnlock {
    pub endpoint: String,
    pub paths: Vec<NormalizedPath>,
    pub locks: Vec<LockEntry>,
}

/// Only local owners can reach this control socket. Remote snapshots must
/// never supply status or liveness for a local pane with the same ID.
#[derive(Default)]
struct LiveOwners {
    /// Daemons whose Herdr 1 snapshot is currently connected & populated.
    connected_daemons: HashSet<String>,
    /// Whether any window has a live herdr-core snapshot.
    core_connected: bool,
    owners: BTreeMap<OwnerKey, OwnerMeta>,
}

fn status_name(status: AgentStatus) -> &'static str {
    match status {
        AgentStatus::Idle => "idle",
        AgentStatus::Working => "working",
        AgentStatus::Blocked => "blocked",
        AgentStatus::Done => "done",
        AgentStatus::Unknown => "unknown",
    }
}

fn collect_live_owners(cx: &App) -> LiveOwners {
    let mut connected_daemons = HashSet::new();
    let mut core_connected = false;
    let mut owners = BTreeMap::new();

    for handle in main_windows(cx) {
        let _ = handle.read_with(cx, |view, _| {
            for (index, endpoint) in view.endpoints.iter().enumerate() {
                if endpoint.connection.target.is_remote() {
                    continue;
                }
                let live = if index == view.selected_endpoint {
                    &view.live
                } else {
                    &endpoint.live
                };
                if !live.status.is_connected() {
                    continue;
                }
                let Some(snapshot) = live.snapshot.as_deref() else {
                    continue;
                };
                let daemon = endpoint
                    .connection
                    .target
                    .socket_path()
                    .ok()
                    .and_then(|p| p.to_str().map(str::to_owned));
                if let Some(ref daemon_path) = daemon {
                    connected_daemons.insert(daemon_path.clone());
                }
                for pane in &snapshot.panes {
                    let agent = snapshot
                        .agents
                        .iter()
                        .find(|agent| agent.pane_id == pane.pane_id);
                    let tab_title = snapshot
                        .tabs
                        .iter()
                        .find(|tab| tab.tab_id == pane.tab_id)
                        .map(|tab| tab.label.clone())
                        .filter(|label| !label.is_empty());
                    let label = tab_title
                        .or_else(|| agent.and_then(|a| a.display_agent.clone()))
                        .or_else(|| agent.and_then(|a| a.agent.clone()))
                        .or_else(|| agent.and_then(|a| a.title.clone()))
                        .or_else(|| pane.label.clone());
                    let status = agent.map_or(AgentStatus::Unknown, |a| a.agent_status);
                    let meta = OwnerMeta {
                        label,
                        agent_status: Some(status_name(status).to_owned()),
                        blocked: status == AgentStatus::Blocked,
                    };
                    let key = OwnerKey {
                        daemon: daemon.clone(),
                        pane: Some(pane.pane_id.clone()),
                        terminal: None,
                    };
                    owners.insert(key, meta.clone());
                    // Also index without daemon path for callers that omitted HERDR_SOCKET_PATH.
                    owners
                        .entry(OwnerKey {
                            daemon: None,
                            pane: Some(pane.pane_id.clone()),
                            terminal: None,
                        })
                        .or_insert(meta);
                }
            }

            if let Some(store) = cx.try_global::<crate::browser::Store>() {
                core_connected |= view
                    .core_terminals
                    .host_backend(&Host::Local)
                    .is_some_and(|b| !b.core().is_lost());
                for tab in store.tabs().filter(|tab| tab.scope.is_local()) {
                    let Some(crate::browser::Location::CoreTerminal { panes, .. }) = &tab.location
                    else {
                        continue;
                    };
                    for terminal in panes.terminals() {
                        let info = view.core_terminals.reported(&Host::Local, terminal);
                        let running = info
                            .map(|i| matches!(i.state, RunState::Running))
                            .unwrap_or(true);
                        if !running {
                            continue;
                        }
                        let agent_status = info.map(|i| i.agent).unwrap_or(AgentStatus::Unknown);
                        let label = (!tab.title.is_empty())
                            .then(|| tab.title.clone())
                            .or_else(|| info.and_then(sheprd_core_client::agent_name));
                        let key = OwnerKey {
                            daemon: None,
                            pane: None,
                            terminal: Some(terminal.as_str().to_owned()),
                        };
                        // The store is shared, but not every window has a core snapshot.
                        if info.is_some() || !owners.contains_key(&key) {
                            owners.insert(
                                key,
                                OwnerMeta {
                                    label,
                                    agent_status: Some(status_name(agent_status).to_owned()),
                                    blocked: agent_status == AgentStatus::Blocked,
                                },
                            );
                        }
                    }
                }
            }
        });
    }

    LiveOwners {
        connected_daemons,
        core_connected,
        owners,
    }
}

fn lookup_owner_meta(live: &LiveOwners, owner: &OwnerKey) -> Option<OwnerMeta> {
    if let Some(meta) = live.owners.get(owner) {
        return Some(meta.clone());
    }
    // Fall back to terminal-only key when caller also carried daemon_socket.
    if let Some(terminal) = &owner.terminal {
        return live
            .owners
            .get(&OwnerKey {
                daemon: None,
                pane: None,
                terminal: Some(terminal.clone()),
            })
            .cloned();
    }
    None
}

fn is_owner_live(live: &LiveOwners, owner: &OwnerKey) -> bool {
    if lookup_owner_meta(live, owner).is_some() {
        return true;
    }
    if let Some(terminal) = &owner.terminal {
        let _ = terminal;
        // Only prune a core terminal when a core backend is actually connected.
        return !live.core_connected;
    }
    if let Some(daemon) = &owner.daemon {
        return !live.connected_daemons.contains(daemon);
    }
    live.connected_daemons.is_empty()
}

/// Runs on every 50ms control-server tick: prunes expired leases and closed
/// panes, syncs live agent statuses (including auto-releasing Hook locks on
/// Working -> Idle/Done transitions), and notifies open windows whenever lock
/// or waiter state changed so tab badges refresh immediately.
pub(super) fn tick(cx: &mut App) {
    let now = Instant::now();
    let table = cx.default_global::<LockTable>();
    table.prune_expired(now);
    if table.needs_owner_sync() {
        let live = collect_live_owners(cx);
        let table = cx.default_global::<LockTable>();
        table.prune_dead_owners(|owner| is_owner_live(&live, owner), now);
        table.sync_owner_states(|owner| lookup_owner_meta(&live, owner), now);
    }
    if cx.default_global::<LockTable>().take_ui_changed() {
        for win in main_windows(cx) {
            let _ = win.update(cx, |_, _, cx| cx.notify());
        }
    }
}

/// Drains pending lock events for `events.rs`.
pub(super) fn drain_events(cx: &mut App) -> Vec<engine::LockEvent> {
    if cx.has_global::<LockTable>() {
        cx.global_mut::<LockTable>().drain_events()
    } else {
        Vec::new()
    }
}

/// Shared slot populated by the background path-canonicalization task.
type ResolvedPathsSlot = Rc<RefCell<Option<Result<Vec<NormalizedPath>, String>>>>;

/// Canonicalizes `raw_paths` on the background executor and writes the result
/// into `slot` so a parked `Watch` picks it up without blocking the UI thread.
fn spawn_canonicalize(raw_paths: Vec<String>, cx: &mut App) -> ResolvedPathsSlot {
    let slot = Rc::new(RefCell::new(None));
    let filled = Rc::clone(&slot);
    let task = cx.background_executor().spawn(async move {
        let mut out = Vec::with_capacity(raw_paths.len());
        for raw in raw_paths {
            let norm = canonicalize_for_lock(&PathBuf::from(&raw))
                .map_err(|error| format!("Cannot resolve lock path {raw}: {error}"))?;
            out.push(norm);
        }
        Ok(out)
    });
    cx.spawn(async move |_| {
        let result = task.await;
        *filled.borrow_mut() = Some(result);
    })
    .detach();
    slot
}

pub(super) fn serve(
    call: Call<LockOp>,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let Call { caller, op } = call;
    if !valid_caller(&caller) {
        incoming.respond(Response::error(
            ErrorCode::InvalidRequest,
            "Invalid workspace, pane, or daemon",
        ));
        return;
    }
    if let Err(message) = op.validate() {
        incoming.respond(Response::error(ErrorCode::InvalidRequest, message));
        return;
    }
    // The control socket and filesystem being canonicalized are local. A bare
    // HC_TERMINAL_ID is unique only within this core, not across the SSH tabs
    // in the window store. Daemon sockets distinguish owners, not filesystems.
    let endpoint = crate::endpoint::LOCAL.to_owned();
    match op {
        LockOp::Claim {
            paths,
            wait_seconds,
            reason,
            provenance,
        } => serve_claim(
            caller,
            endpoint,
            paths,
            wait_seconds,
            reason,
            provenance,
            incoming,
            watches,
            cx,
        ),
        LockOp::Release {
            paths,
            all,
            hook_only,
        } => serve_release(
            caller, endpoint, paths, all, hook_only, incoming, watches, cx,
        ),
        LockOp::List {
            all,
            root,
            include_recent,
        } => serve_list(endpoint, all, root, include_recent, incoming, watches, cx),
        LockOp::Check { paths } => serve_check(caller, endpoint, paths, incoming, watches, cx),
        LockOp::Unlock { paths, force: _ } => {
            serve_unlock(caller, endpoint, paths, incoming, watches, cx)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn serve_claim(
    caller: Caller,
    endpoint: String,
    raw_paths: Vec<String>,
    wait_seconds: u64,
    reason: Option<String>,
    provenance: LockProvenance,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let Some(owner) = OwnerKey::from_caller(&caller) else {
        incoming.respond(Response::error(
            ErrorCode::InvalidRequest,
            "Claim locks from a Herdr pane or herdr-core terminal",
        ));
        return;
    };

    let pending = PendingClaim {
        endpoint,
        owner,
        provenance,
        reason,
        received: incoming.received_at(),
        wait_seconds,
    };
    let slot = spawn_canonicalize(raw_paths, cx);
    let mut waiting: Option<WaitingClaim> = None;
    watches.add(
        incoming,
        Duration::from_secs(wait_seconds + 5),
        move |cx| {
            if let Some(claim) = &mut waiting {
                return claim.poll(cx.default_global::<LockTable>(), Instant::now());
            }
            let paths = match slot.borrow_mut().take()? {
                Ok(paths) => paths,
                Err(message) => return Some(Response::error(ErrorCode::InvalidRequest, message)),
            };
            let live = collect_live_owners(cx);
            pending.admit(
                cx.default_global::<LockTable>(),
                &live,
                paths,
                Instant::now(),
                &mut waiting,
            )
        },
        Response::error(ErrorCode::Busy, "Timed out waiting for file lock"),
        cx,
    );
}

struct PendingClaim {
    endpoint: String,
    owner: OwnerKey,
    provenance: LockProvenance,
    reason: Option<String>,
    received: Instant,
    wait_seconds: u64,
}

impl PendingClaim {
    /// Path resolution may outlive the requesting pane or the wait budget.
    /// Recheck both against the snapshot taken after resolution.
    fn admit(
        &self,
        table: &mut LockTable,
        live: &LiveOwners,
        paths: Vec<NormalizedPath>,
        now: Instant,
        waiting: &mut Option<WaitingClaim>,
    ) -> Option<Response> {
        let Self {
            endpoint,
            owner,
            provenance,
            reason,
            received,
            wait_seconds,
        } = self;
        let deadline = *received + Duration::from_secs(*wait_seconds);
        let owner_meta = match lookup_owner_meta(live, owner) {
            Some(meta) => meta,
            None if is_owner_live(live, owner) => OwnerMeta::default(),
            None => {
                return Some(Response::error(
                    ErrorCode::NotFound,
                    "The requesting pane is no longer active",
                ));
            }
        };
        if *wait_seconds > 0 && now >= deadline {
            return Some(Response::error(
                ErrorCode::Busy,
                "Lock wait elapsed before admission",
            ));
        }
        match table.try_claim(
            ClaimRequest {
                endpoint: endpoint.clone(),
                owner: owner.clone(),
                owner_meta: owner_meta.clone(),
                paths: paths.clone(),
                provenance: *provenance,
                reason: reason.clone(),
                ttl: ClaimRequest::default_ttl(),
                waiter: None,
            },
            now,
        ) {
            ClaimOutcome::Granted(locks) => Some(Response::Lock {
                reply: Reply::Claimed {
                    locks,
                    waited: false,
                },
            }),
            ClaimOutcome::CapacityFull => Some(Response::error(
                ErrorCode::Busy,
                "Too many active file locks",
            )),
            ClaimOutcome::Conflict {
                conflicts,
                queued_behind,
                any_holder_blocked,
            } => {
                if *wait_seconds == 0 {
                    return Some(Response::error(
                        ErrorCode::Busy,
                        LockTable::format_conflict(&conflicts, &queued_behind, any_holder_blocked),
                    ));
                }
                match table.register_waiter(endpoint, owner.clone(), owner_meta, paths, now) {
                    Ok(guard) => {
                        *waiting = Some(WaitingClaim {
                            progress_chunk: *wait_seconds == CLAIM_PROGRESS_SECONDS,
                            guard,
                            revision: table.revision,
                            deadline,
                            provenance: *provenance,
                            reason: reason.clone(),
                        });
                        None
                    }
                    Err(report) => Some(Response::error(
                        ErrorCode::Deadlock,
                        report.format_message(),
                    )),
                }
            }
        }
    }
}

/// The table already tracks this waiter's paths and refreshes its metadata
/// once per tick. Only a change in the table can make a blocked claim succeed.
struct WaitingClaim {
    progress_chunk: bool,
    guard: WaiterGuard,
    revision: u64,
    deadline: Instant,
    provenance: LockProvenance,
    reason: Option<String>,
}

impl WaitingClaim {
    fn poll(&mut self, table: &mut LockTable, now: Instant) -> Option<Response> {
        if self.revision == table.revision && now < self.deadline {
            return None;
        }
        let Some(waiter) = table.waiter(&self.guard) else {
            return Some(Response::error(
                ErrorCode::NotFound,
                "Lock waiter is no longer active",
            ));
        };
        if now >= self.deadline {
            // A delayed UI tick may see a release after the deadline. Report
            // current blockers without granting the expired attempt.
            let (conflicts, _, queued) = table.blockers_for(
                &waiter.endpoint,
                &waiter.owner,
                &waiter.paths,
                Some(waiter.sequence),
                now,
            );
            if self.progress_chunk {
                table.keep_place_for_retry(&self.guard, self.deadline);
            }
            let message = if conflicts.is_empty() && queued.is_empty() {
                "Lock wait elapsed".to_owned()
            } else {
                LockTable::format_conflict(
                    &conflicts,
                    &queued,
                    conflicts.iter().any(|c| c.holder.blocked),
                )
            };
            return Some(Response::error(ErrorCode::Busy, message));
        }
        let request = ClaimRequest {
            endpoint: waiter.endpoint.clone(),
            owner: waiter.owner.clone(),
            owner_meta: waiter.owner_meta.clone(),
            paths: waiter.paths.clone(),
            provenance: self.provenance,
            reason: self.reason.clone(),
            ttl: ClaimRequest::default_ttl(),
            waiter: Some(&self.guard),
        };
        self.revision = table.revision;
        match table.try_claim(request, now) {
            ClaimOutcome::Granted(locks) => Some(Response::Lock {
                reply: Reply::Claimed {
                    locks,
                    waited: true,
                },
            }),
            ClaimOutcome::CapacityFull => Some(Response::error(
                ErrorCode::Busy,
                "Too many active file locks",
            )),
            ClaimOutcome::Conflict { .. } => None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn serve_release(
    caller: Caller,
    endpoint: String,
    raw_paths: Vec<String>,
    all: bool,
    hook_only: bool,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let Some(owner) = OwnerKey::from_caller(&caller) else {
        incoming.respond(Response::error(
            ErrorCode::InvalidRequest,
            "Release locks from a Herdr pane or herdr-core terminal",
        ));
        return;
    };
    if all {
        let now = Instant::now();
        let response = match cx.default_global::<LockTable>().release(
            Some(&endpoint),
            &owner,
            &[],
            true,
            hook_only,
            now,
        ) {
            Ok(paths) => Response::Lock {
                reply: Reply::Released { paths },
            },
            Err(ReleaseError::OwnedByOther(msg)) => Response::error(ErrorCode::Busy, msg),
        };
        incoming.respond(response);
        return;
    }

    let slot = spawn_canonicalize(raw_paths, cx);
    watches.add(
        incoming,
        Duration::from_secs(5),
        move |cx| {
            let resolved = slot.borrow_mut().take()?;
            let paths = match resolved {
                Ok(paths) => paths,
                Err(message) => return Some(Response::error(ErrorCode::InvalidRequest, message)),
            };
            let now = Instant::now();
            Some(
                match cx.default_global::<LockTable>().release(
                    Some(&endpoint),
                    &owner,
                    &paths,
                    false,
                    hook_only,
                    now,
                ) {
                    Ok(paths) => Response::Lock {
                        reply: Reply::Released { paths },
                    },
                    Err(ReleaseError::OwnedByOther(msg)) => Response::error(ErrorCode::Busy, msg),
                },
            )
        },
        Response::error(ErrorCode::Timeout, "Timed out resolving lock paths"),
        cx,
    );
}

fn serve_list(
    endpoint: String,
    all: bool,
    root: Option<String>,
    include_recent: bool,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let Some(root_raw) = root.filter(|_| !all) else {
        let now = Instant::now();
        let table = cx.default_global::<LockTable>();
        let (locks, waiters) = table.list(&endpoint, None, all, now);
        let recent = if include_recent {
            table.recent(&endpoint, None, all, now)
        } else {
            Vec::new()
        };
        incoming.respond(Response::Lock {
            reply: Reply::Listed {
                locks,
                waiters,
                recent,
            },
        });
        return;
    };

    let slot = spawn_canonicalize(vec![root_raw], cx);
    watches.add(
        incoming,
        Duration::from_secs(5),
        move |cx| {
            let resolved = slot.borrow_mut().take()?;
            let root = match resolved {
                Ok(mut paths) => paths.pop(),
                Err(message) => return Some(Response::error(ErrorCode::InvalidRequest, message)),
            };
            let now = Instant::now();
            let table = cx.default_global::<LockTable>();
            let (locks, waiters) = table.list(&endpoint, root.as_ref(), false, now);
            let recent = if include_recent {
                table.recent(&endpoint, root.as_ref(), false, now)
            } else {
                Vec::new()
            };
            Some(Response::Lock {
                reply: Reply::Listed {
                    locks,
                    waiters,
                    recent,
                },
            })
        },
        Response::error(ErrorCode::Timeout, "Timed out resolving checkout root"),
        cx,
    );
}

fn serve_check(
    caller: Caller,
    endpoint: String,
    raw_paths: Vec<String>,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let owner = OwnerKey::from_caller(&caller);
    let slot = spawn_canonicalize(raw_paths, cx);
    watches.add(
        incoming,
        Duration::from_secs(5),
        move |cx| {
            let resolved = slot.borrow_mut().take()?;
            let paths = match resolved {
                Ok(paths) => paths,
                Err(message) => return Some(Response::error(ErrorCode::InvalidRequest, message)),
            };
            let now = Instant::now();
            let table = cx.default_global::<LockTable>();
            let conflicts = table.check(&endpoint, owner.as_ref(), &paths, now);
            let recent = table.recent_for(&endpoint, owner.as_ref(), &paths, now);
            Some(Response::Lock {
                reply: Reply::Checked {
                    available: conflicts.is_empty(),
                    conflicts,
                    recent,
                },
            })
        },
        Response::error(ErrorCode::Timeout, "Timed out resolving lock paths"),
        cx,
    );
}

fn serve_unlock(
    caller: Caller,
    endpoint: String,
    raw_paths: Vec<String>,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let owner = OwnerKey::from_caller(&caller);
    let slot = spawn_canonicalize(raw_paths, cx);
    watches.add(
        incoming,
        Duration::from_secs(5),
        move |cx| {
            let resolved = slot.borrow_mut().take()?;
            let paths = match resolved {
                Ok(paths) => paths,
                Err(message) => return Some(Response::error(ErrorCode::InvalidRequest, message)),
            };
            let now = Instant::now();
            let (matching, caller_owns_all) = cx.default_global::<LockTable>().matching_for_unlock(
                &endpoint,
                owner.as_ref(),
                &paths,
                now,
            );
            if matching.is_empty() {
                return Some(Response::error(
                    ErrorCode::NotFound,
                    "No active lock matches those paths",
                ));
            }
            if caller_owns_all {
                let removed = cx
                    .default_global::<LockTable>()
                    .force_unlock(&endpoint, &paths, now);
                return Some(Response::Lock {
                    reply: Reply::Unlocked {
                        message: format!("Unlocked {} path(s)", removed.len()),
                        paths: removed,
                        pending_confirmation: false,
                    },
                });
            }
            let pending = PendingUnlock {
                endpoint: endpoint.clone(),
                paths: paths.clone(),
                locks: matching.clone(),
            };
            let matched_paths: Vec<String> = matching.into_iter().map(|l| l.path).collect();
            let count = matched_paths.len();
            Some(in_free_window(&caller, cx, move |view, window, cx| {
                if view.ask_to_unlock_locks(pending, window, cx) {
                    super::work::bring_forward(window, cx);
                    Response::Lock {
                        reply: Reply::Unlocked {
                            paths: matched_paths,
                            pending_confirmation: true,
                            message: format!(
                                "Confirm breaking {count} lock(s) in the Sheprd window"
                            ),
                        },
                    }
                } else {
                    Response::error(
                        ErrorCode::WindowBusy,
                        "A dialog is open in the window; close it first",
                    )
                }
            }))
        },
        Response::error(ErrorCode::Timeout, "Timed out resolving lock paths"),
        cx,
    );
}

#[cfg(test)]
mod tests;
