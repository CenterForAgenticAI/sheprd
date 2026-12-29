use super::*;
use crate::relay::tests::dial_keys::pair;
use crate::web::tests::state;
use p256::ecdsa::SigningKey;
use sheprd_relay::client::public;

#[test]
fn a_paired_devices_dial_key_is_put_to_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let shared = state(dir.path());
    let devices = pair(&shared, 2);
    let dial = public(&SigningKey::from_slice(&[2; 32]).unwrap());
    let name = shared
        .auth()
        .devices()
        .records()
        .iter()
        .find(|record| record.id == devices[1])
        .map(|record| record.name.clone());
    assert!(name.is_some());
    assert_eq!(known(&shared, &dial), name);
}

#[test]
fn a_strangers_key_has_no_name() {
    let dir = tempfile::tempdir().unwrap();
    let shared = state(dir.path());
    pair(&shared, 1);
    let stranger = public(&SigningKey::from_slice(&[9; 32]).unwrap());
    assert_eq!(known(&shared, &stranger), None);
}
