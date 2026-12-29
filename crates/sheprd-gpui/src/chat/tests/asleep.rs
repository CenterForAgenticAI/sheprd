//! A chat whose agent sleeps: it says so, and wakes as the person returns.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::Command;
use sheprd_client::ConnectTarget;

fn asleep() -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.asleep = true;
    transcript.idle_sleep = Some(crate::config::chat::DEFAULT_SLEEP_AFTER);
    transcript.entries = vec![agent(1, "Done.")];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

fn next_command(stream: &mut Peer) -> Command {
    match read(stream) {
        Some(ClientMessage::Command { command, .. }) => command,
        other => panic!("a command, got {other:?}"),
    }
}

#[gpui::test]
fn opening_a_sleeping_chat_or_clicking_in_it_wakes_its_agent(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, asleep(), cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    poll(&view, &program, cx);
    let (active, focused) = cx.update(|window, cx| {
        let view = view.read(cx);
        let pane = view.chats.panes().next().unwrap();
        (
            window.is_window_active(),
            pane.focused_handle(window, cx).is_some(),
        )
    });
    assert_eq!((active, focused), (true, true));
    assert_eq!(next_command(&mut stream), Command::Wake);

    // It slept again under the person's eyes: only a click wakes it.
    poll(&view, &program, cx);
    let chat = cx.debug_bounds("chat-view").unwrap();
    cx.simulate_click(chat.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(next_command(&mut stream), Command::Wake);
}
