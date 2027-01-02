use super::*;
use crate::{
    chat::{Program, Route, Surface, Target},
    endpoint::Endpoint,
    state::{ConnectionStatus, LiveState},
    window::MockPeer,
};
use serde_json::json;
use sheprd_chat_protocol::{
    Agent, Cursor, EndpointId, Harnesses, ServerMessage, Status, Transcript, Turn, VERSION,
};
use sheprd_client::{ConnectTarget, protocol::ClientShellSnapshot};
use std::{path::PathBuf, sync::Arc, time::Instant};

const STUDIO_HOST: &str = "studio.local";

fn snapshot_for(workspace: &str, pane_id: &str, cwd: &str) -> ClientShellSnapshot {
    let mut snapshot: ClientShellSnapshot = serde_json::from_str(include_str!(
        "../../../../../../sheprd-protocol/tests/fixtures/endpoint-snapshot-v1.json"
    ))
    .unwrap();
    snapshot.focused_workspace_id = Some(workspace.into());
    snapshot.focused_pane_id = Some(pane_id.into());
    let tab_id = format!("{workspace}:t1");
    snapshot.workspaces.truncate(1);
    snapshot.workspaces[0].workspace_id = workspace.into();
    snapshot.workspaces[0].active_tab_id = tab_id.clone();
    snapshot.tabs.truncate(1);
    snapshot.tabs[0].tab_id = tab_id.clone();
    snapshot.tabs[0].workspace_id = workspace.into();
    snapshot.panes.truncate(1);
    snapshot.panes[0].pane_id = pane_id.into();
    snapshot.panes[0].tab_id = tab_id;
    snapshot.panes[0].workspace_id = workspace.into();
    snapshot.panes[0].cwd = Some(cwd.into());
    snapshot.panes[0].foreground_cwd = Some(cwd.into());
    snapshot
}

fn live_with(snapshot: ClientShellSnapshot, local_peer: bool) -> LiveState {
    let mut live = LiveState::default();
    live.status = ConnectionStatus::Connected;
    live.snapshot = Some(Arc::new(snapshot));
    live.local_daemon_peer = local_peer;
    live
}

fn attach_chat_with_turn(
    view: &mut crate::SheprdWindow,
    pane_id: &str,
    route: Route,
    agent: Agent,
    turn: Option<Turn>,
) -> EndpointId {
    let endpoint = EndpointId::random();
    let target = Target {
        endpoint: endpoint.clone(),
        existing: None,
        pane_id: pane_id.into(),
        route: route.clone(),
        surface: Surface::Herdr,
    };
    let mut targets: Vec<Target> = view
        .chats
        .all_panes()
        .map(|pane| pane.target.clone())
        .collect();
    targets.push(target);
    view.chats
        .reconcile(targets, Instant::now(), &mut |_, _, _| {
            Err(crate::chat::Error::Start(
                crate::chat::StartError::ProgramUnknown,
            ))
        });
    view.chats.set_selected_route(Some(route));
    let pane = view.chats.pane_mut(pane_id).unwrap();
    let mut transcript = Transcript::new(agent.display_name());
    transcript.status = Status::Idle;
    transcript.turn = turn;
    transcript.harnesses = Some(Harnesses {
        available: vec![agent],
        current: Some(agent),
    });
    pane.session
        .receive(ServerMessage::Welcome {
            agent: agent.display_name().into(),
            pane: Some(pane_id.into()),
            version: VERSION,
        })
        .unwrap();
    pane.session
        .receive(ServerMessage::Snapshot {
            cursor: Cursor::new_epoch(),
            transcript: Box::new(transcript),
        })
        .unwrap();
    endpoint
}

fn attach_chat(
    view: &mut crate::SheprdWindow,
    pane_id: &str,
    route: Route,
    agent: Agent,
) -> EndpointId {
    attach_chat_with_turn(view, pane_id, route, agent, None)
}

