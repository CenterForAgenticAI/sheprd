#![allow(clippy::unwrap_used)]
use super::*;

fn running(percent: u8) -> Progress {
    Progress {
        state: ProgressState::Running { percent },
        label: None,
    }
}

#[test]
fn a_report_shows_until_cleared_and_only_on_its_own_space() {
    let mut progress = SpaceProgress::default();
    let now = Instant::now();
    assert_eq!(
        progress.set("local", "w_1", Some(running(15)), now),
        Some(STALE_AFTER)
    );
    assert_eq!(progress.get("local", "w_1", now), Some(&running(15)));
    assert_eq!(progress.get("local", "w_2", now), None);
    assert_eq!(progress.get("box", "w_1", now), None);
    progress.set("local", "w_1", Some(running(40)), now);
    assert_eq!(progress.get("local", "w_1", now), Some(&running(40)));
    assert_eq!(progress.set("local", "w_1", None, now), None);
    assert_eq!(progress.get("local", "w_1", now), None);
    assert!(progress.hosts.is_empty());
}

#[test]
fn finished_work_lapses_after_a_few_seconds_and_stale_work_after_half_an_hour() {
    let mut progress = SpaceProgress::default();
    let now = Instant::now();
    let done = Progress {
        state: ProgressState::Done,
        label: Some("Release built".into()),
    };
    assert_eq!(
        progress.set("local", "w_1", Some(done.clone()), now),
        Some(DONE_FOR)
    );
    progress.set("local", "w_2", Some(running(15)), now);
    assert_eq!(
        progress.get("local", "w_1", now + DONE_FOR / 2),
        Some(&done)
    );
    assert_eq!(progress.get("local", "w_1", now + DONE_FOR), None);
    assert!(progress.get("local", "w_2", now + DONE_FOR).is_some());
    assert_eq!(progress.get("local", "w_2", now + STALE_AFTER), None);
    progress.prune(now + DONE_FOR);
    assert_eq!(progress.len(), 1);
}

#[test]
fn the_oldest_report_makes_room_once_full() {
    let mut progress = SpaceProgress::default();
    let start = Instant::now();
    for index in 0..MAX_SPACES {
        let at = start + Duration::from_millis(index as u64);
        progress.set("local", &format!("w_{index}"), Some(running(1)), at);
    }
    let later = start + Duration::from_secs(1);
    progress.set("local", "w_0", Some(running(2)), later);
    assert_eq!(progress.len(), MAX_SPACES);
    progress.set("box", "w_new", Some(running(3)), later);
    assert_eq!(progress.len(), MAX_SPACES);
    assert!(progress.get("local", "w_1", later).is_none());
    assert!(progress.get("local", "w_0", later).is_some());
    assert!(progress.get("box", "w_new", later).is_some());
}

#[test]
fn labels_are_one_bounded_line_of_safe_text() {
    assert_eq!(
        clean_label("  Running\n tests\t"),
        Some("Running tests".into())
    );
    assert_eq!(clean_label(" \n\t"), None);
    assert_eq!(clean_label("\u{1b}[31mred\u{202e}"), Some("[31mred".into()));
    let long = "x".repeat(MAX_LABEL * 2);
    assert_eq!(
        clean_label(&long).map(|label| label.chars().count()),
        Some(MAX_LABEL)
    );
}

/// However often spaces report, one timer waits, for the first report to
/// lapse, and none once nothing shows.
#[gpui::test]
fn one_timer_waits_for_the_first_report_to_lapse(cx: &mut gpui::TestAppContext) {
    let wake = |cx: &mut gpui::TestAppContext| {
        cx.update(|cx| SpaceProgress::of(cx).and_then(|all| all.wake.as_ref().map(|(at, _)| *at)))
    };
    let report = |cx: &mut gpui::TestAppContext, id: &str, progress: Option<Progress>| {
        cx.update(|cx| {
            SpaceProgress::update(cx, |all| all.set("local", id, progress, Instant::now()));
            schedule(cx);
        });
    };
    for percent in 0..50 {
        report(cx, "w_1", Some(running(percent)));
    }
    let first = wake(cx).unwrap();
    let done = Progress {
        state: ProgressState::Done,
        label: None,
    };
    report(cx, "w_2", Some(done));
    let sooner = wake(cx).unwrap();
    assert!(sooner < first, "the finished report lapses first");
    report(cx, "w_1", Some(running(60)));
    assert_eq!(wake(cx), Some(sooner), "a later lapse keeps the timer");
    report(cx, "w_2", None);
    report(cx, "w_1", None);
    assert_eq!(wake(cx), None);
}
