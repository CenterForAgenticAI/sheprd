//! Regression tests for syncing >[`sync::MAX_ANSWER_BYTES`] fleet logs whose
//! heads have diverged.

use super::*;

/// Builds a fleet log shared by `a` and `b` whose encoded operations exceed
/// `sync::MAX_ANSWER_BYTES`, so an export from operation 0 must paginate.
fn large_shared_log() -> (Device, Device, Log) {
    let (a, b) = (computer(1), computer(2));
    let mut log = found(&a);
    admit(&mut log, &a, &b);
    act(&mut log, &a, Body::HostAdd(plain_host(40)));
    let mut total_bytes: usize = log.ops().map(|op| op.encode().len()).sum();
    let mut rev = 2u64;
    while total_bytes <= sync::MAX_ANSWER_BYTES + 64 * 1024 {
        let mut record = plain_host(40).record;
        record.relays = (0..4)
            .map(|index| format!("https://relay-{index}-{rev}.example.invalid"))
            .collect();
        record.rev = rev;
        let op = act(
            &mut log,
            &a,
            Body::HostSeen(HostSeen {
                record,
                signature: None,
            }),
        );
        total_bytes += op.encode().len();
        rev += 1;
    }
    let full = sync::answer(&log, &[], 0);
    assert!(
        full.more,
        "fixture log must exceed MAX_ANSWER_BYTES to exercise pagination"
    );
    (a, b, log)
}

#[test]
fn divergent_large_logs_converge_in_one_round_with_locators() {
    let (a, b, shared) = large_shared_log();
    let mut log_a = copy(&shared);
    let mut log_b = copy(&shared);

    let op_a = act(&mut log_a, &a, Body::HostAdd(plain_host(61)));
    let op_b = act(&mut log_b, &b, Body::HostAdd(plain_host(62)));

    // Bare heads alone miss the common ancestor and restart at op 0 with
    // `more: true`, returning only early ops `log_a` already holds.
    let bare = sync::answer(&log_b, log_a.heads(), 0);
    assert!(bare.more);
    assert!(
        !sync::decode_ops(&bare.ops)
            .unwrap()
            .iter()
            .any(|op| op.id() == op_b.id()),
        "bare-heads page 1 should not yet reach op_b"
    );

    // Sending `sync_locators` hits the recent common ancestor in one round
    // trip and transfers only the divergent operation.
    let locators = log_a.sync_locators(sync::MAX_LOCATORS);
    assert!(locators.len() <= sync::MAX_LOCATORS);
    let answered = sync::answer(&log_b, &locators, 0);
    assert!(!answered.more);
    let decoded = sync::decode_ops(&answered.ops).unwrap();
    assert_eq!(decoded.len(), 1);
    assert_eq!(decoded[0].id(), op_b.id());

    for op in decoded {
        apply(&mut log_a, op);
    }
    // After applying `op_b`, `log_a` knows `log_b`'s head so the push side
    // also sends only `op_a` in one round trip.
    let push = sync::answer(&log_a, log_b.heads(), 0);
    assert!(!push.more);
    let pushed = sync::decode_ops(&push.ops).unwrap();
    assert_eq!(pushed.len(), 1);
    assert_eq!(pushed[0].id(), op_a.id());
    for op in pushed {
        apply(&mut log_b, op);
    }
    assert_eq!(log_a.heads(), log_b.heads());
    assert_eq!(log_a.state(), log_b.state());
}

#[test]
fn page_frontier_converges_divergent_large_logs_without_locators() {
    let (a, b, shared) = large_shared_log();
    let mut log_a = copy(&shared);
    let mut log_b = copy(&shared);

    let _op_a = act(&mut log_a, &a, Body::HostAdd(plain_host(71)));
    let op_b = act(&mut log_b, &b, Body::HostAdd(plain_host(72)));

    // Simulate a peer that emits no `locators` and receives no `locators`:
    // PageFrontier alone must advance past already-known early pages until
    // `op_b` arrives and `more` becomes false.
    let mut frontier = sync::PageFrontier::default();
    let mut rounds = 0;
    loop {
        rounds += 1;
        assert!(rounds <= 16, "sync livelocked across {rounds} rounds");
        let a_heads: Vec<String> = log_a.heads().iter().map(ToString::to_string).collect();
        let req_heads: Vec<OpId> = frontier
            .heads(&a_heads, &[])
            .iter()
            .map(|hex| OpId::from_hex(hex).unwrap())
            .collect();
        let page = sync::answer(&log_b, &req_heads, 0);
        frontier.record_encoded(&page.ops);
        for op in sync::decode_ops(&page.ops).unwrap() {
            let _ = log_a.insert(op, NOW);
        }
        if !page.more {
            break;
        }
    }
    assert!(rounds > 1, "expected multi-page sync without locators");
    assert!(
        log_a.get(&op_b.id()).is_some(),
        "log_a should have received op_b after paging"
    );
}

#[test]
fn sync_locators_respects_limit_and_includes_heads_and_root() {
    let (a, _b, log) = large_shared_log();
    let _ = a;
    assert!(log.sync_locators(0).is_empty());

    let locators = log.sync_locators(sync::MAX_LOCATORS);
    assert!(locators.len() <= sync::MAX_LOCATORS);
    for (index, head) in log.heads().iter().enumerate() {
        assert_eq!(locators[index], *head);
    }
    let unique: std::collections::HashSet<OpId> = locators.iter().copied().collect();
    assert_eq!(unique.len(), locators.len(), "locators must be unique");

    let oldest = log
        .ops()
        .find(|op| matches!(op.body(), Body::Found(_)))
        .unwrap()
        .id();
    assert!(
        locators.contains(&oldest),
        "locators should reach the oldest operation"
    );
}
