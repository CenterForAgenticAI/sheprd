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

#[gpui::test]
fn layouts_with_bubbles_keep_the_right_for_the_person(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, updated(), cx);
    for (mode, mine, theirs) in [
        (ChatLayoutMode::Bubbles, "chat-bubble-1", "chat-bubble-3"),
        (
            ChatLayoutMode::IMessage,
            "chat-imessage-1",
            "chat-imessage-3",
        ),
    ] {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(mode, |_| Ok(()), cx)
        });
        poll(&view, &program, cx);
        let mine = cx.debug_bounds(mine).unwrap();
        let theirs = cx.debug_bounds(theirs).unwrap();
        assert!(theirs.left() < mine.left(), "{mode:?}: across");
        assert!(theirs.right() < mine.right(), "{mode:?}: across");
        assert!(cx.debug_bounds("chat-sender-3").is_some(), "{mode:?}");
        assert!(cx.debug_bounds("chat-delivered").is_none(), "{mode:?}");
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
    let copy = cx.debug_bounds("chat-queue-copy-0").unwrap().center();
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
    transcript.turn = Some(sheprd_chat_protocol::Turn { started_ms: 1 });
    transcript.queued = vec![sheprd_chat_protocol::Queued {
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
fn what_the_chat_that_started_this_one_adds_is_not_the_persons(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let told = format!(
        "{}\n\nAdd a test.",
        sheprd_chat_protocol::WorkerMessage::HEADER
    );
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![user(1, "Fix it"), agent(2, "Done."), user(3, &told)];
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
        assert!(named(3, cx), "{mode:?}");
        assert!(!named(1, cx), "{mode:?}");
    }
}
