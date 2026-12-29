#![allow(clippy::unwrap_used)]

use crate::chat::main_ci::{
    COVERED_RUNNING, COVERED_SETTLED, FAILED, LIMIT, MainCi, Pace, RUNNING, Reads, SETTLED, summary,
};
use sheprd_github::pull_request::{Outcome, branch_fixture};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

fn read(ci: &mut Reads, cwd: &str, outcome: Outcome, now: Instant) {
    assert!(ci.start(cwd, Pace::default(), now));
    let checks = branch_fixture("main", &[("build", outcome)]);
    assert!(ci.finish(cwd, Ok(Some(checks)), None, now));
}

#[test]
fn running_checks_are_read_sooner_than_settled_ones() {
    let now = Instant::now();
    let mut ci = Reads::default();
    read(&mut ci, "/running", Outcome::Pending, now);
    read(&mut ci, "/green", Outcome::Passed, now);
    let soon = now + RUNNING;
    assert!(ci.start("/running", Pace::default(), soon));
    assert!(!ci.start("/green", Pace::default(), soon));
    assert!(ci.start("/green", Pace::default(), now + SETTLED));
}

#[test]
fn one_read_at_a_time_and_failures_keep_the_last_answer() {
    let now = Instant::now();
    let mut ci = Reads::default();
    read(&mut ci, "/repo", Outcome::Failed, now);
    let later = now + SETTLED;
    assert!(ci.start("/repo", Pace::default(), later));
    assert!(
        !ci.start("/repo", Pace::default(), later),
        "already in flight"
    );
    let error = sheprd_github::Error::PullRequest(sheprd_github::pull_request::Error::Timeout);
    assert!(!ci.finish("/repo", Err(error), None, later));
    assert_eq!(
        ci.get("/repo").and_then(|checks| checks.outcome()),
        Some(Outcome::Failed)
    );
    assert!(!ci.start("/repo", Pace::default(), later + SETTLED));
    assert!(ci.start("/repo", Pace::default(), later + FAILED));
}

#[test]
fn another_branch_shows_nothing() {
    let now = Instant::now();
    let mut ci = Reads::default();
    read(&mut ci, "/repo", Outcome::Passed, now);
    assert!(ci.start("/repo", Pace::default(), now + SETTLED));
    assert!(ci.finish("/repo", Ok(None), None, now + SETTLED));
    assert!(ci.get("/repo").is_none());
}

#[test]
fn remembers_a_bounded_number_of_checkouts() {
    let now = Instant::now();
    let mut ci = Reads::default();
    for index in 0..=LIMIT {
        read(
            &mut ci,
            &format!("/repo{index}"),
            Outcome::Passed,
            now + Duration::from_secs(index as u64),
        );
    }
    assert_eq!(ci.entries.len(), LIMIT);
    assert!(ci.get("/repo0").is_none());
    assert!(ci.get(&format!("/repo{LIMIT}")).is_some());
}

#[test]
fn a_failure_beside_a_running_check_is_read_soon() {
    let now = Instant::now();
    let mut ci = Reads::default();
    assert!(ci.start("/repo", Pace::default(), now));
    let checks = branch_fixture(
        "main",
        &[("lint", Outcome::Failed), ("test", Outcome::Pending)],
    );
    assert!(ci.finish("/repo", Ok(Some(checks)), None, now));
    assert!(ci.start("/repo", Pace::default(), now + RUNNING));
}

#[test]
fn github_s_cooldown_outlasts_the_retry_delay() {
    let now = Instant::now();
    let mut ci = Reads::default();
    assert!(ci.start("/repo", Pace::default(), now));
    let error = sheprd_github::Error::PullRequest(sheprd_github::pull_request::Error::Timeout);
    let wait = Duration::from_secs(600);
    assert!(!ci.finish("/repo", Err(error), Some(wait), now));
    assert!(!ci.start("/repo", Pace::default(), now + FAILED));
    assert!(ci.start("/repo", Pace::default(), now + wait));
}

#[test]
fn counts_show_only_when_they_explain_the_verdict() {
    let checks = branch_fixture(
        "main",
        &[("build", Outcome::Passed), ("lint", Outcome::Failed)],
    );
    let plain = |text: String| text.replace(['\u{2068}', '\u{2069}'], "");
    assert_eq!(plain(summary(&checks)), "1 failed");
    let all = branch_fixture("main", &[("build", Outcome::Passed)]);
    assert_eq!(plain(summary(&all)), "1/1 passed");
}

