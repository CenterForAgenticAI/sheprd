#![allow(clippy::unwrap_used)]

use super::*;
use crate::ssh_access::{AuthorizedKeys, SshAccess};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use p256::ecdsa::SigningKey;
use std::net::{Ipv4Addr, SocketAddr};

fn ed25519(seed: u8) -> String {
    let blob = [
        &11u32.to_be_bytes()[..],
        b"ssh-ed25519",
        &32u32.to_be_bytes(),
        &[seed; 32],
    ]
    .concat();
    format!("ssh-ed25519 {}", STANDARD.encode(blob))
}

fn request(dial_seed: u8, tunnel_seed: u8, ssh_seed: u8) -> DesktopEnroll {
    let dial = SigningKey::from_slice(&[dial_seed; 32]).unwrap();
    DesktopEnroll {
        name: "Laptop".into(),
        via: "m4max".into(),
        dial: URL_SAFE_NO_PAD.encode(sheprd_relay::client::public(&dial)),
        tunnel: URL_SAFE_NO_PAD.encode([tunnel_seed; 32]),
        ssh_key: ed25519(ssh_seed),
        relay_offer: None,
    }
}

fn auth_with_ssh(dir: &std::path::Path) -> Auth {
    let mut auth = Auth::load(dir, crate::auth::Limits::default()).unwrap();
    auth.set_ssh_access(SshAccess {
        host_key_dir: dir.to_path_buf(),
        keys: AuthorizedKeys::at(dir.join("authorized_keys")),
        server: SocketAddr::from((Ipv4Addr::LOCALHOST, 22)),
    });
    auth
}

#[test]
fn enroll_desktop_adds_device_and_loopback_authorized_key() {
    let dir = tempfile::tempdir().unwrap();
    let mut auth = auth_with_ssh(dir.path());
    let req = request(3, 4, 5);
    let id = auth.enroll_desktop(&req, 1_000).unwrap();
    let record = auth.devices().get(&id).unwrap();
    assert_eq!(record.name, "Laptop");
    assert_eq!(record.via.as_deref(), Some("m4max"));
    assert!(!record.share_github);
    assert!(record.ssh.is_some());
    let authorized = std::fs::read_to_string(dir.path().join("authorized_keys")).unwrap();
    assert!(authorized.contains(&req.ssh_key));
    assert!(authorized.contains("from=\"127.0.0.1,::1\""));
    assert!(authorized.contains(&format!("sheprd-desktop:{}", id.0)));
}

#[test]
fn reenrolling_same_desktop_reuses_device_and_updates_ssh_key() {
    let dir = tempfile::tempdir().unwrap();
    let mut auth = auth_with_ssh(dir.path());
    let first_id = auth.enroll_desktop(&request(3, 4, 5), 1_000).unwrap();
    let updated = request(3, 4, 9);
    let second_id = auth.enroll_desktop(&updated, 2_000).unwrap();
    assert_eq!(first_id, second_id);
    assert_eq!(auth.devices().len(), 1);
    let authorized = std::fs::read_to_string(dir.path().join("authorized_keys")).unwrap();
    assert!(authorized.contains(&updated.ssh_key));
    assert!(!authorized.contains(&ed25519(5)));
}

#[test]
fn partial_relay_key_clash_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut auth = auth_with_ssh(dir.path());
    auth.enroll_desktop(&request(3, 4, 5), 1_000).unwrap();
    // Same dial key, different tunnel key -> refused, and authorized_keys stays clean.
    assert!(matches!(
        auth.enroll_desktop(&request(3, 7, 8), 2_000),
        Err(Error::RelayKeysTaken)
    ));
    let authorized = std::fs::read_to_string(dir.path().join("authorized_keys")).unwrap();
    assert!(!authorized.contains(&ed25519(8)));
}
