#![allow(clippy::expect_used, clippy::panic)]

use super::*;
use crate::engine::{
    capacity::{Limits, Resources},
    tests::FakeBackend,
};
use sheprd_machine_broker_client::protocol::{
    CapacityInfo, ClaimTarget, GuestOs, ImageInfo, LeaseId, LeaseInfo, LeasePolicy, NetworkPolicy,
    Owner, Reply, Request, SettingsChange,
};
use sheprd_machine_protocol::Request as AgentRequest;
use std::{
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Instant,
};

#[derive(Default)]
struct Host {
    inner: FakeBackend,
    clones: AtomicUsize,
    fail_start: AtomicBool,
    fail_stop: AtomicBool,
    reserve_during_boot: std::sync::OnceLock<std::sync::Weak<Engine>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    large: AtomicBool,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    resume_large: AtomicBool,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    desktop_booted_large: AtomicBool,
}

impl Backend for Host {
    fn supports_network_policy(&self, policy: &NetworkPolicy) -> bool {
        matches!(policy, NetworkPolicy::HostNat | NetworkPolicy::Offline)
    }

    fn list_machines(&self) -> Result<Vec<BackendMachine>> {
        let mut list = self.inner.list_machines()?;
        for item in &mut list {
            item.sandbox = item.name.starts_with("box");
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            if !item.sandbox && self.resume_large.load(Ordering::SeqCst) {
                item.saved = !item.state.is_live();
            }
        }
        Ok(list)
    }

    fn list_images(&self) -> Result<Vec<ImageInfo>> {
        let mut images = self.inner.list_images()?;
        for image in &mut images {
            image.sandbox = image.name == "box";
            if image.sandbox {
                image.guest_os = GuestOs::Linux;
            }
        }
        Ok(images)
    }

    fn capacity(&self) -> Result<CapacityInfo> {
        self.inner.capacity()
    }

    fn create_from_image(&self, name: &Name, image: &Name) -> Result<()> {
        self.clones.fetch_add(1, Ordering::SeqCst);
        self.inner.create_from_image(name, image)
    }

    fn fork_machine(&self, _: &Name, _: &Name) -> Result<()> {
        unreachable!()
    }

    fn delete_machine(&self, name: &Name) -> Result<()> {
        self.inner.delete_machine(name)
    }

    fn delete_image(&self, name: &Name) -> Result<()> {
        self.inner.delete_image(name)
    }

    fn save_image(&self, _: &Name, _: &Name) -> Result<ImageInfo> {
        unreachable!()
    }

