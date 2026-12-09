//! A host shared with members left out lands whole or not at all.

use super::*;
use crate::control::fleet::{HostKind, Log};

/// Replaces `node`'s log with a valid checkpoint whose `access_rev` is
/// `u64::MAX`, so `Body::HostAdd` still succeeds while any subsequent
/// `Body::Access` exclusion fails with `Error::Rev`.
fn exhaust_access_rev(node: &Node) {
    let mut inner = node.fleet.inner();
    let log = inner.log.as_ref().unwrap();
    let mut state = log.state().clone();
    state.access_rev = u64::MAX;
    let state_bytes = state.encode().unwrap();
    let cp = log
        .draft(
            node.fleet.me(),
            now_ms(),
            Body::Checkpoint(state.hash().unwrap()),
        )
        .sign(node.fleet.key())
        .unwrap();
    inner.log = Some(Log::from_checkpoint(cp, &state_bytes).unwrap());
    node.fleet.save(&inner).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_whose_exclusion_is_refused_is_not_shared() {
    let (http, _, _) = relay().await;
    let a = Node::new(http, 1).await;
    assert_eq!(a.ask(Ask::Found), Answer::Done);
    let other = Node::new("127.0.0.1:9".parse().unwrap(), 9).await;
    let mut intro = me::intro(&other.state, now_ms()).unwrap();
    intro.kind = HostKind::Sheprd;
    // HostAdd succeeds, but the accompanying Access exclusion fails `Error::Rev`.
    exhaust_access_rev(&a);
    let heads = a.fleet.inner().log.as_ref().unwrap().heads().to_vec();
    let hosts = a.view().hosts;
    let result = ask::answer(
        &a.state,
        &a.fleet,
        Ask::AddHost {
            intro: sync::text(&intro.to_bytes().unwrap()),
            deny: vec![a.me()],
        },
        now_ms(),
    );
    assert!(result.is_err());
    assert_eq!(a.view().hosts, hosts);
    assert_eq!(
        a.fleet.inner().log.as_ref().unwrap().heads(),
        heads.as_slice()
    );
    // Nor did the file take it.
    let again = Fleet::load(a.dir.path(), now_ms()).unwrap();
    assert_eq!(
        again.inner().log.as_ref().unwrap().heads(),
        heads.as_slice()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_lands_with_its_exclusions() {
    let (http, _, _) = relay().await;
    let (a, b) = (Node::new(http, 1).await, Node::new(http, 2).await);
    assert_eq!(a.ask(Ask::Found), Answer::Done);
    join(&a, &b);
    let other = Node::new("127.0.0.1:9".parse().unwrap(), 9).await;
    let mut intro = me::intro(&other.state, now_ms()).unwrap();
    intro.kind = HostKind::Sheprd;
    let host = intro.id().unwrap();
    let before = a.ops().len();
    assert_eq!(
        a.ask(Ask::AddHost {
            intro: sync::text(&intro.to_bytes().unwrap()),
            deny: vec![b.me(), b.me()],
        }),
        Answer::Done
    );
    assert_eq!(a.ops().len(), before + 2);
    let inner = a.fleet.inner();
    let state = inner.log.as_ref().unwrap().state();
    assert!(!state.allowed(&host, &b.fleet.me()));
}
