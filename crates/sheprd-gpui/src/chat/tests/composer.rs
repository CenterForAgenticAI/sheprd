//! The composer keeps a prompt's lines: a pasted or recalled prompt with
//! several lines goes into the draft line by line, and a long draft never
//! pushes the editable line out of the pane.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use gpui::{ClipboardItem, Modifiers, TestAppContext};
use sheprd_chat_protocol::Command;
use sheprd_client::ConnectTarget;

mod undo;

fn idle() -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Hi.")];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

fn prompt_text(stream: &mut Peer) -> String {
    match read(stream) {
        Some(ClientMessage::Command {
            command: Command::Prompt { text, .. },
            ..
        }) => text,
        other => panic!("a prompt, got {other:?}"),
    }
}

fn paste_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-shift-v"
    }
}

#[gpui::test]
fn composer_action_icons_follow_font_size(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    for font_size in [14., 24., 48.] {
        view.update(cx, |view, _| view.config.terminal.size = font_size);
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-shortcuts").is_none());
        assert!(cx.debug_bounds("chat-automations").is_none());
        let button = cx.debug_bounds("chat-attach").unwrap();
        let icon = cx.debug_bounds("chat-attach-icon").unwrap();
        let side = gpui::px(font_size - 1.);
        assert_eq!(icon.size, gpui::size(side, side));
        assert!(button.contains(&icon.origin) && button.contains(&icon.bottom_right()));
    }
}

#[gpui::test]
fn a_pasted_prompt_keeps_its_lines(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(), cx);
    cx.simulate_input("see: ");
    cx.write_to_clipboard(ClipboardItem::new_string(
        "fn main() {\r\n    run();\n}".into(),
    ));
    cx.simulate_keystrokes(paste_key());
    poll(&view, &program, cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(prompt_text(&mut stream), "see: fn main() {\n    run();\n}");

    // Up brings the whole prompt back, lines and all.
    cx.simulate_keystrokes("up");
    cx.simulate_keystrokes("enter");
    assert_eq!(prompt_text(&mut stream), "see: fn main() {\n    run();\n}");
}

#[gpui::test]
fn a_mobile_reference_reaches_the_agent_with_its_host_and_thread(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(), cx);
    let link = "[Sheprd chat](sheprd://chat-thread/core%3Aabc12345-7437?on=0123456789ABCDEF&thread=0123abcd-0123-4567-89ab-0123456789ab)";
    cx.simulate_input("Compare with ");
    cx.write_to_clipboard(ClipboardItem::new_string(link.into()));
    cx.simulate_keystrokes(paste_key());
    poll(&view, &program, cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(prompt_text(&mut stream), format!("Compare with {link}"));
}

#[gpui::test]
fn a_long_prompt_grows_the_field_and_keeps_it_in_the_pane(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    poll(&view, &program, cx);
    let single = cx.debug_bounds("chat-composer").unwrap().size.height;
    // At most as many lines as stay in the field rather than attach.
    let most = crate::config::chat::ChatConfig::default().long_paste_lines - 1;
    let lines: Vec<String> = (0..most).map(|n| format!("line {n}")).collect();
    cx.write_to_clipboard(ClipboardItem::new_string(lines.join("\n")));
    cx.simulate_keystrokes(paste_key());
    poll(&view, &program, cx);
    let grown = cx.debug_bounds("chat-composer").unwrap().size.height;
    assert!(
        grown > single,
        "the field grows with the text: {single:?} -> {grown:?}"
    );
    let chat = cx.debug_bounds("chat-view").unwrap();
    let composer = cx.debug_bounds("chat-composer").unwrap();
    assert!(
        composer.bottom() <= chat.bottom(),
        "{composer:?} in {chat:?}"
    );
}

