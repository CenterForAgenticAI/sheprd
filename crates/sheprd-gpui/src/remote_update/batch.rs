//! Updating Sheprd across a whole fleet or every connected machine (and this
//! computer) in one confirmation. Remote install requests go out first; when
//! this computer is included, its own update starts only after every remote
//! request has returned so quitting never aborts an in-flight SSH command.
// i18n: migrated

use super::{Dialog, Error, HostUpdate, Phase};
use crate::{
    APP_VERSION, SheprdWindow,
    automations::Machine,
    control::protocol::hosts::{UpdateSkipped, UpdateTarget},
    fleet::{Fleet, Standing},
    menu::Page,
    updater::{Disabled, State},
};
use gpui::{App, Context, Global, Window};
use sheprd_remote_control::control::fleet::{HostKind, HostView, View};
use std::collections::{HashMap, HashSet};

/// App-wide tracker for in-flight remote `update install` requests across all
/// windows, so a local Sheprd update never starts and restarts the app while
/// any remote SSH install request (from this batch, an earlier single-host
/// update, or another window) is still being delivered.
#[derive(Default)]
struct InFlightRemoteUpdates {
    next_id: u64,
    active: HashSet<u64>,
    local_requested: bool,
}

impl Global for InFlightRemoteUpdates {}

/// Registers an in-flight remote install request and returns its unique id.
pub(super) fn begin_in_flight(cx: &mut App) -> u64 {
    let state = cx.default_global::<InFlightRemoteUpdates>();
    state.next_id = state.next_id.wrapping_add(1);
    let id = state.next_id;
    state.active.insert(id);
    id
}

/// Marks request `id` finished (idempotent). Once every in-flight remote
/// install request across all windows has completed, triggers any queued
/// local Sheprd update.
pub(super) fn finish_in_flight(id: u64, cx: &mut App) {
    if !cx.has_global::<InFlightRemoteUpdates>() {
        return;
    }
    let trigger = {
        let state = cx.global_mut::<InFlightRemoteUpdates>();
        if !state.active.remove(&id) {
            return;
        }
        if state.active.is_empty() && state.local_requested {
            state.local_requested = false;
            true
        } else {
            false
        }
    };
    if trigger {
        let _ = crate::remote::Supervisor::request_update(cx);
        cx.refresh_windows();
    }
}

/// Requests this computer's own update once no remote install request is in
/// flight across any window (or immediately if none are in flight).
pub(super) fn request_local_when_idle(cx: &mut App) {
    let trigger = {
        let state = cx.default_global::<InFlightRemoteUpdates>();
        if state.active.is_empty() {
            state.local_requested = false;
            true
        } else {
            state.local_requested = true;
            false
        }
    };
    if trigger {
        let _ = crate::remote::Supervisor::request_update(cx);
    }
}

/// Whether a confirmed batch update is currently waiting for in-flight remote
/// install requests to finish before starting this computer's update.
pub(crate) fn local_update_pending(cx: &App) -> bool {
    cx.try_global::<InFlightRemoteUpdates>()
        .is_some_and(|state| state.local_requested)
}

#[cfg(test)]
pub(super) fn in_flight_count(cx: &App) -> usize {
    cx.try_global::<InFlightRemoteUpdates>()
        .map_or(0, |state| state.active.len())
}

/// Which machines a batch update covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Every reachable computer and Sheprd host in the fleet, plus this computer.
    Fleet,
    /// Every connected machine running Sheprd, plus this computer.
    Everywhere,
}

/// One machine that will be asked to update once confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BatchItem {
    pub(crate) machine: Machine,
    pub(crate) label: String,
    pub(crate) current: Option<String>,
    pub(crate) latest: Option<String>,
    /// True when the machine already knows a newer release is available;
    /// false when it will check and update only if newer.
    pub(crate) offered: bool,
}

/// One machine left out of a batch update, with why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BatchSkipped {
    pub(crate) label: String,
    pub(crate) reason: String,
}

/// A planned batch update ready to confirm or run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Batch {
    pub(crate) scope: Scope,
    /// Remote machines first, then this computer (`Machine::Local`) last.
    pub(crate) items: Vec<BatchItem>,
    pub(crate) skipped: Vec<BatchSkipped>,
}

impl Batch {
    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn offered_count(&self) -> usize {
        self.items.iter().filter(|item| item.offered).count()
    }

