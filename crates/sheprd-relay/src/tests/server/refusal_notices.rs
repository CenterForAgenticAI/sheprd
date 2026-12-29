//! A computer that asks hears, over its own listener, of dials the relay
//! refused for a key it did not name; the stranger still hears `Offline`.

use super::*;
use crate::client::{self, Arrival, Listener, public};
use crate::wire::Refused;
use std::time::Duration;

async fn next_refused(listener: &Listener) -> Refused {
    let pending = tokio::time::timeout(Duration::from_secs(5), listener.next_stream())
        .await
        .expect("a notice arrives")
        .unwrap();
    match pending.arrival().await.unwrap() {
        Arrival::Refused(refused) => refused,
        other => panic!("expected a refusal notice, got {other:?}"),
    }
}

#[tokio::test]
async fn a_listener_that_asks_hears_of_keys_refused_on_its_route() {
    let relay = start_both(&options(Limits::default())).await;
    let connection = client::connect(relay.quic, relay.pin).await.unwrap();
    let mut listener = Listener::listen(connection, &signing_key(180), b"")
        .await
        .unwrap();
    listener
        .set_dial_keys(vec![public(&signing_key(181))])
        .await
        .unwrap();
    listener.set_refusals(true).await.unwrap();
    let stranger = client::connect(relay.quic, relay.pin).await.unwrap();
    let forgotten = signing_key(182);
    for _ in 0..3 {
        let refused = client::dial(&stranger, listener.route(), &forgotten).await;
        assert!(matches!(
            refused,
            Err(client::Error::Refused(Status::Offline))
        ));
    }
    let first = next_refused(&listener).await;
    let second = next_refused(&listener).await;
    assert_eq!(first.key, public(&forgotten));
    let mut counts = [first.count, second.count];
    counts.sort_unstable();
    assert_eq!(counts, [1, 2]);
    // The third refusal is no doubling, so it goes untold.
    let quiet = tokio::time::timeout(Duration::from_millis(300), listener.next_stream()).await;
    assert!(quiet.is_err(), "no notice for a count that is no doubling");
}

#[tokio::test]
async fn a_listener_that_did_not_ask_hears_nothing() {
    let relay = start_both(&options(Limits::default())).await;
    let connection = client::connect(relay.quic, relay.pin).await.unwrap();
    let mut listener = Listener::listen(connection, &signing_key(183), b"")
        .await
        .unwrap();
    listener
        .set_dial_keys(vec![public(&signing_key(184))])
        .await
        .unwrap();
    let stranger = client::connect(relay.quic, relay.pin).await.unwrap();
    let refused = client::dial(&stranger, listener.route(), &signing_key(185)).await;
    assert!(matches!(
        refused,
        Err(client::Error::Refused(Status::Offline))
    ));
    let quiet = tokio::time::timeout(Duration::from_millis(300), listener.next_stream()).await;
    assert!(
        quiet.is_err(),
        "no stream reaches a listener that did not ask"
    );
}
