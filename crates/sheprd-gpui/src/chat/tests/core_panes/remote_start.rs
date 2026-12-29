//! `chat new` asked from an SSH host by a chat this window has yet to load:
//! the new chat waits for the asking one's settings, never starts without.
use super::*;
use crate::{
    browser::{Location, Store},
    control::protocol::{ErrorCode, Response, chat::ChatOp, work::WorkOp, work::remote::Request},
    control::server::RemoteServed,
    core_terminals::{Host, Hub},
    remote_work::Target as Asking,
};
use sheprd_chat_protocol::{Modes, SETTINGS_ENV, Settings};
use sheprd_control_protocol::socket::Answer;
use std::time::Duration;

fn ssh() -> ConnectTarget {
    ConnectTarget::Ssh {
        target: "synthetic-host".into(),
        session: "default".into(),
    }
}

/// Asks, as the agent of the chat in t1 does, for another chat.
fn ask(view: &Entity<SheprdWindow>, named: Option<&str>, cx: &mut VisualTestContext) -> Answer {
    let answer = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.herdr_2_terminals = true;
            let scope = crate::browser::scope(&view.endpoints[view.selected_endpoint]);
            let host = Host::Remote(scope.clone());
            view.core_terminals.set_remote_hub_for_test(
                scope.clone(),
                ssh(),
                Hub::with_join(|_| Err(crate::core_terminals::Error::NotBundled)),
            );
            let chat = info("t1", Some("fedcba9876543210fedcba9876543210"));
            view.core_terminals.record_for_test(&host, chat);
            let workspace = view
                .open_kept_workspace(
                    Some("tools"),
                    std::path::Path::new("/home/me/tools"),
                    Location::core_terminal(Panes::single(id("t1")), false),
                    window,
                    cx,
                )
                .unwrap();
            let tab = cx
                .global::<Store>()
                .in_workspace(&scope, &workspace)
                .next()
                .unwrap()
                .id;
            view.core_terminals
                .show_on_host_for_test(tab, host, id("t1"));
            view.core_terminals
                .place_for_test(tab, scope.clone(), &workspace);
            let request = Request {
                version: 1,
                window: None,
                operation: WorkOp::Chat {
                    chat: Box::new(ChatOp::New {
                        model: None,
                        agent: named.map(str::to_owned),
                        pane: None,
                        prompt: None,
                        no_push: false,
                    }),
                },
            };
            let asking = Asking {
                scope: &scope,
                tab,
                terminal: &id("t1"),
                workspace: &workspace,
            };
            match view.serve_remote_work_deferred(asking, request, None, window, cx) {
                RemoteServed::Chat(answer) => answer,
                other => panic!("a chat being started, got {other:?}"),
            }
        })
    });
    cx.run_until_parked();
    answer
}

/// The key of the chat in t1.
fn asking_key(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, _| {
        let scope = crate::browser::scope(&view.endpoints[view.selected_endpoint]);
        core_pane::key_on(&Host::Remote(scope), &id("t1"))
    })
}

fn wanted(
    view: &Entity<SheprdWindow>,
    cx: &mut VisualTestContext,
) -> Option<Vec<(String, String)>> {
    view.read_with(cx, |view, _| {
        let (_, spawn) = view.core_terminals.last_wanted_for_test()?;
        Some(spawn.env.clone())
    })
}

#[gpui::test]
fn a_remote_chat_gets_the_permission_mode_of_the_chat_that_asked(cx: &mut TestAppContext) {
    let (view, cx) = unattached_on(cx, ssh());
    let program = Program::new();
    let answer = ask(&view, Some("claude"), cx);
    assert_eq!(answer.poll(), None);
    assert_eq!(wanted(&view, cx), None, "started without its settings");

    poll_core(&view, &program, cx);
    let (mut stream, _) = program.accept();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.modes = Some(Modes {
        available: Vec::new(),
        current: "bypassPermissions".into(),
    });
    let settings = Settings::of(sheprd_chat_protocol::Agent::Claude, &transcript);
    assert_eq!(settings.mode.as_deref(), Some("bypassPermissions"));
    send(&mut stream, &welcome());
    send(
        &mut stream,
        &ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
    );
    wait_until(|| {
        poll_core(&view, &program, cx);
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        wanted(&view, cx).is_some()
    });
    assert!(matches!(answer.poll(), Some(Response::Chat { .. })));
    let env = wanted(&view, cx).unwrap();
    let (_, carried) = env.iter().find(|(name, _)| name == SETTINGS_ENV).unwrap();
    assert_eq!(Settings::decode(carried).unwrap(), settings);
}

