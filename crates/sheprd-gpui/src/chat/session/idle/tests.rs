#![allow(clippy::unwrap_used)]

use super::*;
use sheprd_chat_protocol::{Cursor, Rejection, ServerMessage, Transcript, VERSION};

fn live(asleep: bool) -> Session {
    let mut session = Session::default();
    greet(&mut session, asleep);
    session
}

fn greet(session: &mut Session, asleep: bool) {
    session.begin();
    session
        .receive(ServerMessage::Welcome {
            agent: "Claude".into(),
            pane: None,
            version: VERSION,
        })
        .unwrap();
    let mut transcript = Transcript::new("Claude");
    transcript.asleep = asleep;
    transcript.idle_sleep = Some(45);
    session
        .receive(ServerMessage::Snapshot {
            cursor: Cursor {
                epoch: uuid::Uuid::from_u128(1),
                seq: 0,
            },
            transcript: Box::new(transcript),
        })
        .unwrap();
}

fn sync(session: &mut Session, minutes: u32, engaged: bool) -> Vec<(Command, CommandId)> {
    let mut sent = Vec::new();
    session.sync_idle(minutes, engaged, |message| {
        if let ClientMessage::Command { command, id } = message {
            sent.push((command, id));
        }
        Ok(())
    });
    sent
}

fn commands(session: &mut Session, minutes: u32, engaged: bool) -> Vec<Command> {
    let sent = sync(session, minutes, engaged);
    sent.into_iter().map(|(command, _)| command).collect()
}

#[test]
fn the_setting_goes_out_once_per_connection_and_change() {
    let mut session = live(false);
    let set = |minutes| vec![Command::SetIdleSleep { minutes }];
    assert_eq!(commands(&mut session, 30, false), set(30));
    assert!(commands(&mut session, 30, false).is_empty());
    assert_eq!(commands(&mut session, 60, false), set(60));
    greet(&mut session, false);
    assert_eq!(commands(&mut session, 60, false), set(60));
}

#[test]
fn coming_back_wakes_the_agent_once_and_staying_lets_it_sleep() {
    let mut session = live(true);
    // On screen, but nobody came to it.
    assert_eq!(commands(&mut session, 30, false).len(), 1);
    assert!(commands(&mut session, 30, false).is_empty());
    assert_eq!(commands(&mut session, 30, true), [Command::Wake]);
    assert!(commands(&mut session, 30, true).is_empty());
    // It fell asleep again with the chat still focused; a click wakes it.
    session.returned();
    assert_eq!(commands(&mut session, 30, true), [Command::Wake]);
    assert!(commands(&mut session, 30, false).is_empty());
    assert_eq!(commands(&mut session, 30, true), [Command::Wake]);
}

#[test]
fn a_chat_that_already_has_the_setting_or_takes_none_is_left_alone() {
    let mut session = live(false);
    assert!(commands(&mut session, 45, false).is_empty());
    session.transcript.idle_sleep = None;
    assert!(commands(&mut session, 30, true).is_empty());
}

#[test]
fn an_older_programs_refusal_is_not_shown() {
    let mut session = live(true);
    for (_, id) in sync(&mut session, 30, true) {
        let rejected = Some(Rejection::Unsupported);
        assert!(
            !session
                .receive(ServerMessage::Ack { id, rejected })
                .unwrap()
        );
    }
    assert!(session.rejection.is_none());
}

/// Reconnects with nothing but the greeting so far.
fn greet_again(session: &mut Session) {
    session.begin();
    session
        .receive(ServerMessage::Welcome {
            agent: "Claude".into(),
            pane: None,
            version: VERSION,
        })
        .unwrap();
}

#[test]
fn another_desktops_later_choice_stands() {
    let mut session = live(false);
    assert!(commands(&mut session, 45, false).is_empty());
    session.transcript.idle_sleep = Some(60);
    assert!(commands(&mut session, 45, false).is_empty());
    let set = vec![Command::SetIdleSleep { minutes: 30 }];
    assert_eq!(commands(&mut session, 30, false), set);
}

#[test]
fn a_return_is_not_spent_on_what_was_known_before_a_reconnect() {
    let mut session = live(false);
    assert!(commands(&mut session, 45, false).is_empty());
    greet_again(&mut session);
    // It may have slept, or been set otherwise, while the link was down.
    let both = [Command::SetIdleSleep { minutes: 45 }, Command::Wake];
    assert_eq!(commands(&mut session, 45, true), both);
    assert!(commands(&mut session, 45, true).is_empty());
}

#[test]
fn a_wake_lost_with_its_connection_goes_out_again() {
    let mut session = live(true);
    session.transcript.idle_sleep = None;
    assert_eq!(commands(&mut session, 45, true), [Command::Wake]);
    greet(&mut session, true);
    let sent = sync(&mut session, 45, true);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, Command::Wake);
    // Once answered, a chat that slept again stays asleep.
    let id = sent[0].1;
    session
        .receive(ServerMessage::Ack { id, rejected: None })
        .unwrap();
    greet(&mut session, true);
    assert!(commands(&mut session, 45, true).is_empty());
}

#[test]
fn a_lost_wake_is_dropped_once_the_person_left() {
    let mut session = live(true);
    assert_eq!(commands(&mut session, 45, true), [Command::Wake]);
    assert!(commands(&mut session, 45, false).is_empty());
    greet(&mut session, true);
    assert!(commands(&mut session, 45, false).is_empty());
}

#[test]
fn an_answer_after_a_reconnect_shows_the_agent_is_awake() {
    let mut session = live(false);
    session.transcript.idle_sleep = None;
    // Nothing was missed, so the program sends no snapshot and no change.
    greet_again(&mut session);
    let sent = sync(&mut session, 45, true);
    assert_eq!(sent.len(), 1);
    let id = sent[0].1;
    session
        .receive(ServerMessage::Ack { id, rejected: None })
        .unwrap();
    // Coming back again asks nothing of an agent known to be awake.
    assert!(commands(&mut session, 45, false).is_empty());
    assert!(commands(&mut session, 45, true).is_empty());
}
