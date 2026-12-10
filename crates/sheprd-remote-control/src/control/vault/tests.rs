use super::*;
use secrecy::ExposeSecret as _;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// The bodies the iOS and Android tests read too.
fn example(name: &str) -> Value {
    let fixture: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/vault/wire-v1.json"
    )))
    .unwrap();
    fixture[name].clone()
}

fn round_trips<T: DeserializeOwned + Serialize>(name: &str) -> T {
    let body: T = serde_json::from_value(example(name)).unwrap();
    assert_eq!(
        serde_json::to_value(&body).unwrap(),
        example(name),
        "{name}"
    );
    body
}

#[test]
fn the_phones_example_bodies_round_trip() {
    round_trips::<Requests>("requests_response");
    round_trips::<DeliverReceipts>("deliver_response");
    round_trips::<Remove>("remove_request");
    round_trips::<RemoveReceipts>("remove_response");
    round_trips::<HeldList>("held_response");
}

#[test]
fn a_delivery_reads_its_values_and_never_shows_them() {
    let body: Deliver = serde_json::from_value(example("deliver_request")).unwrap();
    assert_eq!(body.items.len(), 3);
    assert_eq!(body.items[0].value.expose_secret(), "not-a-real-secret");
    assert_eq!(body.items[0].target.workspace(), Some("w3"));
    assert!(!body.items[0].allow_tracked && body.items[1].allow_tracked);
    assert_eq!(body.items[2].target, Target::Computer);
    let shown = format!("{body:?}");
    assert!(!shown.contains("not-a-real-secret") && !shown.contains("not real"));
}

#[test]
fn every_refusal_the_phones_word_is_one_of_ours() {
    let words: Vec<Refusal> = serde_json::from_value(example("enums")["refusal"].clone()).unwrap();
    assert_eq!(words.len(), 9);
}