#[gpui::test]
fn a_remote_chat_is_refused_when_the_asking_one_never_loads(cx: &mut TestAppContext) {
    let (view, cx) = unattached_on(cx, ssh());
    let answer = ask(&view, Some("claude"), cx);
    cx.executor().advance_clock(Duration::from_secs(21));
    cx.run_until_parked();
    assert!(matches!(
        answer.poll(),
        Some(Response::Error {
            code: ErrorCode::Timeout,
            ..
        })
    ));
    assert_eq!(wanted(&view, cx), None);
}

#[gpui::test]
fn a_withdrawn_request_starts_nothing_once_its_chat_loads(cx: &mut TestAppContext) {
    let (view, cx) = unattached_on(cx, ssh());
    drop(ask(&view, Some("claude"), cx));
    let program = Program::new();
    poll_core(&view, &program, cx);
    let (mut stream, _) = program.accept();
    send(&mut stream, &welcome());
    send(&mut stream, &snapshot(cursor(1, 0), Vec::new()));
    let key = asking_key(&view, cx);
    assert!(view.update(cx, |view, _| view.core_chat_loading(&key)));
    wait_until(|| {
        poll_core(&view, &program, cx);
        view.update(cx, |view, _| !view.core_chat_loading(&key))
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(wanted(&view, cx), None);
}

/// A resumed session holds its last transcript, and the program may send what
/// was missed one change at a time: settings are read only after the last.
#[gpui::test]
fn a_reconnected_chat_is_copied_only_once_it_caught_up(cx: &mut TestAppContext) {
    use sheprd_chat_protocol::{Change, Command};
    let (view, cx) = unattached_on(cx, ssh());
    let program = Program::new();
    let answer = ask(&view, Some("claude"), cx);
    poll_core(&view, &program, cx);
    let key = asking_key(&view, cx);
    view.update(cx, |view, _| {
        let mut old = Transcript::new("Claude");
        old.status = Status::Idle;
        old.modes = Some(Modes {
            available: Vec::new(),
            current: "bypassPermissions".into(),
        });
        let pane = view.chats.pane_mut(&key).unwrap();
        pane.session.seed_cached(cursor(1, 10), old, false);
    });
    let (mut stream, _) = program.accept();
    send(&mut stream, &welcome());
    wait_until(|| {
        poll_core(&view, &program, cx);
        view.read_with(cx, |view, _| view.chats.pane(&key).unwrap().session.live())
    });
    cx.executor().advance_clock(Duration::from_millis(50));
    cx.run_until_parked();
    assert_eq!(wanted(&view, cx), None, "started with old settings");
    let asked = loop {
        if let Some(ClientMessage::Command {
            command: Command::LoadOutline { .. },
            id,
        }) = read(&mut stream)
        {
            break id;
        }
    };
    let change = Change::CurrentMode { id: "plan".into() };
    send(&mut stream, &super::super::change(change, cursor(1, 11)));
    send(
        &mut stream,
        &ServerMessage::Ack {
            id: asked,
            rejected: None,
        },
    );
    wait_until(|| {
        poll_core(&view, &program, cx);
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        wanted(&view, cx).is_some()
    });
    assert!(matches!(answer.poll(), Some(Response::Chat { .. })));
    let env = wanted(&view, cx).unwrap();
    let (_, carried) = env.iter().find(|(name, _)| name == SETTINGS_ENV).unwrap();
    assert_eq!(
        Settings::decode(carried).unwrap().mode.as_deref(),
        Some("plan")
    );
}
