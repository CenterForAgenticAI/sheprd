use super::*;

#[test]
fn sign_and_verify_bind_route_identity_user_relays_host_keys_and_desktop() {
    let signing = SigningKey::from_slice(&[0x33; 32]).unwrap();
    let route = RouteId::of(signing.verifying_key()).to_string();
    let relays = vec!["https://relay.example".to_owned()];
    let host_keys = vec!["ssh-ed25519 AAAA".to_owned()];
    let att = sign(
        &signing, &route, "id", "penso", "dial", "tunnel", &relays, &host_keys,
    )
    .unwrap();
    assert!(verify(
        &att, &route, "id", "penso", "dial", "tunnel", &relays, &host_keys
    ));
    assert!(!verify(
        &att, &route, "other", "penso", "dial", "tunnel", &relays, &host_keys
    ));
    assert!(!verify(
        &att, &route, "id", "attacker", "dial", "tunnel", &relays, &host_keys
    ));
    assert!(!verify(
        &att,
        &route,
        "id",
        "penso",
        "other-dial",
        "tunnel",
        &relays,
        &host_keys
    ));
    let other_signing = SigningKey::from_slice(&[0x44; 32]).unwrap();
    let other_route = RouteId::of(other_signing.verifying_key()).to_string();
    assert!(!verify(
        &att,
        &other_route,
        "id",
        "penso",
        "dial",
        "tunnel",
        &relays,
        &host_keys
    ));
}
