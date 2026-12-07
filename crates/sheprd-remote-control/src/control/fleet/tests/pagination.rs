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
fn wide_histories_fit_in_frontier_while_excess_heads_are_bounded() {
    let a = computer(1);
    let log = found(&a);
    let base_head = log.heads()[0];
    let (intro_a, ca_a) = ca_host(1, HostKind::Member);
    let host_a = intro_a.id().unwrap();

    // More than web/phone MAX_HEADS (64) independent forked heads must still
    // fit in the desktop frontier and Apply::heads() without truncation.
    let wide_count = sync::MAX_HEADS + 20;
    let mut independent = Vec::new();
    for rev in 2..=(wide_count as u64 + 1) {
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
    assert_eq!(frontier.heads().len(), wide_count + 1);
    assert!(
        sync::Apply {
            heads: frontier.heads(),
            ..sync::Apply::default()
        }
        .heads()
        .is_ok()
    );

    let too_many_heads = vec!["00".repeat(32); sync::MAX_APPLY_HEADS + 1];
    let too_many = sync::Apply {
        heads: too_many_heads.clone(),
        ..sync::Apply::default()
    };
    assert_eq!(too_many.heads(), Err(Error::Bounds));
    assert_eq!(
        sync::bound_heads(&too_many_heads).len(),
        sync::MAX_APPLY_HEADS
    );
}

#[test]
fn full_log_capacity_refusals_are_distinguished_from_forgeries_so_removals_still_arrive() {
    let a = computer(1);
    let b = computer(2);
    let c = computer(3);
    let (intro_a, _) = ca_host(1, HostKind::Member);
    let host_a = intro_a.id().unwrap();

    let mut log_a = found(&a);
    admit(&mut log_a, &a, &b);
    admit(&mut log_a, &a, &c);
    let shared_head = log_a.heads()[0];

    // Fill log_a to MAX_OPS - 2 so a chained batch overflows `over_caps` AND
    // orphans verified descendants in the same batch.
    let mut parent = shared_head;
    let mut seq = log_a.state().members[&a.id()].seq;
    let needed = MAX_OPS - 2 - log_a.ops().count();
    let mut batch = Vec::with_capacity(MAX_PENDING);
    for step in 0..needed {
        seq += 1;
        let op = sign_on(
            &log_a,
            &a,
            &[parent],
            seq,
            Body::Access(Access {
                host: host_a,
                member: b.id(),
                allow: step % 2 == 0,
                rev: (step + 1) as u64,
            }),
        );
        parent = op.id();
        batch.push(op);
        if batch.len() == MAX_PENDING || step + 1 == needed {
            for (id, res) in log_a.insert_all(std::mem::take(&mut batch), NOW) {
                assert_eq!(res, Ok(Inserted::Applied), "{id:?}");
            }
        }
    }
    assert_eq!(log_a.ops().count(), MAX_OPS - 2);

    // A 6-op chain from `a` overflows the remaining 2 slots: every refused op
    // (whether directly rejected by `over_caps` or orphaned by it) is a
    // verified capacity refusal (`full == refused`).
    let mut chain_batch = Vec::with_capacity(6);
    let mut chain_parent = parent;
    for step in 0..6 {
        seq += 1;
        let op = sign_on(
            &log_a,
            &a,
            &[chain_parent],
            seq,
            Body::Access(Access {
                host: host_a,
                member: b.id(),
                allow: step % 2 == 0,
                rev: (needed + step + 1) as u64,
            }),
        );
        chain_parent = op.id();
        chain_batch.push(op);
    }
    let (chain_results, chain_full) = log_a.insert_all_checked(chain_batch, NOW);
    let chain_refused = chain_results.iter().filter(|(_, r)| r.is_err()).count();
    assert!(chain_refused >= 4, "expected overflow refusals");
    assert_eq!(chain_full, chain_refused);
    assert_eq!(
        sync::answer(&log_a, &[], chain_refused)
            .with_full(chain_full)
            .unverified_refused(),
        0
    );

    // Top off any remaining slots so log_a is exactly at MAX_OPS.
    let mut top_parent = log_a.heads()[0];
    let mut top_rev = log_a
        .state()
        .access
        .values()
        .map(|reg| reg.rev)
        .max()
        .unwrap_or(0);
    while log_a.ops().count() < MAX_OPS {
        seq += 1;
        top_rev += 1;
        let op = sign_on(
            &log_a,
            &a,
            &[top_parent],
            seq,
            Body::Access(Access {
                host: host_a,
                member: b.id(),
                allow: true,
                rev: top_rev,
            }),
        );
        top_parent = op.id();
        assert_eq!(log_a.insert_all(vec![op], NOW)[0].1, Ok(Inserted::Applied));
    }
    assert_eq!(log_a.ops().count(), MAX_OPS);

    // b signs a valid ordinary op on shared_head (which hits Error::Full on
    // full log_a) and an independent removal of c (which has reserved capacity).
    let overflow_op = sign_on(
        &log_a,
        &b,
        &[shared_head],
        1,
        Body::Access(Access {
            host: host_a,
            member: c.id(),
            allow: false,
            rev: 1,
        }),
    );

    // Applying the validly signed ordinary op on full log_a reports refused==1,
    // full==1 -> unverified_refused==0, so pagination advances past it.
    let (results, full) = log_a.insert_all_checked(vec![overflow_op.clone()], NOW);
    let refused = results.iter().filter(|(_, r)| r.is_err()).count();
    assert_eq!(refused, 1);
    assert_eq!(full, 1);
    let applied = sync::answer(&log_a, &[], refused).with_full(full);
    assert_eq!(applied.unverified_refused(), 0);

    // A forged operation reports refused==1, full==0 -> unverified_refused==1.
    let mut forged_bytes = overflow_op.encode();
    let last = forged_bytes.len() - 1;
    forged_bytes[last] ^= 0xff;
    let forged = Op::decode(&forged_bytes).unwrap();
    let (forged_results, forged_full) = log_a.insert_all_checked(vec![forged], NOW);
    let forged_refused = forged_results.iter().filter(|(_, r)| r.is_err()).count();
    assert_eq!(forged_refused, 1);
    assert_eq!(forged_full, 0);
    let forged_applied = sync::answer(&log_a, &[], forged_refused).with_full(forged_full);
    assert_eq!(forged_applied.unverified_refused(), 1);

    // Because pagination advances past the verified capacity refusal, the
    // removal on a later page still arrives and removes c.
    let removal_op = sign_on(&log_a, &b, &[shared_head], 2, remove_body(&c));
    let (rem_results, rem_full) = log_a.insert_all_checked(vec![removal_op], NOW);
    assert_eq!(rem_results.len(), 1);
    assert_eq!(rem_results[0].1, Ok(Inserted::Applied));
    assert_eq!(rem_full, 0);
    assert!(!log_a.state().members.contains_key(&c.id()));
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
