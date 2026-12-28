//! History can arrive long before a hidden chat prepares its message bodies.

use super::*;
use crate::{SheprdWindow, agent_interactions::InteractionStore};
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::DeltaSnapshot;
use sheprd_client::ConnectTarget;

const RUNBOOK: &str = ":::runbook Rotate\n- [ ] you: rotate\n- [ ] agent: test\n:::\n";

fn poll(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext, shown: bool, until: Cursor) {
    wait_until(|| {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.chats.poll(Instant::now(), |_| shown);
                view.sync_chat_interactions(window, cx);
                view.chats.pane("w1:p1").unwrap().session.since() == Some(until)
            })
        })
    });
}

fn assert_quiet(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let store = InteractionStore::global(cx);
        let now = Instant::now();
        assert!(store.read(cx).summaries(now).is_empty());
        assert_eq!(store.read(cx).active_edge_cue(now), None);
    });
}

fn dismiss_runbook(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        InteractionStore::global(cx).update(cx, |store, _| {
            let items = store.summaries(Instant::now());
            let [card] = items.as_slice() else {
                panic!("expected one runbook, got {items:?}");
            };
            assert_eq!(card.title, "Rotate");
            assert!(store.dismiss(&card.id));
        });
    });
}

#[gpui::test]
fn dismissed_runbook_stays_closed_after_hidden_reload_but_a_new_block_opens(
    cx: &mut TestAppContext,
) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut peer = overlay::attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    let push = Change::Push {
        entry: agent(1, RUNBOOK),
    };
    send(&mut peer, &change(push, cursor(1, 1)));
    poll(&view, cx, true, cursor(1, 1));
    dismiss_runbook(cx);

    // A fresh view has no prepared body when the snapshot first arrives.
    send(&mut peer, &snapshot(cursor(2, 0), vec![]));
    poll(&view, cx, true, cursor(2, 0));
    send(&mut peer, &snapshot(cursor(2, 1), vec![agent(1, RUNBOOK)]));
    poll(&view, cx, false, cursor(2, 1));
    poll(&view, cx, true, cursor(2, 1));
    assert_quiet(cx);

    send(&mut peer, &change(append(1, "More text.\n"), cursor(2, 2)));
    poll(&view, cx, true, cursor(2, 2));
    assert_quiet(cx);
    send(&mut peer, &change(append(1, RUNBOOK), cursor(2, 3)));
    poll(&view, cx, true, cursor(2, 3));
    dismiss_runbook(cx);
}

#[gpui::test]
fn older_pages_and_delta_snapshots_are_quiet_but_live_replies_still_open(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut initial = snapshot(cursor(1, 0), vec![agent(10, "Recent")]);
    if let ServerMessage::Snapshot { transcript, .. } = &mut initial {
        transcript.truncated = true;
    }
    let mut peer = overlay::attach_with(&view, &program, initial, cx);
    let (id, meta) = view.update(cx, |view, _| {
        let session = &mut view.chats.pane_mut("w1:p1").unwrap().session;
        let ClientMessage::Command { id, .. } = session.request_history(10).unwrap() else {
            panic!("history request");
        };
        (id, session.transcript().meta())
    });
    send(
        &mut peer,
        &ServerMessage::History {
            id,
            entries: vec![agent(
                1,
                "::cue done\n:::modal Old\nchoices: OK | Cancel\n:::",
            )],
            has_more: false,
            trimmed: false,
        },
    );
    send(&mut peer, &change(append(10, "."), cursor(1, 1)));
    poll(&view, cx, true, cursor(1, 1));
    assert_quiet(cx);

    send(
        &mut peer,
        &ServerMessage::DeltaSnapshot(Box::new(DeltaSnapshot {
            cursor: cursor(1, 20),
            base_seq: 1,
            truncated_before: None,
            entries: vec![agent(11, RUNBOOK)],
            meta,
        })),
    );
    poll(&view, cx, false, cursor(1, 20));
    send(
        &mut peer,
        &change(append(11, "Still working."), cursor(1, 21)),
    );
    poll(&view, cx, false, cursor(1, 21));
    poll(&view, cx, true, cursor(1, 21));
    assert_quiet(cx);
    send(
        &mut peer,
        &change(
            Change::Push {
                entry: agent(12, RUNBOOK),
            },
            cursor(1, 22),
        ),
    );
    poll(&view, cx, true, cursor(1, 22));
    dismiss_runbook(cx);
}

#[gpui::test]
fn session_load_replays_old_replies_before_the_first_live_turn(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let initial = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(Transcript::new("Claude")),
    };
    let mut peer = overlay::attach_with(&view, &program, initial, cx);
    let changes = [
        Change::Push {
            entry: agent(1, "::cue done\n:::diff Past\n:::"),
        },
        Change::Status {
            status: Status::Idle,
        },
        Change::Status {
            status: Status::Working,
        },
        Change::Push {
            entry: agent(2, RUNBOOK),
        },
    ];
    for (index, event) in changes.into_iter().enumerate() {
        send(&mut peer, &change(event, cursor(1, index as u64 + 1)));
    }
    // Both replies reach the view together. Only the live one may alert.
    poll(&view, cx, false, cursor(1, 4));
    poll(&view, cx, true, cursor(1, 4));
    dismiss_runbook(cx);
    assert_quiet(cx);
}

