use super::*;
use crate::{Host, Message, SNAPSHOT_SPACING, Usage};
use std::{collections::HashSet, time::Instant};

fn poll(usage: &mut Usage, now: Instant) -> bool {
    let config = UsageConfig {
        show: true,
        ..UsageConfig::default()
    };
    // In the background: a boundary read must not wait for focus.
    usage.poll(None, &config, &HashSet::new(), 0, false, now)
}

#[test]
fn answers_are_kept_for_the_ledger_until_taken() {
    let now = Instant::now();
    let claude = provider("claude");
    let mut usage = Usage::default();
    begin(&mut usage, &Host::Local, now);
    usage.apply(
        Message::Reading(Host::Local, claude, Ok(report(claude, 20.))),
        now,
    );
    usage.apply(
        Message::Reading(Host::Local, claude, Err(Error::RateLimited)),
        now,
    );
    let fresh = usage.take_fresh();
    assert_eq!(fresh.len(), 1, "only answers are kept, not failures");
    assert_eq!(fresh[0].host, Host::Local);
    assert_eq!(fresh[0].report, report(claude, 20.));
    assert!(usage.take_fresh().is_empty());

    for _ in 0..super::super::FRESH_LIMIT + 5 {
        usage.apply(
            Message::Reading(Host::Local, claude, Ok(report(claude, 1.))),
            now,
        );
    }
    assert_eq!(usage.take_fresh().len(), super::super::FRESH_LIMIT);

    begin(&mut usage, &Host::Demo, now);
    usage.apply(
        Message::Reading(Host::Demo, claude, Ok(report(claude, 1.))),
        now,
    );
    assert!(usage.take_fresh().is_empty(), "demo numbers are made up");
}

#[test]
fn a_boundary_read_waits_for_the_spacing_then_runs_in_the_background() {
    let now = Instant::now();
    let mut usage = Usage::default();
    begin(&mut usage, &Host::Demo, now);
    usage.apply(Message::Done(Host::Demo, Ok(())), now);
    usage.host = None;

    usage.snapshot(Host::Demo, now + Duration::from_secs(1));
    assert!(!poll(&mut usage, now + Duration::from_secs(2)));
    assert!(
        !usage.busy_host(&Host::Demo),
        "too soon after the last read"
    );

    let due = now + SNAPSHOT_SPACING;
    assert!(poll(&mut usage, due));
    assert!(usage.busy_host(&Host::Demo), "read while inactive");
    assert!(usage.snapshot.is_none());
}

#[test]
fn a_rate_limited_host_skips_the_boundary_read() {
    let now = Instant::now();
    let claude = provider("claude");
    let mut usage = Usage::default();
    begin(&mut usage, &Host::Demo, now);
    usage.apply(
        Message::Reading(Host::Demo, claude, Err(Error::RateLimited)),
        now,
    );
    usage.apply(Message::Done(Host::Demo, Ok(())), now);
    usage.host = None;

    usage.snapshot(Host::Demo, now);
    let later = now + SNAPSHOT_SPACING;
    assert!(!poll(&mut usage, later));
    assert!(!usage.busy_host(&Host::Demo));
    assert!(usage.snapshot.is_none(), "dropped, not retried at once");
}

#[test]
fn the_earliest_boundary_read_wins_and_hiding_usage_drops_it() {
    let now = Instant::now();
    let mut usage = Usage::default();
    usage.snapshot(Host::Local, now + Duration::from_secs(60));
    usage.snapshot(Host::Local, now);
    assert_eq!(usage.snapshot, Some((Host::Local, now)));
    usage.poll(
        None,
        &UsageConfig {
            show: false,
            ..UsageConfig::default()
        },
        &HashSet::new(),
        0,
        false,
        now,
    );
    assert!(usage.snapshot.is_none());
}
