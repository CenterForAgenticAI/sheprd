#![allow(clippy::unwrap_used)]

use crate::{
    BrokerEngine, HostBackend,
    backend::validate_project,
    mcp::{
        BrokerMcpHandler, InProcessTransport,
        sandbox::{Grant, setup_failure},
    },
};
use serde_json::json;
use sheprd_machine_broker_client::protocol::{
    ErrorCode, LeaseId, LeaseInfo, LeaseRole, NetworkPolicy, Owner, OwnerKind, Request,
};
use sheprd_mcp::{Call, Handler};
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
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
    let mut handler = BrokerMcpHandler::new(InProcessTransport::new(engine), owner, false, None);
    // The real broker returns LeaseExpired for these stale IDs. A lost lease
    // during cleanup must be forgotten without touching the other machine.
    for (name, cancelled) in [("previous", false), ("new", true)] {
        let flag = Arc::new(AtomicBool::new(false));
        handler.begin_request(Arc::clone(&flag));
        let lease = LeaseInfo {
            network: NetworkPolicy::Offline,
            lease_id: LeaseId::new(name),
            machine: name.into(),
            owner: handler.owner.clone(),
            role: LeaseRole::Driver,
            disposable: true,
            source_image: Some("linux".into()),
            expires_in_seconds: 300,
            paused_for_human: None,
        };
        handler
            .record_claim(&lease, &NetworkPolicy::Offline)
            .unwrap();
        assert_eq!(handler.pending_offline_claim.as_deref(), Some(name));
        flag.store(cancelled, Ordering::Relaxed);
        handler.end_request();
        assert!(handler.pending_offline_claim.is_none());
    }
    assert!(handler.require_lease("previous").is_ok());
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
