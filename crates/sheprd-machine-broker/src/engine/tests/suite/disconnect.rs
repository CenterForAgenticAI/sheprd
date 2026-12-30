use super::*;

#[test]
fn emergency_disconnect_preempts_agents_and_preserves_human_leases() {
    let engine = BrokerEngine::new(
        FakeBackend::default()
            .with_machine("vm-agent", MachineState::Running)
            .with_machine("vm-human", MachineState::Running),
    );
    let t0 = Instant::now();

    let Reply::Claimed { lease: agent_lease } = engine
        .handle_at(
            Request::Claim {
                target: ClaimTarget::Machine {
                    name: "vm-agent".into(),
                },
                owner: owner("claude", OwnerKind::Agent),
                policy: LeasePolicy::default(),
            },
            t0,
        )
        .expect("agent claim")
    else {
        panic!("expected claimed");
    };

    let Reply::Claimed { lease: human_lease } = engine
        .handle_at(
            Request::Claim {
                target: ClaimTarget::Machine {
                    name: "vm-human".into(),
                },
                owner: owner("alice", OwnerKind::Human),
                policy: LeasePolicy::default(),
            },
            t0,
        )
        .expect("human claim")
    else {
        panic!("expected claimed");
    };

    // Non-human caller is refused.
    let denied = engine
        .handle_at(
            Request::EmergencyDisconnect {
                owner: owner("claude", OwnerKind::Agent),
                reason: None,
            },
            t0,
        )
        .expect_err("agent disconnect refused");
    assert_eq!(denied.to_wire().0, ErrorCode::Unauthorized);

    // Human emergency disconnect preempts only the agent lease.
    let Reply::Disconnected { preempted } = engine
        .handle_at(
            Request::EmergencyDisconnect {
                owner: owner("menubar", OwnerKind::Human),
                reason: Some("kill switch".into()),
            },
            t0,
        )
        .expect("human emergency disconnect")
    else {
        panic!("expected disconnected");
    };
    assert_eq!(preempted, vec!["vm-agent".to_owned()]);

    // Agent receives typed Preempted on next call; human lease remains valid.
    let err = engine
        .handle_at(
            Request::Agent {
                lease_id: agent_lease.lease_id,
                request: AgentRequest::Hello,
            },
            t0,
        )
        .expect_err("preempted agent refused");
    assert_eq!(err.to_wire().0, ErrorCode::Preempted);

    engine
        .handle_at(
            Request::Renew {
                lease_id: human_lease.lease_id,
                ttl_seconds: Some(120),
            },
            t0,
        )
        .expect("human lease still valid");
}

#[test]
fn emergency_disconnect_deletes_disposable_agent_clones() {
    let engine = BrokerEngine::new(FakeBackend::default().with_image("base"));
    let t0 = Instant::now();
    let Reply::Claimed { lease } = engine
        .handle_at(
            Request::Claim {
                target: ClaimTarget::Image {
                    image: "base".into(),
                    name_prefix: Some("agent".into()),
                },
                owner: owner("claude", OwnerKind::Agent),
                policy: LeasePolicy::disposable(60),
            },
            t0,
        )
        .expect("disposable claim")
    else {
        panic!("expected claimed");
    };
    let clone_name = lease.machine.clone();

    engine
        .handle_at(
            Request::EmergencyDisconnect {
                owner: owner("menubar", OwnerKind::Human),
                reason: Some("kill switch".into()),
            },
            t0,
        )
        .expect("emergency disconnect");

    let Reply::Machines { machines } = engine
        .handle_at(Request::ListMachines, t0)
        .expect("list machines")
    else {
        panic!("expected machines");
    };
    assert!(
        !machines.iter().any(|m| m.name == clone_name),
        "disposable clone {clone_name} must be deleted on EmergencyDisconnect"
    );
}

#[test]
fn emergency_disconnect_preserves_user_vms_and_saved_images() {
    let engine = BrokerEngine::new(
        FakeBackend::default()
            .with_machine("user-mac", MachineState::Stopped)
            .with_image("golden-macos"),
    );
    let t0 = Instant::now();

    // Agent claims both a persistent user VM and a disposable clone of the image.
    let Reply::Claimed { lease: user_lease } = engine
        .handle_at(
            Request::Claim {
                target: ClaimTarget::Machine {
                    name: "user-mac".into(),
                },
                owner: owner("claude", OwnerKind::Agent),
                policy: LeasePolicy::default(),
            },
            t0,
        )
        .expect("claim user vm")
    else {
        panic!("expected claimed");
    };
    assert!(!user_lease.disposable);

    let Reply::Claimed { lease: clone_lease } = engine
        .handle_at(
            Request::Claim {
                target: ClaimTarget::Image {
                    image: "golden-macos".into(),
                    name_prefix: Some("scratch".into()),
                },
                owner: owner("claude", OwnerKind::Agent),
                policy: LeasePolicy::disposable(60),
            },
            t0,
        )
        .expect("claim disposable clone")
    else {
        panic!("expected claimed");
    };
    assert!(clone_lease.disposable);

    let Reply::Disconnected { preempted } = engine
        .handle_at(
            Request::EmergencyDisconnect {
                owner: owner("sheprd-ui", OwnerKind::Human),
                reason: Some("safety stop".into()),
            },
            t0,
        )
        .expect("emergency disconnect")
    else {
        panic!("expected disconnected");
    };
    assert_eq!(preempted.len(), 2);

    let Reply::Status {
        machines, images, ..
    } = engine
        .handle_at(Request::Status, t0)
        .expect("status after disconnect")
    else {
        panic!("expected status");
    };
    assert!(
        machines.iter().any(|m| m.name == "user-mac"),
        "user VM must never be deleted by EmergencyDisconnect"
    );
    assert!(
        !machines.iter().any(|m| m.name == clone_lease.machine),
        "disposable clone must be deleted by EmergencyDisconnect"
    );
    assert!(
        images.iter().any(|img| img.name == "golden-macos"),
        "golden images must never be deleted by EmergencyDisconnect"
    );
}
