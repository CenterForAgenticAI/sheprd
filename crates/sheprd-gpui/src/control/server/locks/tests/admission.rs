use crate::control::{
    protocol::{
        ErrorCode, Response,
        locks::{CLAIM_PROGRESS_SECONDS, LockProvenance, Reply},
    },
    server::locks::{
        LiveOwners, PendingClaim, WaitingClaim,
        engine::{ClaimOutcome, LockTable},
        tests::{claim_req, meta, owner, path},
    },
};
use std::time::{Duration, Instant};

fn pending(received: Instant, wait_seconds: u64) -> PendingClaim {
    PendingClaim {
        endpoint: "local".into(),
        owner: owner("B"),
        provenance: LockProvenance::Manual,
        reason: None,
        received,
        wait_seconds,
    }
}

#[test]
fn resolution_rechecks_the_pane_against_the_connected_daemon() {
    let now = Instant::now();
    let mut live = LiveOwners::default();
    live.connected_daemons.insert("/tmp/herdr.sock".into());
    live.owners.insert(owner("B"), meta("B", "working"));
    let mut table = LockTable::default();
    let claim = pending(now, 5);
    live.owners.remove(&claim.owner);
    let mut waiting = None;
    let resolved = || vec![path("/repo")];
    assert!(matches!(
        claim.admit(&mut table, &live, resolved(), now, &mut waiting),
        Some(Response::Error {
            code: ErrorCode::NotFound,
            ..
        })
    ));
    assert!(waiting.is_none() && table.locks.is_empty() && table.drain_events().is_empty());

    // An unavailable snapshot cannot prove the pane closed.
    live.connected_daemons.clear();
    assert!(matches!(
        claim.admit(&mut table, &live, resolved(), now, &mut waiting),
        Some(Response::Lock {
            reply: Reply::Claimed { .. }
        })
    ));
}

#[test]
fn delayed_admission_rejects_expired_waits_but_preserves_explicit_no_wait() {
    let start = Instant::now();
    let mut table = LockTable::default();
    let mut admit = |seconds| {
        pending(start, seconds).admit(
            &mut table,
            &LiveOwners::default(),
            vec![path("/repo")],
            start + Duration::from_secs(2),
            &mut None,
        )
    };
    assert!(matches!(
        admit(1),
        Some(Response::Error {
            code: ErrorCode::Busy,
            ..
        })
    ));
    assert!(matches!(
        admit(0),
        Some(Response::Lock {
            reply: Reply::Claimed { waited: false, .. }
        })
    ));
    assert_eq!(table.drain_events().len(), 1);
}

fn park(table: &mut LockTable, now: Instant, seconds: u64) -> WaitingClaim {
    let mut waiting = None;
    let result = pending(now, seconds).admit(
        table,
        &LiveOwners::default(),
        vec![path("/repo")],
        now,
        &mut waiting,
    );
    assert!(result.is_none());
    waiting.unwrap()
}

fn held_checkout(now: Instant) -> LockTable {
    let mut table = LockTable::default();
    assert!(matches!(
        table.try_claim(
            claim_req("A", &["/repo/a"], LockProvenance::Manual, None),
            now,
        ),
        ClaimOutcome::Granted(_)
    ));
    table
}

fn younger_claim(table: &mut LockTable, now: Instant) -> ClaimOutcome {
    table.try_claim(
        claim_req("C", &["/repo/c"], LockProvenance::Manual, None),
        now,
    )
}

#[test]
fn progress_reply_keeps_the_fifo_barrier_until_the_claim_rejoins() {
    let start = Instant::now();
    let mut table = held_checkout(start);
    let mut claim = park(&mut table, start, CLAIM_PROGRESS_SECONDS);
    let sequence = table.waiters[0].sequence;
    let deadline = claim.deadline;
    assert!(matches!(
        claim.poll(&mut table, deadline),
        Some(Response::Error {
            code: ErrorCode::Busy,
            ..
        })
    ));
    drop(claim);
    let now = deadline + Duration::from_millis(1);
    assert!(
        matches!(younger_claim(&mut table, now), ClaimOutcome::Conflict { queued_behind, .. }
        if queued_behind[0].pane_id.as_deref() == Some("B"))
    );
    let mut retry = park(&mut table, now, CLAIM_PROGRESS_SECONDS);
    assert_eq!(table.waiters.len(), 1);
    assert_eq!(table.waiters[0].sequence, sequence);
    table
        .release(Some("local"), &owner("A"), &[], true, false, now)
        .unwrap();
    assert!(matches!(
        retry.poll(&mut table, now),
        Some(Response::Lock {
            reply: Reply::Claimed { waited: true, .. }
        })
    ));
    assert!(table.waiters.is_empty());
}

#[test]
fn progress_grace_expires_and_wakes_younger_waiters() {
    let start = Instant::now();
    let mut table = held_checkout(start);
    let mut claim = park(&mut table, start, CLAIM_PROGRESS_SECONDS);
    let deadline = claim.deadline;
    assert!(claim.poll(&mut table, deadline).is_some());
    drop(claim);
    let guard = table
        .register_waiter(
            "local",
            owner("C"),
            meta("C", "working"),
            vec![path("/repo/c")],
            deadline,
        )
        .unwrap();
    let mut younger = WaitingClaim {
        guard,
        revision: table.revision,
        deadline: deadline + Duration::from_secs(5),
        provenance: LockProvenance::Manual,
        reason: None,
        progress_chunk: true,
    };
    assert!(younger.poll(&mut table, deadline).is_none());
    let expired = deadline + Duration::from_secs(2);
    table.prune_expired(expired);
    assert!(matches!(
        younger.poll(&mut table, expired),
        Some(Response::Lock { .. })
    ));
}

#[test]
fn cancellation_and_short_final_waits_leave_no_fifo_barrier() {
    let now = Instant::now();
    for seconds in [CLAIM_PROGRESS_SECONDS, 1] {
        let mut table = held_checkout(now);
        let mut claim = park(&mut table, now, seconds);
        let end = if seconds == 1 {
            assert!(claim.poll(&mut table, claim.deadline).is_some());
            claim.deadline
        } else {
            now
        };
        drop(claim);
        assert!(matches!(
            younger_claim(&mut table, end),
            ClaimOutcome::Granted(_)
        ));
    }
}
