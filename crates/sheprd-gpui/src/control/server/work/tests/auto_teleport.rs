//! What `teleport --to auto` refuses at once, and how it queues. No test
//! here decides, which would read the hosts.

use super::*;
use crate::{
    config::TeleportConfig,
    control::{
        protocol::work::{AutoTeleport, Reply, TeleportState},
        server::work::auto_teleport::{Asked, ask, cancel, status},
    },
};
use sheprd_chat_protocol::EndpointId;

/// The fixture window with a working chat in pane p0 of the linked worktree
/// w4, and an SSH host the person allowed. Answers that pane as a caller.
fn chat_window(
    cx: &mut gpui::TestAppContext,
) -> (
    gpui::Entity<SheprdWindow>,
    &mut gpui::VisualTestContext,
    Caller,
) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.live.status = crate::state::ConnectionStatus::Connected;
            view.live.local_daemon_peer = true;
            let shown = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            shown.workspaces = snapshot(7).workspaces;
            shown.agents = snapshot(7).agents;
            shown.agents.truncate(1);
            shown.agents[0].workspace_id = "w4".into();
            shown.agents[0].tokens = vec![(
                sheprd_chat_protocol::TOKEN.into(),
                EndpointId::random().to_string(),
            )];
            view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Local;
            view.endpoints
                .push(crate::sidebar::layout_tests::fixture_remote());
            view.config.teleport = TeleportConfig {
                auto_moves: true,
                auto_move_allowed_hosts: vec!["ssh:test".into()],
                ..TeleportConfig::default()
            };
        })
    });
    let caller = Caller {
        pane_id: Some("p0".into()),
        ..caller(Some("w4"))
    };
    (view, cx, caller)
}

fn queued() -> AutoTeleport {
    AutoTeleport {
        when_idle: true,
        yes: true,
        ..AutoTeleport::default()
    }
}

fn now(asked: Asked) -> Response {
    match asked {
        Asked::Now(response) => response,
        Asked::Later(asking) => panic!("it waits: {asking:?}"),
    }
}

fn message(response: Response) -> String {
    match response {
        Response::Error { message, .. } => message,
        response => panic!("{response:?}"),
    }
}

#[gpui::test]
fn an_agent_queues_its_own_worktree_once(cx: &mut gpui::TestAppContext) {
    let (view, cx, caller) = chat_window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let response = now(ask(view, &caller, queued(), cx));
            assert_eq!(error_code(&response), None, "{response:?}");
            let again = now(ask(view, &caller, queued(), cx));
            assert_eq!(error_code(&again), Some(ErrorCode::Busy));

            let Response::Work {
                reply:
                    Reply::TeleportMove {
                        moving: Some(moving),
                    },
            } = status(view, &caller, cx)
            else {
                panic!("it is queued");
            };
            assert_eq!(moving.state, TeleportState::Queued);
            assert!(view.menu.page.is_none(), "nothing opens");

            let response = cancel(view, &caller, cx);
            assert_eq!(error_code(&response), None, "{response:?}");
            let again = cancel(view, &caller, cx);
            assert_eq!(error_code(&again), Some(ErrorCode::NotFound));
        })
    });
}

#[gpui::test]
fn yes_never_replaces_the_persons_setting(cx: &mut gpui::TestAppContext) {
    let (view, cx, caller) = chat_window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.config.teleport.auto_moves = false;
            let off = message(now(ask(view, &caller, queued(), cx)));
            assert!(off.contains("Settings"), "{off}");
            view.config.teleport.auto_moves = true;
            view.config.teleport.answer("ssh:test", false);
            let named = AutoTeleport {
                host: Some("Remote".into()),
                ..queued()
            };
            let unlisted = message(now(ask(view, &caller, named, cx)));
            assert!(unlisted.contains("Remote"), "{unlisted}");
            // One nobody answered for is taken on: the person is asked.
            view.config.teleport.auto_move_refused_hosts.clear();
            let named = AutoTeleport {
                host: Some("Remote".into()),
                ..queued()
            };
            let response = now(ask(view, &caller, named, cx));
            assert_eq!(error_code(&response), None, "{response:?}");
        })
    });
}