#[gpui::test]
fn a_long_paste_attaches_as_a_txt_file_and_leaves_the_field(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    poll(&view, &program, cx);
    cx.simulate_input("see: ");
    let text = format!(
        "{:?}\n{}",
        std::time::SystemTime::now(),
        "log line\n".repeat(40)
    );
    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
    cx.simulate_keystrokes(paste_key());
    cx.run_until_parked();
    poll(&view, &program, cx);
    let state = |cx: &gpui::VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let pane = view.chats.panes().next().unwrap();
            (
                pane.composer.as_ref().unwrap().read(cx).text().to_owned(),
                pane.attachments.clone(),
            )
        })
    };
    let (draft, attached) = state(cx);
    assert_eq!(draft, "see: ");
    let [file] = attached.as_slice() else {
        panic!("one attachment, got {attached:?}");
    };
    assert_eq!(file.extension().unwrap(), "txt");
    assert_eq!(std::fs::read_to_string(file).unwrap(), text);
    let [undo, redo] = crate::actions::HISTORY_KEYS;
    cx.simulate_keystrokes(undo);
    assert_eq!(state(cx), (format!("see: {text}"), vec![]));
    cx.simulate_keystrokes(undo);
    assert_eq!(state(cx), ("see: ".into(), vec![]));
    cx.simulate_keystrokes(redo);
    cx.simulate_keystrokes(redo);
    assert_eq!(state(cx), ("see: ".into(), attached.clone()));
    std::fs::remove_file(file).unwrap();
}

#[gpui::test]
fn a_long_paste_stays_in_the_field_once_attaching_is_off(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| view.config.chat.long_paste_as_file = false);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    poll(&view, &program, cx);
    let text = "log line\n".repeat(40);
    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
    cx.simulate_keystrokes(paste_key());
    cx.run_until_parked();
    poll(&view, &program, cx);
    let (draft, attached) = view.read_with(cx, |view, cx| {
        let pane = view.chats.panes().next().unwrap();
        let draft = pane.composer.as_ref().unwrap().read(cx).text().to_string();
        (draft, pane.attachments.clone())
    });
    assert_eq!(draft, text);
    assert!(attached.is_empty(), "{attached:?}");
}

#[gpui::test]
fn a_paste_splits_at_the_cursor(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(), cx);
    cx.simulate_input("before");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("AB");
    cx.simulate_keystrokes("left");
    cx.write_to_clipboard(ClipboardItem::new_string("x\ny".into()));
    cx.simulate_keystrokes(paste_key());
    poll(&view, &program, cx);
    // Typing goes on right after the pasted text, before the line's tail.
    cx.simulate_input("Z");
    cx.simulate_keystrokes("enter");
    assert_eq!(prompt_text(&mut stream), "before\nAx\nyZB");
}

#[gpui::test]
fn a_prompt_waits_for_its_files_to_finish_copying(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(), cx);
    view.update(cx, |view, _| {
        if let Some(pane) = view.chats.panes_mut().next() {
            pane.uploading = 1;
        }
    });
    cx.simulate_input("look at this");
    cx.simulate_keystrokes("enter");
    let error = view.read_with(cx, |view, _| {
        view.chats
            .panes()
            .next()
            .and_then(|pane| pane.error.clone())
    });
    assert!(error.is_some(), "the send is held while files copy");
    view.update(cx, |view, _| {
        if let Some(pane) = view.chats.panes_mut().next() {
            pane.uploading = 0;
        }
    });
    cx.simulate_keystrokes("enter");
    assert_eq!(prompt_text(&mut stream), "look at this");
}

#[gpui::test]
fn a_long_queue_keeps_the_composer_in_the_pane(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    transcript.queued = (0..20)
        .map(|n| sheprd_chat_protocol::Queued {
            once: None,
            edit_token: None,
            guest: None,
            attachments: Vec::new(),
            id: sheprd_chat_protocol::CommandId::random(),
            held: false,
            steered: false,
            text: format!("queued {n}"),
        })
        .collect();
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let _stream = attach_with(&view, &program, snapshot, cx);
    let queue = cx.debug_bounds("chat-queue").unwrap();
    let chat = cx.debug_bounds("chat-view").unwrap();
    assert!(
        queue.size.height < chat.size.height / 2.0,
        "the queue is bounded"
    );
    // Every queued prompt keeps its withdraw button, in the scrolled list.
    assert!(cx.debug_bounds("chat-unqueue-19").is_some());
    let composer = cx.debug_bounds("chat-composer").unwrap();
    assert!(
        composer.bottom() <= chat.bottom(),
        "{composer:?} in {chat:?}"
    );
}

