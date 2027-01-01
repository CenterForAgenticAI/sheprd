#![allow(clippy::unwrap_used)]

use super::*;
use sheprd_commands::Command;
use sheprd_github::pr_actions::Target;

mod chat;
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

/// What `act` sent to chats, as the journal has it.
pub(crate) fn chat_actions(act: impl FnOnce()) -> Vec<String> {
    start();
    act();
    stop()
        .into_iter()
        .filter_map(|entry| match entry.event {
            Event::Chat { action, .. } => Some(action),
            _ => None,
        })
        .collect()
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
fn file_locks_comment_text_and_refused_actions_stay_out() {
    start();
    take();
    app_event(EventKind::Lock, "src/secret.rs", Some("held"));
    app_event(EventKind::TabOpened, "4", Some("w1"));
    let pr = pull_request::green_fixture().unwrap();
    let mut actions = Actions::default();
    actions.track(Some(Target::try_from(&pr).unwrap()));
    let mut comment = || {
        let token = ServerToken::github(std::sync::Arc::new("fixture-token".into()));
        let action = Action::Comment("private words".into());
        start_pull_action(&mut actions, action, &[], token, &mut Writes::default())
    };
    comment().unwrap();
    // One runs already, so this one is refused and was never asked for.
    comment().unwrap_err();
    let events = take();
    assert_eq!(kinds(&events), ["app", "pull_action"]);
    assert!(!format!("{events:?}").contains("private words"));
    stop();
}

#[test]
fn a_new_day_opens_with_all_that_is_in_view() {
    start();
    let pull = || Pull {
        url: "https://x/1".into(),
        ..Pull::default()
    };
    let see = |day: &str| {
        let day = day.parse().unwrap();
        with(|recorder| {
            recorder.turn(day);
            recorder.see(Some(1), vec![look(1, "usage")]);
            recorder.see_pulls(1, std::iter::once(pull()));
        });
    };
    let all = ["active", "view", "place", "pull"];
    see("2026-03-01");
    assert_eq!(kinds(&take())[1..], all);
    see("2026-03-01");
    assert!(take().is_empty());
    // What waits for a write is kept over midnight.
    command(Command::NewWorktree, gpui::WindowId::from(1));
    see("2026-03-02");
    let events = kinds(&take());
    assert_eq!(events[0], "command");
    assert_eq!(events[1..], all);
    stop();
}

#[test]
fn pull_requests_the_store_let_go_of_are_forgotten() {
    let pull = |number: usize| Pull {
        url: format!("https://x/{number}"),
        ..Pull::default()
    };
    let mut recorder = Recorder::default();
    recorder.see_pulls(1, (0..3).map(pull));
    assert_eq!(recorder.pending.len(), 3);
    recorder.see_pulls(2, (2..3).map(pull));
    assert_eq!(recorder.pending.len(), 3);
    // Seen afresh when they come back, which shows they were not kept.
    recorder.see_pulls(3, (0..3).map(pull));
    assert_eq!(recorder.pending.len(), 5);
}

#[test]
fn what_only_keeps_the_app_in_step_is_no_action() {
    let prompt = ChatCommand::Prompt {
        text: "private words".into(),
        attachments: Vec::new(),
        origin: None,
    };
    assert_eq!(look::chat_action(&prompt), Some("prompt"));
    assert_eq!(look::chat_action(&ChatCommand::Cancel), Some("stop"));
    let run = ChatCommand::RunCommand {
        line: "private words".into(),
    };
    assert_eq!(look::chat_action(&run), Some("run_command"));
    assert_eq!(look::chat_action(&ChatCommand::UnwatchCpu), None);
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
