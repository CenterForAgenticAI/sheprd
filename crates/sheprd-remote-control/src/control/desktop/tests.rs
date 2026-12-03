use super::*;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use sheprd_relay::RouteId;

fn signed_enrolled(signing: &SigningKey, dial: &str, tunnel: &str) -> DesktopEnrolled {
    let route = RouteId::of(signing.verifying_key()).to_string();
    let mut enrolled = DesktopEnrolled {
        computer: "Studio".into(),
        identity: "tunnel-identity".into(),
        relays: vec!["https://relay.example".into()],
        route,
        user: "penso".into(),
        host_keys: vec!["ssh-ed25519 AAAA".into()],
        attestation: None,
    };
    let message = enrolled.attestation_message(dial, tunnel).unwrap();
    let sig: Signature = signing.sign(&message);
    enrolled.attestation = Some(DesktopAttestation {
        route_key: URL_SAFE_NO_PAD.encode(signing.verifying_key().to_sec1_point(true).as_bytes()),
        signature: URL_SAFE_NO_PAD.encode(sig.to_bytes()),
    });
    enrolled
}

#[test]
fn desktop_enrolled_attestation_binds_route_identity_user_host_keys_and_desktop() {
    let signing = SigningKey::from_slice(&[0x42; 32]).unwrap();
    let enrolled = signed_enrolled(&signing, "dial-key", "tunnel-key");
    assert!(enrolled.verify_attestation("dial-key", "tunnel-key"));

    // Rebinding to another desktop's dial or tunnel key fails.
    assert!(!enrolled.verify_attestation("other-dial", "tunnel-key"));
    assert!(!enrolled.verify_attestation("dial-key", "other-tunnel"));

    // Tampering with identity, user, relays, or host keys fails.
    let mut bad_identity = enrolled.clone();
    bad_identity.identity = "attacker-identity".into();
    assert!(!bad_identity.verify_attestation("dial-key", "tunnel-key"));

    let mut bad_user = enrolled.clone();
    bad_user.user = "attacker".into();
    assert!(!bad_user.verify_attestation("dial-key", "tunnel-key"));

    let mut bad_keys = enrolled.clone();
    bad_keys.host_keys = vec!["ssh-ed25519 BBBB".into()];
    assert!(!bad_keys.verify_attestation("dial-key", "tunnel-key"));

    let mut bad_relays = enrolled.clone();
    bad_relays.relays = vec!["https://evil.example".into()];
    assert!(!bad_relays.verify_attestation("dial-key", "tunnel-key"));

    // Signing with a different route key than `enrolled.route` fails.
    let other_signing = SigningKey::from_slice(&[0x99; 32]).unwrap();
    let mut mismatched_route = signed_enrolled(&other_signing, "dial-key", "tunnel-key");
    mismatched_route.route = enrolled.route.clone();
    assert!(!mismatched_route.verify_attestation("dial-key", "tunnel-key"));

    // Missing attestation fails.
    let mut unsigned = enrolled;
    unsigned.attestation = None;
    assert!(!unsigned.verify_attestation("dial-key", "tunnel-key"));
}
