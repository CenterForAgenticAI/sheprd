//! Every layout shows, under the conversation, that the agent is still on
//! a turn, and stops once the turn ends.

use crate::chat::tests::{
    overlay::{attach_with, open, poll},
    timeline::conversation,
    *,
};
use crate::config::ChatLayoutMode;
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{Tool, ToolKind, ToolStatus};
use sheprd_client::ConnectTarget;
use std::time::Instant;

fn running() -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    transcript.entries = vec![Entry {
        id: EntryId(1),
        kind: EntryKind::User {
            guest: None,
            text: "Fix it".into(),
            files: 0,
            note: None,
        },
    }];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn every_layout_shows_the_agent_working(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, running(), cx);
    for &layout in ChatLayoutMode::ALL {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(layout, |_| Ok(()), cx)
        });
        poll(&view, &program, cx);
        let dots = cx.debug_bounds("chat-thinking-dots").unwrap();
        let prompt = cx.debug_bounds("chat-copy-1").unwrap();
        assert!(dots.top() >= prompt.bottom(), "{layout:?}");
        assert!(dots.top() - prompt.bottom() < gpui::px(110.), "{layout:?}");
        let sign = if layout == ChatLayoutMode::IMessage {
            "chat-typing"
        } else {
            "chat-working"
        };
        let working = cx
            .debug_bounds(sign)
            .unwrap_or_else(|| panic!("{layout:?}"));
        let composer = cx.debug_bounds("chat-composer").unwrap();
        assert!(
            working.bottom() <= composer.top(),
            "{layout:?}: above the composer"
        );
    }
}

#[gpui::test]
fn the_sign_is_gone_between_turns(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, conversation(false), cx);
    for &layout in ChatLayoutMode::ALL {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(layout, |_| Ok(()), cx)
        });
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-working").is_none(), "{layout:?}");
        assert!(
            cx.debug_bounds("chat-thinking-dots").is_none(),
            "{layout:?}"
        );
        assert!(cx.debug_bounds("chat-typing").is_none(), "{layout:?}");
    }
}

fn running_steps(count: u64) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    transcript.entries = (1..=count)
        .map(|id| Entry {
            id: EntryId(id),
            kind: EntryKind::Tool(Tool {
                call_id: format!("call-{id}"),
                content: Vec::new(),
                kind: ToolKind::Execute,
                locations: Vec::new(),
                parent: None,
                started_ms: None,
                status: ToolStatus::InProgress,
                title: "sed -i one\nsed -i two".into(),
            }),
        })
        .collect();
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn the_row_opens_and_closes_the_steps_in_full(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, running_steps(1), cx);
    assert!(cx.debug_bounds("chat-steps").is_none());
    assert!(cx.debug_bounds("chat-thinking-dots").is_none());
    let row = cx.debug_bounds("chat-working").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    // Once it has grown all the way in: the time is read before the frame
    // is drawn, so the frame checked is one drawn after the growth ended.
    let opened = Instant::now();
    wait_until(|| {
        let grown = opened.elapsed() > crate::motion::ENTER * 2;
        poll(&view, &program, cx);
        grown && cx.debug_bounds("chat-step-0").is_some()
    });
    let step = cx.debug_bounds("chat-step-0").unwrap();
    assert!(
        step.size.height > row.size.height,
        "both lines of the command show"
    );
    let composer = cx.debug_bounds("chat-composer").unwrap();
    assert!(step.bottom() <= composer.top());
    assert!(cx.debug_bounds("chat-steps-hidden").is_none());
    let row = cx.debug_bounds("chat-working").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-steps").is_none()
    });
}

#[gpui::test]
fn the_list_says_when_it_has_no_room_for_every_step(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, running_steps(40), cx);
    let row = cx.debug_bounds("chat-working").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-steps-hidden").is_some()
    });
}

#[gpui::test]
fn a_step_that_waits_shows_how_far_along_it_is(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Pi");
    transcript.status = Status::Working;
    transcript.entries = vec![Entry {
        id: EntryId(1),
        kind: EntryKind::Tool(Tool {
            call_id: "wait".into(),
            content: Vec::new(),
            kind: ToolKind::Execute,
            locations: Vec::new(),
            parent: None,
            started_ms: Some(now_ms().saturating_sub(60_000)),
            status: ToolStatus::InProgress,
            title: "for i in $(seq 1 9); do sleep 60; gh pr checks 1827; done".into(),
        }),
    }];
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let _stream = attach_with(&view, &program, snapshot, cx);
    for &layout in ChatLayoutMode::ALL {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(layout, |_| Ok(()), cx)
        });
        poll(&view, &program, cx);
        if layout == ChatLayoutMode::IMessage {
            // Not typing: waiting on something, which it names.
            assert!(cx.debug_bounds("chat-polling").is_some());
            assert!(cx.debug_bounds("chat-typing").is_none());
        } else {
            let row = cx.debug_bounds("chat-working").unwrap();
            let meter = cx
                .debug_bounds("chat-poll-meter")
                .unwrap_or_else(|| panic!("{layout:?}"));
            assert!(row.contains(&meter.center()), "{layout:?}");
        }
    }
}

/// The pulse animates in the scene without notifying a view.
#[gpui::test]
fn the_pulse_beats_without_rebuilding_the_sidebar(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, running(), cx);
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-working").is_some());
    let sidebar = cx.update(|_, cx| view.read(cx).sidebar_view.clone());
    assert!(cx.debug_bounds("chat-working-sign").is_some());
    // Stay below the elapsed-time tick while settling the attachment.
    let frames = |count: usize, cx: &mut gpui::VisualTestContext| {
        for _ in 0..count {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
    };
    frames(4, cx);
    let renders = cx.update(|_, cx| sidebar.read(cx).renders);
    frames(6, cx);
    cx.update(|_, cx| assert_eq!(sidebar.read(cx).renders, renders));
    assert!(cx.debug_bounds("chat-working").is_some());
}
