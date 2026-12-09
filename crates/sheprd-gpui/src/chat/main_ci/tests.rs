#![allow(clippy::unwrap_used)]

use super::{FAILED, LIMIT, MainCi, RUNNING, SETTLED};
use sheprd_github::pull_request::{Outcome, branch_fixture};
use std::time::{Duration, Instant};

fn read(ci: &mut MainCi, cwd: &str, outcome: Outcome, now: Instant) {
    assert!(ci.start(cwd, now));
    let checks = branch_fixture("main", &[("build", outcome)]);
    assert!(ci.finish(cwd, Ok(Some(checks)), now));
}

#[test]
fn running_checks_are_read_sooner_than_settled_ones() {
    let now = Instant::now();
    let mut ci = MainCi::default();
    read(&mut ci, "/running", Outcome::Pending, now);
    read(&mut ci, "/green", Outcome::Passed, now);
    let soon = now + RUNNING;
    assert!(ci.start("/running", soon));
    assert!(!ci.start("/green", soon));
    assert!(ci.start("/green", now + SETTLED));
}

#[test]
fn one_read_at_a_time_and_failures_keep_the_last_answer() {
    let now = Instant::now();
    let mut ci = MainCi::default();
    read(&mut ci, "/repo", Outcome::Failed, now);
    let later = now + SETTLED;
    assert!(ci.start("/repo", later));
    assert!(!ci.start("/repo", later), "already in flight");
    let error = sheprd_github::Error::PullRequest(sheprd_github::pull_request::Error::Timeout);
    assert!(!ci.finish("/repo", Err(error), later));
    assert_eq!(
        ci.get("/repo").and_then(|checks| checks.outcome()),
        Some(Outcome::Failed)
    );
    assert!(!ci.start("/repo", later + SETTLED));
    assert!(ci.start("/repo", later + FAILED));
}

#[test]
fn another_branch_shows_nothing() {
    let now = Instant::now();
    let mut ci = MainCi::default();
    read(&mut ci, "/repo", Outcome::Passed, now);
    assert!(ci.start("/repo", now + SETTLED));
    assert!(ci.finish("/repo", Ok(None), now + SETTLED));
    assert!(ci.get("/repo").is_none());
}

#[test]
fn remembers_a_bounded_number_of_checkouts() {
    let now = Instant::now();
    let mut ci = MainCi::default();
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
