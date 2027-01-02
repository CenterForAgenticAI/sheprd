//! A prompt another agent answers: picked as a shortcut, waiting, and the
//! lines around it in the conversation.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::{
    config::ChatLayoutMode,
    text_shortcuts::{Store, approved::Approved},
};
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{
    Agent, Command, CommandId, HandedOver, Once, OnceContext, OnceMark, Queued,
};
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::shortcuts::{TextShortcut, TextShortcuts};

fn next_command(stream: &mut Peer) -> Command {
    match read(stream) {
        Some(ClientMessage::Command { command, .. }) => command,
        other => panic!("a command, got {other:?}"),
    }
}

fn sonnet() -> Once {
    Once {
        agent: Some(Agent::Claude),
        model: Some("Sonnet 5.6".to_owned()),
        context: OnceContext::Short,
    }
}

fn mark(id: u64, once: OnceMark) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Handoff(HandedOver {
            from: Some(Agent::Claude),
            kept: 2,
            omitted: 0,
            resumed: matches!(once, OnceMark::Ended { .. }),
            to: Agent::Claude,
            once: Some(once),
        }),
    }
}

fn answered(queued: Vec<Queued>) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.queued = queued;
    transcript.entries = vec![
        mark(
            1,
            OnceMark::Began {
                model: Some("Sonnet 5.6".to_owned()),
                context: OnceContext::Short,
            },
        ),
        agent(2, "Updated the changelog."),
        mark(
            3,
            OnceMark::Ended {
                model: Some("Opus 5.6".to_owned()),
            },
        ),
    ];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn lines_mark_leaving_and_returning_in_every_layout(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, answered(Vec::new()), cx);
    for layout in [
        ChatLayoutMode::Bubbles,
        ChatLayoutMode::Cards,
        ChatLayoutMode::Document,
        ChatLayoutMode::Terminal,
        ChatLayoutMode::Timeline,
    ] {
        view.update(cx, |view, cx| {
            view.config.chat.layout = layout;
            cx.notify();
        });
        poll(&view, &program, cx);
        for shown in ["chat-once-1", "chat-once-icon-1", "chat-once-3"] {
            assert!(cx.debug_bounds(shown).is_some(), "{layout:?} {shown}");
        }
        // Coming back is quieter than leaving.
        assert!(cx.debug_bounds("chat-once-icon-3").is_none());
        let (line, icon) = (
            cx.debug_bounds("chat-once-1").unwrap(),
            cx.debug_bounds("chat-once-icon-1").unwrap(),
        );
        assert!(icon.left() > line.left() && icon.right() < line.right());
    }
}

#[gpui::test]
fn a_waiting_prompt_says_who_answers_it(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let row = |once| Queued {
        edit_token: Some(CommandId::random()),
        attachments: Vec::new(),
        guest: None,
        held: false,
        id: CommandId::random(),
        once,
        steered: false,
        text: "Update the changelog".to_owned(),
    };
    let queued = answered(vec![row(None), row(Some(sonnet()))]);
    let _stream = attach_with(&view, &program, queued, cx);
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-queued-once-0").is_none());
    assert!(cx.debug_bounds("chat-queued-once-1").is_some());
    let pencil = cx.debug_bounds("chat-queue-edit-1").unwrap().center();
    cx.simulate_click(pencil, Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-queue-editor").is_some());
    assert!(cx.debug_bounds("chat-queued-once-1").is_some());
}

#[gpui::test]
fn a_shortcut_has_another_agent_answer_and_keeps_the_draft(cx: &mut TestAppContext) {
    let text = "$ sheprd chat once claude --model 'Sonnet 5.6' --prompt 'Update the changelog'";
    cx.update(|cx| {
        cx.set_global(Approved::default());
        Approved::approve(cx, "once", text);
        let shortcut = TextShortcut {
            id: "once".into(),
            title: "Changelog".into(),
            text: text.into(),
            uses: 0,
            pinned: false,
        };
        Store::hold(cx, TextShortcuts::new([shortcut], 10));
    });
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, answered(Vec::new()), cx);
    cx.simulate_input("half a thought");
    for button in ["chat-attach", "chat-shortcut-0"] {
        poll(&view, &program, cx);
        let at = cx.debug_bounds(button).unwrap().center();
        cx.simulate_click(at, Modifiers::none());
    }
    poll(&view, &program, cx);
    let Command::PromptOnce {
        text,
        origin,
        once,
        relayed,
        ..
    } = next_command(&mut stream)
    else {
        panic!("the prompt was not sent for another agent");
    };
    assert_eq!((text.as_str(), once), ("Update the changelog", sonnet()));
    // The person picked it, so these are their words.
    assert!(origin.is_some() && !relayed);
    let draft = view.read_with(cx, |view, cx| {
        let pane = view.chats.panes().next().unwrap();
        pane.composer.as_ref().unwrap().read(cx).text().to_owned()
    });
    assert_eq!(draft, "half a thought");
    assert_eq!(cx.update(|_, cx| Store::current(cx).shortcuts[0].uses), 1);
}
