//! What Sheprd itself sent to wake the agent: never drawn as the person's
//! words, folded to its news in every layout, and opened to the whole text.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::config::ChatLayoutMode;
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::Automatic;
use sheprd_client::ConnectTarget;

fn user(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            guest: None,
            text: text.into(),
            files: 0,
            note: None,
        },
    }
}

fn updated() -> ServerMessage {
    updated_with(1)
}

/// The conversation with an update telling of `checks` failures.
fn updated_with(checks: usize) -> ServerMessage {
    let news = "\n- A check failed.".repeat(checks);
    let update = format!(
        "{}\n\nacme/app#7 (https://github.com/acme/app/pull/7):{news}\n\nLook closer with `gh pr checks`.",
        Automatic::PullRequests.header()
    );
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![user(1, "Fix it"), agent(2, "Done."), user(3, &update)];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn an_update_folds_to_its_news_and_opens_in_every_layout(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, updated(), cx);
    for mode in ChatLayoutMode::ALL {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(*mode, |_| Ok(()), cx)
        });
        poll(&view, &program, cx);
        let header = cx
            .debug_bounds("chat-automatic-3")
            .unwrap_or_else(|| panic!("{mode:?}: folded"));
        assert!(cx.debug_bounds("chat-automatic-1").is_none(), "{mode:?}");
        let expanded = |cx: &mut gpui::VisualTestContext| {
            view.read_with(cx, |view, _| {
                view.chats
                    .all_panes()
                    .any(|pane| pane.expanded.contains(&EntryId(3)))
            })
        };
        cx.simulate_click(header.center(), Modifiers::default());
        poll(&view, &program, cx);
        assert!(expanded(cx), "{mode:?}: opens");
        // The open text can scroll its header under the pinned prompt, whose
        // click brings the update back into view and leaves it open.
        let header = cx.debug_bounds("chat-automatic-3").unwrap();
        if cx
            .debug_bounds("chat-pinned")
            .is_some_and(|pinned| pinned.contains(&header.center()))
        {
            cx.simulate_click(header.center(), Modifiers::default());
            poll(&view, &program, cx);
            assert!(expanded(cx), "{mode:?}: the pin only scrolls");
            assert!(cx.debug_bounds("chat-pinned").is_none(), "{mode:?}");
        }
        let header = cx.debug_bounds("chat-automatic-3").unwrap();
        cx.simulate_click(header.center(), Modifiers::default());
        poll(&view, &program, cx);
        assert!(!expanded(cx), "{mode:?}: closes");
    }
}

/// `count` turns updates of a passed check woke, after the person's own.
fn passing(count: u64) -> ServerMessage {
    let update = format!(
        "{}\n\nacme/app#7 (https://github.com/acme/app/pull/7):\n- A check passed.",
        Automatic::PullRequests.header()
    );
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    let ended = |id| Entry {
        id: EntryId(id),
        kind: EntryKind::Turn(sheprd_chat_protocol::TurnSummary {
            model: None,
            duration_ms: 1_000,
            ended_ms: Some(id * 60_000),
            end: sheprd_chat_protocol::TurnEnd::Done,
            patch: None,
            tokens: None,
        }),
    };
    transcript.entries = vec![user(1, "Fix it"), agent(2, "Done."), ended(3)];
    for id in (1..=count).map(|turn| turn * 10) {
        transcript.entries.extend([
            user(id, &update),
            agent(id + 1, "Still running."),
            ended(id + 2),
        ]);
    }
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn passing_checks_share_one_line_that_opens_to_every_reply(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, passing(3), cx);
    for mode in ChatLayoutMode::ALL {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(*mode, |_| Ok(()), cx)
        });
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-automatic-10").is_none(), "{mode:?}");
        assert!(cx.debug_bounds("chat-automatic-20").is_none(), "{mode:?}");
        let line = cx.debug_bounds("chat-automatic-30").unwrap();
        cx.simulate_click(line.center(), Modifiers::default());
        poll(&view, &program, cx);
        assert!(
            cx.debug_bounds("chat-automatic-details-30").is_some(),
            "{mode:?}: opens"
        );
        let full = cx.debug_bounds("chat-automatic-full-30").unwrap();
        cx.simulate_click(full.center(), Modifiers::default());
        poll(&view, &program, cx);
        view.update(cx, |view, _| {
            let pane = view.chats.pane_mut("w1:p1").unwrap();
            assert!(pane.updates.full(EntryId(30)), "{mode:?}: the whole text");
            pane.toggle_update_full(EntryId(30));
            pane.toggle_expanded(EntryId(30));
        });
    }
}

