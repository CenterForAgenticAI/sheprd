//! `[chat] auto_rename_spaces`: background space renaming after 3 completed
//! round trips with an agent, without sending anything to the ACP chat.

use super::{
    overlay::{attach_with, poll},
    *,
};
use crate::{SheprdWindow, sidebar::layout_tests::fixture_window, window::MockPeer};
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::{Command, TurnEnd, TurnSummary};
use sheprd_client::ConnectTarget;
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

const ENDPOINT: &str = "0123456789abcdef0123456789abcdef";

fn open_with_rename(
    cx: &mut TestAppContext,
) -> (Entity<SheprdWindow>, MockPeer, &mut VisualTestContext) {
    let peer = MockPeer::advertising(&["workspace.rename"]);
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.features.acp_chats = true;
        peer.prepare(&mut view, cx);
        view.endpoints[0].connection.target = ConnectTarget::Local;
        view.live.local_daemon_peer = true;
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.product_announcement = None;
        snapshot.config_diagnostic = None;
        snapshot.agents[0].tokens = vec![(sheprd_chat_protocol::TOKEN.into(), ENDPOINT.into())];
        window.focus(&view.focus, cx);
        view
    });
    (view, peer, cx)
}

fn configure(view: &Entity<SheprdWindow>, enabled: bool, cx: &mut VisualTestContext) {
    view.update(cx, |view, _| {
        view.config.chat.auto_rename_spaces = enabled;
    });
}

fn user(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            files: 0,
            guest: None,
            note: None,
            text: text.into(),
        },
    }
}

fn turn_done(id: u64) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Turn(TurnSummary {
            duration_ms: 10,
            ended_ms: None,
            end: TurnEnd::Done,
            tokens: None,
        }),
    }
}

fn turn_cancelled(id: u64) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Turn(TurnSummary {
            duration_ms: 10,
            ended_ms: None,
            end: TurnEnd::Cancelled,
            tokens: None,
        }),
    }
}

fn exchange(base: u64, prompt: &str, reply: &str) -> Vec<Entry> {
    vec![
        user(base, prompt),
        agent(base + 1, reply),
        turn_done(base + 2),
    ]
}

fn poll_all(view: &Entity<SheprdWindow>, program: &Program, cx: &mut VisualTestContext) {
    poll(view, program, cx);
    view.update(cx, |view, cx| view.poll_auto_rename_spaces(cx));
    cx.run_until_parked();
}

/// Sends a marker command on the chat stream and asserts it is the very first
/// command received, proving automatic renaming sent nothing to the ACP agent.
fn assert_acp_untouched(
    view: &Entity<SheprdWindow>,
    stream: &mut Peer,
    cx: &mut VisualTestContext,
) {
    view.update(cx, |view, cx| view.chat_send("w1:p1", Command::Cancel, cx));
    match read(stream) {
        Some(ClientMessage::Command {
            command: Command::Cancel,
            ..
        }) => {}
        other => panic!("expected only Cancel marker on ACP stream, got {other:?}"),
    }
}

#[gpui::test]
fn renames_unnamed_herdr_space_after_three_round_trips_without_touching_acp(
    cx: &mut TestAppContext,
) {
    let (view, mut peer, cx) = open_with_rename(cx);
    let program = Program::new();
    configure(&view, true, cx);

    let seen_chats: Arc<Mutex<Vec<Vec<(String, String)>>>> = Arc::default();
    let recorded = seen_chats.clone();
    view.update(cx, |view, _| {
        view.auto_rename
            .set_runner_for_test(Arc::new(move |chats, _| {
                recorded.lock().unwrap().push(chats);
                Ok("Fix auth redirect".into())
            }));
    });

    // Attach with 0 round trips first, then progress 1 -> 2 -> 3.
    let mut stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    poll_all(&view, &program, cx);
    assert!(seen_chats.lock().unwrap().is_empty());

    // 2 completed round trips + 1 cancelled turn: still below 3.
    let mut entries = exchange(1, "Investigate login", "Checking OAuth callback.");
    entries.extend(exchange(
        4,
        "Fix redirect URI",
        "Updated redirect validation.",
    ));
    entries.push(user(7, "Never mind"));
    entries.push(turn_cancelled(8));
    send(&mut stream, &snapshot(cursor(1, 1), entries.clone()));
    wait_until(|| {
        poll_all(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane("w1:p1").unwrap().session.since() == Some(cursor(1, 1))
        })
    });
    assert!(
        seen_chats.lock().unwrap().is_empty(),
        "must not rename before 3 completed round trips"
    );

    // 3rd completed round trip triggers background rename.
    entries.extend(exchange(
        9,
        "Add regression test",
        "Added tests and verified.",
    ));
    send(&mut stream, &snapshot(cursor(1, 2), entries));
    wait_until(|| {
        poll_all(&view, &program, cx);
        !seen_chats.lock().unwrap().is_empty()
            && !view.read_with(cx, |v, _| v.auto_rename.is_running())
    });

    let request = peer.request();
    assert_eq!(request["method"], "workspace.rename");
    assert_eq!(request["params"]["workspace_id"], "w1");
    assert_eq!(request["params"]["label"], "Fix auth redirect");

    // The background runner received the session excerpt, and ACP saw nothing.
    let calls = seen_chats.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert!(calls[0][0].1.contains("Investigate login"));
    assert!(calls[0][0].1.contains("Add regression test"));
    drop(calls);
    assert_acp_untouched(&view, &mut stream, cx);

    // A 4th round trip never re-triggers renaming for the same space.
    let mut more = exchange(1, "Investigate login", "Checking OAuth callback.");
    more.extend(exchange(
        4,
        "Fix redirect URI",
        "Updated redirect validation.",
    ));
    more.extend(exchange(
        9,
        "Add regression test",
        "Added tests and verified.",
    ));
    more.extend(exchange(12, "Clean up", "Cleaned up."));
    send(&mut stream, &snapshot(cursor(1, 3), more));
    wait_until(|| {
        poll_all(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane("w1:p1").unwrap().session.since() == Some(cursor(1, 3))
        })
    });
    assert_eq!(seen_chats.lock().unwrap().len(), 1);
}

