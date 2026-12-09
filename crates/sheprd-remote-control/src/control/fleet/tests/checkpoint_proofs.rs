//! Tests for retained checkpoint host-removal proofs, including signer
//! removal (`tombstones`) and multi-checkpoint persistence.

use super::*;

#[test]
fn removed_and_readded_host_adopts_with_proof_and_survives_disk_roundtrip() {
    let (a, b) = (computer(1), computer(2));
    let mut log_a = found(&a);
    admit(&mut log_a, &a, &b);
    let plain_id = plain_host(40).id().unwrap();
    // Stale removal from before `b`'s state (cannot be replayed later).
    let stale_remove = act(&mut log_a, &a, Body::HostRemove(plain_id));
    act(&mut log_a, &a, Body::HostAdd(plain_host(40)));
    let mut elevated = plain_host(40).record;
    elevated.rev = 5;
    elevated.route = "route-v5".into();
    act(
        &mut log_a,
        &a,
        Body::HostSeen(HostSeen {
            record: elevated,
            signature: None,
        }),
    );
    act(
        &mut log_a,
        &a,
        Body::Access(Access {
            host: plain_id,
            member: b.id(),
            allow: false,
            rev: 1,
        }),
    );
    let log_b = log_a.clone();
    assert!(!log_b.state().allowed(&plain_id, &b.id()));

    // `a` removes the plain host, re-adds it with the same SSH keys, a new
    // name, and a reset `record.rev = 1`, then checkpoints and prunes.
    act(&mut log_a, &a, Body::HostRemove(plain_id));
    let mut renamed = plain_host(40);
    renamed.name = "renamed-box".into();
    renamed.record.route = "route-readded".into();
    act(&mut log_a, &a, Body::HostAdd(renamed));
    let cp = log_a
        .checkpoint_draft(a.id(), NOW)
        .unwrap()
        .sign(&a.key)
        .unwrap();
    apply(&mut log_a, cp.clone());
    log_a.prune(&cp.id()).unwrap();

    // Disk roundtrip preserves the `proofs2` host-removal proof and rejects tampering.
    let encoded = saved::encode(&log_a).unwrap();
    let reloaded = saved::decode(&encoded, NOW).unwrap();
    assert_eq!(reloaded.root_host_removal_proofs().len(), 1);
    assert_eq!(reloaded.root_host_removal_keys().count(), 0);
    let mut tampered = encoded;
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    assert!(saved::decode(&tampered, NOW).is_err());

    let answer = sync::answer(&reloaded, &[], 0);
    let decoded = answer.checkpoint.as_ref().unwrap().decode_full().unwrap();
    assert_eq!(decoded.host_removals.len(), 1);
    assert!(decoded.host_removal_keys.is_empty());

    // Without proof, or with a stale pre-`log_b` removal proof, adoption fails.
    assert_eq!(
        log_b.clone().adopt_checkpoint_with_proofs(
            decoded.op.clone(),
            &decoded.state,
            CheckpointProofs::default(),
            NOW,
        ),
        Err(Error::Checkpoint)
    );
    assert_eq!(
        log_b.clone().adopt_checkpoint_with_proofs(
            decoded.op.clone(),
            &decoded.state,
            CheckpointProofs {
                host_removals: std::slice::from_ref(&stale_remove),
                ..CheckpointProofs::default()
            },
            NOW,
        ),
        Err(Error::Checkpoint)
    );

    // With the genuine retained host-removal proof, `log_b` adopts cleanly.
    let mut adopted = log_b;
    assert_eq!(
        adopted.adopt_checkpoint_with_proofs(
            decoded.op.clone(),
            &decoded.state,
            decoded.proofs(),
            NOW,
        ),
        Ok(true)
    );
    assert_eq!(adopted.state().hosts[&plain_id].intro.name, "renamed-box");
    assert_eq!(adopted.state().hosts[&plain_id].record.rev, 1);
    assert!(adopted.state().allowed(&plain_id, &b.id()));
    assert_eq!(adopted.root_host_removal_proofs().len(), 1);
}

