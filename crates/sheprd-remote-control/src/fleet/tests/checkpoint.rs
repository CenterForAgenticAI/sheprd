//! Automatic checkpointing, pruning, checkpoint sync between daemons, and
//! `fleet checkpoint` (online and offline).

use super::*;
use crate::control::fleet::{
    Body, HostIntro, HostKind, MAX_OPS, Method, Reason, Remove, SelfRecord, Verified,
    sync::{Apply, Frontier},
};

fn plain_host(seed: u8) -> HostIntro {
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
fn fill_log_to(node: &Node, target_ops: usize, now: u64) {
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
    assert_eq!(a.fleet.inner().log.as_ref().unwrap().counted_ops().0, MAX_OPS);

    // Admitting `b` onto a completely full 2,048-op log automatically
    // checkpoints & prunes BEFORE signing `Body::Admit`, so `Admit` lands
    // after the checkpoint root and succeeds!
    let fleet_id = a.view().fleet;
    let Answer::Bundle { bundle, signature } = b.ask(Ask::Bundle {
        fleet: fleet_id.clone(),
    }) else {
        panic!("no bundle");
    };
    assert_eq!(
        a.ask(Ask::Admit {
            bundle,
            signature,
            method: Method::Ssh,
        }),
        Answer::Done
    );
    {
        let inner = a.fleet.inner();
        let log = inner.log.as_ref().unwrap();
        assert!(log.root().is_some(), "full log should have been pruned");
        assert_eq!(log.ops().count(), 1, "new Admit op must live after checkpoint root");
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
        let cp_id = Frontier::summarize_checkpoint(answer.checkpoint.as_ref());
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
    let missing_parent = c
        .fleet
        .sign(Body::HostAdd(plain_host(88)), now)
        .unwrap();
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
                checkpoint: Some(sync::Checkpoint::encode(&cp, &state)),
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
