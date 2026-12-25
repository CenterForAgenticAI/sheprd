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
