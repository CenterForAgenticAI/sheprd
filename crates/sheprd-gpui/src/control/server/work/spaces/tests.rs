use super::*;
use crate::{sidebar::layout_tests::fixture_window, worktree_landing::Remembered};
use serde_json::json;

#[test]
fn parses_herdr_workspace_created_with_optional_pane() {
    let parsed = parse_herdr_created(&json!({
        "result": {
            "type": "workspace_created",
            "workspace": {
                "workspace_id": "w9",
                "label": "api",
                "cwd": "/work/api"
            },
            "root_pane": {
                "pane_id": "w9:p1"
            }
        }
    }))
    .unwrap();
    assert_eq!(parsed.workspace, "w9");
    assert_eq!(parsed.label.as_deref(), Some("api"));
    assert_eq!(parsed.path.as_deref(), Some("/work/api"));
    assert_eq!(parsed.pane.as_deref(), Some("w9:p1"));

    assert!(parse_herdr_created(&json!({"result": {"type": "other"}})).is_none());
    assert!(
        parse_herdr_created(&json!({
            "result": {"type": "workspace_created", "workspace": {"workspace_id": ""}}
        }))
        .is_none()
    );
}

#[test]
fn rejects_invalid_args_and_nonexistent_local_dir() {
    assert!(
        validate(CreateArgs {
            cwd: Some(String::new()),
            label: None,
            backend: None,
            focus: false,
        })
        .is_err()
    );
    assert!(
        validate(CreateArgs {
            cwd: None,
            label: Some("   ".into()),
            backend: None,
            focus: false,
        })
        .is_err()
    );
    assert!(
        validate(CreateArgs {
            cwd: None,
            label: Some("bad\nlabel".into()),
            backend: None,
            focus: false,
        })
        .is_err()
    );
    let missing = tempfile::tempdir().unwrap();
    let gone = missing.path().join("does-not-exist");
    assert!(check_local_directory(gone.to_str().unwrap()).is_err());
    assert!(check_local_directory(missing.path().to_str().unwrap()).is_ok());
}

#[gpui::test]
fn creates_kept_spaces_on_core_and_tmux_and_remembers_explicit_choice(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let dir = tempfile::tempdir().unwrap();
    let dir_str = dir.path().to_string_lossy().into_owned();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.snapshot = None;
            view.live.missing_installation = true;
            view.core_terminals.pause_spawns_for_test();

            // Background Herdr 2 space.
            let step = start_create(
                view,
                Plan {
                    endpoint_id: view.endpoints[0].id.clone(),
                    backend: TerminalBackend::Core,
                    explicit: false,
                    cwd: Some(dir_str.clone()),
                    label: Some("api".into()),
                    focus: false,
                },
                window,
                cx,
            );
            let CreateStep::Done(Response::Work {
                reply: Reply::Space { space },
            }) = step
            else {
                panic!("expected created space");
            };
            assert_eq!(space.backend, TerminalBackend::Core);
            assert_eq!(space.label, "api");
            assert_eq!(space.path.as_deref(), Some(dir_str.as_str()));
            assert!(view.is_kept_workspace(&space.workspace));
            // Implicit pick did not overwrite Remembered.
            assert_eq!(Remembered::space_backend(cx), None);
            let scope = crate::browser::scope(&view.endpoints[0]);
            assert_eq!(
                view.pending_workspace_backend(&scope, &space.workspace),
                Some(TerminalBackend::Core)
            );

            // Explicit tmux space records tmux as last-used and focuses when asked.
            #[cfg(feature = "tmux")]
            {
                let step = start_create(
                    view,
                    Plan {
                        endpoint_id: view.endpoints[0].id.clone(),
                        backend: TerminalBackend::Tmux,
                        explicit: true,
                        cwd: Some(dir_str.clone()),
                        label: Some("tmux-space".into()),
                        focus: true,
                    },
                    window,
                    cx,
                );
                let CreateStep::Done(Response::Work {
                    reply: Reply::Space { space: tmux_space },
                }) = step
                else {
                    panic!("expected created tmux space");
                };
                assert_eq!(tmux_space.backend, TerminalBackend::Tmux);
                assert_eq!(view.kept_in_front(), Some(tmux_space.workspace.as_str()));
                assert_eq!(Remembered::space_backend(cx), Some(TerminalBackend::Tmux));
                assert_eq!(
                    view.pending_workspace_backend(&scope, &tmux_space.workspace),
                    Some(TerminalBackend::Tmux)
                );
                // Next implicit space picks tmux (last used).
                let (plan, _) = prepare(
                    view,
                    &Caller::default(),
                    CreateArgs {
                        cwd: None,
                        label: None,
                        backend: None,
                        focus: false,
                    },
                    cx,
                )
                .unwrap();
                assert_eq!(plan.backend, TerminalBackend::Tmux);
            }
        });
    });
}