#[gpui::test]
fn what_cannot_be_asked_is_refused_at_once(cx: &mut gpui::TestAppContext) {
    let (view, cx, caller) = chat_window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let refused = |view: &mut SheprdWindow, caller: &Caller, request, cx: &mut _| {
                message(now(ask(view, caller, request, cx)))
            };
            // A working chat, without waiting for it.
            let at_once = AutoTeleport {
                yes: true,
                ..AutoTeleport::default()
            };
            refused(view, &caller, at_once, cx);
            let unconfirmed = AutoTeleport {
                yes: false,
                ..queued()
            };
            refused(view, &caller, unconfirmed, cx);
            // Its own host, one that is not there, and a shell, which nobody
            // could tell to go on.
            let own = AutoTeleport {
                host: Some(view.endpoints[0].id.clone()),
                ..queued()
            };
            refused(view, &caller, own, cx);
            let unknown = AutoTeleport {
                host: Some("nowhere".into()),
                ..queued()
            };
            refused(view, &caller, unknown, cx);
            let shell = Caller {
                pane_id: Some("p7".into()),
                ..caller.clone()
            };
            refused(view, &shell, queued(), cx);
            // The main checkout.
            let shown = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            shown.agents[0].workspace_id = "w3".into();
            let main = Caller {
                workspace_id: Some("w3".into()),
                ..caller.clone()
            };
            refused(view, &main, queued(), cx);
        })
    });
}

/// A script's output is untrusted, and an agent would take it for Sheprd's
/// words.
#[gpui::test]
fn no_reply_carries_what_a_host_printed(cx: &mut gpui::TestAppContext) {
    let (view, cx, caller) = chat_window(cx);
    let printed = cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let shown = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            shown.agents[0].agent_status = sheprd_client::protocol::AgentStatus::Idle;
        });
        crate::teleport::auto::hosts_that_print(cx)
    });
    let at_once = AutoTeleport::default();
    for request in [
        AutoTeleport {
            dry_run: true,
            ..at_once.clone()
        },
        // The dialog, then the move itself.
        at_once.clone(),
        AutoTeleport {
            yes: true,
            ..at_once
        },
    ] {
        let mut asking = cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                match ask(view, &caller, request.clone(), cx) {
                    Asked::Later(asking) => asking,
                    Asked::Now(response) => panic!("{response:?}"),
                }
            })
        });
        let response = (0..2000)
            .find_map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(1));
                cx.update(|window, cx| {
                    view.update(cx, |view, cx| {
                        view.poll_auto_moves(window, cx);
                        asking.poll(view, &caller, window, cx)
                    })
                })
            })
            .unwrap();
        let response = serde_json::to_string(&response).unwrap();
        assert!(response.contains("fail"), "{request:?}: {response}");
        assert!(!response.contains(printed), "{request:?}: {response}");
    }
    let response = view.update(cx, |view, cx| status(view, &caller, cx));
    let response = serde_json::to_string(&response).unwrap();
    assert!(response.contains("stayed"), "{response}");
    assert!(!response.contains(printed), "{response}");
}

/// A parked command that timed out, or whose caller left, is dropped: its
/// move must not start later, when nobody expects it.
#[gpui::test]
fn a_move_is_dropped_with_the_command_that_waited(cx: &mut gpui::TestAppContext) {
    let (view, cx, caller) = chat_window(cx);
    cx.update(|_, cx| crate::teleport::auto::hosts_that_print(cx));
    let at_once = AutoTeleport {
        yes: true,
        ..AutoTeleport::default()
    };
    let asked = view.update(cx, |view, cx| {
        let shown = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        shown.agents[0].agent_status = sheprd_client::protocol::AgentStatus::Idle;
        ask(view, &caller, at_once, cx)
    });
    let state = |cx: &mut gpui::VisualTestContext| {
        let response = view.update(cx, |view, cx| status(view, &caller, cx));
        match response {
            Response::Work {
                reply: Reply::TeleportMove { moving },
            } => moving.unwrap().state,
            response => panic!("{response:?}"),
        }
    };
    assert!(matches!(asked, Asked::Later(_)));
    assert_eq!(state(cx), TeleportState::Queued);
    drop(asked);
    cx.update(|window, cx| view.update(cx, |view, cx| view.poll_auto_moves(window, cx)));
    assert_eq!(state(cx), TeleportState::Stayed);
}