#[gpui::test]
fn an_open_device_viewer_stays_when_its_call_folds_away(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, passing(1), cx);
    view.update(cx, |view, cx| {
        // It draws under the last entry, 12.
        let target = "android:test".to_owned();
        view.open_chat_display_panel("w1:p1", Route::Local, target, cx);
    });
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-display-panel").is_some());

    send(&mut stream, &passing(2));
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            let pane = view.chats.pane("w1:p1").unwrap();
            pane.updates.folded(EntryId(12)) == Some(EntryId(20))
        })
    });
    assert!(cx.debug_bounds("chat-automatic-10").is_none());
    assert!(cx.debug_bounds("chat-display-panel").is_some());
}

#[gpui::test]
fn only_the_timeline_marks_an_update_in_its_gutter(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, passing(1), cx);
    for mode in ChatLayoutMode::ALL {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(*mode, |_| Ok(()), cx)
        });
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-automatic-10").is_some(), "{mode:?}");
        assert_eq!(
            cx.debug_bounds("chat-avatar-10").is_some(),
            *mode == ChatLayoutMode::Timeline,
            "{mode:?}"
        );
        // Its reply goes on from the line, unnamed.
        assert!(cx.debug_bounds("chat-avatar-11").is_none(), "{mode:?}");
    }
}

#[gpui::test]
fn a_long_update_opens_to_its_whole_text_not_a_file_card(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, updated_with(200), cx);
    poll(&view, &program, cx);
    view.read_with(cx, |view, _| {
        let pane = view.chats.all_panes().next().unwrap();
        let body = pane.prepared.body(EntryId(3));
        assert!(matches!(
            body.as_deref(),
            Some(crate::chat::prepared::Body::Message(_))
        ));
    });
}

#[gpui::test]
fn a_message_too_long_to_draw_whole_offers_to_copy_it(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    let long = "a line\n".repeat(600);
    transcript.queued = [long.as_str(), "short"]
        .into_iter()
        .map(|text| sheprd_chat_protocol::Queued {
            once: None,
            edit_token: None,
            guest: None,
            attachments: Vec::new(),
            id: sheprd_chat_protocol::CommandId::random(),
            held: false,
            steered: true,
            text: text.into(),
        })
        .collect();
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let _stream = attach_with(&view, &program, snapshot, cx);
    let row = cx.debug_bounds("chat-queued-1").unwrap().center();
    cx.simulate_click(row, Modifiers::default());
    assert!(cx.debug_bounds("chat-queue-open").is_some());
    assert!(cx.debug_bounds("chat-queue-copy-1").is_none());
    let row = cx.debug_bounds("chat-queued-0").unwrap().center();
    cx.simulate_click(row, Modifiers::default());
    // The queue scrolls in the space above the composer. Scroll its margin, so
    // the message's own scrolling does not take the wheel.
    let area = cx.debug_bounds("chat-queue-viewport").unwrap();
    cx.simulate_event(gpui::ScrollEvent {
        position: gpui::point(area.left() + gpui::px(4.), area.center().y),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-800.))),
        ..Default::default()
    });
    poll(&view, &program, cx);
    let copy = cx.debug_bounds("chat-queue-copy-0").unwrap().center();
    assert!(area.contains(&copy), "{copy:?} in {area:?}");
    cx.simulate_click(copy, Modifiers::default());
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(long)
    );
}

