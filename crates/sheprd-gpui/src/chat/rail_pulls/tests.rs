use crate::chat::rail_pulls::*;
use crate::pull_request::fixture;
use sheprd_chat_protocol::{RailButton, RailTone, RailWhen};

fn key(url: &str) -> Key {
    Key::new(url, "mona")
}

const URL: &str = "https://github.com/Example/Project/pull/8";

#[test]
fn a_shown_pull_request_is_read_again_only_after_a_while() {
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    assert!(pulls.due(&key(URL), true, now));
    pulls.start(&key(URL));
    assert!(!pulls.due(&key(URL), true, now), "one read at a time");
    pulls.finish(key(URL), Some(&fixture().unwrap()), now);
    assert!(
        !pulls.due(&key("https://github.com/example/project/pull/8"), true, now),
        "kept by address, whatever its case"
    );
    assert!(!pulls.due(&key(URL), true, now + Duration::from_secs(30)));
    assert!(pulls.due(&key(URL), true, now + EVERY));

    // A failed read waits to retry, even when the store lost the answer,
    // as does one never found.
    pulls.finish(key(URL), None, now);
    assert!(!pulls.due(&key(URL), false, now + EVERY));
    assert!(pulls.due(&key(URL), false, now + RETRY));
    let gone = "https://github.com/example/project/pull/9";
    pulls.finish(key(gone), None, now);
    assert!(!pulls.due(&key(gone), true, now + EVERY));
    assert!(pulls.due(&key(gone), true, now + RETRY));
}

#[test]
fn reads_in_flight_and_kept_pull_requests_are_bounded() {
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let url = |number: usize| format!("https://github.com/o/r/pull/{number}");
    for number in 1..=MAX_IN_FLIGHT {
        pulls.start(&key(&url(number)));
    }
    assert!(!pulls.due(&key(&url(99)), true, now));
    let mut pulls = RailPulls::default();
    for number in 1..=(MAX_KEPT + 5) {
        pulls.finish(
            key(&url(number)),
            None,
            now + Duration::from_secs(number as u64),
        );
    }
    assert_eq!(pulls.read.len(), MAX_KEPT);
    assert!(!pulls.read.contains_key(&key(&url(1))));
}

#[test]
fn a_panel_names_the_pull_requests_its_buttons_merge_or_wait_for() {
    let button = |action, when| RailButton {
        label: "Go".into(),
        tone: RailTone::Normal,
        action,
        when,
    };
    let panel = RailPanel {
        id: "ship".into(),
        title: "Ship".into(),
        icon: None,
        badge: None,
        pinned: false,
        below_header: None,
        body: vec![RailComponent::Actions {
            buttons: vec![
                button(
                    RailAction::MergePullRequest { url: URL.into() },
                    vec![RailWhen::ChecksFailed {
                        url: "https://github.com/o/r/pull/2".into(),
                    }],
                ),
                button(RailAction::Copy { text: "x".into() }, Vec::new()),
            ],
        }],
    };
    let urls: Vec<_> = panel_urls(&panel).collect();
    assert_eq!(urls, [URL, "https://github.com/o/r/pull/2"]);
    assert_eq!(parts(URL), Some(("Example".into(), "Project".into(), 8)));
    assert_eq!(parts("https://example.com/o/r/pull/2"), None);
}

#[test]
fn the_first_read_matches_events_against_the_returned_head() {
    use sheprd_chat_protocol::nudge::{Kind, Target};
    let now = Instant::now();
    let mut pr = fixture().unwrap();
    pr.head_ref_oid = "a".repeat(40);
    for (target, matches) in [
        (Target::Pull(8), true),
        (Target::Pull(9), false),
        (Target::Head(pr.head_ref_oid.clone()), true),
        (Target::Head("b".repeat(40)), false),
    ] {
        let mut pulls = RailPulls::default();
        let key = key(URL);
        pulls.start(&key);
        let event = Nudge::new("example/project", Kind::Checks, target).unwrap();
        pulls.nudge(1, &event);
        pulls.finish(key.clone(), Some(&pr), now);
        assert!(!pulls.due(&key, true, now));
        assert_eq!(pulls.due(&key, true, now + nudge::FLOOR), matches);
    }
}

#[test]
fn a_nudge_reads_sooner_but_not_after_a_failure() {
    use sheprd_chat_protocol::nudge::{Kind, Target};
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let nudge =
        |number| Nudge::new("example/project", Kind::PullRequest, Target::Pull(number)).unwrap();
    pulls.finish(key(URL), Some(&fixture().unwrap()), now);
    let soon = now + nudge::FLOOR;
    pulls.nudge(1, &nudge(9));
    assert!(!pulls.due(&key(URL), true, soon));
    pulls.nudge(2, &nudge(8));
    assert!(
        !pulls.due(&key(URL), true, now),
        "a little time between two reads"
    );
    assert!(pulls.due(&key(URL), true, soon));

    // One that comes during a read asks once more.
    pulls.start(&key(URL));
    pulls.nudge(3, &nudge(8));
    pulls.finish(key(URL), Some(&fixture().unwrap()), soon);
    assert!(pulls.due(&key(URL), true, soon + nudge::FLOOR));
    pulls.start(&key(URL));
    pulls.finish(key(URL), None, soon);
    pulls.nudge(4, &nudge(8));
    assert!(!pulls.due(&key(URL), true, soon + nudge::FLOOR));
}

#[test]
fn a_merged_or_closed_pull_request_is_read_again_less_often() {
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let mut merged = fixture().unwrap();
    merged.state = State::Merged;
    pulls.finish(key(URL), Some(&merged), now);
    assert!(!pulls.due(&key(URL), true, now + EVERY));
    assert!(pulls.due(&key(URL), true, now + SETTLED));
}

