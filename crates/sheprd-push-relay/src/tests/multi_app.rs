//! A relay serving several apps: an attestation picks its app, the
//! credential names it, and each push goes with its own app's topic and key.

use super::{
    attest::{PRODUCTION, Pki, Shape, attestation},
    *,
};
use crate::{
    Platform,
    credential::LIFETIME_S,
    relay::{AttestRequest, Reply, RevokeRequest},
    shared::{Groups, MAX_CARDS},
};
use base64::engine::general_purpose::STANDARD;

/// A second app, of another team.
const SECOND_APP: &str = "FGHIJ67890.com.example.notes";

fn two_apps(pki: &Pki) -> Fixture {
    fixture_attesting(
        Rates::default(),
        Host::Production,
        Verifier::with_apps([APP_ID, SECOND_APP], pki.root.clone()),
    )
}

fn attest_for(fixture: &Fixture, pki: &Pki, app_id: &str) -> Result<String, Reply> {
    let challenge = fixture.relay.challenge(source(), NOW_MS).unwrap();
    let shape = Shape {
        aaguid: PRODUCTION,
        app_id,
        challenge: challenge.as_bytes(),
        ..Shape::default()
    };
    let (object, key_id) = attestation(pki, &shape);
    let request = AttestRequest {
        attestation: STANDARD.encode(object),
        challenge,
        key_id: STANDARD.encode(key_id),
    };
    fixture
        .relay
        .attest(source(), &request, NOW_MS)
        .map(|issued| issued.credential)
}

async fn push_alert(fixture: &Fixture, credential: &str, byte: u8) -> Reply {
    let id = format!("{byte:02x}").repeat(16);
    let handle = handle_with(credential, "alert", &id, byte);
    fixture
        .relay
        .push(source(), request(handle, PushType::Alert), NOW_MS)
        .await
}

#[tokio::test]
async fn an_attestation_picks_its_app_and_pushes_go_with_it() {
    let pki = Pki::new();
    let fixture = two_apps(&pki);
    let second = attest_for(&fixture, &pki, SECOND_APP).unwrap();
    let first = attest_for(&fixture, &pki, APP_ID).unwrap();
    assert_eq!(
        issuer().check(&second).unwrap().app,
        Some(AppId::of(SECOND_APP))
    );
    assert_eq!(issuer().check(&first).unwrap().app, Some(AppId::of(APP_ID)));

    assert_eq!(push_alert(&fixture, &second, 2).await, Reply::Delivered);
    assert_eq!(push_alert(&fixture, &first, 1).await, Reply::Delivered);
    assert_eq!(
        fixture.apple.apps(),
        [AppId::of(SECOND_APP), AppId::of(APP_ID)]
    );
    let tokens: Vec<_> = fixture
        .apple
        .sent()
        .into_iter()
        .map(|sent| sent.0)
        .collect();
    assert_eq!(tokens, [token(2), token(1)]);
}

#[test]
fn an_attestation_for_an_app_the_relay_does_not_serve_is_refused() {
    let pki = Pki::new();
    let fixture = two_apps(&pki);
    assert_eq!(
        attest_for(&fixture, &pki, "ABCDE12345.com.example.unknown"),
        Err(Reply::Refused)
    );
    // A relay serving only the first app refuses the second's builds.
    let first_only = fixture_attesting(Rates::default(), Host::Production, pki.verifier());
    assert_eq!(
        attest_for(&first_only, &pki, SECOND_APP),
        Err(Reply::Refused)
    );
}

#[tokio::test]
async fn a_credential_from_before_several_apps_pushes_to_the_first() {
    let pki = Pki::new();
    let fixture = two_apps(&pki);
    let legacy = issuer().issue(PHONE, Host::Production, NOW_S);
    assert_eq!(issuer().check(&legacy).unwrap().app, None);
    assert_eq!(push_alert(&fixture, &legacy, 1).await, Reply::Delivered);
    assert_eq!(fixture.apple.apps(), [AppId::of(APP_ID)]);
}

#[tokio::test]
async fn a_credential_for_an_app_the_relay_does_not_serve_is_refused() {
    let pki = Pki::new();
    let fixture = two_apps(&pki);
    let unknown = AppId::of("ABCDE12345.com.example.unknown");
    let credential = issuer().issue_app(PHONE, unknown, Host::Production, NOW_S);
    assert_eq!(push_alert(&fixture, &credential, 1).await, Reply::Refused);
    // Nor may an Android handle carry an app.
    let android = issuer().issue_app(PHONE, AppId::of(APP_ID), Host::Production, NOW_S);
    let handle = seal_to(
        &relay_key(),
        &json!({ "credential": android, "id": "a".repeat(32), "kind": "alert",
            "platform": "fcm", "token": "fcm-registration-token-for-a-test" }),
        seal::HANDLE_INFO,
    );
    let push = request(handle, PushType::Alert);
    assert_eq!(
        fixture.relay.push(source(), push, NOW_MS).await,
        Reply::Refused
    );
    assert!(fixture.apple.sent().is_empty() && fixture.apple.fcm_sent().is_empty());
}