#[gpui::test]
fn creates_herdr_1_space_in_background_and_returns_workspace_and_pane(
    cx: &mut gpui::TestAppContext,
) {
    use sheprd_client::{
        ConnectOptions, ConnectTarget, Stream, connect_with_connector,
        protocol::{endpoint::*, *},
    };
    use std::time::Duration;

    let (stream, mut server) = Stream::pair().unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let client = connect_with_connector(
        ConnectTarget::Socket("/unused".into()),
        ConnectOptions::default(),
        true,
        move |_, _| Ok(stream),
    )
    .unwrap();
    assert!(matches!(
        read_message(&mut server, MAX_FRAME_SIZE).unwrap(),
        ClientMessage::EndpointControl { .. }
    ));
    let mut welcome: Value = serde_json::from_str(include_str!(
        "../../../../../../sheprd-protocol/tests/fixtures/endpoint-welcome-v1.json"
    ))
    .unwrap();
    welcome["methods"] = json!(["workspace.create", "workspace.focus"]);
    let snapshot: ClientShellSnapshot = serde_json::from_str(include_str!(
        "../../../../../../sheprd-protocol/tests/fixtures/endpoint-snapshot-v1.json"
    ))
    .unwrap();
    for (kind, data) in [
        (ENDPOINT_WELCOME_KIND, welcome.to_string()),
        (
            ENDPOINT_SNAPSHOT_KIND,
            serde_json::to_string(&snapshot).unwrap(),
        ),
    ] {
        write_message(
            &mut server,
            &ServerMessage::EndpointControl {
                kind: kind.into(),
                data,
            },
            MAX_GRAPHICS_FRAME_SIZE,
        )
        .unwrap();
    }
    let connected = client.events.recv_timeout(Duration::from_secs(3)).unwrap();
    let snapshot_event = client.events.recv_timeout(Duration::from_secs(3)).unwrap();

    let (view, cx) = cx.add_window_view(fixture_window);
    let wait = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.apply(connected);
            view.live.apply(snapshot_event);
            view.live.local_daemon_peer = true;
            view.endpoints[0].connection.handle = Some(client.handle.clone());
            *view.endpoints[0].connection.inbox.lock().unwrap() = view.live.clone();
            let step = start_create(
                view,
                Plan {
                    endpoint_id: view.endpoints[0].id.clone(),
                    backend: TerminalBackend::Herdr,
                    explicit: true,
                    cwd: Some("/work/demo".into()),
                    label: Some("demo".into()),
                    focus: false,
                },
                window,
                cx,
            );
            match step {
                CreateStep::WaitingHerdr(wait) => wait,
                CreateStep::Done(other) => panic!("expected WaitingHerdr, got {other:?}"),
            }
        })
    });

    let ClientMessage::ClientShellEndpointRequest { request, .. } =
        read_message(&mut server, MAX_FRAME_SIZE).unwrap()
    else {
        panic!("expected daemon request");
    };
    let request: Value = serde_json::from_str(&request).unwrap();
    assert_eq!(request["method"], Method::WorkspaceCreate.as_str());
    assert_eq!(
        request["params"],
        json!({
            "cwd": "/work/demo",
            "label": "demo",
            "focus": false,
            "trust_repository": false,
        })
    );
    let id = request["id"].as_str().unwrap();
    let reply = json!({
        "id": id,
        "result": {
            "type": "workspace_created",
            "workspace": {
                "workspace_id": "w9",
                "label": "demo",
                "cwd": "/work/demo"
            },
            "root_pane": {
                "pane_id": "w9:p1"
            }
        }
    });
    write_message(
        &mut server,
        &ServerMessage::ClientShellEndpointResponseChunk {
            boot_id: snapshot.boot_id.clone(),
            request_id: id.into(),
            final_chunk: true,
            data: serde_json::to_vec(&reply).unwrap(),
        },
        MAX_GRAPHICS_FRAME_SIZE,
    )
    .unwrap();
    let answered = loop {
        let event = client.events.recv_timeout(Duration::from_secs(3)).unwrap();
        if matches!(event, sheprd_client::ClientEvent::Response { .. }) {
            break event;
        }
    };
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let live = {
                let mut inbox = view.endpoints[0].connection.inbox.lock().unwrap();
                inbox.apply(answered);
                inbox.clone()
            };
            view.live = live;
            let response = poll_herdr(view, &wait, cx).unwrap();
            let Response::Work {
                reply: Reply::Space { space },
            } = response
            else {
                panic!("expected Space reply, got {response:?}");
            };
            assert_eq!(space.host, "local");
            assert_eq!(space.workspace, "w9");
            assert_eq!(space.backend, TerminalBackend::Herdr);
            assert_eq!(space.label, "demo");
            assert_eq!(space.path.as_deref(), Some("/work/demo"));
            assert_eq!(space.pane.as_deref(), Some("w9:p1"));
            assert_eq!(Remembered::space_backend(cx), Some(TerminalBackend::Herdr));
        });
    });
    client.handle.disconnect();
}