/// Sets up a window with Local (`endpoints[0]`) and Studio (`endpoints[1]`),
/// with Studio currently selected in the UI.
fn setup_local_and_studio(
    view: &mut crate::SheprdWindow,
    local_peer: &MockPeer,
    studio_peer: &MockPeer,
    local_snapshot: ClientShellSnapshot,
    studio_snapshot: ClientShellSnapshot,
) {
    view.config.features.acp_chats = true;
    view.chats.program = Program::Found(PathBuf::from("/opt/herdr-acp"));
    view.chats.program_briefs = true;

    let local_live = live_with(local_snapshot, true);
    view.endpoints[0].never_connect();
    view.endpoints[0].connection.detach(false);
    view.endpoints[0].connection.target = ConnectTarget::Local;
    view.endpoints[0].connection.handle = Some(local_peer.handle());
    view.endpoints[0].connection.api_stream = Some(Arc::new(|| {
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "mock local has no api socket",
        ))
    }));
    view.endpoints[0].live = local_live.clone();
    if let Ok(mut inbox) = view.endpoints[0].connection.inbox.lock() {
        *inbox = local_live;
        inbox.dirty = false;
    }

    let studio_live = live_with(studio_snapshot, false);
    let mut studio = Endpoint::new(
        "studio".into(),
        "studio".into(),
        ConnectTarget::Ssh {
            target: STUDIO_HOST.into(),
            session: "default".into(),
        },
        true,
    );
    studio.never_connect();
    studio.connection.handle = Some(studio_peer.handle());
    studio.live = studio_live.clone();
    if let Ok(mut inbox) = studio.connection.inbox.lock() {
        *inbox = studio_live.clone();
        inbox.dirty = false;
    }
    view.endpoints.push(studio);

    // The window is currently viewing Studio (`endpoints[1]`), not Local.
    view.selected_endpoint = 1;
    view.live = studio_live;
    view.chats
        .set_selected_route(Some(Route::Ssh(STUDIO_HOST.into())));
}

#[gpui::test]
fn local_caller_stays_on_local_host_when_window_views_another_host(cx: &mut gpui::TestAppContext) {
    let mut local_peer = MockPeer::advertising(&["tab.create"]);
    let mut studio_peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    let local_creator = view.update(cx, |view, _| {
        setup_local_and_studio(
            view,
            &local_peer,
            &studio_peer,
            snapshot_for("w2V", "w2V:p3W", "/code/herdr-gpui"),
            snapshot_for("wRN", "wRN:p1", "/studio/repo"),
        );
        // Attach Local's chat while Local is selected, then switch the view to Studio.
        view.chats.set_selected_route(Some(Route::Local));
        let creator = attach_chat(view, "w2V:p3W", Route::Local, Agent::Antigravity);
        view.chats
            .set_selected_route(Some(Route::Ssh(STUDIO_HOST.into())));
        creator
    });

    let response = cx.cx.update(|cx| {
        serve(
            Call {
                caller: Caller {
                    workspace_id: Some("w2V".into()),
                    pane_id: Some("w2V:p3W".into()),
                    ..Caller::default()
                },
                op: ChatOp::New {
                    model: None,
                    no_push: false,
                    agent: None,
                    pane: None,
                    prompt: None,
                },
            },
            cx,
        )
    });
    assert_eq!(
        response,
        Response::Chat {
            reply: Reply::Started {
                agent: "antigravity".into(),
            }
        }
    );

    // Tab creation goes to Local (`w2V`), never to the selected Studio host (`wRN`).
    let tab = local_peer.request();
    assert_eq!(tab["method"], "tab.create");
    assert_eq!(tab["params"]["workspace_id"], "w2V");
    assert_eq!(tab["params"]["cwd"], "/code/herdr-gpui");
    assert_eq!(tab["params"]["focus"], false);
    assert_eq!(tab["params"]["env"]["HERDR_ACP"], "/opt/herdr-acp");
    assert_eq!(
        tab["params"]["env"][EndpointId::CREATOR_ENV],
        local_creator.to_string()
    );
    assert!(
        studio_peer.try_request().is_none(),
        "studio must receive no request for a Local caller"
    );

    // Answering Local's script slot completes cleanly while Studio stays selected.
    let created = json!({
        "result": {
            "type": "tab_created",
            "tab": { "tab_id": "w2V:t99" },
            "root_pane": { "pane_id": "w2V:p99" }
        }
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let id = tab["id"].as_str().unwrap().to_owned();
            view.endpoints[0].live.script_response = Some((id, Some(Ok(created))));
            view.poll_chats(window, cx);
            assert_eq!(view.selected_endpoint, 1);
            assert!(!view.chat_starting());
            assert!(view.flash.is_none(), "{:?}", view.flash);
        });
    });
}