#[test]
fn host_removal_proof_survives_signer_removal_and_second_checkpoint() {
    let (a, b, c) = (computer(1), computer(2), computer(3));
    let mut log_a = found(&a);
    admit(&mut log_a, &a, &c);
    let plain_id = plain_host(40).id().unwrap();
    act(&mut log_a, &a, Body::HostAdd(plain_host(40)));
    let mut elevated = plain_host(40).record;
    elevated.rev = 5;
    elevated.route = "route-v5".into();
    act(
        &mut log_a,
        &a,
        Body::HostSeen(HostSeen {
            record: elevated,
            signature: None,
        }),
    );

    // `peer_never_saw_b` forked before `b` was even admitted.
    let peer_never_saw_b = log_a.clone();

    // Admit `b`; `peer_knew_b` knows `b` as a live member.
    admit(&mut log_a, &a, &b);
    let peer_knew_b = log_a.clone();

    // `b` removes the host, `a` re-adds it with a new name & reset rev, then
    // `a` removes `b` (moving `b` to `tombstones`) and checkpoints twice.
    act(&mut log_a, &b, Body::HostRemove(plain_id));
    let mut renamed = plain_host(40);
    renamed.name = "readded-after-b".into();
    renamed.record.route = "route-after-b".into();
    act(&mut log_a, &a, Body::HostAdd(renamed));
    act(
        &mut log_a,
        &a,
        Body::Remove(Remove {
            member: b.id(),
            also_members: Vec::new(),
            also_hosts: Vec::new(),
            reason: Reason::Left,
        }),
    );
    let cp1 = log_a
        .checkpoint_draft(a.id(), NOW)
        .unwrap()
        .sign(&a.key)
        .unwrap();
    apply(&mut log_a, cp1.clone());
    log_a.prune(&cp1.id()).unwrap();
    assert!(log_a.state().tombstones.contains(&b.id()));
    assert_eq!(log_a.root_host_removal_proofs().len(), 1);
    assert_eq!(log_a.root_host_removal_keys().count(), 1);

    // Persist + reload, then take a second checkpoint and prune again; both
    // the removal proof and `b`'s tombstone key must survive.
    let encoded1 = saved::encode(&log_a).unwrap();
    let mut reloaded1 = saved::decode(&encoded1, NOW).unwrap();
    assert_eq!(reloaded1.root_host_removal_proofs().len(), 1);
    assert_eq!(reloaded1.root_host_removal_keys().count(), 1);
    let mut tampered = encoded1;
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    assert!(saved::decode(&tampered, NOW).is_err());

    act(&mut reloaded1, &a, Body::HostAdd(plain_host(41)));
    let cp2 = reloaded1
        .checkpoint_draft(a.id(), NOW)
        .unwrap()
        .sign(&a.key)
        .unwrap();
    apply(&mut reloaded1, cp2.clone());
    reloaded1.prune(&cp2.id()).unwrap();

    let encoded2 = saved::encode(&reloaded1).unwrap();
    let reloaded2 = saved::decode(&encoded2, NOW).unwrap();
    let answer = sync::answer(&reloaded2, &[], 0);
    let decoded = answer.checkpoint.as_ref().unwrap().decode_full().unwrap();
    assert_eq!(decoded.host_removals.len(), 1);
    assert_eq!(decoded.host_removal_keys.len(), 1);

    // Peer that knew `b` adopts cleanly.
    let mut adopted_knew = peer_knew_b;
    assert_eq!(
        adopted_knew.adopt_checkpoint_with_proofs(
            decoded.op.clone(),
            &decoded.state,
            decoded.proofs(),
            NOW,
        ),
        Ok(true)
    );
    assert_eq!(
        adopted_knew.state().hosts[&plain_id].intro.name,
        "readded-after-b"
    );
    assert_eq!(adopted_knew.state().hosts[&plain_id].record.rev, 1);

    // Peer that never even saw `b` admitted adopts cleanly using `host_removal_keys`
    // and retains both the proof and key for forwarding.
    let mut adopted_unseen = peer_never_saw_b;
    assert_eq!(
        adopted_unseen.adopt_checkpoint_with_proofs(
            decoded.op.clone(),
            &decoded.state,
            decoded.proofs(),
            NOW,
        ),
        Ok(true)
    );
    assert_eq!(
        adopted_unseen.state().hosts[&plain_id].intro.name,
        "readded-after-b"
    );
    assert_eq!(adopted_unseen.root_host_removal_proofs().len(), 1);
    assert_eq!(adopted_unseen.root_host_removal_keys().count(), 1);
}