    fn start(&self, name: &Name) -> Result<MachineState> {
        self.inner.start(name)?;
        if let Some(engine) = self
            .reserve_during_boot
            .get()
            .and_then(std::sync::Weak::upgrade)
        {
            engine.handle(Request::UpdateSettings {
                owner: owner(OwnerKind::Human),
                change: SettingsChange::KeepSlot { kept: true },
            })?;
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if name.as_str().starts_with("desk") {
            self.desktop_booted_large.store(
                self.large.load(Ordering::SeqCst) || self.resume_large.load(Ordering::SeqCst),
                Ordering::SeqCst,
            );
        }
        if self.fail_start.load(Ordering::SeqCst) {
            return Err(Error::Busy("boot failed after spawning".into()));
        }
        Ok(MachineState::Running)
    }

    fn suspend(&self, _: &Name) -> Result<MachineState> {
        unreachable!()
    }

    fn stop(&self, name: &Name, force: bool) -> Result<MachineState> {
        if self.fail_stop.load(Ordering::SeqCst) {
            return Err(Error::Busy("still running".into()));
        }
        self.inner.stop(name, force)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn configure(
        &self,
        _: &Name,
        _: sheprd_machine_host::Patch,
    ) -> Result<sheprd_machine_host::Settings> {
        Ok(sheprd_machine_host::Settings {
            cpus: 2,
            memory_gib: if self.large.load(Ordering::SeqCst) {
                7
            } else {
                2
            },
            ..Default::default()
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn booted_settings(&self, name: &Name) -> Result<sheprd_machine_host::Settings> {
        let mut settings = self.configure(name, sheprd_machine_host::Patch::default())?;
        if name.as_str().starts_with("desk") {
            settings.memory_gib = if self.desktop_booted_large.load(Ordering::SeqCst)
                || self.resume_large.load(Ordering::SeqCst)
            {
                7
            } else {
                2
            };
        }
        Ok(settings)
    }

    fn agent_request(&self, name: &Name, request: &AgentRequest) -> Result<serde_json::Value> {
        self.inner.agent_request(name, request)
    }
}

type Engine = BrokerEngine<Host>;

fn engine(slots: u32) -> Engine {
    let host = Host {
        inner: FakeBackend::default()
            .with_limit(1, 0)
            .with_image("box")
            .with_image("desk"),
        ..Default::default()
    };
    let mut engine = BrokerEngine::new(host);
    engine.limits = Limits::new(
        Resources {
            cpus: 8,
            memory_gib: 8,
        },
        1,
        slots,
    );
    engine
}

fn owner(kind: OwnerKind) -> Owner {
    Owner::new("tester", "Tester", kind).expect("owner")
}

fn claim(engine: &Engine, image: &str) -> Result<LeaseInfo> {
    let reply = engine.handle(Request::Claim {
        target: ClaimTarget::Image {
            image: image.into(),
            name_prefix: None,
        },
        owner: owner(OwnerKind::Agent),
        policy: LeasePolicy::disposable(30),
    })?;
    let Reply::Claimed { lease } = reply else {
        panic!("expected lease")
    };
    Ok(lease)
}

fn start(engine: &Engine, id: &LeaseId) -> Result<Reply> {
    engine.handle(Request::Start {
        lease_id: id.clone(),
    })
}

fn enable(engine: &Engine, value: &str) {
    engine.lock_state().pool.spec = Some(Spec::parse(value).expect("spec"));
}

#[test]
fn reserving_a_slot_during_prewarm_retires_the_unpublished_guest() -> Result<()> {
    let engine = Arc::new(engine(2));
    let first = claim(&engine, "box")?;
    start(&engine, &first.lease_id)?;
    enable(&engine, "box:1");
    engine
        .backend
        .reserve_during_boot
        .set(Arc::downgrade(&engine))
        .expect("first hook");
    engine.prepare_one()?;
    assert!(engine.lock_state().settings.agents.keep_slot_for_person);
    assert!(engine.lock_state().pool.ready.is_empty());
    assert_eq!(engine.backend.list_machines()?.len(), 1);
    assert!(matches!(claim(&engine, "box"), Err(Error::CapacityFull(_))));
    Ok(())
}

#[test]
fn offline_project_claim_cannot_consume_a_warm_headless_guest() -> Result<()> {
    let engine = engine(1);
    enable(&engine, "box:1");
    engine.prepare_one()?;
    let ready = engine.lock_state().pool.ready[0].clone();
    let result = engine.handle(Request::Claim {
        target: ClaimTarget::Image {
            image: "box".into(),
            name_prefix: None,
        },
        owner: owner(OwnerKind::Agent),
        policy: LeasePolicy {
            network: NetworkPolicy::Offline,
            ..LeasePolicy::disposable(30)
        },
    });
    assert!(matches!(result, Err(Error::Unsupported(reason)) if reason.contains("desktop image")));
    assert_eq!(claim(&engine, "box")?.machine, ready.as_str());
    Ok(())
}

#[test]
fn independent_admission_for_clones_starts_and_pending_work() -> Result<()> {
    let engine = engine(1);
    let first = claim(&engine, "box")?;
    let second = claim(&engine, "box")?;
    start(&engine, &first.lease_id)?;
    assert!(matches!(
        start(&engine, &second.lease_id),
        Err(Error::CapacityFull(_))
    ));
    assert!(matches!(claim(&engine, "box"), Err(Error::CapacityFull(_))));
    assert_eq!(engine.desktop_capacity()?.available, 1);
    let desk = claim(&engine, "desk")?;
    start(&engine, &desk.lease_id)?;
    assert_eq!(engine.desktop_capacity()?.available, 0);
    engine.handle(Request::Release {
        lease_id: first.lease_id,
    })?;
    let third = claim(&engine, "box")?;
    let name = Name::try_from(second.machine)?;
    let _starting = engine.reserve_start(&name, OwnerKind::Human, false)?;
    assert!(matches!(
        start(&engine, &third.lease_id),
        Err(Error::CapacityFull(_))
    ));
    assert!(matches!(claim(&engine, "box"), Err(Error::CapacityFull(_))));
    Ok(())
}

#[test]
fn clone_reservations_and_waiters_are_class_local() -> Result<()> {
    let engine = engine(1);
    let mut state = engine.lock_state();
    state.image_claims.insert("desk-reserved".into(), false);
    state.enqueue_waiter(OwnerKind::Human.priority(), WaitTarget::Capacity)?;
    drop(state);
    claim(&engine, "box")?;
    assert!(matches!(
        claim(&engine, "desk"),
        Err(Error::CapacityFull(_))
    ));
    Ok(())
}

#[test]
fn caps_only_lower_host_limits() {
    let cpu = Limits::new(
        Resources {
            cpus: 4,
            memory_gib: 64,
        },
        32,
        32,
    );
    assert_eq!((cpu.desktops, cpu.sandboxes), (2, 2));
    let ram = Limits::new(
        Resources {
            cpus: 32,
            memory_gib: 10,
        },
        32,
        32,
    );
    assert_eq!((ram.desktops, ram.sandboxes), (2, 5));
    let capped = Limits::new(ram.budget, 0, 1);
    assert_eq!((capped.desktops, capped.sandboxes), (0, 1));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn aggregate_memory_counts_boot_allocations_after_settings_change() -> Result<()> {
    let engine = engine(3);
    let desk = claim(&engine, "desk")?;
    engine.backend.large.store(true, Ordering::SeqCst);
    start(&engine, &desk.lease_id)?;
    engine.backend.large.store(false, Ordering::SeqCst);
    let sandbox = claim(&engine, "box")?;
    assert!(matches!(
        start(&engine, &sandbox.lease_id),
        Err(Error::CapacityFull(_))
    ));
    engine.handle(Request::Stop {
        lease_id: desk.lease_id,
        force: true,
    })?;
    start(&engine, &sandbox.lease_id)?;
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn external_desktop_reboot_changes_the_budget_between_broker_starts() -> Result<()> {
    let engine = engine(3);
    let desk = claim(&engine, "desk")?;
    let sandbox = claim(&engine, "box")?;
    start(&engine, &desk.lease_id)?;
    let name = Name::try_from(desk.machine)?;
    // The VM service restarts the desktop without a broker census in between.
    engine.backend.stop(&name, true)?;
    engine.backend.large.store(true, Ordering::SeqCst);
    engine.backend.start(&name)?;
    engine.backend.large.store(false, Ordering::SeqCst);
    assert!(matches!(
        start(&engine, &sandbox.lease_id),
        Err(Error::CapacityFull(_))
    ));
    engine.backend.stop(&name, true)?;
    engine.backend.start(&name)?;
    start(&engine, &sandbox.lease_id)?;
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn starting_desktop_keeps_its_reservation_until_boot_finishes() -> Result<()> {
    let engine = engine(3);
    let desk = Name::try_from(claim(&engine, "desk")?.machine)?;
    let sandbox = claim(&engine, "box")?;
    engine.backend.large.store(true, Ordering::SeqCst);
    let _slot = engine.reserve_start(&desk, OwnerKind::Human, false)?;
    engine.backend.large.store(false, Ordering::SeqCst);
    // The desktop appears live before its new boot record is available.
    engine.backend.inner.start(&desk)?;
    assert!(matches!(
        start(&engine, &sandbox.lease_id),
        Err(Error::CapacityFull(_))
    ));
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn resume_and_rediscovered_running_guests_use_booted_memory() -> Result<()> {
    let engine = engine(3);
    let desk = claim(&engine, "desk")?;
    let sandbox = claim(&engine, "box")?;
    // A saved desktop needs 7 GiB, even though its next boot is set to 2.
    engine.backend.resume_large.store(true, Ordering::SeqCst);
    start(&engine, &desk.lease_id)?;
    assert!(matches!(
        start(&engine, &sandbox.lease_id),
        Err(Error::CapacityFull(_))
    ));
    // Rediscover the desktop after a start outside the broker.
    let name = Name::try_from(desk.machine)?;
    engine.backend.stop(&name, true)?;
    engine.backend.start(&name)?;
    assert!(matches!(
        start(&engine, &sandbox.lease_id),
        Err(Error::CapacityFull(_))
    ));
    engine.handle(Request::Stop {
        lease_id: desk.lease_id.clone(),
        force: true,
    })?;
    engine.backend.resume_large.store(false, Ordering::SeqCst);
    start(&engine, &desk.lease_id)?;
    start(&engine, &sandbox.lease_id)?;
    Ok(())
}

#[test]
fn pool_is_opt_in_bounded_and_only_boots_sandbox_images() -> Result<()> {
    for invalid in [
        "",
        "box:0",
        "box:5",
        "box:1:1",
        "../box:1",
        "box:999999999999999999999999",
    ] {
        assert!(Spec::parse(invalid).is_none());
    }
    let engine = engine(2);
    engine.prepare_one()?;
    enable(&engine, "desk:1");
    assert!(engine.prepare_one().is_err());
    assert_eq!(engine.backend.clones.load(Ordering::SeqCst), 0);
    enable(&engine, "box:4");
    engine.prepare_one()?;
    engine.prepare_one()?;
    assert!(matches!(engine.prepare_one(), Err(Error::CapacityFull(_))));
    assert_eq!(engine.backend.clones.load(Ordering::SeqCst), 2);
    Ok(())
}

#[test]
fn idle_clones_are_private_and_checkout_is_single_use_even_at_capacity() -> Result<()> {
    let engine = engine(1);
    enable(&engine, "box:1");
    engine.prepare_one()?;
    let fresh = engine.backend.list_machines()?[0].name.clone();
    assert!(engine.build_machine_list(Instant::now())?.is_empty());
    for request in [
        Request::Claim {
            target: ClaimTarget::Machine {
                name: fresh.clone(),
            },
            owner: owner(OwnerKind::Agent),
            policy: LeasePolicy::default(),
        },
        Request::Watch {
            machine: fresh.clone(),
            owner: owner(OwnerKind::Human),
            ttl_seconds: None,
        },
        Request::TakeOver {
            machine: fresh.clone(),
            owner: owner(OwnerKind::Human),
            ttl_seconds: None,
            keep_machine: true,
            keep_driver: false,
        },
    ] {
        assert!(matches!(engine.handle(request), Err(Error::Busy(_))));
    }
    engine.lock_state().settings.agents.make_machines = false;
    assert!(matches!(claim(&engine, "box"), Err(Error::Unauthorized(_))));
    engine.lock_state().settings.agents.make_machines = true;
    let lease = claim(&engine, "box")?;
    assert_eq!(lease.machine, fresh);
    assert!(lease.disposable);
    assert_eq!(lease.source_image.as_deref(), Some("box"));
    start(&engine, &lease.lease_id)?;
    assert!(matches!(claim(&engine, "box"), Err(Error::CapacityFull(_))));
    let released = engine.handle(Request::Release {
        lease_id: lease.lease_id,
    })?;
    assert!(matches!(released, Reply::Released { deleted: true, .. }));
    assert!(engine.backend.list_machines()?.is_empty());
    engine.prepare_one()?;
    let next = claim(&engine, "box")?;
    assert_ne!(next.machine, fresh);
    assert_eq!(engine.backend.clones.load(Ordering::SeqCst), 2);
    let deleted = engine.reap_expired(Instant::now() + Duration::from_secs(60));
    assert_eq!(deleted, [next.machine]);
    Ok(())
}

#[test]
fn failed_boot_and_stop_stay_quarantined_and_count_against_pool_size() -> Result<()> {
    let engine = engine(2);
    enable(&engine, "box:1");
    engine.backend.fail_start.store(true, Ordering::SeqCst);
    engine.backend.fail_stop.store(true, Ordering::SeqCst);
    assert!(engine.prepare_one().is_err());
    engine.prepare_one()?;
    assert_eq!(engine.backend.clones.load(Ordering::SeqCst), 1);
    assert_eq!(engine.backend.list_machines()?.len(), 1);
    assert!(engine.build_machine_list(Instant::now())?.is_empty());
    engine.backend.fail_stop.store(false, Ordering::SeqCst);
    assert_eq!(engine.reap_expired(Instant::now()).len(), 1);
    assert!(engine.backend.list_machines()?.is_empty());
    Ok(())
}

#[test]
fn image_deletion_and_disconnect_cancel_refills() -> Result<()> {
    for request in [
        Request::DeleteImage {
            owner: owner(OwnerKind::Human),
            image: "box".into(),
        },
        Request::EmergencyDisconnect {
            owner: owner(OwnerKind::Human),
            reason: None,
        },
    ] {
        let engine = engine(2);
        enable(&engine, "box:1");
        engine.prepare_one()?;
        engine.handle(request)?;
        engine.prepare_one()?;
        assert!(engine.backend.list_machines()?.is_empty());
        assert!(engine.lock_state().pool.disabled());
    }
    Ok(())
}

#[test]
fn worker_shutdown_reaps_idle_and_checked_out_but_never_kept_guests() -> Result<()> {
    let engine = Arc::new(engine(3));
    let worker = engine.launch_pool(Spec::parse("box:3").expect("spec"));
    let state = engine.lock_state();
    let (state, _) = engine
        .notify
        .wait_timeout_while(state, Duration::from_secs(3), |s| s.pool.ready.is_empty())
        .expect("pool");
    assert_eq!(state.pool.ready.len(), 1);
    drop(state);
    let kept = claim(&engine, "box")?;
    engine.handle(Request::KeepMachine {
        owner: owner(OwnerKind::Human),
        machine: kept.machine.clone(),
    })?;
    engine.prepare_one()?;
    let _leased = claim(&engine, "box")?;
    engine.prepare_one()?;
    drop(worker);
    let machines = engine.backend.list_machines()?;
    assert_eq!(machines.len(), 1);
    assert_eq!(machines[0].name, kept.machine);
    Ok(())
}

#[test]
fn nonmatching_claim_replaces_idle_clone_without_reusing_it() -> Result<()> {
    let engine = engine(1);
    enable(&engine, "box:1");
    engine.prepare_one()?;
    let idle = engine.backend.list_machines()?[0].name.clone();
    let reply = engine.handle(Request::Claim {
        target: ClaimTarget::Image {
            image: "box".into(),
            name_prefix: Some("box-custom".into()),
        },
        owner: owner(OwnerKind::Agent),
        policy: LeasePolicy::disposable(30),
    })?;
    let Reply::Claimed { lease } = reply else {
        panic!("expected lease")
    };
    assert!(lease.machine.starts_with("box-custom-"));
    assert!(!engine.machine_exists(&idle)?);
    assert_eq!(engine.backend.clones.load(Ordering::SeqCst), 2);
    engine.prepare_one()?;
    assert!(engine.lock_state().pool.ready.is_empty());
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn shared_cpu_pressure_evicts_only_unclaimed_clones() -> Result<()> {
    let mut engine = engine(2);
    engine.limits = Limits::new(
        Resources {
            cpus: 4,
            memory_gib: 32,
        },
        1,
        2,
    );
    enable(&engine, "box:2");
    engine.prepare_one()?;
    engine.prepare_one()?;
    let leased = claim(&engine, "box")?;
    let desk = claim(&engine, "desk")?;
    start(&engine, &desk.lease_id)?;
    assert!(engine.machine_exists(&leased.machine)?);
    assert!(engine.lock_state().pool.ready.is_empty());
    let extra = claim(&engine, "box")?;
    assert!(matches!(
        start(&engine, &extra.lease_id),
        Err(Error::CapacityFull(_))
    ));
    Ok(())
}

#[test]
fn racing_claims_cannot_take_the_same_warm_guest() -> Result<()> {
    let engine = engine(1);
    enable(&engine, "box:1");
    engine.prepare_one()?;
    let results = thread::scope(|scope| {
        let first = scope.spawn(|| claim(&engine, "box"));
        let second = scope.spawn(|| claim(&engine, "box"));
        [first.join().expect("first"), second.join().expect("second")]
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(engine.backend.clones.load(Ordering::SeqCst), 1);
    assert_eq!(engine.lock_state().drivers.len(), 1);
    Ok(())
}

#[test]
fn shutdown_stops_in_flight_guest_before_deleting_disk() -> Result<()> {
    let engine = engine(1);
    enable(&engine, "box:1");
    engine.prepare_one()?;
    let lease = claim(&engine, "box")?;
    {
        let mut state = engine.lock_state();
        state.begin_in_flight(&lease.lease_id, &lease.machine);
        state.shutdown_pool();
    }
    thread::scope(|scope| {
        let stopping = scope.spawn(|| engine.finish_pool_shutdown());
        let until = Instant::now() + Duration::from_secs(2);
        while engine
            .find_machine(&lease.machine)
            .expect("disk still reserved")
            .state
            .is_live()
        {
            assert!(Instant::now() < until, "guest still running");
            thread::yield_now();
        }
        engine
            .lock_state()
            .end_in_flight(&lease.lease_id, &lease.machine, Instant::now());
        engine.notify.notify_all();
        stopping.join().expect("shutdown");
    });
    assert!(engine.backend.list_machines()?.is_empty());
    Ok(())
}

#[cfg(unix)]
#[test]
fn restart_drains_idle_guests_and_prevents_refill_during_handoff() -> Result<()> {
    let engine = engine(2);
    enable(&engine, "box:1");
    engine.prepare_one()?;
    assert_eq!(engine.backend.list_machines()?.len(), 1);
    let reservation = engine.prepare_restart()?;
    assert!(engine.backend.list_machines()?.is_empty());
    engine.lock_state().pool.retry_at = None;
    engine.prepare_one()?;
    assert!(engine.backend.list_machines()?.is_empty());
    drop(reservation);
    engine.prepare_one()?;
    let _active = claim(&engine, "box")?;
    assert!(matches!(engine.prepare_restart(), Err(Error::Busy(_))));
    assert_eq!(engine.backend.list_machines()?.len(), 1);
    Ok(())
}