    pub(crate) fn includes_local(&self) -> bool {
        self.items.iter().any(|item| item.machine.is_local())
    }

    pub(crate) fn to_protocol(&self) -> (Vec<UpdateTarget>, Vec<UpdateSkipped>) {
        let targets = self
            .items
            .iter()
            .map(|item| UpdateTarget {
                host: item.label.clone(),
                local: item.machine.is_local(),
                current: item.current.clone(),
                latest: item.latest.clone(),
                offered: item.offered,
            })
            .collect();
        let skipped = self
            .skipped
            .iter()
            .map(|item| UpdateSkipped {
                host: item.label.clone(),
                reason: item.reason.clone(),
            })
            .collect();
        (targets, skipped)
    }
}

/// Snapshot of fleet-wide Sheprd updates for Settings > Fleet.
#[derive(Clone, Debug)]
pub(crate) struct FleetUpdateSummary {
    pub(crate) batch: Batch,
    /// Fleet machines currently downloading, installing, or restarting.
    pub(crate) updating: usize,
    /// Fleet machines whose last update attempt failed.
    pub(crate) failed: usize,
}

impl FleetUpdateSummary {
    pub(crate) fn offered(&self) -> usize {
        self.batch.offered_count()
    }
}

/// Running Sheprd version and update status for one fleet host, shown on its
/// row in Settings > Fleet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FleetHostStatus {
    pub(crate) current: Option<String>,
    pub(crate) latest: Option<String>,
    pub(crate) state: FleetHostUpdateState,
}

/// Update status of one fleet host's Sheprd.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FleetHostUpdateState {
    UpdateAvailable,
    Updating,
    UpToDate,
    Failed,
    Unknown,
}

fn remote_host_status(host: &HostUpdate) -> Option<FleetHostStatus> {
    let remote = host.remote();
    if let Some(install) = &host.install {
        let state = if install.failed.is_some() {
            FleetHostUpdateState::Failed
        } else {
            FleetHostUpdateState::Updating
        };
        return Some(FleetHostStatus {
            current: remote
                .and_then(|r| r.current.clone())
                .or_else(|| install.from.clone()),
            latest: remote.and_then(|r| r.latest.clone()),
            state,
        });
    }
    let remote = remote?;
    let state = match remote.phase {
        Phase::Offered => FleetHostUpdateState::UpdateAvailable,
        Phase::Working(_) | Phase::Authorizing | Phase::Rejected => FleetHostUpdateState::Updating,
        Phase::Current => FleetHostUpdateState::UpToDate,
        Phase::Failed => FleetHostUpdateState::Failed,
        Phase::Off | Phase::Idle => FleetHostUpdateState::Unknown,
    };
    Some(FleetHostStatus {
        current: remote.current.clone(),
        latest: (state == FleetHostUpdateState::UpdateAvailable)
            .then(|| remote.latest.clone())
            .flatten(),
        state,
    })
}

fn local_host_status(state: &State, pending_local: bool) -> FleetHostStatus {
    let (update_state, latest) = if pending_local {
        (FleetHostUpdateState::Updating, None)
    } else {
        match state {
            State::Available { version, .. }
            | State::Ready { version }
            | State::Homebrew { version, .. }
            | State::Restart { version } => {
                (FleetHostUpdateState::UpdateAvailable, Some(version.clone()))
            }
            State::Checking
            | State::Downloading { .. }
            | State::Installing
            | State::Upgrading { .. }
            | State::Restarting
            | State::Cancelling => (FleetHostUpdateState::Updating, None),
            State::Current => (FleetHostUpdateState::UpToDate, None),
            State::Error(_) => (FleetHostUpdateState::Failed, None),
            State::Idle | State::Disabled(_) => (FleetHostUpdateState::Unknown, None),
        }
    };
    FleetHostStatus {
        current: Some(APP_VERSION.to_owned()),
        latest,
        state: update_state,
    }
}

fn is_local_fleet_host(view: &View, host: &HostView) -> bool {
    (host.kind == HostKind::Member && host.added_by == view.me)
        || view.hosted.as_deref() == Some(host.id.as_str())
}

enum RemoteVerdict {
    Eligible(BatchItem),
    Skipped(String),
    Ignore,
}

