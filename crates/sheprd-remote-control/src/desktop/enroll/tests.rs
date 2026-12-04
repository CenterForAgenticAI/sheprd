#![allow(clippy::unwrap_used)]

use super::*;
use crate::relay::keys::Keys as RelayKeys;

#[test]
fn desktop_keys_returns_public_keys_and_optional_route_id() {
    let dir = tempfile::tempdir().unwrap();
    let first = keys(dir.path()).unwrap();
    assert!(!first.dial.is_empty());
    assert!(!first.tunnel.is_empty());
    assert!(first.ssh_key.starts_with("ssh-ed25519 "));
    assert!(first.self_route_id.is_none());

    // Creating a relay route key makes self_route_id appear without touching desktop keys.
    let relay = RelayKeys::load_or_create(dir.path()).unwrap();
    let expected_id: String = relay.route().as_bytes()[..relay_host::ID_LEN / 2]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let second = keys(dir.path()).unwrap();
    assert_eq!(second.dial, first.dial);
    assert_eq!(second.tunnel, first.tunnel);
    assert_eq!(second.ssh_key, first.ssh_key);
    assert_eq!(second.self_route_id.as_deref(), Some(expected_id.as_str()));
}

#[test]
fn desktop_save_writes_record_and_known_hosts() {
    let dir = tempfile::tempdir().unwrap();
    let relay = RelayKeys::load_or_create(dir.path()).unwrap();
    let identity = URL_SAFE_NO_PAD.encode(relay.tunnel.identity().to_bytes());
    let enrolled = DesktopEnrolled {
        computer: "Studio".into(),
        identity,
        relays: vec!["https://relay.example".into()],
        route: relay.route().to_string(),
        user: "penso".into(),
        host_keys: vec![format!("ssh-ed25519 {}", STANDARD.encode(b"fake-host-key"))],
        attestation: None,
    };
    let saved = save(dir.path(), &enrolled).unwrap();
    assert_eq!(saved.label, "Studio");
    assert!(saved.target.starts_with("penso@r-"));
    assert!(saved.target.ends_with(".sheprd.invalid"));
    let host = saved.target.strip_prefix("penso@").unwrap();
    let known = std::fs::read_to_string(relay_host::known_hosts(dir.path(), host)).unwrap();
    assert!(known.contains(host));
    assert!(known.contains("ssh-ed25519"));
}

#[test]
fn desktop_save_refuses_invalid_user_or_empty_relays_or_host_keys() {
    let dir = tempfile::tempdir().unwrap();
    let relay = RelayKeys::load_or_create(dir.path()).unwrap();
    let identity = URL_SAFE_NO_PAD.encode(relay.tunnel.identity().to_bytes());
    let base = DesktopEnrolled {
        computer: "Studio".into(),
        identity,
        relays: vec!["https://relay.example".into()],
        route: relay.route().to_string(),
        user: "penso".into(),
        host_keys: vec![format!("ssh-ed25519 {}", STANDARD.encode(b"fake-host-key"))],
        attestation: None,
    };
    assert!(
        save(
            dir.path(),
            &DesktopEnrolled {
                user: "-bad".into(),
                ..base.clone()
            }
        )
        .is_err()
    );
    assert!(
        save(
            dir.path(),
            &DesktopEnrolled {
                relays: Vec::new(),
                ..base.clone()
            }
        )
        .is_err()
    );
    assert!(
        save(
            dir.path(),
            &DesktopEnrolled {
                host_keys: Vec::new(),
                ..base
            }
        )
        .is_err()
    );
}
