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
    // Each one synced over the tunnel. A sync counts once the other side says
    // what it holds, which comes after the logs are alike.
    let tunneled = |node: &Node| {
        !node
            .fleet
            .peers
            .tunneled(Duration::from_secs(60))
            .is_empty()
    };
    until(30, || [&a, &b, &c].into_iter().all(tunneled)).await;
}

fn online(node: &Node) -> usize {
    node.view().online.len()
}

#[tokio::test(flavor = "multi_thread")]
async fn members_follow_their_anchor_and_see_who_is_online() {
    let (a, b, c) = three().await;
    for node in [&a, &b, &c] {
        tokio::spawn(crate::fleet::spread::run(node.fleet.clone()));
    }
    // Every member sees all three online: its own session and the
    // anchor's roster.
    until(30, || [&a, &b, &c].iter().all(|node| online(node) == 3)).await;
    let (http, _, _) = relay().await;
    let d = Node::new(http, 4).await;
    join(&c, &d);
    until(15, || holds(&a, &d) && holds(&b, &d)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_next_ranked_takes_over_when_the_anchor_is_away() {
    let (http, _, _) = relay().await;
    let mut nodes = vec![
        Node::new(http, 1).await,
        Node::new(http, 2).await,
        Node::new(http, 3).await,
    ];
    assert_eq!(nodes[0].ask(Ask::Found), Answer::Done);
    join(&nodes[0], &nodes[1]);
    join(&nodes[0], &nodes[2]);
    for at in 1..3 {
        let ops = nodes[0].ops();
        nodes[at].fleet.receive(ops, now_ms()).unwrap();
    }
    let fleet = nodes[0].fleet.inner().log.as_ref().unwrap().fleet();
    let ranked =
        crate::control::fleet::exchange::rank(fleet, nodes.iter().map(|node| node.fleet.me()));
    // The anchor is away: never listening anywhere. The other two start.
    nodes.retain(|node| node.fleet.me() != ranked[0]);
    for node in &mut nodes {
        node.start().await;
        tokio::spawn(crate::fleet::spread::run(node.fleet.clone()));
    }
    let (first, second) = (&nodes[0], &nodes[1]);
    // They find each other: the second ranked is the anchor of both.
    until(45, || online(first) == 2 && online(second) == 2).await;
    let d = Node::new(http, 4).await;
    join(first, &d);
    until(15, || holds(second, &d)).await;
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

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_member_loses_a_session_it_keeps_open() {
    let (a, _b, c) = idle().await;
    // c follows a and never closes its end, as a removed computer that
    // wants later changes would.
    let (mut near, mut far) = tokio::io::duplex(1 << 20);
    let serving = a.fleet.clone();
    let member = c.fleet.me();
    let session = tokio::spawn(async move {
        crate::fleet::spread::follow(serving, member, &mut near).await;
    });
    let reading = tokio::spawn(async move {
        let mut sink = Vec::new();
        let _ = tokio::io::AsyncReadExt::read_to_end(&mut far, &mut sink).await;
    });
    // The session opened and is serving c.
    until(10, || a.fleet.peers.online(a.fleet.me()).contains(&member)).await;
    assert!(!session.is_finished());
    a.ask(Ask::Remove {
        member: c.me(),
        also_members: Vec::new(),
        also_hosts: Vec::new(),
        reason: crate::control::fleet::Reason::Compromised,
    });
    // The removal ends it: a sends c nothing more.
    tokio::time::timeout(Duration::from_secs(10), session)
        .await
        .expect("the session ends at the removal")
        .unwrap();
    reading.await.unwrap();
}
