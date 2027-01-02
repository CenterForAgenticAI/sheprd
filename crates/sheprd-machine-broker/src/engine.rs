//! Core broker engine: exclusive driver leases, priority wait queue, human
//! preemption, read-only watchers, disposable image clones, and audit log.

mod agent_log;
mod capacity;
mod claim;
mod control;
mod install;
mod manage;
mod ops;
mod pool;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) mod recording;
pub(crate) mod rules;
mod state;

use crate::{
    Error, Result,
    backend::{Backend, BackendMachine},
    history::Recorder,
};
use sheprd_machine_broker_client::protocol::{
    History, LeaseId, LeasePolicy, LeaseRole, MAX_ALLOWLIST_DOMAINS, MachineInfo, MachineState,
    NetworkPolicy, Owner, PROTOCOL_VERSION, Reply, Request, clamp_ttl,
};
use sheprd_machine_host::Name;
use state::{ActiveLease, LeaseLocator, LeaseState, MAX_WATCHERS_PER_MACHINE};
use std::{
    path::PathBuf,
    sync::{Condvar, Mutex, OnceLock, RwLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Bounded time ownership transitions (`take_over`, `handoff`, `release`) and
/// machine ops wait on a busy machine gate before returning a retryable `Busy`
/// error. Strictly shorter than the client's 30-second default read timeout so
/// ownership never mutates after the caller times out.
pub(super) const OWNERSHIP_WAIT_TIMEOUT: Duration = Duration::from_secs(10);

/// Time source used by [`BrokerEngine`]: real wall clock in production so
/// post-clone and post-transfer lease clocks start after waits/copies finish,
/// or an explicit fixed instant in deterministic unit tests.
#[derive(Clone, Copy, Debug)]
pub(super) enum Clock {
    Real,
    Fixed(Instant),
}

impl Clock {
    pub(super) fn now(self) -> Instant {
        match self {
            Self::Real => Instant::now(),
            Self::Fixed(instant) => instant,
        }
    }
}

/// RAII guard holding one machine's exclusive operation gate.
pub(super) struct MachineGateGuard<'a, B: Backend> {
    engine: &'a BrokerEngine<B>,
    machine: String,
}

impl<B: Backend> Drop for MachineGateGuard<'_, B> {
    fn drop(&mut self) {
        self.engine.lock_state().busy_machines.remove(&self.machine);
        self.engine.notify.notify_all();
    }
}

/// Shared broker coordinator parameterized over a [`Backend`].
pub struct BrokerEngine<B: Backend> {
    backend: B,
    boot_id: String,
    admission: RwLock<()>,
    capacity_lock: Mutex<capacity::Allocations>,
    limits: capacity::Limits,
    state: Mutex<LeaseState>,
    notify: Condvar,
    install: Mutex<install::Slot>,
    /// Held while the settings file is written.
    settings_write: Mutex<()>,
    history: OnceLock<Recorder>,
    agent_log: OnceLock<agent_log::Log>,
}

impl<B: Backend> BrokerEngine<B> {
    pub fn new(backend: B) -> Self {
        let boot_id = random_hex(8).unwrap_or_else(|_| {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            format!("{:08x}{:08x}", std::process::id(), nanos as u32)
        });
        Self {
            backend,
            boot_id,
            admission: RwLock::default(),
            capacity_lock: Mutex::default(),
            limits: capacity::Limits::host(),
            state: Mutex::new(LeaseState::default()),
            notify: Condvar::new(),
            install: Mutex::default(),
            settings_write: Mutex::default(),
            history: OnceLock::new(),
            agent_log: OnceLock::new(),
        }
    }

