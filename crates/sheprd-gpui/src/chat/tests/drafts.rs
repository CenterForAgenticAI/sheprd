//! What is typed in a chat's composer and not sent is kept, comes back in a
//! new composer for the same chat, as after a restart, and goes once sent,
//! unless another window kept newer text this composer never saw.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::SheprdWindow;
use crate::chat::drafts::{Drafts, Place};
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::Command;
use sheprd_client::ConnectTarget;

fn idle() -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Hi.")];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

fn composer_text(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        let view = view.read(cx);
        let pane = view.chats.panes().next()?;
        Some(pane.composer.as_ref()?.read(cx).text().to_owned())
    })
}

#[gpui::test]
fn user_command_drafts_stay_local_even_when_invalid(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.runs_commands = true;
    transcript.private_commands = true;
    transcript.draft = Some(sheprd_chat_protocol::Draft::default());
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let mut stream = attach_with(&view, &program, snapshot, cx);
    let typed = "  $ echo one";
    cx.simulate_input(typed);
    cx.executor().advance_clock(Duration::from_secs(1));
    poll(&view, &program, cx);
    assert!(cx.update(|_, cx| Drafts::list(cx)).is_empty());
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("private");
    cx.simulate_keystrokes("enter");
    cx.executor().advance_clock(Duration::from_secs(1));
    poll(&view, &program, cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(
        composer_text(&view, cx).unwrap(),
        format!("{typed}\nprivate")
    );
    assert!(cx.update(|_, cx| Drafts::list(cx)).is_empty());
    view.read_with(cx, |view, _| {
        let pane = view.chats.panes().next().unwrap();
        assert_eq!(pane.error, Some(crate::i18n::fl!("chat-run-invalid")));
    });

    // The first message to the program must be the next ordinary draft.
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input("ordinary text");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(matches!(read(&mut stream), Some(ClientMessage::Command {
        command: Command::SetDraft { text, .. }, ..
    }) if text == "ordinary text"));
}

#[gpui::test]
fn an_unsent_draft_comes_back_and_goes_once_sent(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(), cx);
    cx.simulate_input("half a thought");
    poll(&view, &program, cx);
    let place = cx.update(|_, cx| {
        let view = view.read(cx);
        Place::Herdr {
            endpoint: view.endpoints[view.selected_endpoint].id.clone(),
            pane: view.chats.panes().next().unwrap().target.pane_id.clone(),
        }
    });
    let marked = cx.update(|_, cx| Drafts::current(cx));
    assert!(marked.contains(&place), "the draft is kept and marked");
    view.read_with(cx, |view, _| {
        assert!(view.chat_drafts.contains(&place), "the window marks it");
    });

    // A new composer for the same chat, as after a restart, starts with it.
    view.update(cx, |view, _| {
        for pane in view.chats.panes_mut() {
            pane.composer = None;
            pane.composer_typed = None;
        }
    });
    poll(&view, &program, cx);
    assert_eq!(composer_text(&view, cx).as_deref(), Some("half a thought"));

    // Another window's newer text survives this one sending its older text.
    let chat = view.read_with(cx, |view, _| {
        view.chats
            .panes()
            .next()
            .unwrap()
            .target
            .endpoint
            .as_str()
            .to_owned()
    });
    let newer = cx.update(|_, cx| {
        let seen = view.read(cx).chats.panes().next().unwrap().draft_seen;
        Drafts::record(cx, &place, &chat, "half a thought, edited elsewhere", seen)
    });
    cx.update(|window, cx| {
        let focus = view
            .read(cx)
            .chats
            .panes()
            .next()
            .unwrap()
            .input_focus(cx)
            .unwrap();
        window.focus(&focus, cx);
    });
    cx.simulate_keystrokes("enter");
    match read(&mut stream) {
        Some(ClientMessage::Command {
            command: Command::Prompt { text, .. },
            ..
        }) => assert_eq!(text, "half a thought"),
        other => panic!("a prompt, got {other:?}"),
    }
    poll(&view, &program, cx);
    let marked = cx.update(|_, cx| Drafts::current(cx));
    assert!(marked.contains(&place), "the newer draft is kept");

    // A composer that saw the newer draft sends it, and its pencil goes.
    view.update(cx, |view, _| {
        for pane in view.chats.panes_mut() {
            pane.composer = None;
            pane.composer_typed = None;
        }
    });
    poll(&view, &program, cx);
    assert_eq!(
        composer_text(&view, cx).as_deref(),
        Some("half a thought, edited elsewhere")
    );
    assert_eq!(
        view.read_with(cx, |view, _| view.chats.panes().next().unwrap().draft_seen),
        newer
    );
    cx.update(|window, cx| {
        let focus = view
            .read(cx)
            .chats
            .panes()
            .next()
            .unwrap()
            .input_focus(cx)
            .unwrap();
        window.focus(&focus, cx);
    });
    cx.simulate_keystrokes("enter");
    match read(&mut stream) {
        Some(ClientMessage::Command {
            command: Command::Prompt { text, .. },
            ..
        }) => assert_eq!(text, "half a thought, edited elsewhere"),
        other => panic!("a prompt, got {other:?}"),
    }
    poll(&view, &program, cx);
    let marked = cx.update(|_, cx| Drafts::current(cx));
    assert!(!marked.contains(&place), "a sent draft is not kept");
}

#[test]
fn command_bodies_keep_escaped_spaces_and_boundary_newlines() {
    for line in ["echo a\\ ", "\necho b", "echo c\r", "echo d\n"] {
        assert_eq!(
            crate::chat::drafts::command_line(&format!("  $ {line}")),
            Some(line)
        );
    }
}