#[gpui::test]
fn a_steered_update_opens_above_the_composer_and_folds_again(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    transcript.turn = Some(sheprd_chat_protocol::Turn {
        started_ms: 1,
        automated: false,
        answered: false,
    });
    transcript.queued = vec![sheprd_chat_protocol::Queued {
        once: None,
        edit_token: None,
        guest: None,
        attachments: Vec::new(),
        id: sheprd_chat_protocol::CommandId::random(),
        held: false,
        steered: true,
        text: format!(
            "{}\n\nacme/app#7 (https://github.com/acme/app/pull/7):\n- A check failed.",
            Automatic::PullRequests.header()
        ),
    }];
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let _stream = attach_with(&view, &program, snapshot, cx);
    assert!(cx.debug_bounds("chat-queue-open").is_none());
    let row = cx.debug_bounds("chat-queued-0").unwrap().center();
    cx.simulate_click(row, Modifiers::default());
    assert!(cx.debug_bounds("chat-queue-open").is_some());
    assert!(cx.debug_bounds("chat-queue-pull-0").is_some());
    let full = cx.debug_bounds("chat-queue-full-0").unwrap().center();
    cx.simulate_click(full, Modifiers::default());
    assert!(cx.debug_bounds("chat-queue-open").is_some());
    // Opening lifted the row.
    let row = cx.debug_bounds("chat-queued-0").unwrap().center();
    cx.simulate_click(row, Modifiers::default());
    assert!(cx.debug_bounds("chat-queue-open").is_none());
}

#[gpui::test]
fn what_an_agent_wrote_is_not_the_persons(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let [creator, own] =
        sheprd_chat_protocol::Relayed::ALL.map(|from| format!("{}\n\nAdd a test.", from.header()));
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![
        user(1, "Fix it"),
        agent(2, "Done."),
        user(3, &creator),
        agent(4, "Added."),
        user(5, &own),
    ];
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let _stream = attach_with(&view, &program, snapshot, cx);
    for mode in ChatLayoutMode::ALL {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(*mode, |_| Ok(()), cx)
        });
        poll(&view, &program, cx);
        // Some layouts name the speaker, others head the row with its sender.
        let named = |id: u64, cx: &mut gpui::VisualTestContext| {
            ["creator", "sender"].iter().any(|kind| {
                let selector: &'static str = format!("chat-{kind}-{id}").leak();
                cx.debug_bounds(selector).is_some()
            })
        };
        assert!(named(3, cx) && named(5, cx), "{mode:?}");
        assert!(!named(1, cx), "{mode:?}");
    }
}

/// Each layout tells the time under the last row, unless that row does.
#[gpui::test]
fn the_last_message_and_a_running_update_tell_their_time(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let ServerMessage::Snapshot { mut transcript, .. } = passing(1) else {
        unreachable!("passing is a snapshot");
    };
    // The update's turn still runs, its reply being the last thing said.
    transcript.entries.pop();
    transcript.status = Status::Working;
    transcript.turn = Some(sheprd_chat_protocol::Turn {
        started_ms: 600_000,
        automated: false,
        answered: false,
    });
    let running = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: transcript.clone(),
    };
    let mut stream = attach_with(&view, &program, running, cx);
    for mode in ChatLayoutMode::ALL {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(*mode, |_| Ok(()), cx)
        });
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-latest-time").is_some(), "{mode:?}");
    }
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane("w1:p1").unwrap();
        let line = pane.updates.line(EntryId(10)).unwrap();
        assert_eq!(line.to_ms, Some(600_000), "when its turn began");
    });

    // A turn's own line tells when it ended.
    transcript.entries.truncate(3);
    transcript.status = Status::Idle;
    transcript.turn = None;
    let ended = ServerMessage::Snapshot {
        cursor: cursor(1, 1),
        transcript,
    };
    send(&mut stream, &ended);
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            let pane = view.chats.pane("w1:p1").unwrap();
            pane.session.transcript().entries.len() == 3
        })
    });
    assert!(cx.debug_bounds("chat-latest-time").is_none());
}
