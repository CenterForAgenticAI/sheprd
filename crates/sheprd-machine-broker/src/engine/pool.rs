//! Opt-in, single-use sandbox pool. Only this worker can publish a clean
//! clone. A checkout removes it permanently before installing the lease.

use super::{
    BrokerEngine, capacity,
    claim::reserve_clone_name_locked,
    state::{LeaseState, WaitTarget},
};
use crate::{Backend, BackendMachine, Error, Result};
use sheprd_machine_broker_client::protocol::{MachineState, OwnerKind};
use sheprd_machine_host::Name;
use std::{
    collections::HashSet,
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const MAX_IDLE: usize = 4;
const POLL: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub(super) struct Spec {
    image: Name,
    size: usize,
}

impl Spec {
    pub(super) fn parse(value: &str) -> Option<Self> {
        let (image, size) = value.split_once(':')?;
        let image = Name::try_from(image.to_owned()).ok()?;
        let size = size.parse().ok()?;
        (1..=MAX_IDLE)
            .contains(&size)
            .then_some(Self { image, size })
    }
}

#[derive(Default)]
pub(super) struct Pool {
    spec: Option<Spec>,
    /// Includes the one clone being prepared and any failed cleanups, so
    /// persistent stop/delete errors cannot cause unbounded replacements.
    idle: HashSet<String>,
    ready: Vec<Name>,
    /// A boot can outlast the retry delay after a rule change.
    policy_revision: u64,
    retry_at: Option<Instant>,
    checked_out: HashSet<String>,
}

impl Pool {
    pub(super) fn disabled(&self) -> bool {
        self.spec.is_none()
    }

    pub(super) fn ready(&self, image: &Name, machines: &[BackendMachine]) -> Option<Name> {
        if self.spec.as_ref()?.image != *image {
            return None;
        }
        self.ready
            .iter()
            .find(|name| running(name, machines))
            .cloned()
    }

    pub(super) fn checkout(&mut self, name: &Name) {
        self.ready.retain(|entry| entry != name);
        self.idle.remove(name.as_str());
        self.checked_out.insert(name.as_str().to_owned());
    }

    pub(super) fn deleted(&mut self, name: &str) {
        self.idle.remove(name);
        self.checked_out.remove(name);
    }
}

fn running(name: &Name, machines: &[BackendMachine]) -> bool {
    machines.iter().any(|item| {
        item.name == name.as_str() && item.sandbox && item.state == MachineState::Running
    })
}

impl LeaseState {
    /// Retire ready guests and prevent an in-flight boot admitted under
    /// the previous rules from joining the pool after this point.
    pub(super) fn retire_pool_for_rule_change(&mut self) {
        self.pool.policy_revision = self.pool.policy_revision.wrapping_add(1);
        while self.retire_idle().is_some() {}
    }

    /// Evict a never-claimed guest to make room for a real request. Give
    /// the caller time to clone and start before another speculative boot.
    pub(super) fn retire_idle(&mut self) -> Option<Name> {
        let name = self.pool.ready.pop()?;
        self.pending_clones.remove(name.as_str());
        self.pending_deletes.insert(name.as_str().to_owned());
        self.pool.retry_at = Some(Instant::now() + RETRY);
        Some(name)
    }

    // A broker going away also ends its outstanding disposable pool leases.
    // A machine the person explicitly kept has left checked_out already.
    fn shutdown_pool(&mut self) {
        self.disable_pool();
        for name in &self.pool.checked_out {
            if !self.disposable_machines.contains_key(name) {
                continue;
            }
            if let Some(driver) = self.drivers.remove(name) {
                self.by_id.remove(&driver.id);
            }
            if let Some(waiting) = self.parked.remove(name) {
                self.by_id.remove(&waiting.id);
            }
            for watcher in self.watchers.remove(name).into_iter().flatten() {
                self.by_id.remove(&watcher.id);
            }
            self.pending_deletes.insert(name.clone());
        }
    }

    pub(super) fn disable_pool(&mut self) -> bool {
        self.pool.spec = None;
        let deleting = !self.pool.ready.is_empty();
        for name in self.pool.ready.drain(..) {
            self.pending_clones.remove(name.as_str());
            self.pending_deletes.insert(name.into());
        }
        deleting
    }
}

/// The service joins this worker before releasing the socket. Cloning and
/// booting must never delay expiry or client requests.
struct Worker<B: Backend> {
    engine: Arc<BrokerEngine<B>>,
    thread: Option<JoinHandle<()>>,
}

impl<B: Backend> Drop for Worker<B> {
    fn drop(&mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        self.engine.lock_state().shutdown_pool();
        thread.thread().unpark();
        if thread.join().is_err() {
            tracing::warn!("Sandbox pool worker failed");
        }
        self.engine.finish_pool_shutdown();
    }
}

impl<B: Backend> BrokerEngine<B> {
    /// A long guest command can still be in flight when the server leaves.
    /// Tear down the VM and its network grants, but let normal cleanup guard
    /// the disk until every operation has finished.
    fn finish_pool_shutdown(&self) {
        let busy = {
            let state = self.lock_state();
            state
                .pool
                .checked_out
                .iter()
                .filter(|name| state.has_machine_in_flight(name))
                .cloned()
                .collect::<Vec<_>>()
        };
        for machine in &busy {
            let Ok(_gate) = self.acquire_machine_gate(machine, Some(super::OWNERSHIP_WAIT_TIMEOUT))
            else {
                tracing::warn!(%machine, "Sandbox is busy at broker shutdown");
                continue;
            };
            if self.lock_state().pending_deletes.contains(machine)
                && let Err(error) =
                    super::parse_name(machine).and_then(|name| self.backend.stop(&name, true))
            {
                tracing::warn!(%machine, %error, "Could not stop the sandbox on shutdown");
            }
        }
        if !busy.is_empty() {
            let _finished = self
                .notify
                .wait_timeout_while(self.lock_state(), Duration::from_secs(1), |state| {
                    busy.iter().any(|name| state.has_machine_in_flight(name))
                })
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        self.drain_pending_deletes();
    }

    /// Start only after acquiring the broker socket. Keep the guard until
    /// shutdown so no new broker can see the old broker's idle machines.
    pub fn sandbox_pool(self: &Arc<Self>) -> impl Drop + use<B>
    where
        B: 'static,
    {
        let worker = Worker {
            engine: Arc::clone(self),
            thread: None,
        };
        let Some(value) = std::env::var_os("SHEPRD_SANDBOX_POOL") else {
            return worker;
        };
        let Some(spec) = value.to_str().and_then(Spec::parse) else {
            tracing::warn!(
                "Invalid SHEPRD_SANDBOX_POOL, expected TEMPLATE:COUNT with COUNT from 1 to 4"
            );
            return worker;
        };
        self.launch_pool(spec)
    }

    fn launch_pool(self: &Arc<Self>, spec: Spec) -> Worker<B>
    where
        B: 'static,
    {
        let mut worker = Worker {
            engine: Arc::clone(self),
            thread: None,
        };
        let engine = Arc::clone(self);
        let mut state = self.lock_state();
        if state.pool.spec.is_some() || state.disconnect_epoch != 0 || state.refuses_starts {
            return worker;
        }
        match thread::Builder::new()
            .name("sandbox-pool".into())
            .spawn(move || {
                while !engine.lock_state().pool.disabled() {
                    let delay = match engine.prepare_one() {
                        Ok(()) | Err(Error::CapacityFull(_)) => POLL,
                        Err(error) => {
                            tracing::warn!(%error, "Could not prewarm a sandbox");
                            RETRY
                        }
                    };
                    if !engine.lock_state().pool.disabled() {
                        thread::park_timeout(delay);
                    }
                }
            }) {
            Ok(thread) => {
                state.pool.spec = Some(spec);
                worker.thread = Some(thread);
            }
            Err(error) => tracing::warn!(%error, "Could not start the sandbox pool"),
        }
        worker
    }

    pub(super) fn invalidate_pool(&self, image: &Name) {
        let mut state = self.lock_state();
        if state
            .pool
            .spec
            .as_ref()
            .is_some_and(|spec| spec.image == *image)
        {
            state.disable_pool();
            drop(state);
            self.drain_pending_deletes();
        }
    }

    fn prepare_one(&self) -> Result<()> {
        // A service restart reserves the broker even between leases.
        let Ok(_operation) = self.admission.try_read() else {
            return Ok(());
        };
        let Some(spec) = self.lock_state().pool.spec.clone() else {
            return Ok(());
        };
        if !self
            .backend
            .list_images()?
            .iter()
            .any(|item| item.name == spec.image.as_str() && item.sandbox)
        {
            // Never follow a deleted or renamed template to its replacement.
            self.invalidate_pool(&spec.image);
            return Err(Error::InvalidRequest(format!(
                "no sandbox template named {}",
                spec.image
            )));
        }

        let (name, policy_revision) = {
            let _capacity = self.lock_capacity();
            let machines = self.backend.list_machines()?;
            let mut state = self.lock_state();
            if state.pool.disabled() || state.refuses_starts {
                return Ok(());
            }
            if let Some(index) = state.pool.ready.iter().position(|n| !running(n, &machines)) {
                let name = state.pool.ready.remove(index);
                state.pending_clones.remove(name.as_str());
                state.pending_deletes.insert(name.into());
                return Ok(());
            }
            if state.pool.idle.len() >= spec.size
                || state
                    .pool
                    .checked_out
                    .iter()
                    .any(|n| state.pending_deletes.contains(n))
                || state.pool.retry_at.is_some_and(|at| at > Instant::now())
                || !state.settings.agents.make_machines
                || state.has_waiter_with_at_least_priority(0, &WaitTarget::SandboxCapacity)
            {
                return Ok(());
            }
            drop(state);
            let host = self.backend.capacity()?;
            let mut state = self.lock_state();
            if state.pool.disabled() {
                return Ok(());
            }
            let slots = capacity::slots(host, &machines, &self.limits, true, &state);
            state.check_slots(OwnerKind::Automation, true, slots, &machines, true)?;
            let existing = machines.into_iter().map(|m| m.name).collect();
            let name = reserve_clone_name_locked(spec.image.as_str(), &existing, &mut state)?;
            state.pool.idle.insert(name.as_str().to_owned());
            (name, state.pool.policy_revision)
        };
        if let Err(error) = self.backend.create_from_image(&name, &spec.image) {
            // A failed exclusive create never establishes ownership.
            let mut state = self.lock_state();
            state.pending_clones.remove(name.as_str());
            state.pool.deleted(name.as_str());
            return Err(error);
        }
        let started = self.boot_idle(&name);
        let mut state = self.lock_state();
        let key = name.as_str().to_owned();
        let publish = started.is_ok()
            && !state.pool.disabled()
            && state.pool.policy_revision == policy_revision
            && !state.refuses_starts
            && state.settings.agents.make_machines
            && state
                .pool
                .retry_at
                .is_none_or(|when| when <= Instant::now());
        if publish {
            state
                .audit
                .record("sandbox_prewarm", Some(key), None, spec.image.as_str());
            state.pool.ready.push(name);
        } else {
            state.pending_clones.remove(&key);
            state.pending_deletes.insert(key);
            state.pool.retry_at = Some(Instant::now() + RETRY);
        }
        drop(state);
        self.notify.notify_all();
        if !publish {
            self.drain_pending_deletes();
        }
        started
    }

    fn boot_idle(&self, name: &Name) -> Result<()> {
        let _slot = self.reserve_start(name, OwnerKind::Automation, true)?;
        if self.backend.start(name)? != MachineState::Running {
            return Err(Error::MachineNotRunning(name.as_str().to_owned()));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/pool.rs"]
mod tests;
