#![allow(clippy::unwrap_used)]

use crate::{
    BrokerEngine, HostBackend,
    backend::validate_project,
    engine::tests::offline,
    mcp::{
        BrokerMcpHandler, InProcessTransport,
        sandbox::{Grant, sandbox_ready, setup_failure},
    },
};
use serde_json::json;
use sheprd_machine_broker_client::protocol::{
    ErrorCode, LeaseId, NetworkPolicy, Owner, OwnerKind, Request, SettingsChange,
};
use sheprd_mcp::{Call, Handler};
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

#[test]
fn sandbox_requires_a_local_grant_and_refuses_path_and_write_overrides() {
    let engine = Arc::new(BrokerEngine::new(HostBackend::new()));
    let owner = Owner::new("test", "Test", OwnerKind::Agent).unwrap();
    let mut handler = BrokerMcpHandler::new(InProcessTransport::new(engine), owner, false, None);
    let call = |args: serde_json::Value| Call {
        name: "vm_sandbox".into(),
        arguments: args.as_object().unwrap().clone(),
        client: None,
    };
    assert!(!handler.tools().iter().any(|t| t.name == "vm_sandbox"));
    assert!(handler.call(call(json!({"image":"linux"}))).is_err());
    let dir = crate::test_dir::private_dir();
    let root = dir.path().canonicalize().unwrap();
    assert!(validate_project(&root).is_err());
    fs::create_dir(root.join(".git")).unwrap();
    validate_project(&root).unwrap();
    assert!(validate_project(&root.join(".git")).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&root, root.join("alias")).unwrap();
        assert!(validate_project(&root.join("alias")).is_err());
    }
    handler.project = Some(Grant::new(fs::File::open(&root).unwrap(), root, false).unwrap());
    assert!(handler.tools().iter().any(|t| t.name == "vm_sandbox"));
    for ttl in [15, 3601] {
        let args = json!({"image":"linux","ttl_seconds":ttl});
        let error = handler
            .tool_sandbox(args.as_object().unwrap(), None)
            .unwrap_err();
        assert!(error.contains("ttl_seconds"), "{error}");
    }
    for args in [
        json!({"image":"linux","path":"/"}),
        json!({"image":"linux","writable":true}),
        json!({"image":"linux","network":"host_nat"}),
    ] {
        assert!(
            handler
                .tool_sandbox(args.as_object().unwrap(), None)
                .is_err()
        );
    }
}

