use super::*;
use sheprd_usage::model::{Account, Section, WEEK};

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

fn claude(windows: Vec<Window>) -> Report {
    Report::new(
        registry::find("claude").unwrap(),
        Account::default(),
        windows,
    )
}

/// A weekly window half over with `used` percent used.
fn weekly(now: SystemTime, used: f64) -> Window {
    Window::new(Kind::Weekly, used, Some(now + WEEK / 2), Some(WEEK))
}

#[test]
fn a_slow_week_leaves_spare_room() {
    let now = at(10_000_000);
    // 30% used half way: on pace for 60%, 40% spare.
    let report = claude(vec![weekly(now, 30.)]);
    let (ok, lines) = judge(&report, UsageWindow::Weekly, 20, None, now);
    assert!(ok, "{lines:?}");
    assert!(lines[0].contains("on pace for 60%"), "{lines:?}");
    assert!(lines[0].contains("40% spare"), "{lines:?}");
    let (ok, _) = judge(&report, UsageWindow::Weekly, 50, None, now);
    assert!(!ok);
}

#[test]
fn a_fast_week_has_no_spare_room() {
    let now = at(10_000_000);
    // 60% used half way: on pace to run out.
    let report = claude(vec![weekly(now, 60.)]);
    let (ok, lines) = judge(&report, UsageWindow::All, 0, None, now);
    assert!(!ok);
    assert!(lines[0].contains("0% spare"), "{lines:?}");
}

#[test]
fn every_window_must_pass_unless_one_is_named() {
    let now = at(10_000_000);
    let session = Window::new(
        Kind::Session,
        90.,
        Some(now + Duration::from_secs(3_600)),
        Some(Duration::from_secs(5 * 3_600)),
    );
    let report = claude(vec![session, weekly(now, 10.)]);
    assert!(!judge(&report, UsageWindow::All, 10, None, now).0);
    assert!(judge(&report, UsageWindow::Weekly, 10, None, now).0);
    assert!(!judge(&report, UsageWindow::Session, 10, None, now).0);
}

#[test]
fn max_used_caps_what_is_already_spent() {
    let now = at(10_000_000);
    let report = claude(vec![weekly(now, 45.)]);
    assert!(judge(&report, UsageWindow::Weekly, 0, Some(50), now).0);
    let (ok, lines) = judge(&report, UsageWindow::Weekly, 0, Some(40), now);
    assert!(!ok);
    assert!(lines[0].contains("over 40% used"), "{lines:?}");
}

#[test]
fn a_fresh_window_is_judged_by_what_it_used() {
    let now = at(10_000_000);
    let fresh = Window::new(Kind::Weekly, 3., Some(now + WEEK), Some(WEEK));
    let report = claude(vec![fresh]);
    let (ok, lines) = judge(&report, UsageWindow::Weekly, 90, None, now);
    assert!(ok, "{lines:?}");
    assert!(lines[0].contains("too early"), "{lines:?}");
}

#[test]
fn no_current_window_fails() {
    let now = at(10_000_000);
    // Only a window whose reset has passed: it says nothing of the new one.
    let stale = Window::new(
        Kind::Weekly,
        1.,
        Some(now - Duration::from_secs(1)),
        Some(WEEK),
    );
    let (ok, lines) = judge(&claude(vec![stale]), UsageWindow::All, 0, None, now);
    assert!(!ok);
    assert_eq!(lines, ["Claude reports no current limit"]);
    let (ok, lines) = judge(
        &claude(vec![weekly(now, 1.)]),
        UsageWindow::Monthly,
        0,
        None,
        now,
    );
    assert!(!ok);
    assert_eq!(lines, ["Claude reports no monthly limit"]);
}

#[test]
fn a_window_without_timing_fails() {
    let now = at(10_000_000);
    let untimed = Window::new(Kind::Weekly, 10., None, None);
    let (ok, lines) = judge(&claude(vec![untimed]), UsageWindow::Weekly, 0, None, now);
    assert!(!ok);
    assert!(lines[0].contains("pace unknown"), "{lines:?}");
}

#[test]
fn further_limits_count_too() {
    let now = at(10_000_000);
    let report = claude(vec![weekly(now, 10.)]).with_sections([Section::Limit(weekly(now, 70.))]);
    let (ok, lines) = judge(&report, UsageWindow::All, 10, None, now);
    assert!(!ok, "{lines:?}");
    assert_eq!(lines.len(), 2);
}