#[gpui::test]
fn skips_disabled_custom_named_and_preexisting_spaces(cx: &mut TestAppContext) {
    // 1. Disabled by default: never runs even after 3 round trips.
    let (view, _peer, cx) = open_with_rename(cx);
    let program = Program::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    view.update(cx, |view, _| {
        view.auto_rename.set_runner_for_test(Arc::new(move |_, _| {
            count.fetch_add(1, Ordering::SeqCst);
            Ok("Should not run".into())
        }));
    });
    let mut entries = exchange(1, "one", "r1");
    entries.extend(exchange(4, "two", "r2"));
    entries.extend(exchange(7, "three", "r3"));
    let mut stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    poll_all(&view, &program, cx);
    send(&mut stream, &snapshot(cursor(1, 1), entries.clone()));
    wait_until(|| {
        poll_all(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane("w1:p1").unwrap().session.since() == Some(cursor(1, 1))
        })
    });
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    // 2. Turning the setting on when a space ALREADY has 3+ round trips does
    // not retroactively rename that pre-existing space.
    configure(&view, true, cx);
    poll_all(&view, &program, cx);
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    // 3. A workspace with custom_label = true is never auto-renamed.
    configure(&view, false, cx);
    poll_all(&view, &program, cx);
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot
            .workspaces
            .iter_mut()
            .find(|w| w.workspace_id == "w1")
            .unwrap()
            .custom_label = true;
    });
    configure(&view, true, cx);
    send(&mut stream, &snapshot(cursor(1, 2), vec![]));
    wait_until(|| {
        poll_all(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane("w1:p1").unwrap().session.since() == Some(cursor(1, 2))
        })
    });
    send(&mut stream, &snapshot(cursor(1, 3), entries));
    wait_until(|| {
        poll_all(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane("w1:p1").unwrap().session.since() == Some(cursor(1, 3))
        })
    });
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[gpui::test]
fn turning_off_setting_cancels_in_flight_rename(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open_with_rename(cx);
    let program = Program::new();
    configure(&view, true, cx);

    let seen_cancelled = Arc::new(AtomicBool::new(false));
    let cancelled_out = seen_cancelled.clone();
    view.update(cx, |view, _| {
        view.auto_rename
            .set_runner_for_test(Arc::new(move |_, cancelled| {
                cancelled_out.store(cancelled.load(Ordering::Acquire), Ordering::Release);
                Ok("Late background name".into())
            }));
    });

    let mut stream = attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    poll_all(&view, &program, cx);

    let mut entries = exchange(1, "one", "r1");
    entries.extend(exchange(4, "two", "r2"));
    entries.extend(exchange(7, "three", "r3"));
    send(&mut stream, &snapshot(cursor(1, 1), entries));
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane("w1:p1").unwrap().session.since() == Some(cursor(1, 1))
        })
    });
    // Start the background job without draining the background executor yet.
    view.update(cx, |view, cx| view.poll_auto_rename_spaces(cx));
    assert!(view.read_with(cx, |v, _| v.auto_rename.is_running()));

    // Turning off the setting drops the in-flight handle and flags cancellation.
    configure(&view, false, cx);
    view.update(cx, |view, cx| view.poll_auto_rename_spaces(cx));
    assert!(!view.read_with(cx, |v, _| v.auto_rename.is_running()));

    cx.run_until_parked();
    assert!(seen_cancelled.load(Ordering::Acquire));
}