#[gpui::test]
fn unknown_explicit_herdr_pane_never_falls_back_to_focused_workspace(
    cx: &mut gpui::TestAppContext,
) {
    let mut local_peer = MockPeer::advertising(&["tab.create"]);
    let mut studio_peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| {
        setup_local_and_studio(
            view,
            &local_peer,
            &studio_peer,
            snapshot_for("w2V", "w2V:p3W", "/code/herdr-gpui"),
            snapshot_for("wRN", "wRN:p1", "/studio/repo"),
        );
    });

    let response = cx.cx.update(|cx| {
        serve(
            call(ChatOp::New {
                model: None,
                no_push: false,
                agent: Some("claude".into()),
                pane: Some("w2V:p3W".into()),
                prompt: None,
            }),
            cx,
        )
    });
    assert_eq!(code(&response), Some(ErrorCode::NotFound));
    assert!(local_peer.try_request().is_none());
    assert!(studio_peer.try_request().is_none());
}

#[gpui::test]
fn same_pane_id_on_two_hosts_inherits_only_callers_host_chat(cx: &mut gpui::TestAppContext) {
    let mut local_peer = MockPeer::advertising(&["tab.create"]);
    let mut studio_peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    let local_socket = ConnectTarget::Local.socket_path().unwrap();
    view.update(cx, |view, _| {
        setup_local_and_studio(
            view,
            &local_peer,
            &studio_peer,
            snapshot_for("w1", "w1:p1", "/local/repo"),
            snapshot_for("w1", "w1:p1", "/studio/repo"),
        );
        attach_chat(view, "w1:p1", Route::Local, Agent::Antigravity);
        attach_chat(view, "w1:p1", Route::Ssh(STUDIO_HOST.into()), Agent::Claude);
    });

    let response = cx.cx.update(|cx| {
        serve(
            Call {
                caller: Caller {
                    workspace_id: Some("w1".into()),
                    pane_id: Some("w1:p1".into()),
                    daemon_socket: Some(local_socket.to_string_lossy().into_owned()),
                    ..Caller::default()
                },
                op: ChatOp::New {
                    model: None,
                    no_push: false,
                    agent: None,
                    pane: None,
                    prompt: None,
                },
            },
            cx,
        )
    });
    assert_eq!(
        response,
        Response::Chat {
            reply: Reply::Started {
                agent: "antigravity".into(),
            }
        }
    );
    let tab = local_peer.request();
    assert_eq!(tab["params"]["cwd"], "/local/repo");
    assert!(studio_peer.try_request().is_none());
}

#[gpui::test]
fn caller_with_workspace_only_stays_on_its_host_and_workspace(cx: &mut gpui::TestAppContext) {
    let mut local_peer = MockPeer::advertising(&["tab.create"]);
    let mut studio_peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| {
        setup_local_and_studio(
            view,
            &local_peer,
            &studio_peer,
            snapshot_for("w2V", "w2V:p3W", "/code/herdr-gpui"),
            snapshot_for("wRN", "wRN:p1", "/studio/repo"),
        );
    });

    let response = cx.cx.update(|cx| {
        serve(
            Call {
                caller: Caller {
                    workspace_id: Some("w2V".into()),
                    ..Caller::default()
                },
                op: ChatOp::New {
                    model: None,
                    no_push: false,
                    agent: Some("claude".into()),
                    pane: None,
                    prompt: None,
                },
            },
            cx,
        )
    });
    assert_eq!(
        response,
        Response::Chat {
            reply: Reply::Started {
                agent: "claude".into(),
            }
        }
    );
    let tab = local_peer.request();
    assert_eq!(tab["params"]["workspace_id"], "w2V");
    assert_eq!(tab["params"]["cwd"], "/code/herdr-gpui");
    assert!(studio_peer.try_request().is_none());
}

#[gpui::test]
fn explicit_new_space_host_still_targets_named_remote_host(cx: &mut gpui::TestAppContext) {
    let local_peer = MockPeer::advertising(&["tab.create"]);
    let studio_peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    let caller = Caller {
        workspace_id: Some("w2V".into()),
        pane_id: Some("w2V:p3W".into()),
        ..Caller::default()
    };
    view.update(cx, |view, cx| {
        setup_local_and_studio(
            view,
            &local_peer,
            &studio_peer,
            snapshot_for("w2V", "w2V:p3W", "/code/herdr-gpui"),
            snapshot_for("wRN", "wRN:p1", "/studio/repo"),
        );
        view.selected_endpoint = 0;
        view.live = view.endpoints[0].live.clone();
        view.chats.set_selected_route(Some(Route::Local));
        let studio_scope = crate::browser::scope(&view.endpoints[1]);
        let planned = spaces::ChatSpace::plan(
            view,
            &caller,
            "Remote review".into(),
            Some("studio".into()),
            cx,
        )
        .unwrap();
        assert_eq!(planned.host, crate::core_terminals::Host::of(&studio_scope));
    });
}

