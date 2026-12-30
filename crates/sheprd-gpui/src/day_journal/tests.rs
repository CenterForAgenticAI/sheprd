use super::*;
use sheprd_commands::Command;
use sheprd_github::pr_actions::Action;

mod window;

fn look(window: u64, name: &str) -> Look {
    Look {
        window,
        place: Some(Place {
            shows: "section".into(),
            name: Some(name.into()),
            ..Place::default()
        }),
        view: View::default(),
        scroll: None,
    }
}

fn take() -> Vec<Event> {
    let mut entries = Vec::new();
    with(|recorder| entries = std::mem::take(&mut recorder.pending));
    entries.into_iter().map(|entry| entry.event).collect()
}

fn kinds(events: &[Event]) -> Vec<&'static str> {
    events.iter().map(Event::kind).collect()
}

#[test]
fn nothing_is_kept_while_off() {
    command(Command::NewWorktree, gpui::WindowId::from(1));
    app_event(EventKind::TabOpened, "1", None);
    assert!(stop().is_empty());
}

#[test]
fn only_changes_are_written() {
    start();
    let see = |active, looks| {
        with(|recorder| recorder.see(active, looks));
        take()
    };
    assert_eq!(
        kinds(&see(Some(1), vec![look(1, "usage")])),
        ["started", "active", "view", "place"]
    );
    assert!(see(Some(1), vec![look(1, "usage")]).is_empty());
    // A focus in flight shows nothing yet, and is not a visit.
    let unsettled = Look {
        place: None,
        ..look(1, "")
    };
    assert!(see(Some(1), vec![unsettled]).is_empty());
    assert!(see(Some(1), vec![look(1, "usage")]).is_empty());
    assert_eq!(
        kinds(&see(None, vec![look(1, "issues")])),
        ["active", "place"]
    );
    // A window that closed is new if its number ever comes back.
    assert!(see(None, Vec::new()).is_empty());
    assert_eq!(
        kinds(&see(None, vec![look(1, "issues")])),
        ["view", "place"]
    );
    assert_eq!(stop().len(), 1);
}

#[test]
fn file_locks_and_comment_text_stay_out() {
    start();
    take();
    app_event(EventKind::Lock, "src/secret.rs", Some("held"));
    app_event(EventKind::TabOpened, "4", Some("w1"));
    pull_action(&Action::Comment("private words".into()), "https://x/1");
    let events = take();
    assert_eq!(kinds(&events), ["app", "pull_action"]);
    assert!(!format!("{events:?}").contains("private words"));
    stop();
}

#[test]
fn a_command_that_was_not_sent_is_not_recorded() {
    start();
    take();
    let event = || {
        Sending(Some(Event::Chat {
            action: "prompt".into(),
            pane: "p".into(),
            chat: None,
            session: None,
        }))
    };
    event().sent(&Err::<(), _>(()));
    assert!(take().is_empty());
    event().sent(&Ok::<_, ()>(()));
    assert_eq!(kinds(&take()), ["chat"]);
    stop();
}

#[test]
fn what_the_app_sends_by_itself_is_no_action() {
    let prompt = ChatCommand::Prompt {
        text: "private words".into(),
        attachments: Vec::new(),
        origin: None,
    };
    assert_eq!(look::chat_action(&prompt), Some("prompt"));
    assert_eq!(look::chat_action(&ChatCommand::Cancel), Some("stop"));
    let auto = ChatCommand::SetAutoAccept { on: true };
    assert_eq!(look::chat_action(&auto), None);
}

#[test]
fn a_full_buffer_drops_the_newest_and_says_so() {
    let mut recorder = Recorder::default();
    for _ in 0..MAX_PENDING + 2 {
        recorder.push(Event::Stopped);
    }
    assert_eq!(recorder.pending.len(), MAX_PENDING);
    assert_eq!(recorder.dropped, 2);
}

#[test]
fn stopping_writes_what_was_left() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("day-journal");
    start();
    let entries = stop();
    write(&dir, &entries, 0);
    let day = day::read(&dir, day::day_of(entries[0].at).unwrap()).unwrap();
    assert_eq!(day.entries, entries);
    assert!(!recording());
}
