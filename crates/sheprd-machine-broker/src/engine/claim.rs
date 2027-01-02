//! Exclusive driver claiming for named machines and golden image clones,
//! with priority-ordered waiting and atomic clone-name reservation.

use super::{
    BrokerEngine, Clock, capacity,
    manage::only_a_person,
    new_lease_id, parse_name, random_hex,
    rules::Doing,
    state::{ActiveLease, LeaseLocator, LeaseState, MAX_DRIVER_LEASES, WaitTarget},
    validate_network_policy,
};
use crate::{Error, Result, backend::Backend};
use sheprd_machine_broker_client::protocol::{
    ClaimTarget, GuestOs, LeasePolicy, LeaseRole, NetworkPolicy, Owner, OwnerKind, Reply, clamp_ttl,
};
use sheprd_machine_host::Name;
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

/// Why an agent does not get the last slot.
pub(super) const KEPT_SLOT: &str = "the last VM slot is kept for the person at this computer; stop a machine you started, or ask them";

/// RAII guard that guarantees a queued waiter is always removed on every exit
/// path (success, timeout, or early `?` error), so no orphaned waiter can ever
/// block subsequent claims.
struct WaiterGuard<'a, B: Backend> {
    engine: &'a BrokerEngine<B>,
    seq: u64,
}

impl<'a, B: Backend> WaiterGuard<'a, B> {
    fn enqueue(engine: &'a BrokerEngine<B>, priority: u8, target: WaitTarget) -> Result<Self> {
        let seq = engine.lock_state().enqueue_waiter(priority, target)?;
        Ok(Self { engine, seq })
    }

    fn seq(&self) -> u64 {
        self.seq
    }
}

impl<B: Backend> Drop for WaiterGuard<'_, B> {
    fn drop(&mut self) {
        self.engine.lock_state().remove_waiter(self.seq);
        self.engine.notify.notify_all();
    }
}

impl<B: Backend> BrokerEngine<B> {
    pub(super) fn claim(
        &self,
        target: ClaimTarget,
        owner: Owner,
        policy: LeasePolicy,
        clock: Clock,
    ) -> Result<Reply> {
        owner.validate()?;
        validate_network_policy(&policy.network)?;
        if !self.backend.supports_network_policy(&policy.network) {
            return Err(Error::Unsupported(format!(
                "backend does not enforce requested network policy {:?}",
                policy.network
            )));
        }
        if policy.network == NetworkPolicy::Offline
            && (!policy.disposable || !matches!(target, ClaimTarget::Image { .. }))
        {
            return Err(Error::Unsupported(
                "offline requires a disposable Linux image clone".into(),
            ));
        }
        if matches!(target, ClaimTarget::Image { .. }) {
            self.lock_state().may(&owner, Doing::MakeMachines)?;
        }
        match target {
            ClaimTarget::Machine { name } => self.claim_machine(&name, owner, policy, clock),
            ClaimTarget::Image { image, name_prefix } => {
                self.claim_image(&image, name_prefix.as_deref(), owner, policy, clock)
            }
        }
    }

