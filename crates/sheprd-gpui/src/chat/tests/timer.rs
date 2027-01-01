//! The time limit over the composer: picked in two clicks, counted down,
//! and shown at once, before the chat's program answers.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::{Command, CommandId, Rejection, time_limit::TimeLimit};
use sheprd_client::ConnectTarget;

const BAND: &str = "chat-timer-band";

fn chat(limit: Option<TimeLimit>) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Hi.")];
    transcript.time_limit = limit;
    transcript.commands = vec![sheprd_chat_protocol::SlashCommand {
        name: "timer".into(),
        description: String::new(),
        hint: None,
    }];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

fn click(
    view: &Entity<crate::SheprdWindow>,
    program: &Program,
    selector: &'static str,
    cx: &mut VisualTestContext,
) {
    let at = cx.debug_bounds(selector).expect(selector).center();
    cx.simulate_click(at, Modifiers::default());
    poll(view, program, cx);
}

fn asked(stream: &mut Peer) -> (CommandId, Option<u32>) {
    loop {
        match read(stream) {
            Some(ClientMessage::Command {
                id,
                command: Command::SetTimeLimit { seconds, loosen },
            }) => {
                assert!(loosen, "the person's own word");
                return (id, seconds);
            }
            Some(_) => {}
            None => panic!("no time limit was sent"),
        }
    }
}

fn shown(view: &Entity<crate::SheprdWindow>, cx: &VisualTestContext) -> Option<TimeLimit> {
    view.read_with(cx, |view, _| view.chats.panes().next()?.time_limit())
}

/// An icon missing from the embedded list draws as an empty gap.
#[test]
fn the_clock_is_embedded() {
    use gpui::AssetSource as _;
    let clock = crate::icons::Icons.load("icons/clock.svg").unwrap();
    assert!(clock.is_some());
}

#[gpui::test]
fn a_time_is_picked_and_shows_before_the_program_answers(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, chat(None), cx);
    assert!(cx.debug_bounds(BAND).is_none());
    click(&view, &program, "chat-timer", cx);
    assert!(cx.debug_bounds(BAND).is_some());
    click(&view, &program, "chat-timer-60", cx);
    let limit = shown(&view, cx).expect("shown without an answer");
    let left = limit.left(now_ms());
    assert!((3595..=3600).contains(&left), "{left}");
    assert!(cx.debug_bounds("chat-timer-60").is_none());
    let (id, seconds) = asked(&mut stream);
    assert_eq!(seconds, Some(3600));

    // Refused, the limit does not stay as if it held.
    send(
        &mut stream,
        &ServerMessage::Ack {
            id,
            rejected: Some(Rejection::Unsupported),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        shown(&view, cx).is_none()
    });
    assert!(cx.debug_bounds("chat-problem").is_some());
}

#[gpui::test]
fn a_running_limit_takes_more_time_or_is_turned_off(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let limit = TimeLimit {
        ends_ms: now_ms() + 600_000,
        reached: false,
    };
    let mut stream = attach_with(&view, &program, chat(Some(limit)), cx);
    click(&view, &program, "chat-timer-more", cx);
    // From the end the program keeps, not from the time left by this clock.
    let later = Command::ExtendTimeLimit { seconds: 900 };
    while !matches!(read(&mut stream), Some(ClientMessage::Command { command, .. }) if command == later)
    {
    }
    assert_eq!(shown(&view, cx).unwrap().ends_ms, limit.ends_ms + 900_000);
    click(&view, &program, "chat-timer-off", cx);
    assert_eq!(asked(&mut stream).1, None);
    assert!(cx.debug_bounds(BAND).is_none());
}

#[gpui::test]
fn a_reached_limit_says_so_without_a_countdown(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let limit = TimeLimit {
        ends_ms: 1,
        reached: true,
    };
    let _stream = attach_with(&view, &program, chat(Some(limit)), cx);
    assert!(cx.debug_bounds(BAND).is_some());
    assert!(cx.debug_bounds("chat-timer-more").is_none());
}

/// T3 keeps no time limit: its chats offer no button that only fails.
#[gpui::test]
fn a_chat_that_keeps_no_limit_offers_none(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut first = chat(None);
    if let ServerMessage::Snapshot { transcript, .. } = &mut first {
        transcript.commands.clear();
    }
    let _stream = attach_with(&view, &program, first, cx);
    assert!(cx.debug_bounds("chat-composer").is_some());
    assert!(cx.debug_bounds("chat-timer").is_none());
}