#[test]
fn details_no_longer_wanting_ci_stops_its_reads() {
    let ci = MainCi::default();
    assert!(ci.want(Some("/repo")).is_none());
    assert_eq!(ci.wanted.borrow().as_deref(), Some("/repo"));
    ci.want(None);
    assert!(ci.wanted.borrow().is_none());
}

#[test]
fn a_check_during_the_first_read_matches_the_returned_commit() {
    use sheprd_chat_protocol::nudge::{FLOOR, Kind, Nudge, Target};
    let now = Instant::now();
    let mut ci = Reads::default();
    assert!(ci.start("/repo", Pace::default(), now));
    let mut checks = branch_fixture("main", &[("build", Outcome::Pending)]);
    checks.runs_url = "https://github.com/org/app/actions".into();
    checks.oid = "a".repeat(40);
    let event = Nudge::new("org/app", Kind::Checks, Target::Head(checks.oid.clone())).unwrap();
    ci.nudge(1, &event);
    ci.finish("/repo", Ok(Some(checks)), None, now);
    assert!(!ci.due("/repo", now));
    assert!(ci.due("/repo", now + FLOOR));
}

#[test]
fn a_nudge_about_the_branch_reads_sooner_but_not_after_a_failure() {
    use sheprd_chat_protocol::nudge::{FLOOR, Kind, Nudge, Target};
    let now = Instant::now();
    let mut ci = Reads::default();
    read(&mut ci, "/repo", Outcome::Passed, now);
    let (repo, oid) = {
        let checks = ci.get("/repo").unwrap();
        let path = checks.runs_url.strip_prefix("https://github.com/").unwrap();
        let (repo, _) = path.split_once("/actions").unwrap();
        (repo.to_owned(), checks.oid.clone())
    };
    let push = |repo: &str, branch: &str| {
        Nudge::new(repo, Kind::Base, Target::Branch(branch.to_owned())).unwrap()
    };
    let soon = now + FLOOR;
    ci.nudge(1, &push(&repo, "other"));
    ci.nudge(2, &push("someone/else", "main"));
    assert!(!ci.due("/repo", soon));
    ci.nudge(3, &push(&repo, "main"));
    assert!(!ci.due("/repo", now));
    read(&mut ci, "/repo", Outcome::Passed, soon);
    let later = soon + FLOOR;
    assert!(!ci.due("/repo", later));
    if let Some(check) = Nudge::new(&repo, Kind::Checks, Target::Head(oid)) {
        ci.nudge(4, &check);
        assert!(ci.due("/repo", later));
    }
    ci.nudge(5, &push(&repo, "main"));
    assert!(ci.start("/repo", Pace::default(), later));
    let error = sheprd_github::Error::PullRequest(sheprd_github::pull_request::Error::Timeout);
    ci.finish("/repo", Err(error), None, later);
    ci.nudge(6, &push(&repo, "main"));
    assert!(!ci.due("/repo", later + FLOOR));
}

#[test]
fn a_branch_webhooks_report_on_is_read_less_often() {
    let now = Instant::now();
    let mut ci = Reads::default();
    read(&mut ci, "/green", Outcome::Passed, now);
    read(&mut ci, "/running", Outcome::Pending, now);
    let url = &ci.get("/green").unwrap().runs_url;
    let path = url.strip_prefix("https://github.com/").unwrap();
    let repo = path.split_once("/actions").unwrap().0.to_ascii_lowercase();
    ci.cover(&BTreeSet::from([repo]));
    assert!(!ci.due("/running", now + RUNNING));
    assert!(ci.due("/running", now + COVERED_RUNNING));
    assert!(!ci.due("/green", now + SETTLED));
    assert!(ci.due("/green", now + COVERED_SETTLED));
    ci.cover(&BTreeSet::new());
    assert!(ci.due("/running", now + RUNNING));
}

#[test]
fn every_window_draws_what_one_of_them_read() {
    let shared = crate::shared_reads::Shared::default();
    let mut windows = [MainCi::new(shared.clone()), MainCi::new(shared.clone())];
    read(
        &mut shared.borrow_mut(),
        "/repo",
        Outcome::Passed,
        Instant::now(),
    );
    for window in &mut windows {
        assert!(window.changed());
        assert!(!window.changed());
        assert!(window.get("/repo").is_some());
    }
}

#[test]
fn a_refused_account_does_not_start_or_reserve_a_read() {
    let now = Instant::now();
    let reads = std::cell::RefCell::new(Reads::default());
    let refused = Pace {
        refused: Some(FAILED),
        ..Pace::default()
    };
    assert!(!reads.borrow_mut().start("/repo", refused, now));
    assert!(reads.borrow_mut().start("/repo", Pace::default(), now));
}
