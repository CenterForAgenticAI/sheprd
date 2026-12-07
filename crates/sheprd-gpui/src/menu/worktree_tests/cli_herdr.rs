//! `sheprd worktree create --yes --backend herdr`: Herdr 1's daemon makes
//! the worktree as a background creation, and the caller hears what it
//! made without the window leaving the person's workspace.
use super::*;
use crate::menu::{KeptAnswer, KeptCreated, KeptNotMade};

#[gpui::test]
fn a_herdr_1_worktree_is_made_without_the_dialog(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext;
    use serde_json::{Value, json};
    use sheprd_client::{
        ConnectOptions, ConnectTarget, Method, Stream, connect_with_connector,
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
        "../../../../sheprd-protocol/tests/fixtures/endpoint-welcome-v1.json"
    ))
    .unwrap();
    welcome["methods"] = json!(["worktree.list", "worktree.create", "workspace.focus"]);
    let snapshot: ClientShellSnapshot = serde_json::from_str(include_str!(
        "../../../../sheprd-protocol/tests/fixtures/endpoint-snapshot-v1.json"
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
    struct Fixture(Entity<SheprdWindow>);
    impl gpui::Render for Fixture {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            gpui::div()
        }
    }
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        Fixture(cx.new(|cx| sidebar::layout_tests::fixture_window(window, cx)))
    });
    let view = fixture.update(cx, |fixture, _| fixture.0.clone());
    let answer = KeptAnswer::default();
    let cwd = cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.live.apply(connected);
            view.live.apply(snapshot_event);
            view.live.local_daemon_peer = true;
            std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap()).workspaces =
                sidebar::layout_tests::snapshot(7).workspaces;
            view.endpoints[0].connection.handle = Some(client.handle.clone());
            *view.endpoints[0].connection.inbox.lock().unwrap() = view.live.clone();
            let cwd = view.sessions(0).workspace("w3").unwrap().cwd.clone();
            view.create_herdr_worktree_now("w3", Some("feat/cli".into()), None, answer.clone())
                .unwrap();
            assert!(
                view.create_herdr_worktree_now("w3", None, None, KeptAnswer::default())
                    .is_err(),
                "one at a time"
            );
            cwd
        })
    });
    let ClientMessage::ClientShellEndpointRequest { request, .. } =
        read_message(&mut server, MAX_FRAME_SIZE).unwrap()
    else {
        panic!("a request")
    };
    let request: Value = serde_json::from_str(&request).unwrap();
    assert_eq!(request["method"], Method::WorktreeCreate.as_str());
    assert_eq!(
        request["params"],
        json!({"cwd": cwd, "base": "HEAD", "branch": "feat/cli", "focus": false,
            "trust_repository": false})
    );
    let id = request["id"].as_str().unwrap();
    let response = json!({"id": id, "result": {"type": "worktree_created",
        "workspace": {"workspace_id": "w9", "worktree": {"checkout_path": "/wt/feat-cli"}}}});
    write_message(
        &mut server,
        &ServerMessage::ClientShellEndpointResponseChunk {
            boot_id: snapshot.boot_id.clone(),
            request_id: id.into(),
            final_chunk: true,
            data: serde_json::to_vec(&response).unwrap(),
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
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            // As the window's tick does, it reads the connection's inbox.
            let live = {
                let mut inbox = view.endpoints[0].connection.inbox.lock().unwrap();
                inbox.apply(answered);
                inbox.clone()
            };
            view.live = live;
            assert!(view.live.dialog_response.is_none(), "no dialog takes it");
            let front = view
                .live
                .snapshot
                .as_ref()
                .unwrap()
                .focused_workspace_id
                .clone();
            view.poll_creations(window, cx);
            assert_eq!(
                view.live.snapshot.as_ref().unwrap().focused_workspace_id,
                front,
                "the window stays where the person is"
            );
        })
    });
    assert_eq!(
        answer.take(),
        Some(Ok(KeptCreated {
            host: "local".into(),
            workspace: "w9".into(),
            path: "/wt/feat-cli".into(),
            branch: "feat/cli".into(),
        }))
    );
    let read_request = |server: &mut Stream| loop {
        if let ClientMessage::ClientShellEndpointRequest { request, .. } =
            read_message(server, MAX_FRAME_SIZE).unwrap()
        {
            break serde_json::from_str::<Value>(&request).unwrap();
        }
    };
    // Switching to another device does not strand the command: its answer
    // is read from the device it was asked on.
    let away = KeptAnswer::default();
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.creations = Default::default();
            std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap()).boot_id =
                snapshot.boot_id.clone();
            view.create_herdr_worktree_now("w3", Some("feat/away".into()), None, away.clone())
                .unwrap();
            view.endpoints[0].live = view.live.clone();
            view.endpoints.push(sidebar::layout_tests::fixture_remote());
            view.selected_endpoint = 1;
        })
    });
    let request = read_request(&mut server);
    assert_eq!(request["params"]["branch"], "feat/away");
    let id = request["id"].as_str().unwrap();
    let response = json!({"id": id, "result": {"type": "worktree_created",
        "workspace": {"workspace_id": "w10", "worktree": {"checkout_path": "/wt/feat-away"}}}});
    write_message(
        &mut server,
        &ServerMessage::ClientShellEndpointResponseChunk {
            boot_id: snapshot.boot_id.clone(),
            request_id: id.into(),
            final_chunk: true,
            data: serde_json::to_vec(&response).unwrap(),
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
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.endpoints[0]
                .connection
                .inbox
                .lock()
                .unwrap()
                .apply(answered);
            view.poll_creations(window, cx);
        })
    });
    assert!(
        matches!(away.take(), Some(Ok(KeptCreated { ref workspace, .. })) if workspace == "w10")
    );
    // A daemon that restarts before answering tells the caller so.
    let stale = KeptAnswer::default();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            // The finished row no longer holds the connection's slot.
            view.creations = Default::default();
            view.endpoints.truncate(1);
            view.selected_endpoint = 0;
            view.create_herdr_worktree_now("w3", None, None, stale.clone())
                .unwrap();
            std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap()).boot_id =
                "another-boot".into();
            view.poll_creations(window, cx);
        })
    });
    assert!(matches!(stale.take(), Some(Err(KeptNotMade::Refused(_)))));
    client.handle.disconnect();
}
