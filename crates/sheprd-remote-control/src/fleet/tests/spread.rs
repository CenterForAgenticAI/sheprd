//! The log synced between daemons inside the tunnel, around an anchor,
//! with no Sheprd running anywhere.

use super::*;

fn holds(node: &Node, member: &Node) -> bool {
    node.view()
        .members
        .iter()
        .any(|entry| entry.id == member.me())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_reaches_every_member_through_the_tunnel() {
    let (a, b, c) = three().await;
    for node in [&a, &b, &c] {
        tokio::spawn(crate::fleet::spread::run(node.fleet.clone()));
    }
    let (http, _, _) = relay().await;
    let d = Node::new(http, 4).await;
    // Admitted on b alone: a and c hear of it from the daemons.
    join(&b, &d);
    until(30, || holds(&a, &d) && holds(&c, &d)).await;
    let heads = |node: &Node| node.view().heads;
    until(30, || heads(&a) == heads(&b) && heads(&b) == heads(&c)).await;
    // Each one synced over the tunnel.
    for node in [&a, &b, &c] {
        assert!(
            !node
                .fleet
                .peers
                .tunneled(Duration::from_secs(60))
                .is_empty()
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_behind_a_pruned_log_catches_up_through_the_tunnel() {
    let (a, b, c) = three().await;
    // `a` checkpoints and prunes its log, then adds a host after it: `b`
    // and `c` hold none of what `a` kept but the checkpoint's parents.
    assert_eq!(a.ask(Ask::Checkpoint), Answer::Checkpoint { pruned: true });
    let intro = checkpoint::plain_host(77);
    let host = intro.id().unwrap().to_string();
    assert_eq!(
        a.ask(Ask::AddHost {
            intro: sync::text(&intro.to_bytes().unwrap()),
            deny: Vec::new(),
        }),
        Answer::Done
    );
    let root = |node: &Node| node.fleet.inner().log.as_ref().unwrap().root().map(Op::id);
    assert!(root(&b).is_none() && root(&c).is_none());
    for node in [&a, &b, &c] {
        tokio::spawn(crate::fleet::spread::run(node.fleet.clone()));
    }
    let has_host = |node: &Node| node.view().hosts.iter().any(|entry| entry.id == host);
    until(30, || has_host(&b) && has_host(&c)).await;
    assert_eq!(root(&b), root(&a));
    assert_eq!(root(&c), root(&a));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_log_many_frames_long_arrives_whole() {
    let (a, b, c) = three().await;
    // Hundreds of operations on `a` alone: several `Ops` frames, each
    // taken as it arrives.
    let target = 4 * crate::control::fleet::exchange::MAX_BATCH;
    checkpoint::fill_log_to(&a, target, now_ms());
    a.fleet.bump();
    for node in [&a, &b, &c] {
        tokio::spawn(crate::fleet::spread::run(node.fleet.clone()));
    }
    let heads = |node: &Node| node.view().heads;
    until(30, || heads(&b) == heads(&a) && heads(&c) == heads(&a)).await;
}
