//! Pacing syncs across a large fleet (`fleet::pace`).

use super::*;
use crate::fleet::pace::{
    Candidate, Due, MAX_RUNNING, PUSH_FANOUT, RETRY_FIRST, RETRY_LAST, backoff, pick,
};

fn candidate(item: usize, due: Due, ago: Option<u64>, spreads: bool) -> Candidate<usize> {
    let now = Instant::now() + Duration::from_secs(7200);
    Candidate {
        item,
        due,
        last: ago.map(|ago| now - Duration::from_secs(ago)),
        spreads,
    }
}

#[test]
fn twenty_computers_moving_sync_a_few_at_a_time() {
    let candidates = (0..19)
        .map(|index| candidate(index, Due::Change, Some(60), true))
        .collect();
    let mut pushed = 0;
    let picked = pick(candidates, 0, &mut pushed);
    assert_eq!(picked.len(), PUSH_FANOUT.min(MAX_RUNNING));
    assert_eq!(pushed, PUSH_FANOUT);
}

#[test]
fn a_change_is_pushed_to_few_computers_but_every_host() {
    let candidates = (0..10)
        .map(|index| candidate(index, Due::Change, Some(60), index < 8))
        .collect();
    let mut pushed = PUSH_FANOUT;
    // Fleet computers already told; the two hosts that pass nothing on
    // still get the change.
    assert_eq!(pick(candidates, 0, &mut pushed), vec![8, 9]);
}

#[test]
fn running_syncs_take_slots_and_changes_go_first() {
    let candidates = vec![
        candidate(0, Due::Refresh, Some(900), false),
        candidate(1, Due::Change, Some(30), false),
        candidate(2, Due::Change, None, true),
        candidate(3, Due::Refresh, Some(2000), false),
    ];
    let mut pushed = 0;
    let picked = pick(candidates, MAX_RUNNING - 2, &mut pushed);
    // A machine never asked is no push: it does not use up the fan-out.
    assert_eq!(picked, vec![2, 1]);
    assert_eq!(pushed, 0);
    let mut pushed = 0;
    assert!(
        pick(
            vec![candidate(0, Due::Change, None, false)],
            MAX_RUNNING,
            &mut pushed
        )
        .is_empty()
    );
}

#[test]
fn failures_back_off_to_an_hour() {
    let first = backoff("ssh:laptop", 1);
    assert!(first >= RETRY_FIRST * 3 / 4 && first < RETRY_FIRST * 5 / 4);
    let third = backoff("ssh:laptop", 3);
    assert!(third >= RETRY_FIRST * 3 && third < RETRY_FIRST * 5);
    for failures in [8, 20, u32::MAX] {
        assert!(backoff("ssh:laptop", failures) < RETRY_LAST * 5 / 4);
        assert!(backoff("ssh:laptop", failures) >= RETRY_LAST * 3 / 4);
    }
}

#[test]
fn an_unreachable_machine_waits_longer_after_each_failure() {
    let mine = vec!["h1".to_owned()];
    let (mut offline, now) = link(Standing::Member, Duration::from_secs(5), &["h1"]);
    offline.running = true;
    for _ in 0..4 {
        offline.fail();
    }
    assert_eq!(offline.standing, Standing::Failed);
    assert!(!offline.running);
    // Four failures: four minutes or so, never the first retry's half minute.
    offline.last = Some(now - RETRY_FIRST * 2);
    assert_eq!(offline.due("ssh:laptop", &mine, now), None);
    offline.last = Some(now - RETRY_FIRST * 10);
    assert_eq!(offline.due("ssh:laptop", &mine, now), Some(Due::Refresh));
    // Any answer starts the backoff over.
    offline.settle(Standing::Member, Vec::new(), mine.clone(), None);
    offline.fail();
    offline.last = Some(now - RETRY_FIRST * 5 / 4);
    assert_eq!(offline.due("ssh:laptop", &mine, now), Some(Due::Refresh));
}

#[test]
fn a_computer_missed_by_the_spread_syncs_at_its_refresh() {
    let mine = vec!["h2".to_owned()];
    let (moved, now) = link(Standing::Member, Duration::from_secs(5), &["h1"]);
    assert_eq!(moved.due("ssh:studio", &mine, now), Some(Due::Change));
    let (moved, now) = link(
        Standing::Member,
        crate::fleet::pace::REFRESH * 5 / 4,
        &["h1"],
    );
    assert_eq!(moved.due("ssh:studio", &mine, now), Some(Due::Refresh));
}

#[test]
fn a_member_the_daemon_syncs_is_left_to_it_for_an_hour() {
    let (mut member, now) = link(Standing::Member, Duration::from_secs(60), &["h1"]);
    member.host = Some("host-a".into());
    let tunneled: BTreeSet<&str> = ["host-a"].into();
    assert!(member.left_to_daemon(&tunneled, now));
    assert!(!member.left_to_daemon(&BTreeSet::new(), now));
    member.last = Some(now - OUTSIDE);
    assert!(!member.left_to_daemon(&tunneled, now));
    let (mut agent, now) = link(Standing::Agent, Duration::from_secs(60), &["h1"]);
    agent.host = Some("host-a".into());
    assert!(!agent.left_to_daemon(&tunneled, now));
}
