//! The dial keys named to a relay: the fleet's computers always fit beside
//! paired devices, which keep the rest in their order.

use super::*;
use crate::control::fleet::MAX_COMPUTERS;
use sheprd_relay::wire::MAX_DIAL_KEYS;

fn key(seed: u8, kind: u8) -> Key {
    let mut key = [kind; 33];
    key[0] = 2;
    key[1] = seed;
    key
}

#[test]
fn the_fleets_computers_keep_their_dial_keys_beside_many_paired_devices() {
    let max = MAX_DIAL_KEYS;
    let paired: Vec<_> = (0..max)
        .map(|seed| key(u8::try_from(seed).unwrap(), 1))
        .collect();
    let fleet: Vec<_> = (0..MAX_COMPUTERS - 1)
        .map(|seed| key(u8::try_from(seed).unwrap(), 2))
        .collect();
    let (keys, left_out) = listen::combined(paired.clone(), fleet.clone());
    assert_eq!(keys.len(), max);
    assert!(fleet.iter().all(|key| keys.contains(key)));
    // The paired devices keep the rest, first ones first.
    assert_eq!(left_out, fleet.len());
    assert!(
        paired[..max - fleet.len()]
            .iter()
            .all(|key| keys.contains(key))
    );
}

#[test]
fn a_key_both_paired_and_in_the_fleet_counts_once() {
    let shared = key(9, 3);
    let (keys, left_out) = listen::combined(vec![shared, key(1, 1)], vec![shared]);
    assert_eq!(keys, vec![shared, key(1, 1)]);
    assert_eq!(left_out, 0);
}

/// Pairs `count` devices with `shared`, each with a dial key of its own.
pub(crate) fn pair(shared: &crate::web::Shared, count: u8) -> Vec<control::DeviceId> {
    (1..=count)
        .map(|seed| {
            let (device, _) = signed_in(shared, seed);
            let dial = SigningKey::from_slice(&[seed; 32]).unwrap();
            let keys = crate::auth::devices::RelayKeys {
                dial: URL_SAFE_NO_PAD.encode(public(&dial)),
                tunnel: URL_SAFE_NO_PAD.encode([seed; 32]),
            };
            let paired = shared.auth().devices_mut().set_relay(&device, keys, 1);
            assert!(paired.unwrap());
            device
        })
        .collect()
}

#[test]
fn install_links_leave_room_for_webhooks_only_while_they_are_on() {
    let max = u8::try_from(MAX_DIAL_KEYS).unwrap();
    for (webhooks, room) in [(false, 1), (true, 0)] {
        let dir = tempfile::tempdir().unwrap();
        let ca = crate::web_share::Directory {
            url: "https://ca.invalid/directory".into(),
            root: None,
        };
        let serves = crate::web_share::Serves {
            ui: true,
            hooks: webhooks.then(|| dir.path().join("hooks.sock")),
        };
        let web = crate::web_share::WebShare::serving(dir.path(), ca, serves).unwrap();
        let endpoint = Endpoint::parse("https://relay.example").unwrap();
        let relays = Relays::load(dir.path(), vec![endpoint.into()]).unwrap();
        let mut shared = state(dir.path());
        Arc::get_mut(&mut shared).unwrap().relay =
            Some(Arc::new(relays.with_web_share(Some(Arc::new(web)))));
        pair(&shared, max - 1);
        assert_eq!(listen::install_room(&shared), room);
    }
}
