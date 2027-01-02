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

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn handoff_after_dispatch_never_reports_an_unperformed_command()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        Error,
        engine::{Clock, parse_name},
    };
    use sheprd_machine_broker_client::protocol::HandoffNote;
    use sheprd_machine_protocol::Request;
    use std::{io::Write, os::unix::net::UnixStream};

    let engine = BrokerEngine::new(HostBackend::new());
    let now = Instant::now();
    let clock = Clock::Fixed(now);
    let name = parse_name("sandbox")?;
    let id = driver(&engine, now, OwnerKind::Agent, "agent", "sandbox", 60)?.lease_id;
    engine.lock_state().find_lease_mut(&id)?.handoff.enabled = true;
    let request = Request::Exec {
        argv: vec!["true".into()],
        cwd: None,
        timeout_ms: 1000,
    };
    let (socket, mut guest) = UnixStream::pair()?;
    guest.set_read_timeout(Some(Duration::from_secs(3)))?;
    std::thread::scope(|scope| -> Result<(), Box<dyn std::error::Error>> {
        let running =
            scope.spawn(|| engine.exchange_offline(&id, 0, clock, &name, socket, &request));
        assert_eq!(
            sheprd_machine_protocol::read_reply(&guest)?,
            serde_json::to_vec(&request)?
        );
        {
            let mut state = engine.lock_state();
            let agent = state.drivers.remove("sandbox").ok_or(Error::LeaseExpired)?;
            state.parked.insert("sandbox".into(), agent);
        }
        let human = driver(&engine, now, OwnerKind::Human, "human", "sandbox", 60)?;
        let note = HandoffNote {
            user_note: "Settings changed".into(),
            ..Default::default()
        };
        engine.return_control(&human.lease_id, Some(note), clock)?;
        guest.write_all(b"\0\0\0\x02{}")?;
        let result = running.join().map_err(|_| "exchange panicked")?;
        assert!(matches!(result, Err(Error::HandoffAfterDispatch)));
        assert!(matches!(
            engine.lock_state().find_lease_mut(&id),
            Err(Error::HandoffPending)
        ));
        Ok(())
    })
}
