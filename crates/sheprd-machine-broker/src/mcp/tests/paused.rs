//! What an agent sees while a person uses its machine.

use super::*;
use crate::mcp::SocketTransport;
use sheprd_machine_broker_client::protocol::{LeaseId, Reply};
use sheprd_mcp::{Call, Handler, ToolResult};

fn call<T: super::super::BrokerTransport>(
    handler: &mut BrokerMcpHandler<T>,
    name: &str,
    arguments: Value,
) -> ToolResult {
    handler
        .call(Call {
            name: name.into(),
            arguments: arguments.as_object().cloned().unwrap_or_default(),
            client: None,
        })
        .unwrap()
}

fn take_over(engine: &BrokerEngine<MockBackend>) -> LeaseId {
    let request = Request::TakeOver {
        machine: "dev-mac".into(),
        owner: Owner::new("person", "Alex", OwnerKind::Human).unwrap(),
        ttl_seconds: None,
        keep_machine: false,
        keep_driver: true,
    };
    let Reply::Claimed { lease } = engine.handle(request).unwrap() else {
        panic!("expected claimed");
    };
    lease.lease_id
}

/// Over the real socket, where only a client that says hello gets `paused`.
#[test]
fn an_agent_waits_for_a_person_and_keeps_its_lease() {
    let dir = crate::test_dir::private_dir();
    let socket = dir.path().join("broker.sock");
    let engine = Arc::new(BrokerEngine::new(MockBackend::new(2)));
    let _server = crate::server::serve_on(&socket, Arc::clone(&engine)).unwrap();
    let owner = Owner::new("mcp-test", "Claude", OwnerKind::Agent).unwrap();
    let transport = SocketTransport::new(socket, owner.clone());
    let mut agent = BrokerMcpHandler::new(transport, owner, false, None);
    let name = json!({ "name": "dev-mac" });
    assert!(!call(&mut agent, "vm_claim", name.clone()).is_error);
    assert!(!call(&mut agent, "vm_start", name.clone()).is_error);

    let person = take_over(&engine);
    let refused = call(&mut agent, "vm_agent", name.clone());
    assert!(refused.is_error);
    let text = format!("{refused:?}");
    assert!(text.contains("Alex") && text.contains("vm_wait"), "{text}");

    let still = call(
        &mut agent,
        "vm_wait",
        json!({ "name": "dev-mac", "timeout_seconds": 1 }),
    );
    assert!(!still.is_error, "{still:?}");
    assert!(format!("{still:?}").contains("still using"), "{still:?}");

    let hand_back = {
        let engine = Arc::clone(&engine);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            engine
                .handle(Request::HandBack { lease_id: person })
                .unwrap();
        })
    };
    let settled = call(
        &mut agent,
        "vm_wait",
        json!({ "name": "dev-mac", "timeout_seconds": 20 }),
    );
    hand_back.join().unwrap();
    assert!(format!("{settled:?}").contains("settled"), "{settled:?}");
    assert!(!call(&mut agent, "vm_agent", name).is_error);
}

#[test]
fn handoff_interrupts_stale_input_and_is_private_to_one_resumed_call() {
    use sheprd_machine_broker_client::protocol::HandoffNote;
    let dir = crate::test_dir::private_dir();
    let socket = dir.path().join("broker.sock");
    let engine = Arc::new(BrokerEngine::new(MockBackend::new(2)));
    let _server = crate::server::serve_on(&socket, Arc::clone(&engine)).unwrap();
    let owner = Owner::new("test", "Agent", OwnerKind::Agent).unwrap();
    let mut agent = BrokerMcpHandler::new(
        SocketTransport::new(socket, owner.clone()),
        owner,
        false,
        None,
    );
    let name = json!({"name":"dev-mac"});
    assert!(!call(&mut agent, "vm_claim", name.clone()).is_error);
    assert!(!call(&mut agent, "vm_start", name.clone()).is_error);
    for tool in ["vm_wait", "vm_type"] {
        let person = take_over(&engine);
        let mut note = HandoffNote {
            screen_summary: "seen-settings".into(),
            user_note: "my-private-note".into(),
        };
        assert!(!format!("{note:?}").contains("seen-settings"));
        note.user_note = "é".repeat(1025);
        let back = |note| Request::HandBackWithNote {
            lease_id: person.clone(),
            note,
        };
        assert!(matches!(
            engine.handle(back(note.clone())),
            Err(Error::InvalidRequest(_))
        ));
        note.user_note = "my-private-note".into();
        engine.handle(back(note.clone())).unwrap();
        assert!(engine.handle(back(note)).is_err());
        for request in [
            Request::Status,
            Request::Audit {
                since: None,
                limit: None,
            },
        ] {
            let public = serde_json::to_string(&engine.handle(request).unwrap()).unwrap();
            assert!(!public.contains("my-private-note") && !public.contains("seen-settings"));
        }
        let result = call(&mut agent, tool, json!({"name":"dev-mac","text":"stale"}));
        assert_eq!(result.is_error, tool == "vm_type");
        let data = result.structured_content.unwrap();
        assert_eq!(data["handoff"]["user_note"], "my-private-note");
        assert_eq!(data["handoff"]["screen_summary"], "seen-settings");
        let after = call(&mut agent, "vm_agent", name.clone());
        assert!(!after.is_error && !format!("{after:?}").contains("my-private-note"));
    }
}

#[test]
fn an_offline_command_crossing_handback_is_not_safe_to_replay() {
    use crate::mcp::{BrokerTransport, TransportError};
    use sheprd_machine_broker_client::protocol::{ErrorCode, HandoffNote};

    struct Late;
    impl BrokerTransport for Late {
        fn call(&mut self, request: Request) -> Result<Reply, TransportError> {
            match request {
                Request::Agent {
                    request: AgentRequest::Exec { .. },
                    ..
                } => Err(TransportError {
                    code: Some(ErrorCode::HandoffAfterDispatch),
                    message: Error::HandoffAfterDispatch.to_string(),
                }),
                Request::TakeHandoffNote { .. } => Ok(Reply::HandoffNote {
                    note: HandoffNote {
                        user_note: "Check the file".into(),
                        ..Default::default()
                    },
                }),
                Request::Release { .. } => Ok(Reply::Released {
                    machine: "dev".into(),
                    deleted: false,
                }),
                _ => panic!("unexpected request"),
            }
        }
    }
    let owner = Owner::new("test", "Agent", OwnerKind::Agent).unwrap();
    let mut agent = BrokerMcpHandler::new(Late, owner, false, None);
    agent.leases.insert("dev".into(), LeaseId::new("test"));
    let result = call(
        &mut agent,
        "vm_exec",
        json!({"name":"dev","command":["true"]}),
    );
    assert!(result.is_error);
    let text = format!("{result:?}");
    assert!(text.contains("may already have run") && !text.contains("not performed"));
    let data = result.structured_content.unwrap();
    assert_eq!(data["may_have_run"], true);
    assert_eq!(data["handoff"]["user_note"], "Check the file");
}
