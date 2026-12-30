//! Machine lifecycle and guest-agent operations guarded by broker leases,
//! per-machine operation gates, capacity reservations, and in-flight shields.

use super::{
    BrokerEngine, Clock, OWNERSHIP_WAIT_TIMEOUT,
    claim::KEPT_SLOT,
    new_lease_id, parse_name,
    rules::Doing,
    state::{ActiveLease, LeaseLocator},
};
use crate::{Error, Result, backend::Backend};
use sheprd_machine_broker_client::protocol::{
    GuestOs, ImageInfo, LeaseId, LeasePolicy, LeaseRole, MAX_EXEC_TIMEOUT_MS, MAX_REASON_BYTES,
    NetworkPolicy, Owner, OwnerKind, ProjectShare, Reply, clamp_ttl,
};
use sheprd_machine_protocol::{MAX_MACHINE_TYPE_CHARS, Request as AgentRequest};
use std::time::Duration;

/// Turning a machine on or off, or changing it.
fn power(lease: &ActiveLease) -> Option<Doing> {
    Some(Doing::Power {
        temporary: lease.disposable,
    })
}

fn making(_: &ActiveLease) -> Option<Doing> {
    Some(Doing::MakeMachines)
}

/// RAII guard that keeps a lease alive while a backend operation is in flight
/// and extends its TTL on completion.
struct InFlightGuard<'a, B: Backend> {
    engine: &'a BrokerEngine<B>,
    lease_id: LeaseId,
    machine: String,
    clock: Clock,
}

impl<B: Backend> Drop for InFlightGuard<'_, B> {
    fn drop(&mut self) {
        self.engine
            .lock_state()
            .end_in_flight(&self.lease_id, &self.machine, self.clock.now());
        self.engine.notify.notify_all();
    }
}

/// RAII guard that releases a reserved start slot when `backend.start()` ends.
/// It waits for a capacity check under way, which may have read the machine as
/// not running yet and must still find its slot reserved. Never dropped with
/// the capacity or state lock held.
struct StartSlotGuard<'a, B: Backend> {
    engine: &'a BrokerEngine<B>,
    machine: String,
    succeeded: bool,
}

impl<B: Backend> Drop for StartSlotGuard<'_, B> {
    fn drop(&mut self) {
        {
            let _capacity = self.engine.lock_capacity();
            self.engine
                .lock_state()
                .starting_machines
                .remove(&self.machine);
        }
        if !self.succeeded {
            self.engine.notify.notify_all();
        }
    }
}

