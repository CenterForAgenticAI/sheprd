//! A configured relay stands by, connecting only while someone can dial
//! in through it: an enabled relay costs nothing on a computer no
//! phone reaches that way.

use super::*;

async fn state_becomes(relays: &Relays, endpoint: &str, wanted: fn(&Status) -> bool) {
    for _ in 0..100 {
        if relays
            .status()
            .get(endpoint)
            .is_some_and(|status| wanted(&status.state))
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never reached the state: {:?}", relays.status());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_relay_connects_once_a_phone_sends_its_keys_and_stands_by_once_it_is_revoked() {
    let (http, _, _) = relay().await;
    let dir = tempfile::tempdir().unwrap();
    let mut shared = state(dir.path());
    let endpoint = Endpoint::parse(&format!("http://{http}")).unwrap();
    let address = endpoint.to_string();
    let relays = Arc::new(Relays::load(dir.path(), vec![endpoint.into()]).unwrap());
    Arc::get_mut(&mut shared).unwrap().relay = Some(Arc::clone(&relays));
    let (_stop, stopped) = watch::channel(false);
    relays.start(served(dir.path(), &shared).0, stopped);

    // A paired phone that sent no relay keys cannot dial in.
    let (device, token) = signed_in(&shared, 9);
    assert_eq!(relays.status()[&address].state, Status::Standby);
    // It still learns the relays, to make its keys for them.
    assert!(relays.info().is_some());

    let phone_tunnel = TunnelKeys::from_secrets([0x51; 32], [0x52; 64]);
    let phone_dial = SigningKey::from_slice(&[0x53; 32]).unwrap();
    let mut enroll = post(
        "/api/relay",
        serde_json::json!({
            "dial": URL_SAFE_NO_PAD.encode(public(&phone_dial)),
            "tunnel": URL_SAFE_NO_PAD.encode(phone_tunnel.identity().x25519()),
        }),
    );
    enroll.headers_mut().insert(
        header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    assert_eq!(send(&shared, enroll).await.0, StatusCode::OK);
    listening(&relays).await;

    // The last device that could dial in goes: the relay stands by again.
    assert!(shared.auth().revoke(&device).unwrap());
    state_becomes(&relays, &address, |state| *state == Status::Standby).await;
}
