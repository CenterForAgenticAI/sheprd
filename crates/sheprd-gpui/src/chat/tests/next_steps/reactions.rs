//! Reactions: agreeing with a reply, and the badge an agent leaves.

use crate::chat::tests::{
    next_steps::idle,
    overlay::{attach_with, open, poll},
    *,
};
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::Command;
use sheprd_client::ConnectTarget;

#[gpui::test]
fn reactions_send_agreement_once_and_show_the_agents_badge(cx: &mut TestAppContext) {
    use sheprd_chat_protocol::{
        Agent, SessionInfo, TurnEnd, TurnSummary,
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
    let mut transcript = idle(entries);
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
    cx.simulate_click(button.center(), Modifiers::default());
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
            assert_eq!(text, sheprd_chat_protocol::reaction::AGREE);
            assert_eq!(origin, Some(TYPED_HERE));
            assert!(attachments.is_empty());
        }
        other => panic!("expected a prompt, got {other:?}"),
    }
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-agree-3").is_none());
    assert!(cx.debug_bounds("chat-reaction-3").is_some());
}
