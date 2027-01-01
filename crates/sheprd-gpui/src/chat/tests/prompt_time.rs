//! User prompts show their send time on the right of their speaker heading,
//! matching the clock alignment of automatic updates on the timeline.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::config::ChatLayoutMode;
use gpui::TestAppContext;
use sheprd_chat_protocol::{Automatic, Turn, TurnEnd, TurnSummary};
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

fn conversation() -> ServerMessage {
    let base_ms: u64 = 1_798_422_060_000;
    let update = format!(
        "{}\n\nacme/app#7 (https://github.com/acme/app/pull/7):\n- A check failed.",
        Automatic::PullRequests.header()
    );
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    transcript.turn = Some(Turn {
        started_ms: base_ms + 120_000,
        automated: false,
        answered: false,
    });
    transcript.entries = vec![
        user(1, "Open the PR"),
        agent(2, "Opened #7."),
        Entry {
            id: EntryId(3),
            kind: EntryKind::Turn(TurnSummary {
                model: None,
                duration_ms: 95_000,
                ended_ms: Some(base_ms),
                end: TurnEnd::Done,
                patch: None,
                tokens: None,
            }),
        },
        user(10, &update),
        agent(11, "Fixed lint."),
        Entry {
            id: EntryId(12),
            kind: EntryKind::Turn(TurnSummary {
                model: None,
                duration_ms: 5_000,
                ended_ms: Some(base_ms + 60_000),
                end: TurnEnd::Done,
                patch: None,
                tokens: None,
            }),
        },
        user(20, "Fix all findings"),
    ];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn timeline_shows_prompt_time_on_the_right_for_completed_and_running_turns(
    cx: &mut TestAppContext,
) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, conversation(), cx);
    poll(&view, &program, cx);

    let completed = cx
        .debug_bounds("chat-time-1")
        .expect("completed user prompt shows its time");
    let running = cx
        .debug_bounds("chat-time-20")
        .expect("running user prompt shows its time");
    let update = cx
        .debug_bounds("chat-automatic-10")
        .expect("automatic update row is drawn");
    let speaker = cx
        .debug_bounds("chat-speaker")
        .expect("speaker label is drawn");

    assert!(
        completed.left() > speaker.right(),
        "prompt time sits on the right of the speaker label"
    );
    assert_eq!(
        completed.right(),
        update.right(),
        "completed prompt time aligns on the right with received automatic updates"
    );
    assert_eq!(
        running.right(),
        update.right(),
        "running prompt time aligns on the right with received automatic updates"
    );
    assert!(
        cx.debug_bounds("chat-time-2").is_none(),
        "agent messages do not draw a prompt time"
    );
    assert!(
        cx.debug_bounds("chat-latest-time").is_none(),
        "the last prompt already shows its time on the right in Timeline"
    );
}

#[gpui::test]
fn document_layout_shows_prompt_time_on_the_right_of_user_label(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, conversation(), cx);
    view.update(cx, |view, cx| {
        view.set_chat_layout_with(ChatLayoutMode::Document, |_| Ok(()), cx)
    });
    poll(&view, &program, cx);

    let label = cx
        .debug_bounds("chat-user-label")
        .expect("document user label is drawn");
    let time = cx
        .debug_bounds("chat-time-1")
        .expect("document prompt time is drawn");
    let heading = cx
        .debug_bounds("chat-heading-1")
        .expect("document heading is drawn");

    assert!(time.left() > label.right());
    assert_eq!(time.right(), heading.right());
    assert!(cx.debug_bounds("chat-time-20").is_some());
    assert!(cx.debug_bounds("chat-latest-time").is_none());

    // Layouts without a prompt header keep the trailing latest-time line.
    view.update(cx, |view, cx| {
        view.set_chat_layout_with(ChatLayoutMode::Bubbles, |_| Ok(()), cx)
    });
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-latest-time").is_some());
}

#[gpui::test]
fn consecutive_user_prompts_keep_the_trailing_latest_time(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, conversation(), cx);
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-latest-time").is_none());

    // A second prompt pushed directly after the first draws no new speaker
    // heading, so it keeps the trailing latest-time row instead of hiding it.
    send(
        &mut stream,
        &ServerMessage::Change {
            change: Change::Push {
                entry: user(21, "Also check edge cases"),
            },
            cursor: cursor(1, 1),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats
                .pane("w1:p1")
                .is_some_and(|pane| pane.session.transcript().entries.len() == 8)
        })
    });
    for mode in [ChatLayoutMode::Timeline, ChatLayoutMode::Document] {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(mode, |_| Ok(()), cx)
        });
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-time-21").is_none(), "{mode:?}");
        assert!(cx.debug_bounds("chat-latest-time").is_some(), "{mode:?}");
    }
}
