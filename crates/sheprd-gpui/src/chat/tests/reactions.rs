//! Both senders' reactions keep their layout anchors on transcript replay.

use crate::chat::tests::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::config::ChatLayoutMode;
use gpui::{TestAppContext, px};
use sheprd_chat_protocol::{TurnEnd, TurnSummary, reaction::AGREE};
use sheprd_client::ConnectTarget;

fn exchange() -> ServerMessage {
    let user = |id, text: &str| Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            text: text.into(),
            files: 0,
            note: None,
            guest: None,
        },
    };
    snapshot(
        cursor(1, 0),
        vec![
            user(1, "Check it"),
            agent(2, "::react 👀\nProceed?"),
            Entry {
                id: EntryId(3),
                kind: EntryKind::Turn(TurnSummary {
                    duration_ms: 10,
                    ended_ms: None,
                    end: TurnEnd::Done,
                    model: None,
                    patch: None,
                    tokens: None,
                }),
            },
            user(4, AGREE),
        ],
    )
}

#[gpui::test]
fn both_reactions_follow_the_selected_layout(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, exchange(), cx);
    for &mode in ChatLayoutMode::ALL {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(mode, |_| Ok(()), cx)
        });
        poll(&view, &program, cx);
        let mut bounds = |id| {
            cx.debug_bounds(id)
                .unwrap_or_else(|| panic!("{mode:?} missing {id}"))
        };
        let prompt = bounds("chat-message-body-1");
        let answer = bounds("chat-message-body-2");
        let eyes = bounds("chat-reaction-1");
        let thumb = bounds("chat-reaction-2");
        assert!(
            eyes.bottom() <= answer.top(),
            "{mode:?} {eyes:?} {answer:?}"
        );
        assert!(
            thumb.bottom() <= bounds("chat-message-body-4").top(),
            "{mode:?}"
        );
        match mode {
            ChatLayoutMode::Timeline => {
                for (badge, body) in [(eyes, prompt), (thumb, answer)] {
                    assert!(badge.top() >= body.bottom());
                    assert!((badge.left() - body.left()).abs() < px(2.));
                }
            }
            ChatLayoutMode::Bubbles | ChatLayoutMode::IMessage => {
                let bubble = bounds(if mode == ChatLayoutMode::Bubbles {
                    "chat-bubble-1"
                } else {
                    "chat-imessage-1"
                });
                assert!(
                    eyes.top() < bubble.bottom() && eyes.bottom() > bubble.bottom(),
                    "{mode:?} {eyes:?} {bubble:?}"
                );
                assert!((bubble.right() - eyes.right()).abs() < px(12.));
                if mode == ChatLayoutMode::IMessage {
                    let bubble = bounds("chat-imessage-2");
                    assert!(thumb.top() < bubble.bottom() && thumb.bottom() > bubble.bottom());
                    assert!((thumb.left() - bubble.left()).abs() < px(12.));
                } else {
                    assert!(thumb.top() >= answer.bottom());
                }
            }
            ChatLayoutMode::Terminal | ChatLayoutMode::Cards => {
                for (badge, body) in [(eyes, prompt), (thumb, answer)] {
                    assert!(badge.left() >= body.right(), "{mode:?} {badge:?} {body:?}");
                    assert!(badge.top() < body.bottom());
                }
            }
            ChatLayoutMode::Document => {
                let heading = bounds("chat-heading-1");
                assert!(eyes.left() > heading.left() && eyes.right() < heading.center().x);
                assert!(eyes.top() >= heading.top() && eyes.bottom() <= prompt.top());
                assert!(thumb.top() >= answer.bottom());
                assert!(thumb.center().x > answer.center().x);
            }
            ChatLayoutMode::IA => {
                for (badge, body) in [(eyes, prompt), (thumb, answer)] {
                    assert!(
                        badge.left() > body.left() + px(15.) && badge.left() < body.center().x,
                        "{badge:?} {body:?}"
                    );
                    assert!(badge.center().y >= body.top() && badge.center().y <= body.bottom());
                }
            }
            ChatLayoutMode::OpenCode => {
                let block = bounds("chat-opencode-1");
                assert!(eyes.top() >= prompt.bottom() && eyes.bottom() <= block.bottom());
                assert!((eyes.left() - prompt.left()).abs() < px(2.));
                assert!(thumb.top() >= answer.bottom());
            }
        }
        assert!(cx.debug_bounds("chat-agree-2").is_none());
    }
}

#[gpui::test]
fn inline_proceed_is_clickable_after_wrapped_prose(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut message = exchange();
    let ServerMessage::Snapshot { transcript, .. } = &mut message else {
        unreachable!()
    };
    transcript.entries.pop();
    transcript.entries[1] = agent(
        2,
        &format!("{}\n\nProceed?", "An earlier line. ".repeat(12)),
    );
    let mut stream = attach_with(&view, &program, message, cx);
    view.update(cx, |view, cx| {
        view.set_chat_layout_with(ChatLayoutMode::IA, |_| Ok(()), cx)
    });
    poll(&view, &program, cx);
    let body = cx.debug_bounds("chat-message-body-2").unwrap();
    let button = cx.debug_bounds("chat-agree-2").unwrap();
    assert!(button.center().y > body.center().y && button.center().y <= body.bottom());
    cx.simulate_click(button.center(), gpui::Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-agree-2").is_none());
    assert!(cx.debug_bounds("chat-reaction-2").is_some());
    assert!(matches!(
        read(&mut stream),
        Some(ClientMessage::Command {
            command: sheprd_chat_protocol::Command::Prompt { text, .. },
            ..
        }) if text == AGREE
    ));
}

#[gpui::test]
fn reactions_send_agreement_once_and_show_the_agents_badge(cx: &mut TestAppContext) {
    use sheprd_chat_protocol::{
        Agent, Command, SessionInfo,
        thread::{Thread, ThreadId},
    };

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let entries = vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                text: "What's next?".into(),
                files: 0,
                note: None,
                guest: None,
            },
        },
        agent(2, "::react 👀\nChecking."),
        agent(3, "Should I fix it?"),
        Entry {
            id: EntryId(4),
            kind: EntryKind::Turn(TurnSummary {
                duration_ms: 10,
                ended_ms: None,
                end: TurnEnd::Done,
                model: None,
                patch: None,
                tokens: None,
            }),
        },
    ];
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = entries;
    transcript.thread = Some(Thread::new(ThreadId::random(), Agent::Claude));
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: None,
        id: "source".into(),
        title: None,
    });
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-reaction-1").is_some());
    assert!(cx.debug_bounds("chat-agree-2").is_none());
    assert!(cx.debug_bounds("chat-fork-1").is_some());
    assert!(cx.debug_bounds("chat-agree-1").is_none());
    assert!(cx.debug_bounds("chat-fork-3").is_none());
    let button = cx.debug_bounds("chat-agree-3").unwrap();
    cx.simulate_click(button.center(), gpui::Modifiers::default());
    match read(&mut stream) {
        Some(ClientMessage::Command {
            command:
                Command::Prompt {
                    text,
                    origin,
                    attachments,
                },
            ..
        }) => {
            assert_eq!(text, AGREE);
            assert_eq!(origin, Some(TYPED_HERE));
            assert!(attachments.is_empty());
        }
        other => panic!("expected a prompt, got {other:?}"),
    }
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-agree-3").is_none());
    assert!(cx.debug_bounds("chat-reaction-3").is_some());
}