    /// Starts keeping who used which machine in the file at `path`. Call it
    /// once this broker has its socket: opening the file ends the turns a
    /// broker still running would have open.
    pub fn keep_history(&self, path: PathBuf) -> Result<()> {
        let recorder = Recorder::start(path)?;
        let sink = recorder.sink();
        if self.history.set(recorder).is_ok() {
            self.lock_state().audit.pass_on(sink);
        }
        Ok(())
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn boot_id(&self) -> &str {
        &self.boot_id
    }

    /// Dispatches one wire [`Request`] using the wall clock (`Instant::now()`).
    pub fn handle(&self, request: Request) -> Result<Reply> {
        self.handle_with_clock(request, Clock::Real)
    }

    /// Dispatches one wire [`Request`] against an explicit `now` timestamp
    /// (used directly in deterministic unit tests).
    pub fn handle_at(&self, request: Request, now: Instant) -> Result<Reply> {
        self.handle_with_clock(request, Clock::Fixed(now))
    }

    fn handle_with_clock(&self, request: Request, clock: Clock) -> Result<Reply> {
        // Socket, embedded and HTTP callers all enter here. Never queue a
        // mutation behind a restart: its caller may already have timed out.
        let _operation = self
            .admission
            .try_read()
            .map_err(|_| Error::Busy("broker restarting".into()))?;
        self.reap_inner(clock.now());
        match request {
            Request::PrepareRestart => Err(Error::Unsupported(
                "requires a dedicated local socket".into(),
            )),
            Request::Hello { client, .. } => {
                client.validate()?;
                self.lock_state()
                    .audit
                    .record("hello", None, Some(client), "ok");
                Ok(Reply::Hello {
                    protocol: PROTOCOL_VERSION,
                    broker_version: crate::version().to_owned(),
                    boot_id: self.boot_id.clone(),
                })
            }
            Request::Status => {
                let machines = self.build_machine_list(clock.now())?;
                let images = self.backend.list_images()?;
                let capacity = self.desktop_capacity()?;
                Ok(Reply::Status {
                    machines,
                    images,
                    capacity,
                    install: self.install_info(),
                })
            }
            Request::ListMachines => Ok(Reply::Machines {
                machines: self.build_machine_list(clock.now())?,
            }),
            Request::ListImages => Ok(Reply::Images {
                images: self.backend.list_images()?,
            }),
            Request::Capacity => Ok(Reply::Capacity {
                capacity: self.desktop_capacity()?,
            }),
            Request::Claim {
                target,
                owner,
                policy,
            } => self.claim(target, owner, policy, clock),
            Request::Renew {
                lease_id,
                ttl_seconds,
            } => self.renew(&lease_id, ttl_seconds, clock.now()),
            #[cfg(target_os = "macos")]
            Request::OpenOfflineViewer { lease_id } => self.open_offline_viewer(&lease_id, clock),
            #[cfg(not(target_os = "macos"))]
            Request::OpenOfflineViewer { .. } => Err(Error::Unsupported(
                "native offline screens require macOS".into(),
            )),
            Request::CheckLease { lease_id } => {
                let now = clock.now();
                let lease = self.lock_state().find_lease_mut(&lease_id)?.to_info(now);
                Ok(Reply::Holds { lease })
            }
            Request::Release { lease_id } => self.release(&lease_id, clock),
            Request::HandBack { lease_id } => self.hand_back(&lease_id, clock),
            Request::HandBackWithNote { lease_id, note } => {
                self.return_control(&lease_id, Some(note), clock)
            }
            Request::TakeHandoffNote { lease_id } => {
                let mut state = self.lock_state();
                let lease = state.lease_for_maintenance(&lease_id)?;
                let (_, note) = lease
                    .handoff
                    .pending
                    .take()
                    .ok_or_else(|| Error::NotFound("no handoff note".into()))?;
                Ok(Reply::HandoffNote { note })
            }
            Request::TakeOver {
                machine,
                owner,
                ttl_seconds,
                keep_machine,
                keep_driver,
            } => {
                let keep = control::Keep {
                    machine: keep_machine,
                    driver: keep_driver,
                };
                self.take_over(&machine, owner, ttl_seconds, keep, clock)
            }
            Request::PauseForHuman { lease_id, reason } => {
                self.pause_for_human(&lease_id, reason, clock.now())
            }
            Request::Handoff {
                lease_id,
                to,
                ttl_seconds,
            } => self.handoff(&lease_id, to, ttl_seconds, clock),
            Request::Watch {
                machine,
                owner,
                ttl_seconds,
            } => self.watch(&machine, owner, ttl_seconds, clock.now()),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Request::Configure {
                lease_id,
                cpus,
                memory_gib,
                display,
            } => {
                let patch = sheprd_machine_host::Patch {
                    cpus,
                    memory_gib,
                    display: display.map(|s| s.parse()).transpose()?,
                };
                self.configure(&lease_id, patch, clock)
            }
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            Request::Configure { .. } => Err(Error::Unsupported(
                "VM configuration requires macOS or Linux".into(),
            )),
            Request::Start { lease_id } => self.start_machine(&lease_id, None, clock),
            Request::StartProject { lease_id, project } => {
                self.start_machine(&lease_id, Some(project), clock)
            }
            Request::Suspend { lease_id } => self.suspend_machine(&lease_id, clock),
            Request::Stop { lease_id, force } => self.stop_machine(&lease_id, force, clock),
            Request::Snapshot { lease_id, image } => self.snapshot(&lease_id, &image, clock),
            Request::Fork {
                lease_id,
                name,
                owner,
                ttl_seconds,
            } => self.fork(&lease_id, &name, owner, ttl_seconds, clock),
            Request::Agent { lease_id, request } => self.agent(&lease_id, request, clock),
            Request::EmergencyDisconnect { owner, reason } => {
                self.emergency_disconnect(owner, reason)
            }
            Request::CreateLinux { owner, name, image } => self.create_linux(owner, name, image),
            Request::CreateMacos { owner, name } => self.create_macos(owner, name),
            Request::CancelInstall { owner } => self.cancel_install(owner),
            Request::CreateMachine {
                owner,
                image,
                name,
                disposable,
                ttl_seconds,
            } => self.create_machine(owner, &image, &name, disposable, ttl_seconds, clock),
            Request::DeleteMachine { owner, machine } => {
                self.delete_machine(owner, &machine, clock)
            }
            Request::RenameMachine {
                owner,
                machine,
                name,
            } => self.rename_machine(owner, &machine, &name, clock),
            Request::KeepMachine { owner, machine } => self.keep_machine(owner, &machine, clock),
            Request::DeleteImage { owner, image } => self.delete_image(owner, &image),
            Request::RenameImage { owner, image, name } => self.rename_image(owner, &image, &name),
            Request::History {
                since_ms,
                until_ms,
                limit,
            } => {
                let history = match self.history.get() {
                    Some(recorder) => recorder.query(since_ms, until_ms, limit)?,
                    None => History {
                        problem: Some("this broker keeps no history".into()),
                        ..History::default()
                    },
                };
                Ok(Reply::History { history })
            }
            Request::LogWrite { .. }
            | Request::LogFinish { .. }
            | Request::LogRead { .. }
            | Request::LogComputers
            | Request::LogConnect { .. }
            | Request::LogDisconnect { .. } => self.agent_log(request),
            Request::Settings => Ok(self.settings()),
            Request::UpdateSettings { owner, change } => {
                self.update_settings(owner, change, clock.now())
            }
            Request::Audit { since, limit } => {
                self.settle_install();
                let entries = self.lock_state().audit.list(since, limit);
                Ok(Reply::Audit { entries })
            }
        }
    }

    /// Acquires the per-machine operation gate with an optional bounded wait.
    pub(super) fn acquire_machine_gate(
        &self,
        machine: &str,
        timeout: Option<Duration>,
    ) -> Result<MachineGateGuard<'_, B>> {
        let deadline = timeout.map(|limit| Instant::now() + limit);
        let mut guard = self.lock_state();
        loop {
            if !guard.busy_machines.contains(machine) {
                guard.busy_machines.insert(machine.to_owned());
                return Ok(MachineGateGuard {
                    engine: self,
                    machine: machine.to_owned(),
                });
            }
            match deadline {
                Some(limit) => {
                    let now = Instant::now();
                    if now >= limit {
                        return Err(Error::Busy(format!(
                            "{machine} has an in-flight operation; retry"
                        )));
                    }
                    let slice = limit
                        .saturating_duration_since(now)
                        .min(Duration::from_millis(100));
                    let (next, _) = self
                        .notify
                        .wait_timeout(guard, slice)
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    guard = next;
                }
                None => {
                    let next = self
                        .notify
                        .wait(guard)
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    guard = next;
                }
            }
        }
    }