fn classify_remote(host: &HostUpdate, include_missing: bool) -> RemoteVerdict {
    if host.install.is_some() {
        if !host.startable() {
            return RemoteVerdict::Skipped("already updating".into()); // i18n: data
        }
        let remote = host.remote();
        return RemoteVerdict::Eligible(BatchItem {
            machine: host.machine.clone(),
            label: host.label.clone(),
            current: remote.and_then(|r| r.current.clone()),
            latest: remote.and_then(|r| r.latest.clone()),
            offered: remote.is_some_and(|r| r.phase == Phase::Offered),
        });
    }
    match &host.read {
        None => RemoteVerdict::Skipped("not read yet; try again shortly".into()), // i18n: data
        Some(Err(error)) if matches!(**error, Error::Missing) => {
            if include_missing {
                RemoteVerdict::Skipped(error.to_string())
            } else {
                RemoteVerdict::Ignore
            }
        }
        Some(Err(error)) => RemoteVerdict::Skipped(error.to_string()),
        Some(Ok(remote)) => match remote.phase {
            Phase::Offered => RemoteVerdict::Eligible(BatchItem {
                machine: host.machine.clone(),
                label: host.label.clone(),
                current: remote.current.clone(),
                latest: remote.latest.clone(),
                offered: true,
            }),
            Phase::Current | Phase::Idle | Phase::Failed => RemoteVerdict::Eligible(BatchItem {
                machine: host.machine.clone(),
                label: host.label.clone(),
                current: remote.current.clone(),
                latest: None,
                offered: false,
            }),
            Phase::Working(_) | Phase::Authorizing | Phase::Rejected => {
                RemoteVerdict::Skipped("already updating".into()) // i18n: data
            }
            Phase::Off => RemoteVerdict::Skipped(
                host.note()
                    .unwrap_or_else(|| "updates are off in that build".into()), // i18n: data
            ),
        },
    }
}

fn classify_local(
    label: String,
    state: &State,
    latest: Option<&str>,
    pending_local: bool,
) -> Result<BatchItem, BatchSkipped> {
    if pending_local {
        return Err(BatchSkipped {
            label,
            reason: "already updating".into(), // i18n: data
        });
    }
    match state {
        State::Available { version, .. }
        | State::Ready { version }
        | State::Homebrew { version, .. }
        | State::Restart { version } => Ok(BatchItem {
            machine: Machine::Local,
            label,
            current: Some(APP_VERSION.to_owned()),
            latest: Some(version.clone()),
            offered: true,
        }),
        State::Current | State::Idle | State::Error(_) => Ok(BatchItem {
            machine: Machine::Local,
            label,
            current: Some(APP_VERSION.to_owned()),
            latest: latest.map(str::to_owned),
            offered: false,
        }),
        State::Checking
        | State::Downloading { .. }
        | State::Installing
        | State::Upgrading { .. }
        | State::Restarting
        | State::Cancelling => Err(BatchSkipped {
            label,
            reason: "already updating".into(), // i18n: data
        }),
        State::Disabled(reason) => Err(BatchSkipped {
            label,
            reason: format!("updates are off in this build: {reason}"), // i18n: data
        }),
    }
}

/// Whether `host` is a remote Sheprd host in `view` (neither a plain SSH
/// agent nor this computer's own host entry).
fn is_remote_fleet_sheprd(view: &View, host: &HostView) -> bool {
    if host.kind == HostKind::Agent {
        return false;
    }
    if host.kind == HostKind::Member && host.added_by == view.me {
        return false;
    }
    if view.hosted.as_deref() == Some(host.id.as_str()) {
        return false;
    }
    true
}

/// Ranks two `HostUpdate` candidates that reach the same fleet host (e.g.
/// direct SSH and relay SSH): prefer an active update (in-flight install or
/// `Phase::Working`) over `Phase::Offered`, and any good read over an error
/// or unread entry.
fn candidate_rank(host: &HostUpdate) -> u8 {
    if host.following() {
        return 6;
    }
    match &host.read {
        Some(Ok(remote)) if remote.phase.busy() => 5,
        Some(Ok(remote)) if remote.phase == Phase::Offered => 4,
        Some(Ok(remote)) if remote.phase != Phase::Off => 3,
        Some(Ok(_)) => 2,
        Some(Err(_)) => 1,
        None => 0,
    }
}