#[gpui::test]
fn a_steered_prompt_cannot_be_withdrawn_or_sent_now(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    transcript.queued = [true, false]
        .into_iter()
        .map(|steered| sheprd_chat_protocol::Queued {
            once: None,
            edit_token: None,
            guest: None,
            attachments: Vec::new(),
            id: sheprd_chat_protocol::CommandId::random(),
            held: false,
            steered,
            text: format!("steered {steered}"),
        })
        .collect();
    let waiting = transcript.queued[1].id;
    transcript.turn = Some(sheprd_chat_protocol::Turn {
        started_ms: 1,
        automated: false,
        answered: false,
    });
    transcript.session = Some(sheprd_chat_protocol::SessionInfo {
        restored_entries: Default::default(),
        can_steer: true,
        continued: None,
        cwd: None,
        id: "s".into(),
        title: None,
    });
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let mut stream = attach_with(&view, &program, snapshot, cx);
    // The agent already has the first; only the second waits to be sent.
    assert!(cx.debug_bounds("chat-unqueue-0").is_none());
    assert!(cx.debug_bounds("chat-steer-0").is_none());
    assert!(cx.debug_bounds("chat-unqueue-1").is_some());
    let steer = cx.debug_bounds("chat-steer-1").unwrap();
    let hint_shown = std::rc::Rc::new(std::cell::Cell::new(false));
    let observed = hint_shown.clone();
    let _subscription = cx.update(|_, cx| {
        cx.observe_new::<crate::menu::SettingsHint>(move |hint, _, _| {
            observed.set(hint.text.as_ref() == crate::i18n::fl!("chat-steer-hint"));
        })
    });
    cx.simulate_mouse_move(steer.center(), None, Modifiers::default());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(hint_shown.get(), "hover explains steering");
    cx.simulate_click(steer.center(), Modifiers::default());
    assert!(matches!(
        read(&mut stream),
        Some(ClientMessage::Command {
            command: Command::SendNow { id },
            ..
        }) if id == waiting
    ));
}

#[gpui::test]
fn shift_enter_writes_a_newline_and_enter_sends_both(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(), cx);
    cx.simulate_input("first");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("second");
    cx.simulate_keystrokes("enter");
    assert_eq!(prompt_text(&mut stream), "first\nsecond");
}

#[gpui::test]
fn a_long_line_wraps_onto_more_rows_while_typing(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    poll(&view, &program, cx);
    let single = cx.debug_bounds("chat-composer").unwrap().size.height;
    cx.simulate_input(&"one two three four five six seven eight nine ten ".repeat(6));
    poll(&view, &program, cx);
    let wrapped = cx.debug_bounds("chat-composer").unwrap().size.height;
    assert!(
        wrapped > single,
        "the field grows as the text wraps: {single:?} -> {wrapped:?}"
    );
}

fn editable_queue() -> (ServerMessage, sheprd_chat_protocol::Queued) {
    use sheprd_chat_protocol::{Attachment, CommandId, Queued};
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    let row = Queued {
        once: None,
        edit_token: Some(CommandId::random()),
        id: CommandId::random(),
        guest: None,
        attachments: vec![
            Attachment {
                path: "photo.png".into(),
            },
            Attachment {
                path: "notes.txt".into(),
            },
        ],
        held: false,
        steered: false,
        text: "original".into(),
    };
    transcript.queued = vec![
        Queued {
            id: CommandId::random(),
            steered: true,
            ..row.clone()
        },
        Queued {
            id: CommandId::random(),
            edit_token: None,
            ..row.clone()
        },
        row.clone(),
    ];
    (
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        row,
    )
}

