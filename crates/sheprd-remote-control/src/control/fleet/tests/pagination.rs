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

#[test]
fn frontier_caps_heads_and_apply_rejects_excess_heads() {
    let a = computer(1);
    let log = found(&a);
    let base_head = log.heads()[0];
    let (intro_a, ca_a) = ca_host(1, HostKind::Member);
    let host_a = intro_a.id().unwrap();

    // Build more than MAX_HEADS independent operations (all sharing the same parent)
    // so none supersedes another in the DAG frontier.
    let mut independent = Vec::new();
    for rev in 2..=(sync::MAX_HEADS as u64 + 20) {
        let rec = record(host_a, 1, rev);
        let signature = raw_signature(&ca_a, &rec.message().unwrap());
        let op = sign_on(
            &log,
            &a,
            &[base_head],
            rev,
            Body::HostSeen(HostSeen {
                record: rec,
                signature: Some(signature),
            }),
        );
        independent.push(sync::encode_ops([&op]).pop().unwrap());
    }

    let mut frontier = sync::Frontier::from_hex(&["ff".repeat(32)]);
    assert!(frontier.advance(&independent));
    assert_eq!(frontier.heads().len(), sync::MAX_HEADS);

    let too_many = sync::Apply {
        heads: vec!["00".repeat(32); sync::MAX_HEADS + 1],
        ..sync::Apply::default()
    };
    assert_eq!(too_many.heads(), Err(Error::Bounds));
}

#[test]
fn push_frontier_heads_prevent_peer_from_echoing_pushed_page_back() {
    let a = computer(1);
    let b = computer(2);
    let (intro_a, ca_a) = ca_host(1, HostKind::Member);
    let host_a = intro_a.id().unwrap();

    let mut log_a = found(&a);
    admit(&mut log_a, &a, &b);
    let mut log_b = copy(&log_a);

    // log_a signs several new ops that log_b does not have yet.
    for rev in 2..=6 {
        pad_host_seen(&mut log_a, &a, host_a, &ca_a, rev);
    }

    let peer_prior_heads: Vec<String> = log_b.heads().iter().map(ToString::to_string).collect();
    let page = sync::answer(&log_a, log_b.heads(), 0);
    assert!(!page.ops.is_empty());

    let mut push_frontier = sync::Frontier::from_hex(&peer_prior_heads);
    assert!(push_frontier.advance(&page.ops));

    // Peer applies the pushed page, then answers with push_frontier.heads().
    for (id, res) in log_b.insert_all(sync::decode_ops(&page.ops).unwrap(), NOW) {
        assert!(res.is_ok(), "{id:?}: {res:?}");
    }
    let cover: Vec<OpId> = push_frontier
        .heads()
        .iter()
        .map(|head| OpId::from_hex(head).unwrap())
        .collect();
    let reply = sync::answer(&log_b, &cover, 0);
    assert!(
        reply.ops.is_empty(),
        "peer must not echo pushed ops back when send.heads covers the pushed page"
    );
}
