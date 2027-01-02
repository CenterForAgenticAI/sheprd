//! Broker-held offline drivers without starting a hypervisor.
use crate::{
    BrokerEngine, HostBackend,
    engine::state::{ActiveLease, LeaseLocator},
};
use sheprd_machine_broker_client::protocol::{
    LeaseId, LeaseInfo, LeaseRole, NetworkPolicy, Owner, OwnerKind,
};
use std::time::{Duration, Instant};

pub(crate) fn driver(
    engine: &BrokerEngine<HostBackend>,
    now: Instant,
    kind: OwnerKind,
    key: &str,
    machine: &str,
    seconds: u64,
) -> crate::Result<LeaseInfo> {
    let mut state = engine.lock_state();
    let ttl = state.ttl_for(kind, Duration::from_secs(seconds));
    let id = LeaseId::new(key);
    let lease = ActiveLease {
        id: id.clone(),
        machine: machine.into(),
        owner: Owner::new(key, "Test", kind)?,
        role: LeaseRole::Driver,
        disposable: true,
        source_image: Some("linux".into()),
        network: NetworkPolicy::Offline,
        ttl,
        expires_at: now + ttl,
        guest: Default::default(),
        handoff: Default::default(),
        paused_for_human: None,
    };
    let info = lease.to_info(now);
    state.drivers.insert(machine.into(), lease);
    state.by_id.insert(
        id.clone(),
        LeaseLocator {
            machine: machine.into(),
            role: LeaseRole::Driver,
        },
    );
    // Keep deletion queued in memory. Never stop or delete a host VM.
    state.begin_in_flight(&id, machine);
    Ok(info)
}

pub(crate) fn assert_released(engine: &BrokerEngine<HostBackend>, lease: &LeaseInfo) {
    let state = engine.lock_state();
    assert!(!state.by_id.contains_key(&lease.lease_id));
    assert!(!state.drivers.contains_key(&lease.machine));
    assert!(state.pending_deletes.contains(&lease.machine));
}
