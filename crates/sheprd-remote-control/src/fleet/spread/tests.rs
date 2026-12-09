//! Whom a daemon syncs, around its anchor.

use super::*;

fn member(seed: u8) -> MemberId {
    MemberId([seed; 32])
}

fn record() -> Record {
    Record {
        computer: String::new(),
        identity: String::new(),
        relays: Vec::new(),
        route: String::new(),
        fleet: true,
        host: None,
        opening: true,
    }
}

/// A fleet of `count` computers, this one among them, all at `digest`.
fn fleet_of(me: MemberId, count: u8, digest: u8) -> Plan {
    Plan {
        fleet: FleetId([9; 32]),
        digest: [digest; 32],
        peers: (1..=count)
            .map(member)
            .filter(|peer| *peer != me)
            .map(|peer| (peer, record()))
            .collect(),
    }
}

fn ranked(plan: &Plan, me: MemberId) -> Vec<MemberId> {
    exchange::rank(plan.fleet, plan.peers.keys().copied().chain([me]))
}

/// Everyone synced at `digest`.
fn synced(plan: &Plan, digest: u8) -> Shared {
    Shared {
        synced: plan
            .peers
            .keys()
            .map(|peer| (*peer, [digest; 32]))
            .collect(),
        ..Shared::default()
    }
}

#[test]
fn a_member_tells_only_its_anchor_of_a_change() {
    let now = Instant::now();
    let probe = fleet_of(member(1), 20, 2);
    let order = ranked(&probe, member(1));
    // Some member that is not the anchor.
    let me = order[5];
    let plan = fleet_of(me, 20, 2);
    let shared = synced(&plan, 1);
    let (anchor, picked) = targets(me, &plan, &shared, |_| true, |_| true, false, now);
    assert_eq!(anchor, Some(order[0]));
    assert_eq!(picked, vec![order[0]]);
    // Nothing moved and no refresh due: nothing at all.
    let shared = synced(&plan, 2);
    assert!(
        targets(me, &plan, &shared, |_| true, |_| true, false, now)
            .1
            .is_empty()
    );
    // Its refresh comes round: the anchor alone.
    assert_eq!(
        targets(me, &plan, &shared, |_| true, |_| true, true, now).1,
        vec![order[0]]
    );
}

#[test]
fn the_anchor_tells_every_member_not_synced_since() {
    let now = Instant::now();
    let probe = fleet_of(member(1), 20, 2);
    let me = ranked(&probe, member(1))[0];
    let plan = fleet_of(me, 20, 2);
    let mut shared = synced(&plan, 1);
    let told = *plan.peers.keys().next().unwrap();
    shared.synced.insert(told, [2; 32]);
    let (anchor, picked) = targets(me, &plan, &shared, |_| true, |_| true, false, now);
    assert_eq!(anchor, Some(me));
    assert_eq!(picked.len(), 18);
    assert!(!picked.contains(&told) && !picked.contains(&me));
}

#[test]
fn an_anchor_that_went_hands_over_to_the_next() {
    let now = Instant::now();
    let probe = fleet_of(member(1), 20, 2);
    let order = ranked(&probe, member(1));
    let me = order[1];
    let plan = fleet_of(me, 20, 2);
    let shared = synced(&plan, 1);
    // This computer backs off from the first: it is the anchor now.
    let gone = order[0];
    let (anchor, picked) = targets(
        me,
        &plan,
        &shared,
        |peer| *peer != gone,
        |_| true,
        false,
        now,
    );
    assert_eq!(anchor, Some(me));
    assert_eq!(picked.len(), 18);
    assert!(!picked.contains(&gone));
    // Further down, the next one up is its anchor.
    let me = order[4];
    let plan = fleet_of(me, 20, 2);
    let (anchor, _) = targets(
        me,
        &plan,
        &synced(&plan, 1),
        |peer| *peer != gone,
        |_| true,
        false,
        now,
    );
    assert_eq!(anchor, Some(order[1]));
}

#[test]
fn a_member_handed_a_change_by_another_passes_it_on_for_a_while() {
    let now = Instant::now();
    let probe = fleet_of(member(1), 6, 2);
    let me = ranked(&probe, member(1))[3];
    let plan = fleet_of(me, 6, 2);
    let mut shared = synced(&plan, 1);
    shared.serving_until = Some(now + Duration::from_secs(60));
    assert_eq!(
        targets(me, &plan, &shared, |_| true, |_| true, false, now)
            .1
            .len(),
        5
    );
    shared.serving_until = Some(now - Duration::from_secs(1));
    assert_eq!(
        targets(me, &plan, &shared, |_| true, |_| true, false, now)
            .1
            .len(),
        1
    );
}

#[test]
fn a_fleet_alone_syncs_no_one() {
    let me = member(1);
    let plan = fleet_of(me, 1, 2);
    let (anchor, picked) = targets(
        me,
        &plan,
        &Shared::default(),
        |_| true,
        |_| true,
        true,
        Instant::now(),
    );
    assert_eq!(anchor, Some(me));
    assert!(picked.is_empty());
}

#[test]
fn a_slow_session_with_the_anchor_keeps_it_the_anchor() {
    let now = Instant::now();
    let probe = fleet_of(member(1), 20, 2);
    let order = ranked(&probe, member(1));
    for me in [order[0], order[1], order[5]] {
        let plan = fleet_of(me, 20, 2);
        let shared = synced(&plan, 1);
        // A session with the anchor runs: it is not dialed again, and no
        // one else takes its place.
        let busy = |peer: &MemberId| *peer != order[0];
        let (anchor, picked) = targets(me, &plan, &shared, |_| true, busy, false, now);
        assert_eq!(anchor, Some(order[0]));
        if me == order[0] {
            assert_eq!(picked.len(), 19);
        } else {
            assert!(picked.is_empty(), "{picked:?}");
        }
    }
}