#[test]
fn a_replacement_checkout_does_not_inherit_the_grant() {
    let dir = crate::test_dir::private_dir();
    let root = dir.path().canonicalize().unwrap().join("checkout");
    fs::create_dir_all(root.join(".git")).unwrap();
    let grant = Grant::new(fs::File::open(&root).unwrap(), root.clone(), true).unwrap();
    fs::rename(&root, dir.path().join("original")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    validate_project(&root).unwrap();
    assert!(matches!(
        crate::backend::validate_share(&grant.share),
        Err(crate::Error::InvalidRequest(_))
    ));
}

#[test]
fn cancelled_setup_stops_before_boot_and_readiness_probes() {
    let engine = Arc::new(BrokerEngine::new(HostBackend::new()));
    let owner = Owner::new("test", "Test", OwnerKind::Agent).unwrap();
    let mut handler = BrokerMcpHandler::new(InProcessTransport::new(engine), owner, false, None);
    let flag = Arc::new(AtomicBool::new(false));
    handler.begin_request(Arc::clone(&flag));
    flag.store(true, Ordering::Relaxed);
    let start = Request::Start {
        lease_id: LeaseId::new("expired"),
    };
    for result in [
        handler.prepare_project("sandbox", start, false),
        handler.wait_for_agent("sandbox"),
    ] {
        assert!(
            matches!(result, Err(crate::Error::Io(e)) if e.kind() == std::io::ErrorKind::Interrupted)
        );
    }
    handler.end_request();
    assert!(!handler.cancelled());
}

#[test]
fn cancellation_before_reply_releases_only_the_new_sandbox() {
    let engine = Arc::new(BrokerEngine::new(HostBackend::new()));
    let owner = Owner::new("test", "Test", OwnerKind::Agent).unwrap();
    let mut handler =
        BrokerMcpHandler::new(InProcessTransport::new(engine.clone()), owner, false, None);
    for (name, cancelled) in [("previous", false), ("new", true)] {
        let flag = Arc::new(AtomicBool::new(false));
        handler.begin_request(Arc::clone(&flag));
        let lease =
            offline::driver(&engine, Instant::now(), OwnerKind::Agent, name, name, 300).unwrap();
        handler
            .record_claim(&lease, &NetworkPolicy::Offline)
            .unwrap();
        assert_eq!(handler.pending_offline_claim.as_deref(), Some(name));
        flag.store(cancelled, Ordering::Relaxed);
        handler.end_request();
        assert!(handler.pending_offline_claim.is_none());
        if cancelled {
            offline::assert_released(&engine, &lease);
        }
    }
    engine
        .handle(Request::Renew {
            lease_id: handler.require_lease("previous").unwrap(),
            ttl_seconds: None,
        })
        .unwrap();
    assert!(handler.require_lease("new").is_err());
}

#[test]
fn takeover_during_setup_does_not_suggest_waiting_for_a_released_lease() {
    let paused = crate::Error::from(crate::mcp::TransportError {
        code: Some(ErrorCode::Paused),
        message: "Call vm_wait to wait for them; your lease is kept".into(),
    });
    let reason = setup_failure(&paused);
    assert!(reason.contains("vm_sandbox"));
    assert!(!reason.contains("vm_wait"));
    assert!(!reason.contains("lease is kept"));
}

#[test]
fn sandbox_requests_selected_ttl_and_reports_the_broker_limit() {
    let engine = Arc::new(BrokerEngine::new(HostBackend::new()));
    engine
        .handle(Request::UpdateSettings {
            owner: Owner::new("person", "Person", OwnerKind::Human).unwrap(),
            change: SettingsChange::LongestLease { seconds: 600 },
        })
        .unwrap();
    let owner = Owner::new("test", "Test", OwnerKind::Agent).unwrap();
    let mut handler = BrokerMcpHandler::new(
        InProcessTransport::new(engine.clone()),
        owner,
        false,
        Some(450),
    );
    let dir = crate::test_dir::private_dir();
    let root = dir.path().canonicalize().unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    handler.project = Some(Grant::new(fs::File::open(&root).unwrap(), root, false).unwrap());
    for (args, requested, granted) in [
        (json!({"image":"linux"}), 450, 450),
        (json!({"image":"linux","ttl_seconds":16}), 16, 16),
        (json!({"image":"linux","ttl_seconds":900}), 900, 600),
    ] {
        let (request, share) = handler
            .sandbox_request(args.as_object().unwrap(), None)
            .unwrap();
        let Request::Claim { owner, policy, .. } = request else {
            panic!("expected a claim")
        };
        assert_eq!(policy.ttl_seconds, requested);
        assert_eq!(policy.network, NetworkPolicy::Offline);
        assert!(policy.disposable);
        let name = format!("sandbox-{requested}");
        let lease = offline::driver(
            &engine,
            Instant::now(),
            owner.kind,
            &name,
            &name,
            policy.clamped_ttl(),
        )
        .unwrap();
        handler.accept_sandbox(&lease).unwrap();
        let result = sandbox_ready(&lease, share.writable);
        assert_eq!(result.structured_content.unwrap()["ttl_seconds"], granted);
    }
}

#[test]
fn sandbox_releases_a_grant_too_short_to_mount() {
    let engine = Arc::new(BrokerEngine::new(HostBackend::new()));
    let lease = offline::driver(
        &engine,
        Instant::now(),
        OwnerKind::Agent,
        "agent",
        "short",
        15,
    )
    .unwrap();
    let mut handler = BrokerMcpHandler::new(
        InProcessTransport::new(engine.clone()),
        lease.owner.clone(),
        false,
        None,
    );
    let error = handler.accept_sandbox(&lease).unwrap_err();
    assert!(error.contains("15s"), "{error}");
    assert!(handler.require_lease("short").is_err());
    offline::assert_released(&engine, &lease);
}