    /// A successful handoff must exclude both in-flight requests and new
    /// ones, including work that does not yet have a lease (e.g. a clone).
    #[cfg(unix)]
    pub(crate) fn prepare_restart(&self) -> Result<std::sync::RwLockWriteGuard<'_, ()>> {
        let busy = || Error::Busy("broker has active work".into());
        let guard = self.admission.try_write().map_err(|_| busy())?;
        {
            let state = self.lock_state();
            if !state.by_id.is_empty()
                || !state.parked.is_empty()
                || !state.pending_deletes.is_empty()
            {
                return Err(busy());
            }
        }
        if self.install_info().is_some_and(|info| info.running()) {
            return Err(busy());
        }
        // Prewarmed guests have no driver. Drain them under the restart
        // reservation so the worker cannot refill during handoff.
        {
            let mut state = self.lock_state();
            while state.retire_idle().is_some() {}
        }
        self.drain_pending_deletes();
        if !self.lock_state().pending_deletes.is_empty() {
            return Err(busy());
        }
        // Linux owns QEMU children even after the driver's lease ends.
        // On macOS the separate VM service owns running guests.
        #[cfg(target_os = "linux")]
        if self.backend.capacity()?.in_use != 0 {
            return Err(busy());
        }
        Ok(guard)
    }

    /// Expires idle leases and drains any queued disposable clone deletions
    /// (including retries of earlier failed stops/deletes).
    pub fn reap_expired(&self, now: Instant) -> Vec<String> {
        let Ok(_operation) = self.admission.try_read() else {
            return Vec::new();
        };
        self.reap_inner(now)
    }

    fn reap_inner(&self, now: Instant) -> Vec<String> {
        let _ = self.lock_state().prune_expired(now);
        self.drain_pending_deletes()
    }

    /// Safely stops and deletes all machines queued in `pending_deletes`.
    /// Machines stay in `pending_deletes` (blocked from claims/take_over) until
    /// stop and disk deletion both succeed, so failures retry cleanly later.
    fn drain_pending_deletes(&self) -> Vec<String> {
        let candidates: Vec<String> = {
            let state = self.lock_state();
            state
                .pending_deletes
                .iter()
                .filter(|name| {
                    !state.in_progress_deletes.contains(*name) && !state.has_machine_in_flight(name)
                })
                .cloned()
                .collect()
        };
        if candidates.is_empty() {
            return Vec::new();
        }
        let mut deleted = Vec::new();
        for name in candidates {
            if self.delete_pending_clone(&name, None).unwrap_or(false) {
                deleted.push(name);
            }
        }
        if !deleted.is_empty() {
            self.notify.notify_all();
        }
        deleted
    }

    fn delete_pending_clone(&self, name: &str, owner: Option<Owner>) -> Result<bool> {
        let _gate = self.acquire_machine_gate(name, Some(Duration::from_secs(1)))?;
        {
            let mut state = self.lock_state();
            if !state.pending_deletes.contains(name)
                || state.in_progress_deletes.contains(name)
                || state.drivers.contains_key(name)
                || state.has_machine_in_flight(name)
            {
                return Ok(false);
            }
            state.in_progress_deletes.insert(name.to_owned());
        }

        let outcome = self.stop_and_delete_clone_disk(name);
        let mut state = self.lock_state();
        state.in_progress_deletes.remove(name);
        match outcome {
            Ok(()) => {
                state.pending_deletes.remove(name);
                state.disposable_machines.remove(name);
                state.started_by_agents.remove(name);
                state.pool.deleted(name);
                state
                    .audit
                    .record("disposable_delete", Some(name.to_owned()), owner, "ok");
                Ok(true)
            }
            Err(error) => {
                // Keep `name` in `pending_deletes` so no client can claim it and
                // subsequent reap passes retry the stop/delete.
                tracing::warn!(machine = %name, %error, "Disposable clone cleanup deferred for retry");
                Err(error)
            }
        }
    }

    fn stop_and_delete_clone_disk(&self, name: &str) -> Result<()> {
        let parsed = parse_name(name)?;
        // Listings can be cached. Only the runtime can confirm a stop.
        if self.backend.stop(&parsed, true)? != MachineState::Stopped {
            return Err(Error::MachineRunning(name.to_owned()));
        }
        self.backend.delete_machine(&parsed)
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, LeaseState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn lock_capacity(&self) -> std::sync::MutexGuard<'_, capacity::Allocations> {
        self.capacity_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn build_machine_list(&self, now: Instant) -> Result<Vec<MachineInfo>> {
        let raw = self.backend.list_machines()?;
        let state = self.lock_state();
        Ok(raw
            .into_iter()
            .filter(|item| !state.is_reserved_or_deleting(&item.name))
            .map(|item| Self::decorate_machine(item, &state, now))
            .collect())
    }

    fn decorate_machine(item: BackendMachine, state: &LeaseState, now: Instant) -> MachineInfo {
        let driver = state
            .drivers
            .get(&item.name)
            .filter(|lease| lease.expires_at > now)
            .map(|lease| lease.to_summary(now));
        let watchers = state
            .watchers
            .get(&item.name)
            .map(|list| {
                u32::try_from(list.iter().filter(|lease| lease.expires_at > now).count())
                    .unwrap_or(u32::MAX)
            })
            .unwrap_or(0);
        let disposable = item.network == NetworkPolicy::Offline
            || state.disposable_machines.contains_key(&item.name);
        let source_image = state
            .disposable_machines
            .get(&item.name)
            .and_then(Clone::clone);
        let parked = state
            .parked
            .get(&item.name)
            .map(|lease| Box::new(lease.to_summary(now)));
        MachineInfo {
            network: item.network,
            name: item.name,
            guest_os: item.guest_os,
            sandbox: item.sandbox,
            state: item.state,
            saved: item.saved,
            ready: item.ready,
            disk_bytes: item.disk_bytes,
            driver,
            watchers,
            disposable,
            source_image,
            parked,
        }
    }

    fn watch(
        &self,
        raw_machine: &str,
        owner: Owner,
        ttl_seconds: Option<u64>,
        now: Instant,
    ) -> Result<Reply> {
        owner.validate()?;
        let name = parse_name(raw_machine)?;
        let canonical = name.as_str().to_owned();
        let machine = self.find_machine(&canonical)?;
        if machine.network == NetworkPolicy::Offline {
            return Err(Error::Unauthorized(
                "offline machines require the driver lease".into(),
            ));
        }
        let ttl = Duration::from_secs(
            ttl_seconds
                .map(clamp_ttl)
                .unwrap_or_else(|| LeasePolicy::default().clamped_ttl()),
        );
        let lease_id = new_lease_id()?;
        let mut guard = self.lock_state();
        let ttl = guard.ttl_for(owner.kind, ttl);
        if guard.pending_deletes.contains(&canonical) {
            return Err(Error::NotFound(format!("machine {canonical}")));
        }
        if guard.pending_clones.contains(&canonical) {
            return Err(Error::Busy(format!("{canonical} is being created")));
        }
        let entry = guard.watchers.entry(canonical.clone()).or_default();
        if entry.len() >= MAX_WATCHERS_PER_MACHINE {
            return Err(Error::Busy("too many watchers on this machine".into()));
        }
        let lease = ActiveLease {
            id: lease_id.clone(),
            machine: canonical.clone(),
            owner: owner.clone(),
            role: LeaseRole::Watcher,
            disposable: false,
            source_image: None,
            network: NetworkPolicy::HostNat,
            ttl,
            expires_at: now + ttl,
            guest: Default::default(),
            handoff: Default::default(),
            paused_for_human: None,
        };
        let info = lease.to_info(now);
        entry.push(lease);
        guard.by_id.insert(
            lease_id,
            LeaseLocator {
                machine: canonical.clone(),
                role: LeaseRole::Watcher,
            },
        );
        guard
            .audit
            .record("watch", Some(canonical), Some(owner), "ok");
        Ok(Reply::Watched { lease: info })
    }

    fn machine_exists(&self, name: &str) -> Result<bool> {
        Ok(self
            .backend
            .list_machines()?
            .iter()
            .any(|item| item.name == name))
    }

    fn find_machine(&self, name: &str) -> Result<BackendMachine> {
        self.backend
            .list_machines()?
            .into_iter()
            .find(|item| item.name == name)
            .ok_or_else(|| Error::NotFound(format!("machine {name}")))
    }

    fn machine_info(&self, name: &str, now: Instant) -> Result<MachineInfo> {
        let raw = self.find_machine(name)?;
        let state = self.lock_state();
        Ok(Self::decorate_machine(raw, &state, now))
    }
}