fn setup_kept_space_with_core_chat(
    view: &Entity<SheprdWindow>,
    tid: &sheprd_backend::TerminalId,
    endpoint: &str,
    cx: &mut VisualTestContext,
) -> (crate::browser::Scope, String) {
    use crate::{
        browser::{Location, Store},
        core_terminals::panes::Panes,
    };
    use sheprd_backend::{RunState, TerminalInfo};
    use sheprd_client::protocol::AgentStatus;
    use std::collections::BTreeMap;

    view.update(cx, |view, cx| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.agents[0].tokens.clear();
        let scope = crate::browser::scope(&view.endpoints[view.selected_endpoint]);
        let space_id = Store::update(cx, |store| {
            store.keep_workspace(&scope, "my-repo", "/tmp/my-repo", false)
        })
        .unwrap();
        let location = Location::CoreTerminal {
            panes: Panes::single(tid.clone()),
            active: Some(tid.clone()),
            observe: false,
            name: None,
            names: BTreeMap::new(),
            zoomed: None,
        };
        let tab_id = Store::update(cx, |store| {
            store.open(scope.clone(), &space_id, Some(location), None)
        })
        .unwrap();
        let info = TerminalInfo {
            agent: AgentStatus::Unknown,
            cwd: None,
            foreground: Some(sheprd_backend::Process {
                name: "sheprd-acp".into(),
                pid: 99,
                argv: vec!["sheprd-acp".into()],
            }),
            id: tid.clone(),
            labels: BTreeMap::from([(sheprd_chat_protocol::TOKEN.to_owned(), endpoint.to_owned())]),
            name: None,
            reporter: None,
            state: RunState::Running,
            title: None,
        };
        view.core_terminals
            .show_for_test(tab_id, Panes::single(tid.clone()), false, vec![info]);
        (scope, space_id)
    })
}

#[gpui::test]
fn kept_space_renames_in_store_after_three_round_trips(cx: &mut TestAppContext) {
    use crate::browser::Store;
    use sheprd_backend::TerminalId;

    let (view, _peer, cx) = open_with_rename(cx);
    let program = Program::new();
    configure(&view, true, cx);

    let tid = TerminalId::new("t-auto").unwrap();
    let (scope, space_id) =
        setup_kept_space_with_core_chat(&view, &tid, "fedcba9876543210fedcba9876543210", cx);
    view.update(cx, |view, _| {
        view.auto_rename
            .set_runner_for_test(Arc::new(move |_, _| Ok("Auto named space".into())));
    });

    poll(&view, &program, cx);
    let (mut stream, _) = program.accept();
    send(&mut stream, &welcome());
    send(&mut stream, &snapshot(cursor(1, 0), vec![]));
    let key = core_pane::key(&tid);
    wait_until(|| {
        poll_all(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(&key).is_some_and(|pane| pane.attached())
        })
    });

    let mut entries = exchange(1, "Design API", "Drafted routes.");
    entries.extend(exchange(4, "Add auth", "Added middleware."));
    entries.extend(exchange(7, "Run tests", "All passing."));
    send(&mut stream, &snapshot(cursor(1, 1), entries));
    wait_until(|| {
        poll_all(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(&key).unwrap().session.since() == Some(cursor(1, 1))
        }) && !view.read_with(cx, |v, _| v.auto_rename.is_running())
    });

    let renamed = cx.update(|_, cx| {
        cx.global::<Store>()
            .kept_workspace(&scope, &space_id)
            .map(|w| (w.label.clone(), w.custom))
    });
    assert_eq!(renamed, Some(("Auto named space".into(), true)));
}

#[gpui::test]
fn manual_rename_while_background_job_is_running_is_not_overwritten(cx: &mut TestAppContext) {
    use crate::browser::Store;
    use sheprd_backend::TerminalId;

    let (view, _peer, cx) = open_with_rename(cx);
    let program = Program::new();
    configure(&view, true, cx);

    let tid = TerminalId::new("t-race").unwrap();
    let (scope, space_id) =
        setup_kept_space_with_core_chat(&view, &tid, "0123456789abcdef0123456789abcde0", cx);
    view.update(cx, |view, _| {
        view.auto_rename
            .set_runner_for_test(Arc::new(move |_, _| Ok("Stale auto name".into())));
    });

    poll(&view, &program, cx);
    let (mut stream, _) = program.accept();
    send(&mut stream, &welcome());
    send(&mut stream, &snapshot(cursor(1, 0), vec![]));
    let key = core_pane::key(&tid);
    wait_until(|| {
        poll_all(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(&key).is_some_and(|pane| pane.attached())
        })
    });

    let mut entries = exchange(1, "one", "r1");
    entries.extend(exchange(4, "two", "r2"));
    entries.extend(exchange(7, "three", "r3"));
    send(&mut stream, &snapshot(cursor(1, 1), entries));
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(&key).unwrap().session.since() == Some(cursor(1, 1))
        })
    });
    // Start the background job, then manually rename before it finishes.
    view.update(cx, |view, cx| view.poll_auto_rename_spaces(cx));
    assert!(view.read_with(cx, |v, _| v.auto_rename.is_running()));
    cx.update(|_, cx| {
        assert!(Store::update(cx, |store| {
            store.rename_kept(&scope, &space_id, "My manual name")
        }));
    });

    cx.run_until_parked();
    assert!(!view.read_with(cx, |v, _| v.auto_rename.is_running()));
    let kept = cx.update(|_, cx| {
        cx.global::<Store>()
            .kept_workspace(&scope, &space_id)
            .map(|w| (w.label.clone(), w.custom))
    });
    assert_eq!(kept, Some(("My manual name".into(), true)));
}