/// Whether `candidate` should replace `prev` when two SSH routes reach the
/// same fleet host. Active local installs always win; between a passive
/// `Phase::Working` read and another good read (such as `Phase::Offered`
/// after a release check completes), the fresher read wins when timestamps
/// differ.
fn prefer_candidate(candidate: &HostUpdate, prev: &HostUpdate) -> bool {
    let cand_active = candidate.following();
    let prev_active = prev.following();
    if cand_active != prev_active {
        return cand_active;
    }
    if !cand_active
        && let (Some(Ok(c)), Some(Ok(p))) = (&candidate.read, &prev.read)
        && matches!(c.phase, Phase::Working(_)) != matches!(p.phase, Phase::Working(_))
        && let (Some(c_at), Some(p_at)) = (candidate.read_at, prev.read_at)
        && c_at != p_at
    {
        return c_at > p_at;
    }
    match candidate_rank(candidate).cmp(&candidate_rank(prev)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => candidate.read_at > prev.read_at,
    }
}

impl SheprdWindow {
    /// Reads the active updater's state: this window's own unless it is a
    /// secondary window, in which case the primary updater window is read.
    pub(crate) fn local_update_state(&self, cx: &App) -> (State, Option<String>) {
        if !matches!(self.updater.state(), State::Disabled(Disabled::Secondary)) {
            return (
                self.updater.state().clone(),
                self.updater.latest_version().map(str::to_owned),
            );
        }
        let mut windows = crate::window::main_window::MainWindow::all(cx);
        windows.sort_by_key(|handle| handle.window_id().as_u64());
        for handle in windows {
            if self.update_window.belongs_to(handle.window_id()) {
                continue;
            }
            if let Ok(found) = handle.read_with(cx, |view, _| {
                (!matches!(view.updater.state(), State::Disabled(Disabled::Secondary))).then(|| {
                    (
                        view.updater.state().clone(),
                        view.updater.latest_version().map(str::to_owned),
                    )
                })
            }) && let Some(pair) = found
            {
                return pair;
            }
        }
        (
            self.updater.state().clone(),
            self.updater.latest_version().map(str::to_owned),
        )
    }

    fn local_update_label(&self, view: Option<&View>) -> String {
        if let Some(name) = view.and_then(|view| {
            view.members
                .iter()
                .find(|member| member.id == view.me)
                .map(|member| member.name.clone())
        }) {
            return name;
        }
        self.endpoints
            .iter()
            .find(|endpoint| Machine::of(&endpoint.connection.target) == Some(Machine::Local))
            .map_or_else(
                || crate::i18n::fl!("automations-this-computer"),
                |endpoint| endpoint.label.clone(),
            )
    }

