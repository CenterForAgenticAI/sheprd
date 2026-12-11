//! Automatic checkpointing, pruning, checkpoint sync between daemons, and
//! `fleet checkpoint` (online and offline).

use super::*;
use crate::control::fleet::{
    Body, HostIntro, HostKind, MAX_OPS, Method, Reason, Remove, SelfRecord, Verified,
    sync::{Apply, Frontier},
};

pub(super) fn plain_host(seed: u8) -> HostIntro {
    let ssh_key = format!(
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI{}",
        char::from(b'A' + (seed % 26)).to_string().repeat(43)
    );
    let id = HostId::plain(&ssh_key);
    HostIntro {
        kind: HostKind::Agent,
        name: format!("plain-{seed}"),
        user: "me".into(),
        ca: None,
        record: SelfRecord {
            host: id,
            rev: 1,
            route: format!("route-{seed}"),
            relays: vec![format!("https://relay-{seed}.example.org")],
            identity: format!("id-{seed}"),
            direct: Vec::new(),
            ssh_host_keys: vec![ssh_key],
            signed_ms: now_ms(),
        },
        record_signature: None,
        verified: Verified::KnownHosts,
    }
}

/// Fills `node`'s in-memory log directly up to `target_ops` counted ops
/// (without triggering `Fleet::sign`'s auto-checkpoint) so tests can exercise
/// recovery from a legacy full log.
pub(super) fn fill_log_to(node: &Node, target_ops: usize, now: u64) {
    let mut inner = node.fleet.inner();
    let log = inner.log.as_mut().unwrap();
    let me = node.fleet.me();
    let key = node.fleet.key();
    let host_id = log
        .state()
        .hosts
        .values()
        .find(|h| h.intro.kind == HostKind::Member)
        .unwrap()
        .intro
        .id()
        .unwrap();
    let mut rev = log.state().hosts[&host_id].record.rev;
    while log.counted_ops().0 < target_ops {
        rev += 1;
        let mut record = log.state().hosts[&host_id].record.clone();
        record.rev = rev;
        record.route = format!("route-{rev}");
        let body = Body::HostSeen(crate::control::fleet::HostSeen {
            record,
            signature: None,
        });
        let op = log.draft(me, now, body).sign(key).unwrap();
        log.insert(op, now).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn full_log_auto_checkpoints_before_admit_and_joiner_syncs_from_checkpoint() {
    let (http, _, _) = relay().await;
    let (a, b) = (Node::new(http, 1).await, Node::new(http, 2).await);
    assert_eq!(a.ask(Ask::Found), Answer::Done);
    let now = now_ms();
    fill_log_to(&a, MAX_OPS, now);
    assert_eq!(
        a.fleet.inner().log.as_ref().unwrap().counted_ops().0,
        MAX_OPS
    );

    // Admitting `b` onto a completely full 2,048-op log automatically
    // checkpoints & prunes BEFORE signing `Body::Admit`, so `Admit` lands
    // after the checkpoint root and succeeds!
    let fleet_id = a.view().fleet;
    let Answer::Bundle {
        bundle, signature, ..
    } = b.ask(Ask::Bundle {
        fleet: fleet_id.clone(),
    })
    else {
        panic!("no bundle");
    };
    assert_eq!(
        a.ask(Ask::Admit {
            bundle,
            signature,
            method: Method::Ssh,
            level: crate::control::fleet::exchange::LEVEL,
        }),
        Answer::Done
    );
    {
        let inner = a.fleet.inner();
        let log = inner.log.as_ref().unwrap();
        assert!(log.root().is_some(), "full log should have been pruned");
        assert_eq!(
            log.ops().count(),
            1,
            "new Admit op must live after checkpoint root"
        );
    }

    // `b` joins by pulling from `a`'s pruned log via `Fleet::apply` (which
    // sends `checkpoint` + the post-checkpoint `Body::Admit`).
    let mut frontier = Frontier::default();
    for _ in 0..8 {
        let answer = a
            .fleet
            .apply(
                &Apply {
                    fleet: Some(fleet_id.clone()),
                    heads: frontier.heads(),
                    ..Apply::default()
                },
                now,
            )
            .unwrap();
        let cp_id = Frontier::summarize_checkpoint(answer.checkpoint.as_deref());
        let page = Frontier::summarize(&answer.ops);
        let kept = b
            .fleet
            .apply(
                &Apply {
                    fleet: Some(fleet_id.clone()),
                    heads: answer.heads.clone(),
                    ops: answer.ops,
                    checkpoint: answer.checkpoint,
                    ..Apply::default()
                },
                now,
            )
            .unwrap();
        let _ = cp_id.map(|id| frontier.advance_checkpoint(id));
        let _ = frontier.advance_summary(&page);
        frontier.merge_hex(&kept.heads);
        if !answer.more {
            break;
        }
    }
    assert_eq!(b.view().fleet, fleet_id);
    assert!(b.view().members.iter().any(|m| m.id == b.me()));
    assert_eq!(
        b.fleet.inner().log.as_ref().unwrap().root().map(Op::id),
        a.fleet.inner().log.as_ref().unwrap().root().map(Op::id)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pruned_daemon_syncs_checkpoint_to_unpruned_peer_and_converges() {
    let (a, b, _c) = idle().await;
    let now = now_ms();
    let fleet_id = a.view().fleet;

    // `a` checkpoints and adds a new host after the checkpoint.
    assert_eq!(a.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });
    let intro = plain_host(77);
    let intro_id = intro.id().unwrap().to_string();
    assert_eq!(
        a.ask(Ask::AddHost {
            intro: sync::text(&intro.to_bytes().unwrap()),
            deny: Vec::new(),
        }),
        Answer::Done
    );
    assert!(a.fleet.inner().log.as_ref().unwrap().root().is_some());
    assert!(b.fleet.inner().log.as_ref().unwrap().root().is_none());

    // `b` asks `a` with its old pre-checkpoint heads: `a` responds with its
    // checkpoint snapshot + post-checkpoint `HostAdd`.
    let b_heads: Vec<String> = b
        .fleet
        .inner()
        .log
        .as_ref()
        .unwrap()
        .heads()
        .iter()
        .map(ToString::to_string)
        .collect();
    let from_a = a
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id.clone()),
                heads: b_heads,
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert!(from_a.checkpoint.is_some());

    let applied = b
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id.clone()),
                heads: from_a.heads.clone(),
                ops: from_a.ops,
                checkpoint: from_a.checkpoint,
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert_eq!(applied.refused, 0);
    assert_eq!(
        b.fleet.inner().log.as_ref().unwrap().root().map(Op::id),
        a.fleet.inner().log.as_ref().unwrap().root().map(Op::id)
    );
    assert!(b.view().hosts.iter().any(|h| h.id == intro_id));

    // Once `b` has the checkpoint root, asking `a` again does NOT re-send
    // the checkpoint.
    let again = a
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id),
                heads: applied.heads,
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert!(again.checkpoint.is_none());
    assert!(again.ops.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn tick_proactively_checkpoints_at_threshold() {
    let (http, _, _) = relay().await;
    let a = Node::new(http, 1).await;
    assert_eq!(a.ask(Ask::Found), Answer::Done);
    let now = now_ms();
    fill_log_to(&a, crate::control::fleet::CHECKPOINT_OPS_THRESHOLD, now);
    assert!(a.fleet.inner().log.as_ref().unwrap().root().is_none());

    a.fleet.tick(now).unwrap();
    let inner = a.fleet.inner();
    let log = inner.log.as_ref().unwrap();
    assert!(log.root().is_some());
    assert_eq!(log.ops().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn suspended_signers_checkpoint_is_refused() {
    let (a, b, c) = idle().await;
    let now = now_ms();
    let fleet_id = a.view().fleet;

    // `c` removes `a` on top of an op `b` does NOT have yet, so `b` holds
    // an unconfirmed suspension against `a`.
    let missing_parent = c.fleet.sign(Body::HostAdd(plain_host(88)), now).unwrap();
    let pending_removal = c
        .fleet
        .sign(
            Body::Remove(Remove {
                member: a.fleet.me(),
                also_members: Vec::new(),
                also_hosts: Vec::new(),
                reason: Reason::Compromised,
            }),
            now,
        )
        .unwrap();
    let _ = missing_parent;
    // Deliver ONLY `pending_removal` (without its parent) to `b` so `a` is
    // suspended in `b`!
    b.fleet.receive(vec![pending_removal], now).unwrap();
    assert!(b.fleet.suspended().contains(&a.fleet.me()));

    // Now `a` checkpoints and sends its checkpoint to `b`: `b` MUST refuse it.
    assert_eq!(a.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });
    let (cp, state) = a
        .fleet
        .inner()
        .log
        .as_ref()
        .unwrap()
        .checkpoint_snapshot()
        .unwrap()
        .unwrap();
    let applied = b
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id),
                checkpoint: Some(Box::new(sync::Checkpoint::encode(&cp, &state))),
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert_eq!(applied.refused, 1);
    assert!(b.fleet.inner().log.as_ref().unwrap().root().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn run_checkpoint_works_offline_and_idempotently() {
    let (http, _, _) = relay().await;
    let a = Node::new(http, 1).await;
    assert_eq!(a.ask(Ask::Found), Answer::Done);
    let dir = a.dir.path().to_owned();

    // First call compacts and prunes `Found` into a checkpoint root.
    assert!(run_checkpoint(&dir).unwrap());
    let loaded = Fleet::load(&dir, now_ms()).unwrap();
    assert!(loaded.inner().log.as_ref().unwrap().root().is_some());
    assert_eq!(loaded.inner().log.as_ref().unwrap().ops().count(), 0);
    drop(loaded);

    // Second call with 0 ops is a no-op (`false`).
    assert!(!run_checkpoint(&dir).unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn checkpoint_replay_preserves_local_changes_and_refuses_dropping_third_party_ops() {
    let (a, b, c) = idle().await;
    let now = now_ms();
    let fleet_id = a.view().fleet;

    // Add a shared host visible to all three peers.
    let shared = plain_host(42);
    let shared_id = shared.id().unwrap();
    a.ask(Ask::AddHost {
        intro: sync::text(&shared.to_bytes().unwrap()),
        deny: Vec::new(),
    });
    for node in [&b, &c] {
        node.fleet.receive(a.ops(), now).unwrap();
    }

    // While `a` does not see `b`, `b` denies `c` on `shared`, rotates its own
    // SSH key, and adds a new host `offline_host`.
    let offline_host = plain_host(43);
    let offline_host_id = offline_host.id().unwrap();
    b.ask(Ask::Access {
        host: shared_id.to_string(),
        member: c.me(),
        allow: false,
    });
    let mut rotated = b.fleet.inner().log.as_ref().unwrap().state().members[&b.fleet.me()]
        .bundle
        .clone();
    rotated.ssh = Some(format!(
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI{}",
        "Z".repeat(43)
    ));
    let rotated_ssh = rotated.ssh.clone();
    b.fleet.sign(Body::Rotate(rotated), now).unwrap();
    b.ask(Ask::AddHost {
        intro: sync::text(&offline_host.to_bytes().unwrap()),
        deny: Vec::new(),
    });

    // `a` checkpoints without seeing `b`'s ops, and sends its checkpoint to `b`.
    assert_eq!(a.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });
    let (cp, state) = a
        .fleet
        .inner()
        .log
        .as_ref()
        .unwrap()
        .checkpoint_snapshot()
        .unwrap()
        .unwrap();
    let applied = b
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id.clone()),
                checkpoint: Some(Box::new(sync::Checkpoint::encode(&cp, &state))),
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert_eq!(applied.refused, 0);
    {
        let inner = b.fleet.inner();
        let log = inner.log.as_ref().unwrap();
        assert_eq!(log.root().map(Op::id), Some(cp.id()));
        // Every single local change of `b` survived on top of `a`'s checkpoint!
        assert!(!log.state().allowed(&shared_id, &c.fleet.me()));
        assert_eq!(log.state().members[&b.fleet.me()].bundle.ssh, rotated_ssh);
        assert!(log.state().hosts.contains_key(&offline_host_id));
    }

    // Now test a third member's unseen op: `b` denies `a` on `shared` and sends
    // that op to `c` (so `c` holds an unseen `Access` deny signed by `b`, whose
    // key `c` does not have). When `a` sends `a`'s older checkpoint to `c`,
    // `c` MUST refuse it and keep `b`'s deny intact.
    let deny_a = b
        .fleet
        .sign(
            Body::Access(crate::control::fleet::Access {
                host: shared_id,
                member: a.fleet.me(),
                allow: false,
                rev: 1,
            }),
            now,
        )
        .unwrap();
    // Deliver a fresh `Access` deny signed by `b` on `c`'s pre-checkpoint log.
    let (a2, b2, c2) = idle().await;
    let h2 = plain_host(44);
    let h2_id = h2.id().unwrap();
    a2.ask(Ask::AddHost {
        intro: sync::text(&h2.to_bytes().unwrap()),
        deny: Vec::new(),
    });
    for node in [&b2, &c2] {
        node.fleet.receive(a2.ops(), now).unwrap();
    }
    let _ = deny_a;
    let b2_deny = b2
        .fleet
        .sign(
            Body::Access(crate::control::fleet::Access {
                host: h2_id,
                member: a2.fleet.me(),
                allow: false,
                rev: 1,
            }),
            now,
        )
        .unwrap();
    c2.fleet.receive(vec![b2_deny], now).unwrap();
    assert!(
        !c2.fleet
            .inner()
            .log
            .as_ref()
            .unwrap()
            .state()
            .allowed(&h2_id, &a2.fleet.me())
    );

    assert_eq!(a2.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });
    let (cp2, state2) = a2
        .fleet
        .inner()
        .log
        .as_ref()
        .unwrap()
        .checkpoint_snapshot()
        .unwrap()
        .unwrap();
    let refused = c2
        .fleet
        .apply(
            &Apply {
                fleet: Some(a2.view().fleet),
                checkpoint: Some(Box::new(sync::Checkpoint::encode(&cp2, &state2))),
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert_eq!(refused.refused, 1);
    assert!(c2.fleet.inner().log.as_ref().unwrap().root().is_none());
    assert!(
        !c2.fleet
            .inner()
            .log
            .as_ref()
            .unwrap()
            .state()
            .allowed(&h2_id, &a2.fleet.me())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_computer_still_owed_removal_after_checkpoint_prunes_log() {
    let (a, b, c) = idle().await;
    let now = now_ms();

    // `a` removes `c` while `b` is offline, then `a` checkpoints & prunes.
    let removal = a
        .fleet
        .sign(
            Body::Remove(Remove {
                member: c.fleet.me(),
                also_members: Vec::new(),
                also_hosts: Vec::new(),
                reason: Reason::Compromised,
            }),
            now,
        )
        .unwrap();
    assert_eq!(a.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });
    assert_eq!(a.fleet.inner().log.as_ref().unwrap().ops().count(), 0);

    // Even with `log.ops()` empty, `removals::owed` STILL owes `removal` to `b`!
    let owed = removals::owed(&a.fleet);
    assert!(owed.iter().any(
        |(holder, _, ops, _)| *holder == Holder::Member(b.fleet.me())
            && ops.iter().any(|op| op.id() == removal.id())
    ));

    // Retained removal survives reloading from disk.
    let reloaded = Fleet::load(a.dir.path(), now).unwrap();
    let owed_reloaded = removals::owed(&reloaded);
    assert!(owed_reloaded.iter().any(|(holder, _, ops, _)| *holder
        == Holder::Member(b.fleet.me())
        && ops.iter().any(|op| op.id() == removal.id())));

    // Once `b` acknowledges the removal, it is garbage-collected.
    a.fleet
        .held(Holder::Member(b.fleet.me()), [removal.id()], [])
        .unwrap();
    assert!(removals::owed(&a.fleet).is_empty());
    assert!(a.fleet.inner().retained_removals.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn delayed_join_completes_after_multiple_checkpoints_prune_admit() {
    let (http, _, _) = relay().await;
    let (a, b) = (Node::new(http, 1).await, Node::new(http, 2).await);
    assert_eq!(a.ask(Ask::Found), Answer::Done);
    let now = now_ms();
    let fleet_id = a.view().fleet;

    // `a` admits `b`, then checkpoints TWICE before `b` ever receives the log,
    // pruning `Body::Admit(b)` completely out of `a.ops()`.
    let Answer::Bundle {
        bundle, signature, ..
    } = b.ask(Ask::Bundle {
        fleet: fleet_id.clone(),
    })
    else {
        panic!("no bundle");
    };
    assert_eq!(
        a.ask(Ask::Admit {
            bundle,
            signature,
            method: Method::Ssh,
            level: crate::control::fleet::exchange::LEVEL,
        }),
        Answer::Done
    );
    assert_eq!(a.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });
    a.ask(Ask::AddHost {
        intro: sync::text(&plain_host(91).to_bytes().unwrap()),
        deny: Vec::new(),
    });
    assert_eq!(a.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });
    assert_eq!(a.fleet.inner().log.as_ref().unwrap().ops().count(), 0);

    // Delayed join: `b` pulls from `a`'s pruned log and completes joining via
    // the retained `Body::Admit` proof carried on `checkpoint.admissions`.
    let from_a = a
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id.clone()),
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert!(
        from_a
            .checkpoint
            .as_ref()
            .is_some_and(|cp| !cp.admissions.is_empty())
    );
    let applied = b
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id.clone()),
                heads: from_a.heads,
                ops: from_a.ops,
                checkpoint: from_a.checkpoint,
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert_eq!(applied.refused, 0);
    assert_eq!(b.view().fleet, fleet_id);
    assert!(b.view().members.iter().any(|m| m.id == b.me()));
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_allow_does_not_override_checkpoint_deny_on_rebase() {
    let (a, b, c) = idle().await;
    let now = now_ms();
    let fleet_id = a.view().fleet;

    let shared = plain_host(95);
    let shared_id = shared.id().unwrap();
    a.ask(Ask::AddHost {
        intro: sync::text(&shared.to_bytes().unwrap()),
        deny: Vec::new(),
    });
    for node in [&b, &c] {
        node.fleet.receive(a.ops(), now).unwrap();
    }

    // While disconnected from `a`, `b` signs an `Access { allow: true }` for `c`
    // (for instance re-allowing `c` on a stale view). Concurrently, `a` revokes
    // `c`'s access (`allow: false`) and checkpoints & prunes.
    b.ask(Ask::Access {
        host: shared_id.to_string(),
        member: c.me(),
        allow: true,
    });
    a.ask(Ask::Access {
        host: shared_id.to_string(),
        member: c.me(),
        allow: false,
    });
    assert_eq!(a.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });

    let from_a = a
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id.clone()),
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    let applied = b
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id),
                heads: from_a.heads,
                ops: from_a.ops,
                checkpoint: from_a.checkpoint,
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert_eq!(applied.refused, 0);
    assert!(
        !b.fleet
            .inner()
            .log
            .as_ref()
            .unwrap()
            .state()
            .allowed(&shared_id, &c.fleet.me()),
        "concurrent allow must never restore access revoked in the adopted checkpoint"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_identical_and_ahead_checkpoints_converge_between_daemons() {
    let (a, b, _c) = idle().await;
    let now = now_ms();
    let fleet_id = a.view().fleet;

    // Both `a` and `b` independently checkpoint identical history.
    assert_eq!(a.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });
    assert_eq!(b.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });
    assert_ne!(
        a.fleet.inner().log.as_ref().unwrap().root().map(Op::id),
        b.fleet.inner().log.as_ref().unwrap().root().map(Op::id)
    );

    // Syncing both ways converges deterministically to the same checkpoint root.
    let from_a = a
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id.clone()),
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    let on_b = b
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id.clone()),
                heads: from_a.heads,
                ops: from_a.ops,
                checkpoint: from_a.checkpoint,
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert_eq!(on_b.refused, 0);
    let on_a = a
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id.clone()),
                heads: on_b.heads,
                ops: on_b.ops,
                checkpoint: on_b.checkpoint,
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert_eq!(on_a.refused, 0);
    assert_eq!(
        a.fleet.inner().log.as_ref().unwrap().root().map(Op::id),
        b.fleet.inner().log.as_ref().unwrap().root().map(Op::id)
    );

    // Now `a` advances with a new host and checkpoints again: `b` adopts `a`'s
    // newer checkpoint cleanly.
    let newer = plain_host(96);
    let newer_id = newer.id().unwrap();
    a.ask(Ask::AddHost {
        intro: sync::text(&newer.to_bytes().unwrap()),
        deny: Vec::new(),
    });
    assert_eq!(a.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });
    let from_a2 = a
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id.clone()),
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    let on_b2 = b
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id),
                heads: from_a2.heads,
                ops: from_a2.ops,
                checkpoint: from_a2.checkpoint,
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert_eq!(on_b2.refused, 0);
    assert!(
        b.fleet
            .inner()
            .log
            .as_ref()
            .unwrap()
            .state()
            .hosts
            .contains_key(&newer_id)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn checkpoint_sync_carries_retained_link_and_rotation_proofs_across_restart() {
    let (a, b, c) = idle().await;
    let now = now_ms();
    let fleet_id = a.view().fleet;
    let fleet_typed = a.fleet.inner().log.as_ref().unwrap().fleet();

    // Admit a phone on `a`, let it sign a `Body::Link`, and let `b` rotate its
    // SSH key — all without `c` seeing those operations yet.
    let phone_key = SigningKey::from_slice(&[77; 32]).unwrap();
    let phone_bundle = crate::control::fleet::Bundle {
        key: phone_key
            .verifying_key()
            .to_sec1_point(true)
            .as_bytes()
            .try_into()
            .unwrap(),
        kind: crate::control::fleet::Kind::Phone,
        name: "Phone".into(),
        dial: [0x02; 33],
        tunnel: [78; 32],
        ssh: None,
        host: None,
    };
    let phone_id = phone_bundle.id();
    let join_sig: p256::ecdsa::Signature = {
        use p256::ecdsa::signature::Signer as _;
        phone_key.sign(&phone_bundle.join_message(&fleet_typed).unwrap())
    };
    let join_sig_bytes: [u8; 64] = join_sig.to_bytes().into();
    a.fleet
        .sign(
            Body::Admit(crate::control::fleet::Admit {
                bundle: phone_bundle,
                joiner_signature: join_sig_bytes,
                method: Method::Ssh,
            }),
            now,
        )
        .unwrap();
    let a_host_id = a.fleet.inner().log.as_ref().unwrap().state().members[&a.fleet.me()]
        .bundle
        .host
        .as_ref()
        .unwrap()
        .id()
        .unwrap();
    let device_key: Vec<u8> = SigningKey::from_slice(&[79; 32])
        .unwrap()
        .verifying_key()
        .to_sec1_point(false)
        .as_bytes()
        .to_vec();
    let link_op = a
        .fleet
        .inner()
        .log
        .as_ref()
        .unwrap()
        .draft(
            phone_id,
            now,
            Body::Link(crate::control::fleet::Link {
                host: a_host_id,
                device_key: device_key.clone(),
            }),
        )
        .sign(&phone_key)
        .unwrap();
    assert_eq!(a.fleet.receive(vec![link_op], now).unwrap(), 0);

    let mut rotated_b = b.fleet.inner().log.as_ref().unwrap().state().members[&b.fleet.me()]
        .bundle
        .clone();
    rotated_b.ssh = Some(format!(
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI{}",
        "R".repeat(43)
    ));
    let expected_ssh = rotated_b.ssh.clone();
    let rot_op = b.fleet.sign(Body::Rotate(rotated_b), now).unwrap();
    assert_eq!(a.fleet.receive(vec![rot_op], now).unwrap(), 0);

    // `a` checkpoints & prunes, then reloads from disk to verify retained
    // link and rotation proofs survive persistence.
    assert_eq!(a.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });
    let reloaded_a = Fleet::load(a.dir.path(), now).unwrap();

    // `c` (which never saw the link or rotation) syncs from `reloaded_a` and
    // verifies both proofs while adopting the checkpoint.
    let from_a = reloaded_a
        .apply(
            &Apply {
                fleet: Some(fleet_id.clone()),
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    let cp = from_a.checkpoint.as_ref().unwrap();
    assert!(!cp.links.is_empty());
    assert!(!cp.rotations.is_empty());
    let on_c = c
        .fleet
        .apply(
            &Apply {
                fleet: Some(fleet_id),
                heads: from_a.heads,
                ops: from_a.ops,
                checkpoint: from_a.checkpoint,
                ..Apply::default()
            },
            now,
        )
        .unwrap();
    assert_eq!(on_c.refused, 0);
    let c_inner = c.fleet.inner();
    let c_state = c_inner.log.as_ref().unwrap().state();
    assert_eq!(c_state.links.get(&(phone_id, a_host_id)), Some(&device_key));
    assert_eq!(c_state.members[&b.fleet.me()].bundle.ssh, expected_ssh);
}