fn parse_name(raw: &str) -> Result<Name> {
    Name::try_from(raw.to_owned())
        .map_err(|_| Error::InvalidRequest(format!("invalid name: {raw}")))
}

fn validate_network_policy(policy: &NetworkPolicy) -> Result<()> {
    if let NetworkPolicy::Allowlist { domains } = policy {
        if domains.len() > MAX_ALLOWLIST_DOMAINS {
            return Err(Error::InvalidRequest(format!(
                "network allowlist exceeds {MAX_ALLOWLIST_DOMAINS} domains"
            )));
        }
        if domains
            .iter()
            .any(|domain| domain.trim().is_empty() || domain.chars().any(char::is_control))
        {
            return Err(Error::InvalidRequest(
                "network allowlist contains an invalid domain".into(),
            ));
        }
    }
    Ok(())
}

fn new_lease_id() -> Result<LeaseId> {
    Ok(LeaseId::new(format!("lease-{}", random_hex(16)?)))
}

pub(crate) fn random_hex(bytes: usize) -> Result<String> {
    let mut raw = vec![0u8; bytes];
    getrandom::fill(&mut raw).map_err(|error| Error::Randomness(error.to_string()))?;
    let mut out = String::with_capacity(bytes * 2);
    for byte in raw {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests;
