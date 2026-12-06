//! Paginated sync between diverged logs whose shared prefix exceeds
//! [`sync::MAX_ANSWER_BYTES`]: advancing the DAG frontier avoids repeating
//! the first page forever.

use super::*;

fn pad_host_seen(log: &mut Log, by: &Device, host: HostId, ca_key: &SigningKey, rev: u64) {
    let mut rec = record(host, 1, rev);
    // Pad relay URLs so ~80 ops exceed MAX_ANSWER_BYTES (256 KiB).
    rec.relays = (0..10)
        .map(|slot| format!("https://r{slot}-{}.example.org", "a".repeat(220)))
        .collect();
    let signature = raw_signature(ca_key, &rec.message().unwrap());
    act(
        log,
        by,
        Body::HostSeen(HostSeen {
            record: rec,
            signature: Some(signature),
        }),
    );
}

#[test]
fn diverged_logs_past_one_answer_page_converge_with_frontier() {
    let a = computer(1);
    let b = computer(2);
    let (intro_a, ca_a) = ca_host(1, HostKind::Member);
    let (intro_b, ca_b) = ca_host(2, HostKind::Member);
    let host_a = intro_a.id().unwrap();
    let host_b = intro_b.id().unwrap();

    let mut log_a = found(&a);
    admit(&mut log_a, &a, &b);

    // Build a shared prefix exceeding MAX_ANSWER_BYTES (256 KiB).
    let mut rev = 2;
    while log_a.ops().map(|op| op.encode().len()).sum::<usize>()
        <= sync::MAX_ANSWER_BYTES + 64 * 1024
    {
        pad_host_seen(&mut log_a, &a, host_a, &ca_a, rev);
        rev += 1;
    }

    // Both peers hold the >256 KiB shared prefix, then diverge independently.
    let mut log_b = copy(&log_a);
    for step in 0..5 {
        pad_host_seen(&mut log_a, &a, host_a, &ca_a, rev + step);
        pad_host_seen(&mut log_b, &b, host_b, &ca_b, rev + 100 + step);
    }

    // Without Frontier, asking log_b with log_a's unknown head repeats the
    // first page (all already known to log_a) and never reaches log_b's new ops.
    let first = sync::answer(&log_b, log_a.heads(), 0);
    assert!(first.more);
    assert_eq!(
        log_a
            .insert_all(sync::decode_ops(&first.ops).unwrap(), NOW)
            .iter()
            .filter(|(_, res)| matches!(res, Ok(Inserted::Applied)))
            .count(),
        0,
        "first page should contain only already-known shared prefix ops"
    );

    // With Frontier, log_a pulls every page of log_b in bounded rounds.
    let initial_heads: Vec<String> = log_a.heads().iter().map(ToString::to_string).collect();
    let mut frontier = sync::Frontier::from_hex(&initial_heads);
    let mut rounds = 0;
    loop {
        rounds += 1;
        assert!(rounds <= 8, "pagination should converge in a few rounds");
        let heads: Vec<OpId> = frontier
            .heads()
            .iter()
            .map(|head| OpId::from_hex(head).unwrap())
            .collect();
        let page = sync::answer(&log_b, &heads, 0);
        let progressed = frontier.advance(&page.ops);
        let decoded = sync::decode_ops(&page.ops).unwrap();
        for (id, res) in log_a.insert_all(decoded, NOW) {
            assert!(res.is_ok(), "{id:?}: {res:?}");
        }
        let ours: Vec<String> = log_a.heads().iter().map(ToString::to_string).collect();
        frontier.merge_hex(&ours);
        if !page.more || !progressed {
            break;
        }
    }

    // Every op from log_b is now in log_a.
    for op in log_b.ops() {
        assert!(
            log_a.get(&op.id()).is_some(),
            "missing op {:?} after paginated pull",
            op.id()
        );
    }
}

#[test]
fn frontier_detects_stalled_or_repeated_pages() {
    let a = computer(1);
    let log = found(&a);
    let page = sync::answer(&log, &[], 0);
    let mut frontier = sync::Frontier::default();
    assert!(frontier.advance(&page.ops));
    // Re-sending the exact same page makes no progress.
    assert!(!frontier.advance(&page.ops));
    // An empty page makes no progress.
    assert!(!frontier.advance(&[]));
}
