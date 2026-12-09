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
