//! The view lets its copy of the conversation go while the agent sleeps.

use sheprd_chat_protocol::{Change, Cursor, Entry, EntryId, EntryKind, NoticeLevel, Transcript};

use super::*;

fn cursor(seq: u64) -> Cursor {
    Cursor {
        epoch: Default::default(),
        seq,
    }
}

fn entry(id: u64) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Notice {
            level: NoticeLevel::Info,
            text: "note".into(),
            answers: Default::default(),
            details: Default::default(),
        },
    }
}

fn snapshot(seq: u64) -> ServerMessage {
    let transcript = Transcript {
        entries: vec![entry(1)],
        asleep: true,
        ..Transcript::default()
    };
    ServerMessage::Snapshot {
        cursor: cursor(seq),
        transcript: Box::new(transcript),
    }
}

fn resting() -> View {
    let mut view = View::default();
    assert!(matches!(view.receive(snapshot(1)), Received::Applied));
    view.rest();
    assert!(view.transcript.entries.is_empty());
    view
}

fn change(change: Change) -> ServerMessage {
    ServerMessage::Change {
        change,
        cursor: cursor(2),
    }
}

#[test]
fn a_resting_view_asks_for_the_conversation_before_it_changes_or_wakes() {
    for news in [
        Change::Asleep { on: false },
        Change::Push { entry: entry(2) },
    ] {
        let mut view = resting();
        assert!(matches!(view.receive(change(news)), Received::Resync));
        assert!(view.resting);
        assert!(matches!(view.receive(snapshot(2)), Received::Applied));
        assert!(!view.resting);
        assert_eq!(view.transcript.entries.len(), 1);
    }
}

#[test]
fn a_resting_view_follows_what_no_entry_is_part_of() {
    let mut view = resting();
    let news = change(Change::IdleSleep { minutes: 5 });
    assert!(matches!(view.receive(news), Received::Applied));
    assert!(view.resting);
}

#[test]
fn an_idle_view_rests_later_than_a_sleeping_one_and_a_busy_one_never() {
    let mut view = View::default();
    let idle = rest_after(&view, "idle").unwrap();
    assert_eq!(rest_after(&view, "working"), None);
    view.transcript.asleep = true;
    assert!(rest_after(&view, "idle").unwrap() < idle);
}

/// A command that keeps printing, or a draft being typed, in an idle chat.
#[test]
fn news_keeps_the_view_from_resting_until_it_stops() {
    let long_ago = Instant::now().checked_sub(Duration::from_secs(20)).unwrap();
    let mut view = resting();
    let news = Change::Push { entry: entry(2) };
    assert!(matches!(
        view.receive(change(news.clone())),
        Received::Resync
    ));
    assert!(matches!(view.receive(snapshot(1)), Received::Applied));
    // Back from its rest, it does not go again at once.
    let since = quiet_since(Some(long_ago), &mut view, "idle").unwrap();
    assert!(since > long_ago);
    assert_eq!(quiet_since(Some(since), &mut view, "idle"), Some(since));
    // Nor while more arrives.
    assert!(matches!(view.receive(change(news)), Received::Applied));
    assert!(quiet_since(Some(long_ago), &mut view, "idle").unwrap() > long_ago);
    // What it does not show changes nothing.
    let hidden = ServerMessage::Change {
        change: Change::IdleSleep { minutes: 5 },
        cursor: cursor(3),
    };
    assert!(matches!(view.receive(hidden), Received::Applied));
    assert_eq!(
        quiet_since(Some(long_ago), &mut view, "idle"),
        Some(long_ago)
    );
}

#[test]
fn the_first_key_after_a_rest_finds_the_prompts_before_it() {
    use crossterm::event::{KeyCode, KeyEvent};

    let mut view = resting();
    let (outbox, session) = crate::session::Outbox::new(4);
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![Entry {
        id: EntryId(1),
        kind: EntryKind::User {
            text: "earlier".into(),
            files: 0,
            note: None,
            guest: None,
        },
    }];
    outbox
        .try_send(ServerMessage::Snapshot {
            cursor: cursor(2),
            transcript: Box::new(transcript),
        })
        .unwrap();
    assert_eq!(restore(&session, &mut view), None);
    assert!(!view.resting);
    view.key(KeyEvent::from(KeyCode::Up));
    assert_eq!(view.composer.text, "earlier");
}

#[test]
fn a_session_that_ends_as_the_view_comes_back_closes_it() {
    let mut view = resting();
    let (outbox, session) = crate::session::Outbox::new(4);
    let reason = ByeReason::Exiting;
    outbox.try_send(ServerMessage::Bye { reason }).unwrap();
    assert_eq!(restore(&session, &mut view), Some(ByeReason::Exiting));
}