    fn claim_machine(
        &self,
        raw_name: &str,
        owner: Owner,
        policy: LeasePolicy,
        clock: Clock,
    ) -> Result<Reply> {
        let ttl = Duration::from_secs(policy.clamped_ttl());
        let wait = Duration::from_secs(policy.clamped_wait());
        let network = policy.network;
        let name = parse_name(raw_name)?;
        let canonical = name.as_str().to_owned();
        // Only a person can recover an offline disk left by a previous broker.
        if self.find_machine(&canonical)?.network == NetworkPolicy::Offline {
            return Err(Error::Unsupported(
                "an offline clone cannot be claimed by name, use human takeover".into(),
            ));
        }

        let start = clock.now();
        let deadline = start + wait;
        let target = WaitTarget::Machine(canonical.clone());
        let waiter = if !wait.is_zero() {
            Some(WaiterGuard::enqueue(
                self,
                owner.kind.priority(),
                target.clone(),
            )?)
        } else {
            None
        };

        let mut queued_cleanup = false;
        let result = {
            let mut guard = self.lock_state();
            loop {
                let tick = if wait.is_zero() {
                    start
                } else {
                    Instant::now()
                };
                if guard.prune_expired(tick) {
                    queued_cleanup = true;
                }
                if let Some(waiter) = waiter.as_ref()
                    && let Some(reason) = guard.waiter_preempted(waiter.seq())
                {
                    break Err(Error::Preempted(reason.to_owned()));
                }
                if guard.pending_deletes.contains(&canonical) {
                    break Err(Error::NotFound(format!("machine {canonical}")));
                }
                if guard.pending_clones.contains(&canonical) {
                    break Err(Error::Busy(format!("{canonical} is being created")));
                }
                let is_free = !guard.drivers.contains_key(&canonical);
                let our_turn = match waiter.as_ref() {
                    Some(waiter) => guard.is_front_waiter(waiter.seq(), &target),
                    None => {
                        !guard.has_waiter_with_at_least_priority(owner.kind.priority(), &target)
                    }
                };
                if is_free && our_turn {
                    if guard.drivers.len() >= MAX_DRIVER_LEASES {
                        break Err(Error::Busy("too many active driver leases".into()));
                    }
                    let lease_id = match new_lease_id() {
                        Ok(id) => id,
                        Err(error) => break Err(error),
                    };
                    // The rules as they are now: it may have waited a while.
                    let ttl = guard.ttl_for(owner.kind, ttl);
                    let disposable = guard.disposable_machines.contains_key(&canonical);
                    let source_image = guard
                        .disposable_machines
                        .get(&canonical)
                        .and_then(Clone::clone);
                    let lease = ActiveLease {
                        id: lease_id.clone(),
                        machine: canonical.clone(),
                        owner: owner.clone(),
                        role: LeaseRole::Driver,
                        disposable,
                        source_image,
                        network,
                        ttl,
                        expires_at: tick + ttl,
                        guest: Default::default(),
                        handoff: super::state::Handoff {
                            enabled: policy.handoff_notes,
                            pending: None,
                        },
                        paused_for_human: None,
                    };
                    let info = lease.to_info(tick);
                    guard.by_id.insert(
                        lease_id,
                        LeaseLocator {
                            machine: canonical.clone(),
                            role: LeaseRole::Driver,
                        },
                    );
                    guard.drivers.insert(canonical.clone(), lease);
                    guard
                        .audit
                        .record("claim", Some(canonical.clone()), Some(owner.clone()), "ok");
                    break Ok(Reply::Claimed { lease: info });
                }

                if wait.is_zero() || tick >= deadline {
                    let detail = guard
                        .drivers
                        .get(&canonical)
                        .map(|holder| {
                            format!(
                                "{canonical} is held by {} ({}s remaining)",
                                holder.owner.display_name(),
                                holder.remaining_seconds(tick)
                            )
                        })
                        .unwrap_or_else(|| {
                            format!("{canonical} is busy (higher-priority waiter queued)")
                        });
                    break Err(Error::Busy(detail));
                }
                let remaining = deadline.saturating_duration_since(tick);
                let slice = remaining.min(Duration::from_millis(250));
                let (new_guard, _) = self
                    .notify
                    .wait_timeout(guard, slice)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                guard = new_guard;
            }
        };

        drop(waiter);
        if queued_cleanup {
            let _ = self.drain_pending_deletes();
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn claim_image(
        &self,
        raw_image: &str,
        name_prefix: Option<&str>,
        owner: Owner,
        policy: LeasePolicy,
        clock: Clock,
    ) -> Result<Reply> {
        let ttl = Duration::from_secs(policy.clamped_ttl());
        let wait = Duration::from_secs(policy.clamped_wait());
        let disposable = policy.disposable;
        let network = policy.network;
        let image = parse_name(raw_image)?;
        // Validate prefix BEFORE enqueueing any waiter so invalid requests
        // never touch the wait queue.
        let prefix = match name_prefix {
            Some(raw) => parse_name(raw)?.as_str().to_owned(),
            None => image.as_str().to_owned(),
        };
        let images = self.backend.list_images()?;
        let info = images
            .iter()
            .find(|item| item.name == image.as_str())
            .ok_or_else(|| Error::NotFound(format!("image {}", image.as_str())))?;
        if network == NetworkPolicy::Offline && (info.guest_os != GuestOs::Linux || info.sandbox) {
            return Err(Error::Unsupported(
                "offline requires a Linux desktop image".into(),
            ));
        }
        let sandbox = info.sandbox;
        let target = capacity::queue(sandbox);
        let pooled =
            sandbox && disposable && prefix == image.as_str() && network == NetworkPolicy::HostNat;

        let start = clock.now();
        let deadline = start + wait;
        let waiter = if !wait.is_zero() {
            Some(WaiterGuard::enqueue(
                self,
                owner.kind.priority(),
                target.clone(),
            )?)
        } else {
            None
        };

        let reserved_clone = loop {
            let tick = if wait.is_zero() {
                start
            } else {
                Instant::now()
            };
            let _cap_guard = self.lock_capacity();
            let machines = self.backend.list_machines()?;
            let existing: BTreeSet<String> =
                machines.iter().map(|item| item.name.clone()).collect();
            let host = self.backend.capacity()?;
            let mut guard = self.lock_state();
            if let Some(waiter) = waiter.as_ref()
                && let Some(reason) = guard.waiter_preempted(waiter.seq())
            {
                break Err(Error::Preempted(reason.to_owned()));
            }
            // The person may have changed the rules while this waited.
            if let Err(refused) = guard.may(&owner, Doing::MakeMachines) {
                break Err(refused);
            }
            let our_turn = match waiter.as_ref() {
                Some(waiter) => guard.is_front_waiter(waiter.seq(), &target),
                None => !guard.has_waiter_with_at_least_priority(owner.kind.priority(), &target),
            };
            if our_turn
                && pooled
                && !guard.refuses_starts
                && guard.drivers.len() < MAX_DRIVER_LEASES
                && let Some(name) = guard.pool.ready(&image, &machines)
            {
                let id = new_lease_id()?;
                guard.pool.checkout(&name);
                guard.pending_clones.remove(name.as_str());
                if owner.kind == OwnerKind::Human {
                    guard.started_by_agents.remove(name.as_str());
                }
                let now = clock.now();
                let lease = ActiveLease::from_image(
                    id,
                    name,
                    &image,
                    owner,
                    network,
                    ttl,
                    disposable,
                    policy.handoff_notes,
                    now,
                );
                return Ok(guard.grant_image(lease, now, "prewarmed"));
            }
            let slots = capacity::slots(host, &machines, &self.limits, sandbox, &guard);
            let available = guard.check_slots(owner.kind, sandbox, slots, &machines, true);
            if available.is_ok() && our_turn {
                let name = reserve_clone_name_locked(&prefix, &existing, &mut guard)?;
                guard.image_claims.insert(name.as_str().to_owned(), sandbox);
                break Ok((name, guard.disconnect_epoch));
            }
            if sandbox
                && our_turn
                && matches!(available, Err(Error::CapacityFull(_)))
                && let Some(idle) = guard.retire_idle()
            {
                drop(guard);
                drop(_cap_guard);
                self.delete_pending_clone(idle.as_str(), None)?;
                continue;
            }
            if wait.is_zero() || tick >= deadline || guard.refuses_starts {
                break Err(available.err().unwrap_or_else(|| {
                    Error::CapacityFull("a higher-priority claim is waiting".into())
                }));
            }
            drop(_cap_guard);
            let remaining = deadline.saturating_duration_since(tick);
            let slice = remaining.min(Duration::from_millis(250));
            let (_guard, _) = self
                .notify
                .wait_timeout(guard, slice)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        };

        drop(waiter);
        let (clone_name, start_epoch) = reserved_clone?;
        self.clone_and_lease(
            clone_name,
            image,
            owner,
            network,
            ttl,
            disposable,
            policy.handoff_notes,
            start_epoch,
            clock,
        )
    }

    /// Makes machine `name`, exactly as the person called it, and gives them
    /// the lease on it. No slot is needed until it starts.
    pub(super) fn create_machine(
        &self,
        owner: Owner,
        image: &str,
        name: &str,
        disposable: bool,
        ttl_seconds: Option<u64>,
        clock: Clock,
    ) -> Result<Reply> {
        only_a_person(&owner, "make a machine")?;
        let image = self.find_image(image)?;
        let name = parse_name(name)?;
        let ttl = Duration::from_secs(
            ttl_seconds.map_or_else(|| LeasePolicy::default().clamped_ttl(), clamp_ttl),
        );
        let start_epoch = {
            let mut guard = self.lock_state();
            if guard.is_reserved_or_deleting(name.as_str()) {
                return Err(Error::AlreadyExists(format!("machine {name}")));
            }
            guard.pending_clones.insert(name.as_str().to_owned());
            guard.disconnect_epoch
        };
        // Reserved first, so that no other request makes it in between.
        match self.machine_exists(name.as_str()) {
            Ok(false) => {}
            taken => {
                self.lock_state().pending_clones.remove(name.as_str());
                self.notify.notify_all();
                return Err(taken
                    .err()
                    .unwrap_or_else(|| Error::AlreadyExists(format!("machine {name}"))));
            }
        }
        self.clone_and_lease(
            name,
            image,
            owner,
            NetworkPolicy::HostNat,
            ttl,
            disposable,
            false,
            start_epoch,
            clock,
        )
    }

    /// Clones `image` as `clone_name`, which the caller has reserved, and
    /// leases it to `owner`.
    #[allow(clippy::too_many_arguments)]
    fn clone_and_lease(
        &self,
        clone_name: Name,
        image: Name,
        owner: Owner,
        network: NetworkPolicy,
        ttl: Duration,
        disposable: bool,
        handoff_notes: bool,
        start_epoch: u64,
        clock: Clock,
    ) -> Result<Reply> {
        let clone_str = clone_name.as_str().to_owned();

        let created = new_lease_id().and_then(|id| {
            if network == NetworkPolicy::Offline {
                self.backend.create_offline(&clone_name, &image)?;
            } else {
                self.backend.create_from_image(&clone_name, &image)?;
            }
            Ok(id)
        });
        let grant_now = clock.now();
        let mut guard = self.lock_state();
        guard.pending_clones.remove(&clone_str);
        guard.image_claims.remove(&clone_str);
        self.notify.notify_all();
        let lease_id = created?;
        if owner.kind != OwnerKind::Human && guard.disconnect_epoch != start_epoch {
            let reason = guard
                .last_disconnect_reason
                .clone()
                .unwrap_or_else(|| "emergency disconnect".to_owned());
            guard.pending_deletes.insert(clone_str);
            drop(guard);
            self.drain_pending_deletes();
            self.notify.notify_all();
            return Err(Error::Preempted(reason));
        }
        if guard.drivers.len() >= MAX_DRIVER_LEASES {
            guard.pending_deletes.insert(clone_str);
            drop(guard);
            self.drain_pending_deletes();
            return Err(Error::Busy("too many active driver leases".into()));
        }

        let lease = ActiveLease::from_image(
            lease_id,
            clone_name,
            &image,
            owner,
            network,
            ttl,
            disposable,
            handoff_notes,
            grant_now,
        );
        Ok(guard.grant_image(lease, grant_now, "cloned"))
    }
}

impl ActiveLease {
    #[allow(clippy::too_many_arguments)]
    fn from_image(
        id: sheprd_machine_broker_client::protocol::LeaseId,
        name: Name,
        image: &Name,
        owner: Owner,
        network: NetworkPolicy,
        ttl: Duration,
        disposable: bool,
        handoff_notes: bool,
        now: Instant,
    ) -> Self {
        Self {
            id,
            machine: name.into(),
            owner,
            role: LeaseRole::Driver,
            disposable,
            source_image: Some(image.as_str().to_owned()),
            network,
            ttl,
            expires_at: now + ttl,
            guest: Default::default(),
            handoff: super::state::Handoff {
                enabled: handoff_notes,
                pending: None,
            },
            paused_for_human: None,
        }
    }
}

impl LeaseState {
    fn grant_image(&mut self, mut lease: ActiveLease, now: Instant, action: &str) -> Reply {
        lease.ttl = self.ttl_for(lease.owner.kind, lease.ttl);
        lease.expires_at = now + lease.ttl;
        if lease.disposable {
            self.disposable_machines
                .insert(lease.machine.clone(), lease.source_image.clone());
        }
        let info = lease.to_info(now);
        self.by_id.insert(
            lease.id.clone(),
            LeaseLocator {
                machine: lease.machine.clone(),
                role: LeaseRole::Driver,
            },
        );
        self.audit.record(
            "claim_image",
            Some(lease.machine.clone()),
            Some(lease.owner.clone()),
            format!(
                "{action} from {}",
                lease.source_image.as_deref().unwrap_or_default()
            ),
        );
        self.drivers.insert(lease.machine.clone(), lease);
        Reply::Claimed { lease: info }
    }
}

pub(super) fn reserve_clone_name_locked(
    prefix: &str,
    existing: &BTreeSet<String>,
    guard: &mut LeaseState,
) -> Result<Name> {
    let stem_len = prefix.len().min(55);
    let stem = &prefix[..stem_len];
    for _ in 0..32 {
        let candidate = format!("{stem}-{}", random_hex(4)?);
        if !existing.contains(&candidate)
            && !guard.is_reserved_or_deleting(&candidate)
            && !guard.drivers.contains_key(&candidate)
            && let Ok(name) = Name::try_from(candidate.clone())
        {
            guard.pending_clones.insert(candidate);
            return Ok(name);
        }
    }
    Err(Error::Busy("unable to allocate unique clone name".into()))
}

#[cfg(test)]
mod tests;