    /// Which fleet host in `view` a tracked remote `HostUpdate` matches, if
    /// any: `Some(Some(host_id))` when matched to a specific `HostView`,
    /// `Some(None)` when proven `Standing::Member` without a recorded host id,
    /// and `None` when outside the fleet.
    fn fleet_match<'a>(
        &self,
        host: &HostUpdate,
        fleet_hosts: &[&'a HostView],
        cx: &App,
    ) -> Option<Option<&'a str>> {
        let mut endpoint_ids: Vec<&str> = self
            .endpoints
            .iter()
            .filter(|endpoint| {
                endpoint.enabled
                    && Machine::of(&endpoint.connection.target) == Some(host.machine.clone())
            })
            .map(|endpoint| endpoint.id.as_str())
            .collect();
        if let Some(id) = host.endpoint.as_deref()
            && !endpoint_ids.contains(&id)
        {
            endpoint_ids.push(id);
        }
        for ep_id in &endpoint_ids {
            if let Some(proven) = Fleet::host_id(cx, ep_id)
                && let Some(hv) = fleet_hosts.iter().find(|hv| hv.id == proven)
            {
                return Some(Some(hv.id.as_str()));
            }
            if let Some(profile) = crate::endpoint::saved_profile_id(ep_id)
                && let Some(hv) = fleet_hosts
                    .iter()
                    .find(|hv| crate::fleet::saved::device_id(&hv.id).as_deref() == Some(profile))
            {
                return Some(Some(hv.id.as_str()));
            }
        }
        if let Machine::Ssh(target) = &host.machine
            && let Some(hv) = fleet_hosts
                .iter()
                .find(|hv| hv.target.as_deref() == Some(target.as_str()))
        {
            return Some(Some(hv.id.as_str()));
        }
        if endpoint_ids
            .iter()
            .any(|ep_id| Fleet::standing(cx, ep_id) == Standing::Member)
        {
            return Some(None);
        }
        None
    }

    /// Direct SSH and a relay can both reach the same updater. Use only
    /// proven identities to combine them, never a display name.
    pub(crate) fn update_hosts(&self, cx: &App) -> Vec<&HostUpdate> {
        let ids = Fleet::proven_host_ids(cx);
        let mut rows: Vec<&HostUpdate> = Vec::new();
        let mut positions = HashMap::new();
        for host in &self.remote_updates.hosts {
            if let Some(id) = host.endpoint.as_ref().and_then(|ep| ids.get(ep)) {
                let index: usize = *positions.entry(id).or_insert(rows.len());
                if let Some(previous) = rows.get_mut(index) {
                    if prefer_candidate(host, previous) {
                        *previous = host;
                    }
                    continue;
                }
            }
            rows.push(host);
        }
        rows
    }

    /// Plans a batch update across `scope` without starting anything.
    pub(crate) fn plan_batch_remote_update(
        &self,
        scope: Scope,
        fleet_view: Option<&View>,
        cx: &App,
    ) -> Batch {
        let mut items = Vec::new();
        let mut skipped = Vec::new();
        match scope {
            Scope::Everywhere => {
                for host in self.update_hosts(cx) {
                    match classify_remote(host, false) {
                        RemoteVerdict::Eligible(item) => items.push(item),
                        RemoteVerdict::Skipped(reason) => skipped.push(BatchSkipped {
                            label: host.label.clone(),
                            reason,
                        }),
                        RemoteVerdict::Ignore => {}
                    }
                }
            }
            Scope::Fleet => {
                if let Some(view) = fleet_view {
                    let fleet_hosts: Vec<&HostView> = view
                        .hosts
                        .iter()
                        .filter(|host| is_remote_fleet_sheprd(view, host))
                        .collect();
                    // Deduplicate fleet hosts reachable over both direct and relay SSH.
                    let mut by_host_id: HashMap<&str, usize> = HashMap::new();
                    let mut unmatched_members: Vec<usize> = Vec::new();
                    for (index, host) in self.remote_updates.hosts.iter().enumerate() {
                        match self.fleet_match(host, &fleet_hosts, cx) {
                            Some(Some(host_id)) => {
                                let replace = by_host_id.get(host_id).is_none_or(|&prev| {
                                    prefer_candidate(host, &self.remote_updates.hosts[prev])
                                });
                                if replace {
                                    by_host_id.insert(host_id, index);
                                }
                            }
                            Some(None) => unmatched_members.push(index),
                            None => {}
                        }
                    }
                    let mut seen_indices = HashSet::new();
                    for hv in &fleet_hosts {
                        if let Some(&index) = by_host_id.get(hv.id.as_str()) {
                            seen_indices.insert(index);
                            let host = &self.remote_updates.hosts[index];
                            match classify_remote(host, true) {
                                RemoteVerdict::Eligible(item) => items.push(item),
                                RemoteVerdict::Skipped(reason) => skipped.push(BatchSkipped {
                                    label: host.label.clone(),
                                    reason,
                                }),
                                RemoteVerdict::Ignore => {}
                            }
                        } else {
                            let reason = if hv.held {
                                "held: two members added it with different keys" // i18n: data
                            } else if hv.target.is_none() {
                                "this computer does not have access" // i18n: data
                            } else {
                                "offline" // i18n: data
                            };
                            skipped.push(BatchSkipped {
                                label: hv.name.clone(),
                                reason: reason.into(), // i18n: data
                            });
                        }
                    }
                    for index in unmatched_members {
                        if !seen_indices.insert(index) {
                            continue;
                        }
                        let host = &self.remote_updates.hosts[index];
                        match classify_remote(host, true) {
                            RemoteVerdict::Eligible(item) => items.push(item),
                            RemoteVerdict::Skipped(reason) => skipped.push(BatchSkipped {
                                label: host.label.clone(),
                                reason,
                            }),
                            RemoteVerdict::Ignore => {}
                        }
                    }
                }
            }
        }
        let (local_state, local_latest) = self.local_update_state(cx);
        let local_label = self.local_update_label(fleet_view);
        match classify_local(
            local_label,
            &local_state,
            local_latest.as_deref(),
            local_update_pending(cx),
        ) {
            Ok(item) => items.push(item),
            Err(skip) => skipped.push(skip),
        }
        Batch {
            scope,
            items,
            skipped,
        }
    }

    /// Summary of fleet Sheprd updates for Settings > Fleet.
    pub(crate) fn fleet_update_summary(&self, view: &View, cx: &App) -> FleetUpdateSummary {
        let batch = self.plan_batch_remote_update(Scope::Fleet, Some(view), cx);
        let fleet_hosts: Vec<&HostView> = view
            .hosts
            .iter()
            .filter(|host| is_remote_fleet_sheprd(view, host))
            .collect();
        let mut updating = 0;
        let mut failed = 0;
        let mut seen = HashSet::new();
        for host in &self.remote_updates.hosts {
            let Some(matched) = self.fleet_match(host, &fleet_hosts, cx) else {
                continue;
            };
            if let Some(id) = matched
                && !seen.insert(id)
            {
                continue;
            }
            if host.following() || host.remote().is_some_and(|remote| remote.phase.busy()) {
                updating += 1;
            } else if host
                .install
                .as_ref()
                .is_some_and(|install| install.failed.is_some())
            {
                failed += 1;
            }
        }
        let (local_state, _) = self.local_update_state(cx);
        if local_update_pending(cx)
            || matches!(
                local_state,
                State::Checking
                    | State::Downloading { .. }
                    | State::Installing
                    | State::Upgrading { .. }
                    | State::Restarting
                    | State::Cancelling
            )
        {
            updating += 1;
        }
        FleetUpdateSummary {
            batch,
            updating,
            failed,
        }
    }

    /// Running Sheprd version and update status per fleet host id in `view`,
    /// covering this computer's own host and every reachable remote Sheprd
    /// host in the fleet.
    pub(crate) fn fleet_host_statuses(
        &self,
        view: &View,
        cx: &App,
    ) -> HashMap<String, FleetHostStatus> {
        let mut statuses = HashMap::new();
        let (local_state, _) = self.local_update_state(cx);
        let local = local_host_status(&local_state, local_update_pending(cx));
        for host in &view.hosts {
            if is_local_fleet_host(view, host) {
                statuses.insert(host.id.clone(), local.clone());
            }
        }
        let fleet_hosts: Vec<&HostView> = view
            .hosts
            .iter()
            .filter(|host| is_remote_fleet_sheprd(view, host))
            .collect();
        let mut by_host_id: HashMap<&str, usize> = HashMap::new();
        for (index, host) in self.remote_updates.hosts.iter().enumerate() {
            if let Some(Some(host_id)) = self.fleet_match(host, &fleet_hosts, cx) {
                let replace = by_host_id
                    .get(host_id)
                    .is_none_or(|&prev| prefer_candidate(host, &self.remote_updates.hosts[prev]));
                if replace {
                    by_host_id.insert(host_id, index);
                }
            }
        }
        for (host_id, index) in by_host_id {
            if let Some(status) = remote_host_status(&self.remote_updates.hosts[index]) {
                statuses.insert(host_id.to_owned(), status);
            }
        }
        statuses
    }

    /// Opens the batch confirmation dialog for `batch`, unless another page
    /// holds the window. Returns whether it opened.
    pub(crate) fn open_remote_update_batch(
        &mut self,
        batch: Batch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.menu.page.is_some() || !self.open_menu(window, cx) {
            return false;
        }
        self.remote_updates.dialog = Some(Dialog::All(batch));
        self.menu.page = Some(Page::RemoteUpdate);
        true
    }

    /// Opens the batch confirmation for `scope` (dismissing an already open
    /// menu first when triggered from inside App Updates or a single-host
    /// confirmation).
    pub(crate) fn ask_remote_update_all(
        &mut self,
        scope: Scope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = (scope == Scope::Fleet)
            .then(|| Fleet::view(cx).cloned())
            .flatten();
        let batch = self.plan_batch_remote_update(scope, view.as_ref(), cx);
        if self.menu.page.is_some() {
            self.dismiss_menu(window, cx);
        }
        self.open_remote_update_batch(batch, window, cx);
    }

    /// Starts a confirmed batch update: dispatches `update install
    /// --confirmed` to every eligible remote host in parallel, and queues
    /// this computer's own update to begin only once every in-flight remote
    /// install request across all windows has returned.
    pub(crate) fn start_batch_remote_update(&mut self, batch: Batch, cx: &mut Context<Self>) {
        for item in &batch.items {
            if item.machine.is_local() {
                continue;
            }
            self.start_remote_update(&item.machine, cx);
        }
        if batch.includes_local() {
            request_local_when_idle(cx);
        }
        cx.notify();
    }
}