#[gpui::test]
fn first_visible_poll_alerts_only_for_the_suffix_appended_after_import(cx: &mut TestAppContext) {
    use sheprd_control_protocol::protocol::modal::CueKind;

    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut peer = overlay::attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    // A fenced example does not count. The real old request must stay quiet.
    let old = "```\n:::modal Example\n:::\n```\n::cue yubikey\n:::modal Old\n:::\n";
    send(&mut peer, &snapshot(cursor(2, 0), vec![agent(1, old)]));
    poll(&view, cx, false, cursor(2, 0));
    send(
        &mut peer,
        &change(append(1, "::cue done\n:::run"), cursor(2, 1)),
    );
    send(
        &mut peer,
        &change(
            append(1, "book Rotate\n- [ ] you: rotate\n:::"),
            cursor(2, 2),
        ),
    );
    poll(&view, cx, false, cursor(2, 2));
    assert_quiet(cx);
    poll(&view, cx, true, cursor(2, 2));
    dismiss_runbook(cx);
    cx.update(|_, cx| {
        let store = InteractionStore::global(cx);
        assert_eq!(
            store.read(cx).active_edge_cue(Instant::now()),
            Some(CueKind::Done)
        );
    });
}

#[gpui::test]
fn delta_refreshes_the_open_runbook_without_replaying_its_cue(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut peer = overlay::attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    send(
        &mut peer,
        &change(
            Change::Push {
                entry: agent(1, RUNBOOK),
            },
            cursor(1, 1),
        ),
    );
    poll(&view, cx, true, cursor(1, 1));
    let id = cx.update(|_, cx| {
        InteractionStore::global(cx).update(cx, |store, _| {
            let id = store.summaries(Instant::now())[0].id.clone();
            assert!(store.toggle_runbook_step(&id, 0).unwrap().done);
            id
        })
    });
    let meta = view.read_with(cx, |view, _| {
        view.chats
            .pane("w1:p1")
            .unwrap()
            .session
            .transcript()
            .meta()
    });
    let updated = "::cue done\n:::runbook Verify\n- [ ] you: rotate\n- [x] agent: test\n:::";
    send(
        &mut peer,
        &ServerMessage::DeltaSnapshot(Box::new(DeltaSnapshot {
            cursor: cursor(1, 5),
            base_seq: 1,
            truncated_before: None,
            entries: vec![agent(1, updated)],
            meta,
        })),
    );
    poll(&view, cx, true, cursor(1, 5));
    cx.update(|_, cx| {
        InteractionStore::global(cx).update(cx, |store, _| {
            let items = store.summaries(Instant::now());
            assert_eq!(items[0].id, id);
            assert_eq!(items[0].title, "Verify");
            // Both local and remote checks survived. Toggling either clears it.
            assert!(!store.toggle_runbook_step(&id, 0).unwrap().done);
            assert!(!store.toggle_runbook_step(&id, 1).unwrap().done);
            assert!(store.dismiss(&id));
        });
    });
    assert_quiet(cx);
}

#[gpui::test]
fn a_card_goes_back_into_the_core_chat_that_shows_it(cx: &mut TestAppContext) {
    use crate::{
        agent_interactions::EntryModalState,
        core_terminals::{panes::Panes, tests::commands::window_with_split},
    };
    use sheprd_backend::TerminalId;

    let (view, cx, tab) = window_with_split(cx, &["t1"]);
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(860.)));
    let id = TerminalId::new("t1").unwrap();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.features.acp_chats = true;
            view.live.surface = None;
            view.core_terminals.show_for_test(
                tab,
                Panes::single(id.clone()),
                false,
                vec![core_panes::info(
                    "t1",
                    Some("fedcba9876543210fedcba9876543210"),
                )],
            );
            view.show_core_pane(tab, &id, window, cx);
        });
    });
    let program = Program::new();
    let mut peer = overlay::attach_with(&view, &program, snapshot(cursor(1, 0), vec![]), cx);
    let push = Change::Push {
        entry: agent(1, ":::modal Which one?\nA or B\n:::\n"),
    };
    send(&mut peer, &change(push, cursor(1, 1)));
    let state = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.active = true;
                view.chats.poll(Instant::now(), |_| true);
                view.sync_chat_interactions(window, cx);
            });
            let store = InteractionStore::global(cx);
            store
                .read(cx)
                .entry_modal_state("core:t1", EntryId(1), false)
        })
    };
    wait_until(|| state(cx) != EntryModalState::None);
    // Herdr's snapshot never names a herdr-core pane as focused.
    let EntryModalState::InlineOnly(card) = state(cx) else {
        panic!("the chat being read keeps its card in the message");
    };

    cx.update(|window, cx| {
        let store = InteractionStore::global(cx);
        let item = store.update(cx, |store, _| {
            assert!(store.open_card(&card, true));
            let window = window.window_handle().window_id();
            store.for_window(window, Instant::now())[0].clone()
        });
        view.update(cx, |view, cx| {
            // Turned to its terminal, the pane shows its chat again.
            assert!(view.chats.set_raw("core:t1", true));
            view.go_to_interaction(&item, window, cx);
            assert!(view.chats.shown("core:t1"));
            assert_eq!(
                view.focused_core_chat(window, cx),
                Some((tab, id.clone())),
                "the chat takes the keyboard back from the terminal"
            );
        });
    });
    assert_eq!(state(cx), EntryModalState::InlineOnly(card));
}
