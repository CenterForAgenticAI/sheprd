//! The panel of `sheprd chat rail prs-ready`, drawn from the chat's watches.

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use super::*;
use crate::watch::{Check, CheckOutcome, Snapshot, Summary, Watches};
use sheprd_chat_protocol::{
    MAX_RAIL_PANELS, PullRequest, PullRequestAction, RailPanel,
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
        move |_: &PullRequest, _: &Path, _: Option<&[String]>, _: u64| {
            Ok(snapshot.lock().unwrap().clone())
        },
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

fn agent_opens_pull_request(harness: &mut Harness) {
    harness.update(json!({
        "sessionUpdate": "tool_call", "toolCallId": "create",
        "title": "`gh pr create --fill`", "kind": "execute", "status": "completed",
        "content": [{"type": "content", "content": {"type": "text",
            "text": "https://github.com/o/r/pull/9"}}],
    }));
}

#[test]
fn it_takes_the_pull_requests_the_agent_opened() {
    let mut harness = following(&Arc::new(Mutex::new(passed())));
    agent_opens_pull_request(&mut harness);
    // Also one whose watch was stopped before.
    harness.command(1, Command::UnwatchPullRequest { url: None });
    assert_eq!(set(&mut harness, State::On, &[]), None);
    assert!(text(&harness).contains("o/r#9"));
}

#[test]
fn ending_before_the_next_tick_stops_a_newly_armed_watch() {
    for end in [Some(State::Stopped), Some(State::Done), None] {
        let mut harness = following(&Arc::new(Mutex::new(passed())));
        assert_eq!(set(&mut harness, State::On, &[URL]), None);
        agent_opens_pull_request(&mut harness);
        assert!(harness.session.watches.watching(&opened(9).url));
        if let Some(state) = end {
            assert_eq!(set(&mut harness, state, &[]), None);
            assert!(text(&harness).contains("o/r#9"));
        } else {
            harness.command(
                1,
                Command::RemoveRailPanel {
                    id: PANEL_ID.to_owned(),
                },
            );
            assert_eq!(panel(&harness), None);
        }
        assert!(harness.session.watches.listed().is_empty());
        harness.session.arm_watch(&opened(9));
        assert!(harness.session.watches.listed().is_empty(), "still muted");
    }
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
    assert!(
        harness.session.watches.listed().is_empty(),
        "nothing wakes the agent for them any more"
    );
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

/// A pull request of the chat's that its agent opened.
fn opened(number: u64) -> PullRequest {
    let mut pull = PullRequest::parse(&format!("https://github.com/o/r/pull/{number}")).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    pull
}

#[test]
fn a_rail_without_room_for_both_panels_starts_nothing() {
    let mut harness = following(&Arc::new(Mutex::new(passed())));
    set(&mut harness, State::Done, &[]);
    let mut other =
        sheprd_automation::prs_ready_panel(&json!({"state": "on", "pulls": []})).unwrap();
    for index in 0..MAX_RAIL_PANELS - 1 {
        other.id = format!("other-{index}");
        let panel = Box::new(other.clone());
        harness.command(1, Command::UpsertRailPanel { panel });
    }
    let full = Some(Rejection::TooManyRailPanels);
    assert_eq!(set(&mut harness, State::On, &[URL]), full);
    assert_eq!(panel(&harness), None);
    assert!(harness.session.prs_ready.is_none());
    assert!(harness.session.watches.listed().is_empty());
}

#[test]
fn one_already_over_shows_only_when_asked_for() {
    let mut merged = passed();
    merged.state = crate::watch::PullState::Merged;
    let mut harness = following(&Arc::new(Mutex::new(merged)));
    harness.session.transcript.pull_requests = vec![opened(9)];
    assert_eq!(set(&mut harness, State::On, &[URL]), None);
    assert!(text(&harness).contains("o/r#9"));
    until(&mut harness, Instant::now(), "Merged");
    for _ in 0..400 {
        if harness.session.watches.listed().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        harness.session.tick(Instant::now());
    }
    let shown = text(&harness);
    assert!(shown.contains("o/r#3") && shown.contains("1 of 1 PRs ready"));
    assert!(!shown.contains("o/r#9"), "{shown}");
    assert_eq!(
        State::of(&harness.transcript().rail_panels),
        Some(State::On)
    );
}

#[test]
fn it_ends_when_nothing_is_watched_any_more() {
    let mut harness = following(&Arc::new(Mutex::new(passed())));
    set(&mut harness, State::On, &[URL]);
    let now = Instant::now();
    until(&mut harness, now, "1 of 1 PRs ready");
    // A day without a push ends the watch.
    harness
        .session
        .tick(now + Duration::from_secs(25 * 60 * 60));
    let panels = &harness.transcript().rail_panels;
    assert_eq!(State::of(panels), Some(State::Stopped));
    assert!(text(&harness).contains("o/r#3"), "its last state stays");

    let mut harness = following(&Arc::new(Mutex::new(passed())));
    set(&mut harness, State::On, &[URL]);
    harness.command(1, Command::UnwatchPullRequest { url: None });
    let panels = &harness.transcript().rail_panels;
    assert_eq!(State::of(panels), Some(State::Stopped));
}

#[test]
fn past_the_limit_the_asked_and_the_newest_are_kept() {
    let mut harness = following(&Arc::new(Mutex::new(passed())));
    harness.session.transcript.pull_requests = (101..=120).map(opened).collect();
    assert_eq!(set(&mut harness, State::On, &[URL]), None);
    let listed = harness.session.watches.listed();
    let numbers: Vec<_> = listed
        .iter()
        .map(|one| one.url.rsplit('/').next().unwrap())
        .collect();
    let newest = (106..=120).map(|number| number.to_string());
    let expected: Vec<_> = std::iter::once("3".to_owned()).chain(newest).collect();
    assert_eq!(numbers, expected);

    let mut harness = following(&Arc::new(Mutex::new(passed())));
    let urls: Vec<_> = (1..=watch::MAX_WATCHES as u64 + 1)
        .map(|number| opened(number).url)
        .collect();
    let urls: Vec<_> = urls.iter().map(String::as_str).collect();
    let refused = Some(Rejection::TooManyPullRequests);
    assert_eq!(set(&mut harness, State::On, &urls), refused);
    assert_eq!(panel(&harness), None);
}

#[test]
fn stop_takes_queued_news_back_and_keeps_what_came_with_it() {
    for (state, kept) in [(State::Stopped, false), (State::Done, true)] {
        let mut harness = following(&Arc::new(Mutex::new(passed())));
        set(&mut harness, State::On, &[URL]);
        prompt(&mut harness, 0, "Something else");
        let news = "o/r#3 (https://github.com/o/r/pull/3):\n- A check failed.";
        let header = crate::watch::HEADER;
        let wake = |harness: &mut Harness, header: &str, words: &str| {
            let id = CommandId::random();
            harness.session.wake_with(id, header, words, None).unwrap();
        };
        wake(&mut harness, header, news);
        wake(&mut harness, "Reports:", "A worker is done.");
        assert_eq!(harness.transcript().queued.len(), 1, "one prompt");
        set(&mut harness, state, &[]);
        let expected = if kept {
            format!("{header}\n\n{news}\n\nA worker is done.")
        } else {
            "Reports:\n\nA worker is done.".to_owned()
        };
        assert_eq!(harness.transcript().queued[0].text, expected);
    }

    // One with nothing else in it goes, unless the person made it theirs.
    for edited in [false, true] {
        let mut harness = following(&Arc::new(Mutex::new(passed())));
        set(&mut harness, State::On, &[URL]);
        prompt(&mut harness, 0, "Something else");
        let id = CommandId::random();
        let header = crate::watch::HEADER;
        harness.session.wake_with(id, header, "News", None).unwrap();
        if edited {
            harness.session.transcript.queued[0]
                .text
                .push_str(" and mine");
        }
        set(&mut harness, State::Stopped, &[]);
        assert_eq!(harness.transcript().queued.len(), usize::from(edited));
    }
}

#[test]
fn stop_preserves_an_attachment_only_edit_and_leaves_new_reports_separate() {
    let mut harness = following(&Arc::new(Mutex::new(passed())));
    assert_eq!(set(&mut harness, State::On, &[URL]), None);
    prompt(&mut harness, 0, "Something else");
    let id = CommandId::random();
    harness
        .session
        .wake_with(id, crate::watch::HEADER, "News", None)
        .unwrap();
    let file = tempfile::NamedTempFile::new().unwrap();
    let row = &harness.transcript().queued[0];
    let edit = Command::EditQueued {
        id,
        edit_token: row.edit_token.unwrap(),
        text: row.text.clone(),
        keep: vec![],
        attachments: vec![sheprd_chat_protocol::Attachment {
            path: file.path().display().to_string(),
        }],
    };
    harness.command(1, edit);
    assert_eq!(harness.session.handled.back().unwrap().1, None);
    let edited = harness.transcript().queued[0].clone();
    assert_eq!(edited.attachments.len(), 1);
    assert_eq!(set(&mut harness, State::Stopped, &[]), None);
    assert_eq!(harness.transcript().queued, std::slice::from_ref(&edited));
    harness
        .session
        .wake_with(CommandId::random(), "Reports:", "Done", None)
        .unwrap();
    let rows = &harness.transcript().queued;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0], edited);
}

#[test]
fn a_reviewers_request_and_the_newest_score_count() {
    let mut asked = passed();
    asked.changes_requested = true;
    let mut harness = following(&Arc::new(Mutex::new(asked)));
    set(&mut harness, State::On, &[URL]);
    until(&mut harness, Instant::now(), "Changes requested");
    assert!(text(&harness).contains("0 of 1 PRs ready"));

    let summary = |created: &str, edited: Option<&str>, score| Summary {
        id: created.to_owned(),
        created: Some(created.to_owned()),
        edited: edited.map(str::to_owned),
        score: Some(score),
    };
    // A new comment is later than an older one's edit.
    let mut scored = passed();
    scored.summaries = vec![
        summary("2026-12-01T00:00:00Z", Some("2026-12-02T00:00:00Z"), 5),
        summary("2026-12-03T00:00:00Z", None, 3),
    ];
    let mut harness = following(&Arc::new(Mutex::new(scored)));
    set(&mut harness, State::On, &[URL]);
    until(&mut harness, Instant::now(), "3/5");
    assert!(text(&harness).contains("0 of 1 PRs ready"));
}