#[gpui::test]
fn write_brief_links_parent_on_callers_host_not_selected_host(cx: &mut gpui::TestAppContext) {
    let local_peer = MockPeer::advertising(&["tab.create"]);
    let studio_peer = MockPeer::advertising(&["tab.create"]);
    let (view, cx) = cx.add_window_view(fixture_window);
    let local_socket = ConnectTarget::Local.socket_path().unwrap();
    let local_endpoint = view.update(cx, |view, _| {
        setup_local_and_studio(
            view,
            &local_peer,
            &studio_peer,
            snapshot_for("w1", "w1:p1", "/local/repo"),
            snapshot_for("w1", "w1:p1", "/studio/repo"),
        );
        let local_endpoint = attach_chat_with_turn(
            view,
            "w1:p1",
            Route::Local,
            Agent::Antigravity,
            Some(Turn {
                started_ms: 111,
                automated: false,
                answered: false,
            }),
        );
        attach_chat_with_turn(
            view,
            "w1:p1",
            Route::Ssh(STUDIO_HOST.into()),
            Agent::Claude,
            Some(Turn {
                started_ms: 222,
                automated: false,
                answered: false,
            }),
        );
        local_endpoint
    });

    let caller = Caller {
        workspace_id: Some("w1".into()),
        pane_id: Some("w1:p1".into()),
        daemon_socket: Some(local_socket.to_string_lossy().into_owned()),
        ..Caller::default()
    };
    let slot = cx
        .cx
        .update(|cx| write_brief(&caller, "Review local branch".into(), false, cx));
    cx.run_until_parked();
    let brief = slot.take().unwrap().unwrap();
    assert_eq!(
        brief.parent,
        Some(sheprd_chat_protocol::brief::Delegation {
            endpoint: local_endpoint,
            started_ms: 111,
        })
    );
    brief.discard();
}

#[gpui::test]
fn links_require_the_callers_session_token_even_on_the_same_route(cx: &mut gpui::TestAppContext) {
    let local = MockPeer::advertising(&[]);
    let other = MockPeer::advertising(&[]);
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| {
        let mut first = snapshot_for("w1", "p1", "/a");
        let mut second = snapshot_for("w2", "p1", "/b");
        let token = attach_chat(view, "p1", Route::Local, Agent::Gemini);
        for (snapshot, id) in [(&mut first, token), (&mut second, EndpointId::random())] {
            snapshot.agents[0].pane_id = "p1".into();
            snapshot.agents[0].tokens = vec![(sheprd_chat_protocol::TOKEN.into(), id.to_string())];
        }
        // The selected host has the loaded chat. Neither a different session
        // on the same route nor a vanished caller may inherit it.
        setup_local_and_studio(view, &local, &other, second, first);
        view.endpoints[1].connection.target = ConnectTarget::Local;
        view.live.local_daemon_peer = true;
        view.chats.set_selected_route(Some(Route::Local));
    });
    let window = cx.update(|window, _| window.window_handle().window_id().as_u64());
    cx.cx.update(|cx| {
        let link = |workspace: &str| Call {
            caller: Caller {
                workspace_id: Some(workspace.into()),
                pane_id: Some("p1".into()),
                ..Caller::default()
            },
            op: ChatOp::Link {
                pane: None,
                thread: None,
            },
        };
        assert_eq!(code(&serve(link("w2"), cx)), Some(ErrorCode::NotFound));
        let mut gone = link("gone");
        gone.caller.window = Some(window);
        assert_eq!(code(&serve(gone, cx)), Some(ErrorCode::NotFound));
        let Response::Chat {
            reply: Reply::Link(info),
        } = serve(link("w1"), cx)
        else {
            panic!("expected the caller's chat");
        };
        assert_eq!(info.thread_id, None);
        assert!(
            info.reference
                .starts_with("[Sheprd chat](sheprd://chat/p1?on=")
        );
    });
}