#[tokio::test]
async fn revocations_and_limits_stay_per_device_across_apps() {
    let pki = Pki::new();
    let fixture = two_apps(&pki);
    let credential = issuer().issue_app(PHONE, AppId::of(SECOND_APP), Host::Production, NOW_S);
    let id = "c".repeat(32);
    let handle = handle_with(&credential, "alert", &id, 3);
    let revoke = RevokeRequest {
        handle: handle.clone().into(),
    };
    assert_eq!(
        fixture.relay.revoke(source(), revoke, NOW_MS).await,
        Reply::Revoked
    );
    let push = request(handle, PushType::Alert);
    assert_eq!(
        fixture.relay.push(source(), push, NOW_MS).await,
        Reply::Gone
    );
    let expired = issuer().issue_app(
        PHONE,
        AppId::of(SECOND_APP),
        Host::Production,
        NOW_S - LIFETIME_S,
    );
    assert_eq!(push_alert(&fixture, &expired, 4).await, Reply::Expired);
    assert!(fixture.apple.sent().is_empty());
}

#[tokio::test]
async fn one_group_id_in_two_apps_makes_two_cards() {
    let pki = Pki::new();
    let fixture = two_apps(&pki);
    let group = "1234567890abcdef1234567890abcdef";
    let scoped = |credential: String, byte: u8| {
        seal_to(
            &relay_key(),
            &json!({
                "credential": credential,
                "id": format!("{byte:02x}").repeat(16), "token": token_hex(byte),
                "group": group, "slot": "a".repeat(32), "kind": "push_to_start"
            }),
            seal::HANDLE_INFO,
        )
    };
    let report = json!({"revision": 1, "run": 1, "end": false, "question": false,
        "working": 1, "waiting": 0, "done": 0, "total": 1, "state": {"sealed":"opaque"}});
    for (credential, byte) in [
        (issuer().issue(PHONE, Host::Production, NOW_S), 1),
        (
            issuer().issue_app(OTHER_PHONE, AppId::of(SECOND_APP), Host::Production, NOW_S),
            2,
        ),
    ] {
        let mut push = request(scoped(credential, byte), PushType::LiveActivity);
        push.payload = report.to_string();
        assert_eq!(
            fixture.relay.push(source(), push, NOW_MS).await,
            Reply::Delivered
        );
    }
    let events: Vec<_> = fixture
        .apple
        .sent()
        .iter()
        .map(|(_, push)| {
            serde_json::from_slice::<serde_json::Value>(&push.body).unwrap()["aps"]["event"].clone()
        })
        .collect();
    assert_eq!(events, ["start", "start"]);
    assert_eq!(
        fixture.apple.apps(),
        [AppId::of(APP_ID), AppId::of(SECOND_APP)]
    );
}

#[test]
fn one_app_filling_its_cards_leaves_the_others_theirs() {
    let groups = Groups::default();
    let first = (Platform::Apns, AppId::of(APP_ID));
    let second = (Platform::Apns, AppId::of(SECOND_APP));
    let android = (Platform::Fcm, AppId::of("org.sheprd.remote"));
    for index in 0..MAX_CARDS {
        assert!(
            groups
                .entry(first, &format!("{index:032x}"), NOW_S)
                .is_some()
        );
    }
    let fresh = "f".repeat(32);
    assert!(
        groups.entry(first, &fresh, NOW_S).is_none(),
        "the first app is full"
    );
    assert!(
        groups.entry(first, &format!("{:032x}", 0), NOW_S).is_some(),
        "its own cards still answer"
    );
    assert!(groups.entry(second, &fresh, NOW_S).is_some());
    assert!(
        groups.entry(android, &fresh, NOW_S).is_some(),
        "nor is FCM's"
    );
    // The same group id in two apps is two cards.
    let (a, b) = (
        groups.entry(first, &format!("{:032x}", 1), NOW_S).unwrap(),
        groups.entry(second, &format!("{:032x}", 1), NOW_S).unwrap(),
    );
    assert!(!Arc::ptr_eq(&a, &b));
    // An idle app's cards expire, and free its budget.
    let later = NOW_S + 8 * 3600;
    assert!(groups.entry(first, &fresh, later).is_some());
}
