//! Independent queues and slot limits, sharing one budget for guest allocations.
//! A reservation lasts through the backend start, even if a concurrent census
//! has not yet seen the new machine.

use super::{
    BrokerEngine,
    claim::KEPT_SLOT,
    parse_name,
    state::{LeaseState, WaitTarget},
};
use crate::{Backend, BackendMachine, Error, Result};
use sheprd_machine_broker_client::protocol::{CapacityInfo, OwnerKind};
use sheprd_machine_host::Name;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Resources {
    pub(super) cpus: u32,
    pub(super) memory_gib: u32,
}

impl Resources {
    fn add(&mut self, other: Self) {
        self.cpus = self.cpus.saturating_add(other.cpus);
        self.memory_gib = self.memory_gib.saturating_add(other.memory_gib);
    }
}

pub(super) struct Limits {
    pub(super) budget: Resources,
    pub(super) desktops: u32,
    pub(super) sandboxes: u32,
}

impl Limits {
    pub(super) fn host() -> Self {
        #[cfg(all(not(test), any(target_os = "linux", target_os = "macos")))]
        let budget = {
            use sheprd_machine_host::{Limits, metadata::GuestOs};
            let host = Limits::host_for_guest(GuestOs::Linux);
            Resources {
                cpus: u32::from(*host.cpus.end()),
                memory_gib: u32::from(*host.memory_gib.end()),
            }
        };
        // In-memory test backends set their own limits independently of
        // the build machine. Unsupported native hosts reject VM operations.
        #[cfg(any(test, not(any(target_os = "linux", target_os = "macos"))))]
        let budget = Resources {
            cpus: 64,
            memory_gib: 128,
        };
        Self::new(
            budget,
            cap("SHEPRD_DESKTOP_SLOTS"),
            cap("SHEPRD_SANDBOX_SLOTS"),
        )
    }

    pub(super) fn new(budget: Resources, desktops: u32, sandboxes: u32) -> Self {
        // Two vCPUs minimum for either class. Desktop slot sizing also
        // respects the platform's own (possibly lower) limit at admission.
        let cpu_slots = budget.cpus / 2;
        Self {
            desktops: desktops.min(cpu_slots).min((budget.memory_gib / 4).max(1)),
            sandboxes: sandboxes.min(cpu_slots).min(budget.memory_gib / 2),
            budget,
        }
    }
}

fn cap(key: &str) -> u32 {
    const MAX: u32 = 32;
    match std::env::var_os(key) {
        None => MAX,
        Some(value) => value
            .to_str()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|n| *n <= MAX)
            .unwrap_or_else(|| {
                tracing::warn!(
                    key,
                    "Invalid VM slot limit, expected 0..=32. Disabling this class"
                );
                0
            }),
    }
}

pub(super) fn queue(sandbox: bool) -> WaitTarget {
    if sandbox {
        WaitTarget::SandboxCapacity
    } else {
        WaitTarget::Capacity
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The host backend reports all managed guests together. Unknown guests
/// (including an installer), and external VMs remain charged to desktops.
pub(super) fn slots(
    host: CapacityInfo,
    machines: &[BackendMachine],
    limits: &Limits,
    sandbox: bool,
    state: &LeaseState,
) -> CapacityInfo {
    let mut live = [0u32; 2];
    let mut starting = [0u32; 2];
    for item in machines {
        let index = usize::from(item.sandbox);
        if item.state.is_live() {
            live[index] += 1;
        } else if state.starting_machines.contains(&item.name) {
            starting[index] += 1;
        }
    }
    if sandbox {
        CapacityInfo::new(live[1].saturating_add(starting[1]), 0, limits.sandboxes)
    } else {
        let desktops = host.in_use.saturating_sub(live[1]).max(live[0]);
        CapacityInfo::new(
            desktops.saturating_add(starting[0]),
            host.other_vms,
            host.limit.min(limits.desktops),
        )
    }
}

impl LeaseState {
    pub(super) fn check_slots(
        &self,
        owner: OwnerKind,
        sandbox: bool,
        slots: CapacityInfo,
        machines: &[BackendMachine],
        cloning: bool,
    ) -> Result<()> {
        if self.refuses_starts {
            return Err(Error::Busy(
                "the broker is shutting its machines down".into(),
            ));
        }
        if self.kept_for_person(owner, sandbox, &slots, machines) {
            return Err(Error::CapacityFull(KEPT_SLOT.into()));
        }
        let pending = if cloning {
            count(
                self.image_claims
                    .values()
                    .filter(|&&class| class == sandbox)
                    .count(),
            )
        } else {
            0
        };
        if slots.available <= pending {
            let class = if sandbox { "sandbox" } else { "desktop" };
            return Err(Error::CapacityFull(format!(
                "all {} {class} slots are in use ({} managed, {} external, {pending} cloning)",
                slots.limit, slots.in_use, slots.other_vms
            )));
        }
        Ok(())
    }
}

pub(super) struct StartSlot<'a, B: Backend> {
    engine: &'a BrokerEngine<B>,
    machine: String,
}

impl<B: Backend> Drop for StartSlot<'_, B> {
    fn drop(&mut self) {
        let _capacity = self.engine.lock_capacity();
        self.engine
            .lock_state()
            .starting_machines
            .remove(&self.machine);
        self.engine.notify.notify_all();
    }
}

