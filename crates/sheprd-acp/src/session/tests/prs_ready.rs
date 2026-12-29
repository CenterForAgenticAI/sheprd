//! The panel of `sheprd chat rail prs-ready`, drawn from the chat's watches.

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use super::*;
use crate::watch::{Check, CheckOutcome, Snapshot, Watches};
use sheprd_chat_protocol::{
    PullRequest, RailPanel,
    prs_ready::{PANEL_ID, State},
    watch,
};

const URL: &str = "https://github.com/o/r/pull/3";

fn passed() -> Snapshot {
    Snapshot {
        head: "abc".to_owned(),
        checks: vec![Check {
            id: "run:1".to_owned(),
            outcome: CheckOutcome::Passed,
            url: None,
        }],
        complete: true,
        ..Snapshot::default()
    }
}

/// A session whose looks at GitHub answer with the snapshot as it is then.
fn following(snapshot: &Arc<Mutex<Snapshot>>) -> Harness {
    let mut harness = ready();
    let snapshot = Arc::clone(snapshot);
    harness.session.watches = Watches::new(Arc::new(
        move |_: &PullRequest, _: &Path, _: Option<&[String]>| Ok(snapshot.lock().unwrap().clone()),
    ));
    harness
}

fn set(harness: &mut Harness, state: State, urls: &[&str]) -> Option<Rejection> {
    let urls = urls.iter().map(|&url| url.to_owned()).collect();
    harness.command(1, Command::SetPrsReady { state, urls });
    harness.session.handled.back().unwrap().1
}

fn panel(harness: &Harness) -> Option<RailPanel> {
    let panels = &harness.transcript().rail_panels;
    panels.iter().find(|panel| panel.id == PANEL_ID).cloned()
}

fn text(harness: &Harness) -> String {
    serde_json::to_string(&panel(harness)).unwrap()
}

/// Ticks at `at` until the panel says `words`.
fn until(harness: &mut Harness, at: Instant, words: &str) {
    for _ in 0..400 {
        harness.session.tick(at);
        if text(harness).contains(words) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("no {words:?} in {}", text(harness));
}

#[test]
fn the_panel_follows_a_pull_request_until_it_merges() {
    let snapshot = Arc::new(Mutex::new(passed()));
    let mut harness = following(&snapshot);
    assert_eq!(set(&mut harness, State::On, &[URL]), None);
    assert!(text(&harness).contains("Looking…"), "shown at once");
    let now = Instant::now();
    until(&mut harness, now, "1 of 1 PRs ready");

    snapshot.lock().unwrap().conflicting = true;
    let later = now + Duration::from_secs(300);
    until(&mut harness, later, "0 of 1 PRs ready");

    snapshot.lock().unwrap().state = crate::watch::PullState::Merged;
    until(&mut harness, later + Duration::from_secs(300), "Merged");
    assert!(harness.session.watches.listed().is_empty());
    assert!(text(&harness).contains("1 of 1 PRs ready"));
}

#[test]
fn it_takes_the_pull_requests_the_agent_opened() {
    let mut harness = following(&Arc::new(Mutex::new(passed())));
    harness.update(json!({
        "sessionUpdate": "tool_call", "toolCallId": "create",
        "title": "`gh pr create --fill`", "kind": "execute", "status": "completed",
        "content": [{"type": "content", "content": {"type": "text",
            "text": "https://github.com/o/r/pull/9"}}],
    }));
    // Also one whose watch was stopped before.
    harness.command(1, Command::UnwatchPullRequest { url: None });
    assert_eq!(set(&mut harness, State::On, &[]), None);
    assert!(text(&harness).contains("o/r#9"));
}

#[test]
fn ending_it_stops_the_watches_and_keeps_the_panel() {
    for (state, badge, merges) in [
        (State::Done, "Done", true),
        (State::Stopped, "Stopped", false),
    ] {
        let mut harness = following(&Arc::new(Mutex::new(passed())));
        set(&mut harness, State::On, &[URL]);
        until(&mut harness, Instant::now(), "1 of 1 PRs ready");
        assert_eq!(set(&mut harness, state, &[]), None);
        assert!(watch::listed(&harness.transcript().rail_panels).is_empty());
        let ended = panel(&harness).unwrap();
        assert_eq!(ended.badge.as_ref().unwrap().text, badge);
        assert_eq!(ended.has_live_buttons(), merges);
        harness.session.tick(Instant::now());
        assert_eq!(panel(&harness).unwrap(), ended, "it stays as it ended");
    }
}

#[test]
fn no_agent_redraws_it_but_removing_it_turns_it_off() {
    let mut harness = following(&Arc::new(Mutex::new(passed())));
    set(&mut harness, State::On, &[URL]);
    until(&mut harness, Instant::now(), "1 of 1 PRs ready");
    let ours = panel(&harness).unwrap();
    let mut theirs = ours.clone();
    theirs.title = "My own panel".to_owned();
    harness.command(
        1,
        Command::UpsertRailPanel {
            panel: Box::new(theirs),
        },
    );
    harness.session.tick(Instant::now());
    assert_eq!(panel(&harness).unwrap(), ours);
    harness.command(
        1,
        Command::RemoveRailPanel {
            id: PANEL_ID.to_owned(),
        },
    );
    harness.session.tick(Instant::now());
    assert_eq!(panel(&harness), None);
}

#[test]
fn a_bad_address_starts_nothing() {
    let mut harness = following(&Arc::new(Mutex::new(passed())));
    assert_eq!(
        set(&mut harness, State::On, &[URL, "o/r#3"]),
        Some(Rejection::InvalidPullRequest)
    );
    assert_eq!(panel(&harness), None);
    assert!(harness.session.watches.listed().is_empty());
}