impl<B: Backend> BrokerEngine<B> {
    fn verify_driver_under_gate<'a>(
        &'a self,
        lease_id: &LeaseId,
        expected_machine: &str,
        doing: impl FnOnce(&ActiveLease) -> Option<Doing>,
        clock: Clock,
    ) -> Result<(Owner, NetworkPolicy, InFlightGuard<'a, B>)> {
        let now = clock.now();
        let mut guard = self.lock_state();
        let lease = guard.find_lease_mut(lease_id)?;
        if lease.role != LeaseRole::Driver {
            return Err(Error::Unauthorized(
                "watcher leases are read-only; claim a driver lease first".into(),
            ));
        }
        if lease.paused_for_human.is_some() {
            return Err(Error::PausedOnRequest);
        }
        if lease.machine != expected_machine {
            return Err(Error::LeaseExpired);
        }
        lease.expires_at = lease.expires_at.max(now + lease.ttl);
        let owner = lease.owner.clone();
        let network = lease.network.clone();
        let doing = doing(lease);
        if let Some(doing) = doing {
            guard.may(&owner, doing)?;
        }
        guard.begin_in_flight(lease_id, expected_machine);
        drop(guard);
        Ok((
            owner,
            network,
            InFlightGuard {
                engine: self,
                lease_id: lease_id.clone(),
                machine: expected_machine.to_owned(),
                clock,
            },
        ))
    }

    pub(super) fn start_machine(
        &self,
        lease_id: &LeaseId,
        project: Option<ProjectShare>,
        clock: Clock,
    ) -> Result<Reply> {
        let machine = self.lock_state().lookup_machine(lease_id, clock.now())?;
        let name = parse_name(&machine)?;
        let _gate = self.acquire_machine_gate(&machine, Some(OWNERSHIP_WAIT_TIMEOUT))?;
        let (owner, network, _in_flight) =
            self.verify_driver_under_gate(lease_id, name.as_str(), power, clock)?;

        let current = self.find_machine(name.as_str())?;
        if current.network != network {
            return Err(Error::Unauthorized("machine network policy changed".into()));
        }
        let offline = network == NetworkPolicy::Offline;
        let outcome = match &project {
            Some(share) if share.writable => "offline, project read-write",
            Some(_) => "offline, project read-only",
            None if offline => "offline",
            None => "ok",
        };
        if let Some(share) = &project {
            let mut state = self.lock_state();
            state.may(&owner, Doing::RunCommands)?;
            if !offline || !state.find_lease_mut(lease_id)?.disposable {
                return Err(Error::Unsupported(
                    "project sharing requires an offline disposable clone".into(),
                ));
            }
            drop(state);
            crate::backend::validate_share(share)?;
        }
        if offline
            && (current.state.is_live() || current.saved || current.guest_os != GuestOs::Linux)
        {
            return Err(Error::Unsupported(
                "offline requires a cold Linux boot, cannot reuse a live or saved machine".into(),
            ));
        }
        if !current.state.is_live() {
            // Serialize capacity check + slot reservation across concurrent starts.
            let mut slot_guard = {
                let _cap_guard = self.lock_capacity();
                let cap = self.backend.capacity()?;
                let machines = self.backend.list_machines()?;
                let mut state = self.lock_state();
                if state.kept_for_person(owner.kind, Some(&machine), &cap, &machines) {
                    return Err(Error::CapacityFull(KEPT_SLOT.into()));
                }
                let in_flight_starts =
                    u32::try_from(state.starting_machines.len()).unwrap_or(u32::MAX);
                if cap.available <= in_flight_starts {
                    return Err(Error::CapacityFull(format!(
                        "all {} VM slots are in use ({} managed, {} external)",
                        cap.limit, cap.in_use, cap.other_vms
                    )));
                }
                state.starting_machines.insert(machine.clone());
                if owner.kind == OwnerKind::Human {
                    state.started_by_agents.remove(&machine);
                } else {
                    state.started_by_agents.insert(machine.clone());
                }
                StartSlotGuard {
                    engine: self,
                    machine: machine.clone(),
                    succeeded: false,
                }
            };
            if offline {
                self.lock_state()
                    .find_lease_mut(lease_id)?
                    .invalidate_guest_requests();
                self.backend.start_offline(&name, project)?;
            } else {
                self.backend.start(&name)?;
            }
            slot_guard.succeeded = true;
        }
        self.lock_state().audit.record(
            "start",
            Some(name.as_str().to_owned()),
            Some(owner),
            outcome,
        );
        let machine = self.machine_info(name.as_str(), clock.now())?;
        Ok(Reply::Machine { machine })
    }

    pub(super) fn suspend_machine(&self, lease_id: &LeaseId, clock: Clock) -> Result<Reply> {
        let machine = self.lock_state().lookup_machine(lease_id, clock.now())?;
        let name = parse_name(&machine)?;
        let _gate = self.acquire_machine_gate(&machine, Some(OWNERSHIP_WAIT_TIMEOUT))?;
        let (owner, network, _in_flight) =
            self.verify_driver_under_gate(lease_id, name.as_str(), power, clock)?;

        if network == NetworkPolicy::Offline {
            return Err(Error::Unsupported(
                "offline clones cannot be suspended".into(),
            ));
        }
        self.backend.suspend(&name)?;
        let mut state = self.lock_state();
        state.started_by_agents.remove(name.as_str());
        state
            .audit
            .record("suspend", Some(name.as_str().to_owned()), Some(owner), "ok");
        drop(state);
        self.notify.notify_all();
        let machine = self.machine_info(name.as_str(), clock.now())?;
        Ok(Reply::Machine { machine })
    }

    pub(super) fn stop_machine(
        &self,
        lease_id: &LeaseId,
        force: bool,
        clock: Clock,
    ) -> Result<Reply> {
        let machine = self.lock_state().lookup_machine(lease_id, clock.now())?;
        let name = parse_name(&machine)?;
        let _gate = self.acquire_machine_gate(&machine, Some(OWNERSHIP_WAIT_TIMEOUT))?;
        let (owner, network, _in_flight) =
            self.verify_driver_under_gate(lease_id, name.as_str(), power, clock)?;

        if network == NetworkPolicy::Offline {
            self.lock_state()
                .find_lease_mut(lease_id)?
                .invalidate_guest_requests();
        }
        self.backend.stop(&name, force)?;
        let mut state = self.lock_state();
        state.started_by_agents.remove(name.as_str());
        state.audit.record(
            if force { "stop_force" } else { "stop" },
            Some(name.as_str().to_owned()),
            Some(owner),
            "ok",
        );
        drop(state);
        self.notify.notify_all();
        let machine = self.machine_info(name.as_str(), clock.now())?;
        Ok(Reply::Machine { machine })
    }

    pub(super) fn snapshot(
        &self,
        lease_id: &LeaseId,
        raw_image: &str,
        clock: Clock,
    ) -> Result<Reply> {
        let machine = self.lock_state().lookup_machine(lease_id, clock.now())?;
        let name = parse_name(&machine)?;
        let image = parse_name(raw_image)?;
        let _gate = self.acquire_machine_gate(&machine, Some(OWNERSHIP_WAIT_TIMEOUT))?;
        let (owner, network, _in_flight) =
            self.verify_driver_under_gate(lease_id, name.as_str(), making, clock)?;

        let current = self.find_machine(name.as_str())?;
        if current.state.is_live() {
            return Err(Error::MachineRunning(name.as_str().to_owned()));
        }
        if network == NetworkPolicy::Offline {
            return Err(Error::Unsupported(
                "offline clones cannot be saved as images".into(),
            ));
        }
        let info: ImageInfo = self.backend.save_image(&name, &image)?;
        self.lock_state().audit.record(
            "snapshot",
            Some(name.as_str().to_owned()),
            Some(owner),
            format!("saved image {}", info.name),
        );
        Ok(Reply::Image { image: info })
    }

    pub(super) fn fork(
        &self,
        lease_id: &LeaseId,
        raw_new_name: &str,
        owner: Owner,
        ttl_seconds: Option<u64>,
        clock: Clock,
    ) -> Result<Reply> {
        owner.validate()?;
        let machine = self.lock_state().lookup_machine(lease_id, clock.now())?;
        let source = parse_name(&machine)?;
        let new_name = parse_name(raw_new_name)?;
        let new_str = new_name.as_str().to_owned();
        if new_str == source.as_str() {
            return Err(Error::AlreadyExists(new_str));
        }

        let _gate = self.acquire_machine_gate(&machine, Some(OWNERSHIP_WAIT_TIMEOUT))?;
        let (caller, network, _in_flight) =
            self.verify_driver_under_gate(lease_id, source.as_str(), making, clock)?;

        if network == NetworkPolicy::Offline {
            return Err(Error::Unsupported("offline clones cannot be forked".into()));
        }
        let current = self.find_machine(source.as_str())?;
        if current.state.is_live() {
            return Err(Error::MachineRunning(source.as_str().to_owned()));
        }

        // Reserve the destination name BEFORE writing anything on disk so no
        // other client can claim the forked machine before this lease installs.
        let start_epoch = {
            let mut guard = self.lock_state();
            if guard.drivers.contains_key(&new_str) || guard.is_reserved_or_deleting(&new_str) {
                return Err(Error::AlreadyExists(new_str));
            }
            guard.pending_clones.insert(new_str.clone());
            guard.disconnect_epoch
        };

        if let Err(error) = self.backend.fork_machine(&source, &new_name) {
            self.lock_state().pending_clones.remove(&new_str);
            self.notify.notify_all();
            return Err(error);
        }

        let new_id = match new_lease_id() {
            Ok(id) => id,
            Err(error) => {
                let _ = self.backend.delete_machine(&new_name);
                self.lock_state().pending_clones.remove(&new_str);
                self.notify.notify_all();
                return Err(error);
            }
        };

        let ttl = Duration::from_secs(
            ttl_seconds
                .map(clamp_ttl)
                .unwrap_or_else(|| LeasePolicy::default().clamped_ttl()),
        );
        // Start the new lease clock after copying finishes.
        let grant_now = clock.now();
        let mut guard = self.lock_state();
        let ttl = guard.ttl_for(owner.kind, ttl);
        guard.pending_clones.remove(&new_str);
        if (caller.kind != OwnerKind::Human || owner.kind != OwnerKind::Human)
            && guard.disconnect_epoch != start_epoch
        {
            let reason = guard
                .last_disconnect_reason
                .clone()
                .unwrap_or_else(|| "emergency disconnect".to_owned());
            guard.pending_deletes.insert(new_str);
            drop(guard);
            self.drain_pending_deletes();
            self.notify.notify_all();
            return Err(Error::Preempted(reason));
        }
        if guard.drivers.len() >= super::state::MAX_DRIVER_LEASES {
            drop(guard);
            let _ = self.backend.delete_machine(&new_name);
            self.notify.notify_all();
            return Err(Error::Busy("too many active driver leases".into()));
        }
        let lease = ActiveLease {
            id: new_id.clone(),
            machine: new_str.clone(),
            owner,
            role: LeaseRole::Driver,
            disposable: false,
            source_image: None,
            network,
            ttl,
            expires_at: grant_now + ttl,
            guest: Default::default(),
            paused_for_human: None,
        };
        let info = lease.to_info(grant_now);
        guard.by_id.insert(
            new_id,
            LeaseLocator {
                machine: new_str.clone(),
                role: LeaseRole::Driver,
            },
        );
        guard.drivers.insert(new_str.clone(), lease);
        guard.audit.record(
            "fork",
            Some(new_str),
            Some(caller),
            format!("forked from {}", source.as_str()),
        );
        Ok(Reply::Claimed { lease: info })
    }

    /// A viewer may have lost its lease while encoding or waiting on I/O.
    pub(crate) fn may_view(&self, name: &str, lease_id: &LeaseId) -> bool {
        self.lock_state().drivers.get(name).is_some_and(|lease| {
            &lease.id == lease_id
                && lease.paused_for_human.is_none()
                && lease.expires_at > std::time::Instant::now()
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) fn configure(
        &self,
        lease_id: &LeaseId,
        patch: sheprd_machine_host::Patch,
        clock: Clock,
    ) -> Result<Reply> {
        let machine = self.lock_state().lookup_machine(lease_id, clock.now())?;
        let name = parse_name(&machine)?;
        let _gate = self.acquire_machine_gate(&machine, Some(OWNERSHIP_WAIT_TIMEOUT))?;
        let reading = patch == sheprd_machine_host::Patch::default();
        let doing = |lease: &ActiveLease| (!reading).then(|| power(lease)).flatten();
        let (owner, _, _flight) =
            self.verify_driver_under_gate(lease_id, &machine, doing, clock)?;
        let settings = self.backend.configure(&name, patch)?;
        if !reading {
            self.lock_state()
                .audit
                .record("configure", Some(machine), Some(owner), "ok");
        }
        Ok(Reply::Settings {
            cpus: settings.cpus,
            memory_gib: settings.memory_gib,
            display: settings.display.to_string(),
        })
    }

    fn guest_target(&self, lease_id: &LeaseId, clock: Clock) -> Result<(String, u64)> {
        let mut state = self.lock_state();
        let machine = state.lookup_machine(lease_id, clock.now())?;
        Ok((machine, state.find_lease_mut(lease_id)?.guest.generation))
    }

    #[cfg(target_os = "macos")]
    pub(super) fn open_offline_viewer(&self, lease_id: &LeaseId, clock: Clock) -> Result<Reply> {
        let (machine, generation) = self.guest_target(lease_id, clock)?;
        let _gate = self.acquire_machine_gate(&machine, Some(OWNERSHIP_WAIT_TIMEOUT))?;
        let authorize = |lease: &ActiveLease| {
            if lease.owner.kind != OwnerKind::Human
                || lease.role != LeaseRole::Driver
                || lease.network != NetworkPolicy::Offline
                || lease.machine != machine
            {
                return Err(Error::Unauthorized(
                    "only the human driving an offline guest can open its screen".into(),
                ));
            }
            lease.check_guest(generation, clock.now())
        };
        authorize(self.lock_state().find_lease_mut(lease_id)?)?;
        // The service only creates a socket pair here. Never wait for a
        // viewer, a guest frame or an input acknowledgement under the gate.
        let ticket = crate::engine::random_hex(32)?;
        let socket = self.backend.grant_viewer(&parse_name(&machine)?, &ticket)?;
        let mut state = self.lock_state();
        let lease = state.find_lease_mut(lease_id)?;
        authorize(lease)?;
        lease.guest.viewer = Some(socket);
        Ok(Reply::OfflineViewer { ticket })
    }

    pub(super) fn agent(
        &self,
        lease_id: &LeaseId,
        mut request: AgentRequest,
        clock: Clock,
    ) -> Result<Reply> {
        let read_only = request.is_read_only();
        let release_gate_before_io = match &mut request {
            AgentRequest::Exec { timeout_ms, .. } => {
                *timeout_ms = (*timeout_ms).clamp(1, MAX_EXEC_TIMEOUT_MS);
                true
            }
            AgentRequest::Type { text } => {
                if text.chars().count() > MAX_MACHINE_TYPE_CHARS {
                    return Err(Error::InvalidRequest(format!(
                        "type text exceeds {MAX_MACHINE_TYPE_CHARS} characters"
                    )));
                }
                true
            }
            // Watching the screen must not hold up the driver's input.
            _ => read_only,
        };
        let (machine, generation) = self.guest_target(lease_id, clock)?;
        let name = parse_name(&machine)?;
        let gate = self.acquire_machine_gate(&machine, Some(OWNERSHIP_WAIT_TIMEOUT))?;

        let (owner, offline, _in_flight) = {
            let now = clock.now();
            let mut guard = self.lock_state();
            // Captures run outside the machine gate, so without this a stream
            // of overlapping watcher requests could keep a queued disposable
            // clone in flight, and never deleted, for as long as they last.
            if guard.pending_deletes.contains(name.as_str())
                || guard.in_progress_deletes.contains(name.as_str())
            {
                return Err(Error::NotFound(format!("machine {}", name.as_str())));
            }
            let lease = guard.find_lease_mut(lease_id)?;
            if lease.paused_for_human.is_some() {
                // Asking again shows the agent still waits.
                lease.expires_at = lease.expires_at.max(now + lease.ttl);
                return Err(Error::PausedOnRequest);
            }
            if lease.machine != name.as_str() {
                return Err(Error::LeaseExpired);
            }
            if lease.role == LeaseRole::Watcher && !request.is_read_only() {
                return Err(Error::Unauthorized(
                    "watcher leases may only send read-only agent requests (hello, screenshot, frame)"
                        .into(),
                ));
            }
            let offline = lease.network == NetworkPolicy::Offline;
            if offline {
                lease.check_guest(generation, now)?;
            }
            lease.expires_at = lease.expires_at.max(now + lease.ttl);
            let owner = lease.owner.clone();
            if matches!(request, AgentRequest::Exec { .. }) {
                guard.may(&owner, Doing::RunCommands)?;
            }
            let shield = guard
                .shield_guest_io(lease_id, name.as_str(), offline)
                .then(|| InFlightGuard {
                    engine: self,
                    lease_id: lease_id.clone(),
                    machine: name.as_str().to_owned(),
                    clock,
                });
            (owner, offline, shield)
        };

        // Long-running `Exec` and `Type` operations release the machine gate
        // once authorized so human `take_over` / `handoff` can preempt
        // immediately without blocking behind guest execution, while
        // `InFlightGuard` still shields the lease from premature expiry.
        // Captures release it too. KVM serializes its single stream
        // separately, so no guest I/O blocks ownership changes.
        // Offline guests must never hold the gate needed to revoke a share.
        if offline || release_gate_before_io {
            drop(gate);
        }

        let op_name = agent_op_name(&request);
        let payload = if offline {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            {
                self.backend.with_offline_socket(&name, &|socket| {
                    self.exchange_offline(lease_id, generation, clock, &name, socket, &request)
                })?
            }
            #[cfg(not(any(target_os = "macos", target_os = "linux")))]
            return Err(Error::Unsupported(
                "offline guest control is unavailable on this host".into(),
            ));
        } else {
            self.backend.agent_request(&name, &request)?
        };
        // Never log typed text, keys, argv, or command output.
        self.lock_state()
            .audit
            .record(op_name, Some(name.as_str().to_owned()), Some(owner), "ok");
        Ok(Reply::Agent { payload })
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn exchange_offline(
        &self,
        lease_id: &LeaseId,
        generation: u64,
        clock: Clock,
        name: &sheprd_machine_host::Name,
        socket: std::os::unix::net::UnixStream,
        request: &AgentRequest,
    ) -> Result<serde_json::Value> {
        // Connecting by name can race a cold boot. Once connected, this socket
        // can only address that boot. Revalidate before writing any bytes and
        // again before returning a reply, without blocking revocation on I/O.
        let check = || {
            let mut state = self.lock_state();
            let lease = state.find_lease_mut(lease_id)?;
            let now = clock.now();
            lease.check_guest(generation, now)?;
            Ok::<_, Error>((now, lease.expires_at))
        };
        // Connecting can consume part of the lease. Reserve the full command
        // timeout even if the guest stalls halfway through reading the frame.
        let (now, expiry) = check()?;
        let write_by = if let AgentRequest::Exec { timeout_ms, .. } = request {
            let deadline = expiry.checked_sub(Duration::from_millis(*timeout_ms));
            let Some(deadline) = deadline.filter(|deadline| *deadline > now) else {
                return Err(Error::InvalidRequest(format!(
                    "Command not started. The offline lease has {} ms left. Use a shorter timeout or request a longer lease with ttl_seconds.",
                    expiry.saturating_duration_since(now).as_millis()
                )));
            };
            Some(deadline)
        } else {
            None
        };
        let reply = crate::guest_io::request_until(name, socket, request, write_by);
        check()?;
        reply
    }

    pub(super) fn emergency_disconnect(
        &self,
        owner: Owner,
        reason: Option<String>,
    ) -> Result<Reply> {
        owner.validate()?;
        if owner.kind != OwnerKind::Human {
            return Err(Error::Unauthorized(
                "only a human caller may trigger emergency disconnect".into(),
            ));
        }
        let reason_text = match reason {
            Some(text) => {
                let trimmed = text.trim();
                if trimmed.len() > MAX_REASON_BYTES {
                    return Err(Error::InvalidRequest(format!(
                        "reason exceeds {MAX_REASON_BYTES} bytes"
                    )));
                }
                if trimmed.chars().any(char::is_control) {
                    return Err(Error::InvalidRequest(
                        "reason must not contain control characters".into(),
                    ));
                }
                if trimmed.is_empty() {
                    format!("emergency disconnect by {}", owner.label)
                } else {
                    format!("emergency disconnect by {}: {trimmed}", owner.label)
                }
            }
            None => format!("emergency disconnect by {}", owner.label),
        };

        let mut guard = self.lock_state();
        guard.disconnect_epoch = guard.disconnect_epoch.saturating_add(1);
        guard.last_disconnect_reason = Some(reason_text.clone());

        let non_human_machines: Vec<String> = guard
            .drivers
            .iter()
            .filter(|(_, lease)| lease.owner.kind != OwnerKind::Human)
            .map(|(machine, _)| machine.clone())
            .collect();
        let mut preempted = Vec::with_capacity(non_human_machines.len());
        let mut queued_deletes = false;
        let mut revoked_offline = Vec::new();
        for machine in non_human_machines {
            if let Some(lease) = guard.drivers.remove(&machine) {
                guard.by_id.remove(&lease.id);
                guard.record_preempted(lease.id, reason_text.clone());
                guard.audit.record(
                    "disconnected",
                    Some(machine.clone()),
                    Some(lease.owner),
                    "ok",
                );
                // Defense in depth: only broker-created disposable clones are
                // ever deleted on EmergencyDisconnect, never user VMs or images.
                if lease.disposable && guard.disposable_machines.contains_key(&machine) {
                    if lease.network == NetworkPolicy::Offline {
                        revoked_offline.push(machine.clone());
                    }
                    guard.pending_deletes.insert(machine.clone());
                    queued_deletes = true;
                }
                preempted.push(machine);
            }
        }
        // Agents waiting behind a person go too. The person keeps the machine,
        // and their lease deletes a clone when it ends.
        let waiting: Vec<String> = guard.parked.keys().cloned().collect();
        for machine in waiting {
            if guard.end_parked(&machine, &reason_text) {
                preempted.push(machine);
            }
        }
        guard.preempt_waiters_below(OwnerKind::Human.priority(), &reason_text);
        let outcome = format!("preempted {} machine(s)", preempted.len());
        guard
            .audit
            .record("emergency_disconnect", None, Some(owner), outcome);
        drop(guard);
        if queued_deletes {
            self.drain_pending_deletes();
        }
        self.notify.notify_all();
        let state = self.lock_state();
        if revoked_offline
            .iter()
            .any(|name| state.pending_deletes.contains(name))
        {
            return Err(Error::Busy("agents disconnected, offline shutdown or deletion still pending, cleanup will retry".into()));
        }
        Ok(Reply::Disconnected { preempted })
    }
}

fn agent_op_name(request: &AgentRequest) -> &'static str {
    match request {
        AgentRequest::Hello => "agent:hello",
        AgentRequest::Exec { .. } => "agent:exec",
        AgentRequest::Screenshot => "agent:screenshot",
        AgentRequest::Frame { .. } => "agent:frame",
        AgentRequest::Stream { .. } => "agent:stream",
        AgentRequest::Click { .. } => "agent:click",
        AgentRequest::Scroll { .. } => "agent:scroll",
        AgentRequest::Drag { .. } => "agent:drag",
        AgentRequest::Move { .. } => "agent:move",
        AgentRequest::Type { .. } => "agent:type",
        AgentRequest::Key { .. } => "agent:key",
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use crate::{
        Error, Result,
        backend::HostBackend,
        engine::{BrokerEngine, Clock, parse_name, tests::offline},
    };
    use sheprd_machine_broker_client::protocol::{LeaseId, OwnerKind};
    use sheprd_machine_protocol::Request;
    use std::{
        io::{Read, Write},
        net::Shutdown,
        os::unix::net::UnixStream,
        time::{Duration, Instant},
    };

    fn driver(
        engine: &BrokerEngine<HostBackend>,
        now: Instant,
        kind: OwnerKind,
        key: &str,
    ) -> std::result::Result<LeaseId, Box<dyn std::error::Error>> {
        Ok(offline::driver(engine, now, kind, key, "sandbox", 30)?.lease_id)
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn offline_viewer_requires_a_human_and_closes_on_handback()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let engine = BrokerEngine::new(HostBackend::new());
        let now = Instant::now();
        let clock = Clock::Fixed(now);
        let agent = driver(&engine, now, OwnerKind::Agent, "agent")?;
        assert!(matches!(
            engine.open_offline_viewer(&agent, clock),
            Err(Error::Unauthorized(_))
        ));
        {
            let mut state = engine.lock_state();
            let parked = state.drivers.remove("sandbox").ok_or(Error::LeaseExpired)?;
            state.parked.insert("sandbox".into(), parked);
        }
        let person = driver(&engine, now, OwnerKind::Human, "person")?;
        let (socket, mut peer) = UnixStream::pair()?;
        peer.set_nonblocking(true)?;
        engine.lock_state().find_lease_mut(&person)?.guest.viewer = Some(socket.into());
        assert!(
            matches!(peer.read(&mut [0]), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock)
        );
        engine.hand_back(&person, clock)?;
        assert_eq!(peer.read(&mut [0])?, 0);
        assert!(matches!(
            engine.open_offline_viewer(&person, clock),
            Err(Error::LeaseExpired)
        ));
        assert!(
            engine
                .lock_state()
                .find_lease_mut(&agent)?
                .guest
                .viewer
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn offline_exec_must_fit_the_remaining_lease_before_sending()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let engine = BrokerEngine::new(HostBackend::new());
        let now = Instant::now();
        let name = parse_name("sandbox")?;
        let id = driver(&engine, now, OwnerKind::Agent, "driver")?;
        // Connecting consumed ten seconds of the thirty-second lease.
        let clock = Clock::Fixed(now + Duration::from_secs(10));
        let generation = engine.lock_state().find_lease_mut(&id)?.guest.generation;
        for timeout_ms in [360_000, 20_000, 19_000] {
            let request = Request::Exec {
                argv: vec!["true".into()],
                cwd: None,
                timeout_ms,
            };
            let (socket, mut peer) = UnixStream::pair()?;
            if timeout_ms < 20_000 {
                peer.write_all(b"\0\0\0\x02{}")?;
            }
            peer.shutdown(Shutdown::Write)?;
            let result = engine.exchange_offline(&id, generation, clock, &name, socket, &request);
            if timeout_ms < 20_000 {
                assert_eq!(result?, serde_json::json!({}));
                assert_eq!(
                    sheprd_machine_protocol::read_reply(peer)?,
                    serde_json::to_vec(&request)?
                );
            } else {
                assert!(matches!(result, Err(Error::InvalidRequest(_))));
                assert_eq!(peer.read(&mut [0])?, 0);
            }
        }
        Ok(())
    }

    #[test]
    fn offline_exec_stops_writing_when_only_the_command_timeout_remains()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let engine = BrokerEngine::new(HostBackend::new());
        // The initial check sees 20s left. By the first write there are
        // only 18s left, so even a writable socket must receive no bytes.
        let start = Instant::now() - Duration::from_secs(12);
        let id = driver(&engine, start, OwnerKind::Agent, "driver")?;
        let clock = Clock::Fixed(start + Duration::from_secs(10));
        let request = Request::Exec {
            argv: vec!["true".into()],
            cwd: None,
            timeout_ms: 19_000,
        };
        let (socket, mut peer) = UnixStream::pair()?;
        peer.shutdown(Shutdown::Write)?;
        let result =
            engine.exchange_offline(&id, 0, clock, &parse_name("sandbox")?, socket, &request);
        assert!(matches!(result, Err(Error::AgentUnreachable { .. })));
        assert_eq!(peer.read(&mut [0])?, 0);
        Ok(())
    }

    #[test]
    fn offline_input_cannot_follow_a_reboot_or_handback()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let engine = BrokerEngine::new(HostBackend::new());
        let now = Instant::now();
        let clock = Clock::Fixed(now);
        let name = parse_name("sandbox")?;
        let machine = name.as_str().to_owned();
        let id = driver(&engine, now, OwnerKind::Agent, "driver")?;
        let input = Request::Type {
            text: "old input".into(),
        };
        let send = |generation, socket| {
            engine.exchange_offline(&id, generation, clock, &name, socket, &input)
        };
        let assert_discarded = |generation| -> Result<()> {
            let (socket, mut peer) = UnixStream::pair()?;
            peer.shutdown(Shutdown::Write)?;
            assert!(matches!(send(generation, socket), Err(Error::Busy(_))));
            assert_eq!(peer.read(&mut [0])?, 0);
            Ok(())
        };

        // Both transitions keep the same lease ID. A late connection may
        // already point at the replacement guest when the broker gets it.
        let generation =
            || -> Result<u64> { Ok(engine.lock_state().find_lease_mut(&id)?.guest.generation) };
        let before_restart = generation()?;
        engine
            .lock_state()
            .find_lease_mut(&id)?
            .invalidate_guest_requests();
        assert_discarded(before_restart)?;
        let before_takeover = generation()?;
        {
            let mut state = engine.lock_state();
            let driver = state.drivers.remove(&machine).ok_or(Error::LeaseExpired)?;
            state.parked.insert(machine.clone(), driver);
        }
        let (socket, mut peer) = UnixStream::pair()?;
        peer.shutdown(Shutdown::Write)?;
        assert!(matches!(
            send(before_takeover, socket),
            Err(Error::Paused(_))
        ));
        assert_eq!(peer.read(&mut [0])?, 0);
        assert!(engine.lock_state().resume_parked(&machine, now));
        assert_discarded(before_takeover)?;

        let (socket, mut peer) = UnixStream::pair()?;
        peer.write_all(b"\0\0\0\x02{}")?;
        assert_eq!(send(generation()?, socket)?, serde_json::json!({}));
        assert_eq!(
            sheprd_machine_protocol::read_reply(peer)?,
            serde_json::to_vec(&input)?
        );
        Ok(())
    }
}