fn repeat_key(cx: &mut gpui::VisualTestContext, key: &str) {
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: crate::keymap::parse_keystroke(key).unwrap(),
        is_held: true,
        prefer_character_input: false,
    });
}

#[gpui::test]
fn queue_edit_actions_and_multiline_composer_stay_reachable_in_a_short_pane(
    cx: &mut TestAppContext,
) {
    use gpui::{ScrollDelta, ScrollEvent, point, px, size};
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, editable_queue().0, cx);
    cx.simulate_input(&"draft\n".repeat(7));
    poll(&view, &program, cx);
    let pencil = cx.debug_bounds("chat-queue-edit-2").unwrap().center();
    cx.simulate_click(pencil, Modifiers::default());
    poll(&view, &program, cx);
    cx.simulate_input(&"\nrevision".repeat(10));
    cx.simulate_resize(size(px(900.), px(500.)));
    cx.run_until_parked();
    selection::acknowledge_size(&view, cx);
    poll(&view, &program, cx);
    let pane = cx.debug_bounds("chat-view").unwrap();
    let composer = cx.debug_bounds("chat-composer").unwrap();
    let area = cx.debug_bounds("chat-queue-viewport").unwrap();
    assert!(
        composer.bottom() <= pane.bottom(),
        "{composer:?} in {pane:?}"
    );
    assert!(
        area.bottom() <= composer.top() && area.size.height > px(0.),
        "{area:?} above {composer:?}"
    );
    assert!(cx.debug_bounds("chat-queue-editor").unwrap().size.height > area.size.height);
    // Scroll the margin so the field's own text scrolling doesn't consume the wheel.
    cx.simulate_event(ScrollEvent {
        position: point(area.left() + px(4.), area.center().y),
        delta: ScrollDelta::Pixels(point(px(0.), px(-800.))),
        ..Default::default()
    });
    poll(&view, &program, cx);
    for button in ["chat-queue-cancel", "chat-queue-save"] {
        let bounds = cx.debug_bounds(button).unwrap();
        assert!(
            area.contains(&bounds.center()),
            "{button} at {bounds:?} in {area:?}"
        );
    }
    let save = cx.debug_bounds("chat-queue-save").unwrap().center();
    cx.simulate_click(save, Modifiers::default());
    assert!(matches!(read(&mut stream), Some(ClientMessage::Command {
        command: Command::EditQueued { text, .. }, ..
    }) if text == format!("original{}", "\nrevision".repeat(10))));
}

#[gpui::test]
fn queue_edit_preserves_attachments_and_draft_until_ack(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let (snapshot, mut row) = editable_queue();
    let mut stream = attach_with(&view, &program, snapshot, cx);
    assert!(cx.debug_bounds("chat-queue-edit-0").is_none());
    assert!(cx.debug_bounds("chat-queue-edit-1").is_none());
    cx.simulate_input("unrelated draft");
    let pencil = cx.debug_bounds("chat-queue-edit-2").unwrap().center();
    cx.simulate_click(pencil, Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-queue-editor").is_some());
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("révisé");
    cx.simulate_keystrokes("enter");
    poll(&view, &program, cx);
    repeat_key(cx, "enter");
    assert!(cx.debug_bounds("chat-queue-save").is_none());
    let Some(ClientMessage::Command {
        id,
        command:
            Command::EditQueued {
                id: target,
                edit_token,
                text,
                keep,
                attachments,
            },
    }) = read(&mut stream)
    else {
        panic!("expected an in-place edit")
    };
    assert_eq!(target, row.id);
    assert_eq!(Some(edit_token), row.edit_token);
    assert_eq!(text, "original\nrévisé");
    assert_eq!(keep, [0, 1]);
    assert!(attachments.is_empty());
    row.text = text;
    row.edit_token = Some(sheprd_chat_protocol::CommandId::random());
    send(
        &mut stream,
        &change(Change::Queue { queued: vec![row] }, cursor(1, 1)),
    );
    send(&mut stream, &ServerMessage::Ack { id, rejected: None });
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-queue-editor").is_none()
    });
    view.read_with(cx, |view, cx| {
        let chat = view.chats.pane("w1:p1").unwrap();
        assert_eq!(
            chat.composer.as_ref().unwrap().read(cx).text(),
            "unrelated draft"
        );
    });
}

