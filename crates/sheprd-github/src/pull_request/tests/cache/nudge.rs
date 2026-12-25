//! Nudges bring a lookup forward, never past a failure's or a pause's wait.
use super::*;
use crate::pull_request::PullRequest;
use crate::pull_request::store::NUDGE_FLOOR;

const ALL: fn(&Input, Option<&PullRequest>) -> bool = |_, _| true;

/// Whether a poll at `now` asks about `name`.
fn asked(peer: &mut Peer, name: &str, now: Instant) -> bool {
    peer.cache.schedule([input(name)], now);
    peer.cache.poll(now);
    let store = peer.cache.store.borrow();
    store
        .asking
        .iter()
        .any(|(_, asking)| *asking == input(name))
}

#[test]
fn a_nudge_asks_at_once_even_from_an_idle_window_but_not_twice() {
    let mut peer = Peer::new();
    let start = Instant::now();
    peer.cache.seed(input("quiet"), fixture().unwrap(), start);
    peer.cache.idle = true;
    let now = start + NUDGE_FLOOR;
    assert!(!asked(&mut peer, "quiet", now));
    // One about something else.
    peer.cache
        .nudge(1, |_, pr| pr.is_some_and(|pr| pr.number != 8), now);
    assert!(!asked(&mut peer, "quiet", now));
    peer.cache
        .nudge(2, |_, pr| pr.is_some_and(|pr| pr.number == 8), now);
    assert!(asked(&mut peer, "quiet", now));
    peer.complete(now, Ok(Some(fixture().unwrap())), None);
    // Another window passes the same one on.
    let later = now + NUDGE_FLOOR;
    peer.cache.nudge(2, ALL, later);
    assert!(!asked(&mut peer, "quiet", later));
}

#[test]
fn nudges_leave_a_little_time_between_two_reads() {
    let mut peer = Peer::new();
    let now = Instant::now();
    peer.cache.seed(input("busy"), fixture().unwrap(), now);
    peer.cache.nudge(1, ALL, now);
    assert!(!asked(&mut peer, "busy", now));
    assert!(asked(&mut peer, "busy", now + NUDGE_FLOOR));
}

#[test]
fn one_that_comes_during_a_read_asks_once_more() {
    let mut peer = Peer::new();
    let start = Instant::now();
    peer.cache.seed(input("busy"), fixture().unwrap(), start);
    let now = start + NUDGE_FLOOR;
    peer.cache.nudge(1, ALL, now);
    assert!(asked(&mut peer, "busy", now));
    peer.cache.nudge(2, ALL, now);
    peer.complete(now, Ok(Some(fixture().unwrap())), None);
    assert!(!asked(&mut peer, "busy", now));
    let now = now + NUDGE_FLOOR;
    assert!(asked(&mut peer, "busy", now));
    peer.complete(now, Ok(Some(fixture().unwrap())), None);
    assert!(!asked(&mut peer, "busy", now + NUDGE_FLOOR));
}

#[test]
fn a_nudge_waits_out_a_rate_limit_and_a_failure() {
    let mut peer = Peer::new();
    let start = Instant::now();
    peer.cache.seed(input("quiet"), fixture().unwrap(), start);
    let now = start + NUDGE_FLOOR;
    peer.cache
        .seed_rate_limit("fixture", now + Duration::from_secs(600));
    peer.cache.nudge(1, ALL, now);
    assert!(!asked(&mut peer, "quiet", now));
    let now = now + Duration::from_secs(600);
    assert!(asked(&mut peer, "quiet", now));
    peer.complete(now, Err(Error::Status(502)), None);
    peer.cache.nudge(2, ALL, now + NUDGE_FLOOR);
    assert!(!asked(&mut peer, "quiet", now + NUDGE_FLOOR));
}
