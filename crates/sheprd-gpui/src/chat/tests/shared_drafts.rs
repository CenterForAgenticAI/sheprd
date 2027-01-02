//! A draft the chat's program shares fills this composer when another
//! client typed it, and what is typed here goes back to the program.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::SheprdWindow;
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::{Command, Draft, EditorId};
use sheprd_client::ConnectTarget;

fn composer_text(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        let view = view.read(cx);
        let pane = view.chats.panes().next()?;
        Some(pane.composer.as_ref()?.read(cx).text().to_owned())
    })
}

#[gpui::test]
fn a_draft_typed_on_the_phone_is_finished_here(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let phone = EditorId::random();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.draft = Some(Draft {
        text: "begun on the phone".into(),
        editor: phone,
    });
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let mut stream = attach_with(&view, &program, snapshot, cx);
    wait_until(|| {
        poll(&view, &program, cx);
        composer_text(&view, cx).as_deref() == Some("begun on the phone")
    });

    // The phone types more while nothing here waits to be sent.
    let more = Change::Draft {
        draft: Draft {
            text: "begun on the phone, then".into(),
            editor: phone,
        },
    };
    send(&mut stream, &change(more, cursor(1, 1)));
    wait_until(|| {
        poll(&view, &program, cx);
        composer_text(&view, cx).as_deref() == Some("begun on the phone, then")
    });

    // What is typed here reaches the program a moment later.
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
    cx.simulate_input(" finished here");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let editor = match read(&mut stream) {
        Some(ClientMessage::Command {
            command: Command::SetDraft { text, editor },
            ..
        }) => {
            assert_eq!(text, "begun on the phone, then finished here");
            editor
        }
        other => panic!("a draft, got {other:?}"),
    };
    assert_ne!(editor, phone);

    // Its own edit coming back leaves the composer as it is.
    let echo = Change::Draft {
        draft: Draft {
            text: "begun on the phone, then finished here".into(),
            editor,
        },
    };
    send(&mut stream, &change(echo, cursor(1, 2)));
    poll(&view, &program, cx);
    assert_eq!(
        composer_text(&view, cx).as_deref(),
        Some("begun on the phone, then finished here")
    );
}

#[gpui::test]
fn clearing_a_private_command_recovers_the_latest_phone_draft(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let phone = EditorId::random();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.draft = Some(Draft {
        text: "original".into(),
        editor: phone,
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
    wait_until(|| {
        poll(&view, &program, cx);
        composer_text(&view, cx).as_deref() == Some("original")
    });
    let select_all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    cx.simulate_keystrokes(select_all);
    cx.simulate_input("$ echo private");
    send(
        &mut stream,
        &change(
            Change::Draft {
                draft: Draft {
                    text: "newer".into(),
                    editor: phone,
                },
            },
            cursor(1, 1),
        ),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats
                .panes()
                .next()
                .unwrap()
                .session
                .transcript()
                .draft
                .as_ref()
                .is_some_and(|d| d.text == "newer")
        })
    });
    assert_eq!(composer_text(&view, cx).as_deref(), Some("$ echo private"));
    cx.simulate_keystrokes(select_all);
    cx.simulate_keystrokes("backspace");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    poll(&view, &program, cx);
    assert_eq!(composer_text(&view, cx).as_deref(), Some("newer"));
    cx.simulate_input(" here");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(matches!(read(&mut stream), Some(ClientMessage::Command {
        command: Command::SetDraft { text, .. }, ..
    }) if text == "newer here"));
}