#[gpui::test]
fn queue_edit_survives_delivery_and_escape_only_cancels_the_edit(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let (snapshot, _) = editable_queue();
    let mut stream = attach_with(&view, &program, snapshot, cx);
    let pencil = cx.debug_bounds("chat-queue-edit-2").unwrap().center();
    cx.simulate_click(pencil, Modifiers::default());
    poll(&view, &program, cx);
    cx.simulate_input(" change");
    send(
        &mut stream,
        &change(Change::Queue { queued: vec![] }, cursor(1, 1)),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-queued-2").is_none()
    });
    cx.simulate_keystrokes("enter");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-queue-save").is_some());
    cx.simulate_keystrokes("escape");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-queue-editor").is_none());
    repeat_key(cx, "escape");
    cx.simulate_input("next");
    cx.simulate_keystrokes("enter");
    assert_eq!(prompt_text(&mut stream), "next");
}

#[gpui::test]
fn queue_edit_rejection_keeps_the_held_message_edit_for_retry(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let (mut snapshot, mut row) = editable_queue();
    row.held = true;
    if let ServerMessage::Snapshot { transcript, .. } = &mut snapshot {
        transcript.queued = vec![row];
    }
    let mut stream = attach_with(&view, &program, snapshot, cx);
    let pencil = cx.debug_bounds("chat-queue-edit-0").unwrap().center();
    cx.simulate_click(pencil, Modifiers::default());
    poll(&view, &program, cx);
    cx.simulate_input(" revised");
    poll(&view, &program, cx);
    let save = cx.debug_bounds("chat-queue-save").unwrap().center();
    let recorded = crate::day_journal::tests::chat_actions(|| {
        cx.simulate_click(save, Modifiers::default());
    });
    assert_eq!(recorded, ["edit_queued"]);
    let Some(ClientMessage::Command { id, command }) = read(&mut stream) else {
        panic!("expected an edit")
    };
    assert!(matches!(&command, Command::EditQueued {text, ..} if text == "original revised"));
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-queue-save").is_none());
    send(
        &mut stream,
        &ServerMessage::Ack {
            id,
            rejected: Some(sheprd_chat_protocol::Rejection::QueueFull),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-queue-save").is_some()
    });
    view.read_with(cx, |view, _| {
        assert_eq!(view.chats.pane("w1:p1").unwrap().session.rejection(), None);
    });
    let retry = cx.debug_bounds("chat-queue-save").unwrap().center();
    cx.simulate_click(retry, Modifiers::default());
    assert!(
        matches!(read(&mut stream), Some(ClientMessage::Command {id: next, command: retried}) if next != id && retried == command)
    );
}

#[gpui::test]
fn queue_edit_pending_text_can_be_copied_after_disconnect_and_resolves_on_reconnect(
    cx: &mut TestAppContext,
) {
    reconnect_queue_edit(cx, None);
}

#[gpui::test]
fn queue_edit_rejected_after_reconnect_can_be_retried(cx: &mut TestAppContext) {
    reconnect_queue_edit(cx, Some(sheprd_chat_protocol::Rejection::QueueFull));
}

