//! The agent log, through the controller to an embedded broker.

use super::*;
use crate::agent_log::View;
use sheprd_machine_broker_client::{
    Client,
    protocol::{LogLevel, LogNote, Owner, OwnerKind},
};

fn until<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(found) = found() {
            return found;
        }
        assert!(Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn what_agents_log_is_read_while_a_page_shows_it() {
    let dir = TempDir::new().unwrap();
    let config = ControllerConfig {
        socket_path: dir.path().join("broker.sock"),
        tokens_path: dir.path().join("tokens.json"),
        broker_bin_path: "/opt/sheprd-machine-broker".into(),
        embed_broker_if_offline: true,
        mcp_http_bind: None,
        login: None,
        machines_end_with_app: false,
    };
    let controller = MenuController::start_with_backend(config, EmptyBackend::default);
    until("no broker", || {
        controller.snapshot().connected.then_some(())
    });

    let agent = Owner::new("claude", "Claude", OwnerKind::Agent).unwrap();
    let mut client = Client::connect(controller.socket_path()).unwrap();
    for (level, command) in [
        (LogLevel::Destructive, Some("rm -rf /var/old")),
        (LogLevel::Info, None),
    ] {
        let note = LogNote {
            level,
            message: "Free up space".into(),
            command: command.map(str::to_owned),
            host: command.map(|_| "db-01".to_owned()),
            folder: None,
            task: None,
        };
        client.log_write(agent.clone(), note).unwrap();
    }
    assert!(controller.agent_log().is_none(), "no page shows it yet");

    let entries = |count: usize| {
        until("the log was not read", || {
            controller
                .agent_log()
                .filter(|shown| shown.log.entries.len() == count)
        })
    };
    controller.watch_log(Some(View::default()));
    assert_eq!(entries(2).log.problem, None);
    controller.watch_log(Some(View {
        level: Some(LogLevel::Destructive),
        ..View::default()
    }));
    assert_eq!(entries(1).log.entries[0].note.level, LogLevel::Destructive);

    let done = |action| {
        let ticket = controller.dispatch(action);
        until("the action did not end", || {
            controller.is_done(ticket).then_some(())
        });
        controller.feedback().unwrap()
    };
    assert!(!done(MenuAction::CopyLogPrompt).failed);
    let prompt = controller.take_clipboard().unwrap();
    assert!(prompt.contains("/opt/sheprd-machine-broker") && prompt.contains("broker.sock"));
    assert!(!prompt.contains("Bearer"), "agents here need no key");

    assert!(done(MenuAction::ConnectLogComputer("-oX=y".into())).failed);
    assert!(controller.take_clipboard().is_none());
    // Reserved, so it resolves nowhere.
    let host = "nowhere.invalid";
    assert!(!done(MenuAction::ConnectLogComputer(host.into())).failed);
    assert!(
        controller
            .take_clipboard()
            .unwrap()
            .contains("Bearer shlg_")
    );
    assert_eq!(controller.agent_log().unwrap().computers[0].host, host);
    let events = crate::agents::keys(
        &controller.snapshot().tokens,
        &[],
        &crate::clock::Clock {
            zone: chrono::Utc,
            twelve_hour: false,
        },
        0,
    );
    assert!(events.is_empty(), "a log key lets nobody use a machine");
    assert!(!done(MenuAction::DisconnectLogComputer(host.into())).failed);
    assert!(controller.agent_log().unwrap().computers.is_empty());
    controller.shutdown();
}

/// Refuses every request as a broker from before the agent log refuses its.
#[cfg(unix)]
fn older_broker(socket: &std::path::Path) {
    use sheprd_machine_broker_client::protocol::{
        ErrorCode, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, WireResponse, read_frame, write_frame,
    };
    let listener = std::os::unix::net::UnixListener::bind(socket).unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().map_while(std::result::Result::ok) {
            // A connection that only checks for a broker sends nothing.
            if read_frame::<serde_json::Value>(&stream, MAX_REQUEST_BYTES).is_ok() {
                let response = WireResponse::error(
                    ErrorCode::InvalidRequest,
                    "invalid broker JSON: unknown variant `log_read`, expected `hello`",
                );
                let _ = write_frame(&stream, &response, MAX_RESPONSE_BYTES);
            }
        }
    });
}

#[cfg(unix)]
#[test]
fn no_prompt_is_copied_while_an_older_broker_runs() {
    let dir = TempDir::new().unwrap();
    let socket_path = dir.path().join("broker.sock");
    older_broker(&socket_path);
    let config = ControllerConfig {
        socket_path,
        tokens_path: dir.path().join("tokens.json"),
        broker_bin_path: "/opt/sheprd-machine-broker".into(),
        embed_broker_if_offline: false,
        mcp_http_bind: None,
        login: None,
        machines_end_with_app: false,
    };
    let controller = MenuController::start_with_backend(config, EmptyBackend::default);
    for action in [
        MenuAction::CopyLogPrompt,
        MenuAction::ConnectLogComputer("db-01".into()),
    ] {
        let ticket = controller.dispatch(action);
        until("the action did not end", || {
            controller.is_done(ticket).then_some(())
        });
        let feedback = controller.feedback().unwrap();
        assert!(feedback.failed);
        assert!(
            feedback.text.contains("older than this app"),
            "{}",
            feedback.text
        );
        assert!(controller.take_clipboard().is_none());
    }
    controller.shutdown();
}