/// Remember what each running machine booted with. A settings change while
/// running applies to its next boot, so cannot free memory for another VM.
pub(super) type Allocations = HashMap<String, Resources>;

impl<B: Backend> BrokerEngine<B> {
    pub(super) fn desktop_capacity(&self) -> Result<CapacityInfo> {
        let _capacity = self.lock_capacity();
        let machines = self.backend.list_machines()?;
        let host = self.backend.capacity()?;
        Ok(slots(
            host,
            &machines,
            &self.limits,
            false,
            &self.lock_state(),
        ))
    }

    pub(super) fn reserve_start(
        &self,
        machine: &Name,
        owner: OwnerKind,
        warming: bool,
    ) -> Result<StartSlot<'_, B>> {
        loop {
            let mut allocations = self.lock_capacity();
            let machines = self.backend.list_machines()?;
            let item = machines
                .iter()
                .find(|m| m.name == machine.as_str())
                .ok_or_else(|| Error::NotFound(format!("machine {machine}")))?;
            if warming && !item.sandbox {
                return Err(Error::InvalidRequest(
                    "only sandbox templates can be prewarmed".into(),
                ));
            }
            let host = self.backend.capacity()?;
            let starting = {
                let mut state = self.lock_state();
                let cap = slots(host, &machines, &self.limits, item.sandbox, &state);
                let available = state.check_slots(owner, item.sandbox, cap, &machines, warming);
                if !warming
                    && item.sandbox
                    && matches!(available, Err(Error::CapacityFull(_)))
                    && let Some(idle) = state.retire_idle()
                {
                    drop(state);
                    drop(allocations);
                    self.delete_pending_clone(idle.as_str(), None)?;
                    continue;
                }
                available?;
                state.starting_machines.clone()
            };
            allocations.retain(|name, _| {
                starting.contains(name)
                    || machines
                        .iter()
                        .any(|m| m.name == *name && m.state.is_live())
            });
            for live in machines.iter().filter(|m| m.state.is_live()) {
                if !allocations.contains_key(&live.name) {
                    let settings = self.resources(&parse_name(&live.name)?, live)?;
                    allocations.insert(live.name.clone(), settings);
                }
            }
            let requested = self.resources(machine, item)?;
            let mut total = requested;
            for value in allocations.values() {
                total.add(*value);
            }
            let budget = &self.limits.budget;
            if total.cpus > budget.cpus || total.memory_gib > budget.memory_gib {
                let retired = if warming {
                    None
                } else {
                    self.lock_state().retire_idle()
                };
                if let Some(idle) = retired {
                    drop(allocations);
                    self.delete_pending_clone(idle.as_str(), None)?;
                    continue;
                }
                return Err(Error::CapacityFull(format!(
                    "starting {machine} needs a total of {} vCPUs and {} GiB, host budget is {} vCPUs and {} GiB",
                    total.cpus, total.memory_gib, budget.cpus, budget.memory_gib
                )));
            }
            let mut state = self.lock_state();
            if state.refuses_starts
                || (warming && (state.pool.disabled() || !state.settings.agents.make_machines))
            {
                return Err(Error::Busy(
                    "the broker is ending sandbox preparation".into(),
                ));
            }
            let name = machine.as_str().to_owned();
            allocations.insert(name.clone(), requested);
            state.starting_machines.insert(name.clone());
            if owner == OwnerKind::Human {
                state.started_by_agents.remove(&name);
            } else {
                state.started_by_agents.insert(name.clone());
            }
            return Ok(StartSlot {
                engine: self,
                machine: name,
            });
        }
    }

    fn resources(&self, name: &Name, machine: &BackendMachine) -> Result<Resources> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let settings = if machine.saved || machine.state.is_live() {
            self.backend.booted_settings(name)
        } else {
            self.backend
                .configure(name, sheprd_machine_host::Patch::default())
        };
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        match settings {
            Ok(settings) => {
                return Ok(Resources {
                    cpus: u32::from(settings.cpus),
                    memory_gib: u32::from(settings.memory_gib),
                });
            }
            Err(Error::Unsupported(_)) => {}
            Err(error) => return Err(error),
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let _ = (name, machine);
        // Backends without settings expose only their own slot count.
        Ok(Resources::default())
    }
}