fn reconnect_queue_edit(
    cx: &mut TestAppContext,
    rejected: Option<sheprd_chat_protocol::Rejection>,
) {
    use crate::chat::link::Link;
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, editable_queue().0, cx);
    let pencil = cx.debug_bounds("chat-queue-edit-2").unwrap().center();
    cx.simulate_click(pencil, Modifiers::default());
    poll(&view, &program, cx);
    cx.simulate_input(" updated");
    cx.simulate_keystrokes("enter");
    let sent = read(&mut stream).unwrap();
    let ClientMessage::Command {
        id,
        command: Command::EditQueued { .. },
    } = sent
    else {
        panic!("expected edit")
    };
    drop(stream);
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| !view.chats.pane("w1:p1").unwrap().attached())
    });
    assert!(cx.debug_bounds("chat-queue-save").is_none());
    let copy = cx.debug_bounds("chat-queue-copy-edit").unwrap().center();
    cx.simulate_click(copy, Modifiers::default());
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("original updated")
    );
    view.update(cx, |view, _| {
        let chat = view.chats.pane_mut("w1:p1").unwrap();
        chat.start(Instant::now(), 0, 1, &mut |_, since, resend| {
            assert_eq!(resend.as_slice(), std::slice::from_ref(&sent));
            Link::start(program.path.clone(), since, resend)
        });
    });
    let (mut stream, _) = program.accept();
    assert_eq!(read(&mut stream), Some(sent));
    send(&mut stream, &welcome());
    // A resumed chat asks for an empty outline to mark the end of replay.
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| view.chats.pane("w1:p1").unwrap().attached())
    });
    let probe = match read(&mut stream) {
        Some(ClientMessage::Command {
            id,
            command: Command::LoadOutline { before: EntryId(0) },
        }) => id,
        other => panic!("expected a catch-up request, got {other:?}"),
    };
    send(&mut stream, &ServerMessage::Ack { id, rejected });
    send(
        &mut stream,
        &ServerMessage::Ack {
            id: probe,
            rejected: None,
        },
    );
    if rejected.is_some() {
        wait_until(|| {
            poll(&view, &program, cx);
            cx.debug_bounds("chat-queue-error").is_some()
        });
        let retry = cx.debug_bounds("chat-queue-save").unwrap().center();
        cx.simulate_click(retry, Modifiers::default());
        match read(&mut stream) {
            Some(ClientMessage::Command {
                id: next,
                command: Command::EditQueued { text, .. },
            }) => {
                assert_ne!(next, id);
                assert_eq!(text, "original updated");
            }
            other => panic!("expected a retried edit, got {other:?}"),
        }
        return;
    }
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-queue-editor").is_none()
    });
}

#[gpui::test]
fn queue_edit_rejection_clears_on_typing_and_leaves_unrelated_errors_alone(
    cx: &mut TestAppContext,
) {
    use sheprd_chat_protocol::Rejection;
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, editable_queue().0, cx);
    let other = view.update(cx, |view, _| {
        view.chats
            .pane_mut("w1:p1")
            .unwrap()
            .send(Command::Cancel)
            .unwrap()
    });
    assert!(matches!(read(&mut stream), Some(ClientMessage::Command { id, .. }) if id == other));
    send(
        &mut stream,
        &ServerMessage::Ack {
            id: other,
            rejected: Some(Rejection::Unsupported),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats
                .pane("w1:p1")
                .unwrap()
                .session
                .rejection()
                .is_some()
        })
    });
    let pencil = cx.debug_bounds("chat-queue-edit-2").unwrap().center();
    cx.simulate_click(pencil, Modifiers::default());
    poll(&view, &program, cx);
    cx.simulate_input(" revision");
    cx.simulate_keystrokes("enter");
    let Some(ClientMessage::Command {
        id,
        command: Command::EditQueued { .. },
    }) = read(&mut stream)
    else {
        panic!("expected edit")
    };
    send(
        &mut stream,
        &ServerMessage::Ack {
            id,
            rejected: Some(Rejection::QueueFull),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-queue-error").is_some()
    });
    cx.update(|window, cx| {
        let field = view
            .read(cx)
            .chats
            .pane("w1:p1")
            .unwrap()
            .queue
            .focus(cx)
            .unwrap();
        window.focus(&field, cx);
    });
    poll(&view, &program, cx);
    cx.simulate_input("!");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-queue-error").is_none());
    assert!(cx.debug_bounds("chat-queue-save").is_some());
    cx.simulate_keystrokes("escape");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-queue-editor").is_none());
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.chats.pane("w1:p1").unwrap().session.rejection(),
            Some(Rejection::Unsupported)
        );
    });
}
