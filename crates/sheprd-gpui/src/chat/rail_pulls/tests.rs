use super::*;
use crate::pull_request::fixture;
use sheprd_chat_protocol::{RailButton, RailTone, RailWhen};

const URL: &str = "https://github.com/Example/Project/pull/8";

#[test]
fn a_shown_pull_request_is_read_again_only_after_a_while() {
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    assert!(pulls.due(URL, true, now));
    pulls.start(URL);
    assert!(!pulls.due(URL, true, now), "one read at a time");
    pulls.finish(URL, Some(&fixture().unwrap()), now);
    assert!(
        !pulls.due("https://github.com/example/project/pull/8", true, now),
        "kept by address, whatever its case"
    );
    assert!(!pulls.due(URL, true, now + Duration::from_secs(30)));
    assert!(pulls.due(URL, true, now + EVERY));

    // A failed read waits to retry, even when the store lost the answer,
    // as does one never found.
    pulls.finish(URL, None, now);
    assert!(!pulls.due(URL, false, now + EVERY));
    assert!(pulls.due(URL, false, now + RETRY));
    let gone = "https://github.com/example/project/pull/9";
    pulls.finish(gone, None, now);
    assert!(!pulls.due(gone, true, now + EVERY));
    assert!(pulls.due(gone, true, now + RETRY));
}

#[test]
fn reads_in_flight_and_kept_pull_requests_are_bounded() {
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let url = |number: usize| format!("https://github.com/o/r/pull/{number}");
    for number in 1..=MAX_IN_FLIGHT {
        pulls.start(&url(number));
    }
    assert!(!pulls.due(&url(99), true, now));
    let mut pulls = RailPulls::default();
    for number in 1..=(MAX_KEPT + 5) {
        pulls.finish(&url(number), None, now + Duration::from_secs(number as u64));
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
fn a_nudge_reads_sooner_but_not_after_a_failure() {
    use sheprd_chat_protocol::nudge::{Kind, Target};
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let nudge =
        |number| Nudge::new("example/project", Kind::PullRequest, Target::Pull(number)).unwrap();
    pulls.finish(URL, Some(&fixture().unwrap()), now);
    let soon = now + nudge::FLOOR;
    pulls.nudge(1, &nudge(9));
    assert!(!pulls.due(URL, true, soon));
    pulls.nudge(2, &nudge(8));
    assert!(
        !pulls.due(URL, true, now),
        "a little time between two reads"
    );
    assert!(pulls.due(URL, true, soon));

    // One that comes during a read asks once more.
    pulls.start(URL);
    pulls.nudge(3, &nudge(8));
    pulls.finish(URL, Some(&fixture().unwrap()), soon);
    assert!(pulls.due(URL, true, soon + nudge::FLOOR));
    pulls.start(URL);
    pulls.finish(URL, None, soon);
    pulls.nudge(4, &nudge(8));
    assert!(!pulls.due(URL, true, soon + nudge::FLOOR));
}

#[test]
fn a_merged_or_closed_pull_request_is_read_again_less_often() {
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let mut merged = fixture().unwrap();
    merged.state = State::Merged;
    pulls.finish(URL, Some(&merged), now);
    assert!(!pulls.due(URL, true, now + EVERY));
    assert!(pulls.due(URL, true, now + SETTLED));
}

#[test]
fn a_found_pull_request_the_store_dropped_is_read_again_soon() {
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let mut merged = fixture().unwrap();
    merged.state = State::Merged;
    pulls.finish(URL, Some(&merged), now);
    assert!(!pulls.due(URL, true, now + DROPPED));
    // Signed out or evicted: back well before its settled wait, but never
    // straight away, so windows cannot evict each other in a loop.
    assert!(!pulls.due(URL, false, now));
    assert!(pulls.due(URL, false, now + DROPPED));
    let gone = "https://github.com/example/project/pull/9";
    pulls.finish(gone, None, now);
    assert!(!pulls.due(gone, false, now), "never found: waits to retry");
}

#[test]
fn a_pull_request_webhooks_report_on_is_read_less_often() {
    let covered = BTreeSet::from(["example/project".to_owned()]);
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let mut open = fixture().unwrap();
    open.merge_state_status = MergeState::Clean;
    pulls.finish(URL, Some(&open), now);
    pulls.cover(&covered);
    assert!(!pulls.due(URL, true, now + EVERY));
    assert!(pulls.due(URL, true, now + COVERED), "should one get lost");
    // No webhook says when GitHub worked out whether it can merge.
    open.merge_state_status = MergeState::Unknown;
    pulls.finish(URL, Some(&open), now);
    assert!(pulls.due(URL, true, now + EVERY));
    // They stopped: back to the timer.
    open.merge_state_status = MergeState::Clean;
    pulls.finish(URL, Some(&open), now);
    pulls.cover(&BTreeSet::new());
    assert!(pulls.due(URL, true, now + EVERY));
}

#[test]
fn a_short_allowance_slows_the_timer_and_a_refusal_stops_it() {
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let mut open = fixture().unwrap();
    open.merge_state_status = MergeState::Clean;
    pulls.finish(URL, Some(&open), now);
    let mut pace = Pace {
        stretch: 2.,
        refused: None,
    };
    assert!(!pulls.due_at(URL, true, pace, now + EVERY));
    assert!(pulls.due_at(URL, true, pace, now + EVERY * 2));
    pace.refused = Some(Duration::from_secs(60));
    assert!(!pulls.due_at(URL, true, pace, now + SETTLED));
    assert!(!pulls.due_at("https://github.com/o/r/pull/1", false, pace, now));
    // Another account still has its own allowance.
    assert!(pulls.due_at(URL, true, Pace::default(), now + EVERY));
}

#[test]
fn a_nudge_every_window_passes_on_counts_once() {
    use sheprd_chat_protocol::nudge::{Kind, Target};
    let mut pulls = RailPulls::default();
    let now = Instant::now();
    let mut open = fixture().unwrap();
    open.merge_state_status = MergeState::Clean;
    pulls.finish(URL, Some(&open), now);
    let nudge = Nudge::new("example/project", Kind::PullRequest, Target::Pull(8)).unwrap();
    pulls.nudge(1, &nudge);
    pulls.start(URL);
    pulls.nudge(1, &nudge);
    pulls.finish(URL, Some(&open), now);
    assert!(!pulls.due(URL, true, now + nudge::FLOOR));
}