#[test]
fn a_found_pull_request_the_store_dropped_is_read_again_soon() {
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let mut merged = fixture().unwrap();
    merged.state = State::Merged;
    pulls.finish(key(URL), Some(&merged), now);
    assert!(!pulls.due(&key(URL), true, now + DROPPED));
    // Signed out or evicted: back well before its settled wait, but never
    // straight away, so windows cannot evict each other in a loop.
    assert!(!pulls.due(&key(URL), false, now));
    assert!(pulls.due(&key(URL), false, now + DROPPED));
    let gone = "https://github.com/example/project/pull/9";
    pulls.finish(key(gone), None, now);
    assert!(
        !pulls.due(&key(gone), false, now),
        "never found: waits to retry"
    );
}

#[test]
fn a_pull_request_webhooks_report_on_is_read_less_often() {
    let covered = BTreeSet::from(["example/project".to_owned()]);
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let mut open = fixture().unwrap();
    open.merge_state_status = MergeState::Clean;
    pulls.finish(key(URL), Some(&open), now);
    pulls.cover(&covered);
    assert!(!pulls.due(&key(URL), true, now + EVERY));
    assert!(
        pulls.due(&key(URL), true, now + COVERED),
        "should one get lost"
    );
    // No webhook says when GitHub worked out whether it can merge.
    open.merge_state_status = MergeState::Unknown;
    pulls.finish(key(URL), Some(&open), now);
    assert!(pulls.due(&key(URL), true, now + EVERY));
    // They stopped: back to the timer.
    open.merge_state_status = MergeState::Clean;
    pulls.finish(key(URL), Some(&open), now);
    pulls.cover(&BTreeSet::new());
    assert!(pulls.due(&key(URL), true, now + EVERY));
}

#[test]
fn a_short_allowance_slows_the_timer_and_a_refusal_stops_it() {
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let mut open = fixture().unwrap();
    open.merge_state_status = MergeState::Clean;
    pulls.finish(key(URL), Some(&open), now);
    let mut pace = Pace {
        stretch: 2.,
        refused: None,
    };
    assert!(!pulls.due_at(&key(URL), true, pace, now + EVERY));
    assert!(pulls.due_at(&key(URL), true, pace, now + EVERY * 2));
    pace.refused = Some(Duration::from_secs(60));
    assert!(!pulls.due_at(&key(URL), true, pace, now + SETTLED));
    assert!(!pulls.due_at(&key("https://github.com/o/r/pull/1"), false, pace, now));
    // Another account still has its own allowance.
    assert!(pulls.due_at(&key(URL), true, Pace::default(), now + EVERY));
}

#[test]
fn a_nudge_every_window_passes_on_counts_once() {
    use sheprd_chat_protocol::nudge::{Kind, Target};
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let mut open = fixture().unwrap();
    open.merge_state_status = MergeState::Clean;
    pulls.finish(key(URL), Some(&open), now);
    let nudge = Nudge::new("example/project", Kind::PullRequest, Target::Pull(8)).unwrap();
    pulls.nudge(1, &nudge);
    pulls.start(&key(URL));
    pulls.nudge(1, &nudge);
    pulls.finish(key(URL), Some(&open), now);
    assert!(!pulls.due(&key(URL), true, now + nudge::FLOOR));
}

#[test]
fn one_accounts_in_flight_or_failed_read_does_not_hold_another() {
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let first = key(URL);
    let other = Key::new(URL, "sam");
    pulls.start(&first);
    assert!(!pulls.due(&Key::new(URL, "MONA"), false, now));
    assert!(pulls.due(&other, false, now));
    pulls.finish(first.clone(), None, now);
    assert!(pulls.due(&other, false, now));
    pulls.start(&other);
    pulls.finish(other.clone(), Some(&fixture().unwrap()), now);
    assert!(!pulls.due(&first, true, now + EVERY));
    assert!(pulls.due(&other, true, now + EVERY));
    assert!(pulls.due(&first, true, now + RETRY));
}

#[gpui::test]
fn a_late_read_cannot_publish_after_sign_out_or_token_replacement(cx: &mut gpui::TestAppContext) {
    use crate::{github::Auth, sidebar::layout_tests::fixture_window};
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| {
        view.menu.github = Auth::connected_fixture();
        let requested = view.pr_tokens().unwrap();
        assert!(view.rail_account_current(&requested));
        for auth in [Auth::no_account_fixture(), Auth::connected_fixture()] {
            let key = Key::new(URL, "fixture-user");
            view.rail_pulls.borrow_mut().start(&key);
            view.menu.github = auth;
            view.finish_rail_read(
                key.clone(),
                Ok(Some(fixture().unwrap())),
                Instant::now(),
                &requested,
            );
            assert!(view.rail_pull_request(URL).is_none());
            assert!(view.rail_pulls.borrow().due(&key, false, Instant::now()));
        }
    });
}

#[test]
fn a_refresh_in_progress_rejoins_soon_without_bypassing_account_pacing() {
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    pulls.start(&key(URL));
    pulls.complete(
        key(URL),
        Err(sheprd_github::pull_request::Error::Refreshing.into()),
        now,
    );
    assert!(!pulls.due(&key(URL), false, now));
    assert!(pulls.due(&key(URL), false, now + REJOIN));
    assert!(!pulls.due_at(
        &key(URL),
        false,
        Pace {
            refused: Some(EVERY),
            ..Pace::default()
        },
        now + REJOIN
    ));
    pulls.start(&key(URL));
    pulls.complete(
        key(URL),
        Err(sheprd_github::Error::Status(500)),
        now + REJOIN,
    );
    assert!(!pulls.due(&key(URL), false, now + EVERY));
    assert!(pulls.due(&key(URL), false, now + REJOIN + RETRY));
}
