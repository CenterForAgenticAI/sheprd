//! Where the fleet's computers take webhooks: shared over the sessions the
//! fleet keeps open, checked on arrival, and gone with the member.

use super::*;
use crate::control::fleet::{
    FleetId, MAX_SKEW_MS, MemberId,
    exchange::{self, Message},
    hook_labels::{Computers, HOOK_LABELS_LEVEL, Labels, MAX_HOSTS, Signed},
    sync,
};

const HOST: &str = "abcdefghij.aaaabbbbccccdddd.zone.test";
const OTHER: &str = "jihgfedcba.ddddccccbbbbaaaa.zone.test";

fn fleet_id(node: &Node) -> FleetId {
    node.fleet.inner().log.as_ref().unwrap().fleet()
}

fn computers(node: &Node) -> Computers {
    let Answer::Hooks(computers) = node.ask(Ask::Hooks) else {
        panic!("no answer");
    };
    computers
}

fn hosts_of(node: &Node, other: &Node) -> Option<Vec<String>> {
    computers(node)
        .others
        .into_iter()
        .find(|computer| computer.id == other.me())
        .and_then(|computer| computer.hosts)
}

fn signed(by: &Node, member: MemberId, at: u64, hosts: &[&str]) -> Signed {
    Signed::new(
        fleet_id(by),
        &Labels {
            member,
            at,
            hosts: hosts.iter().map(ToString::to_string).collect(),
        },
        by.fleet.key(),
    )
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn members_learn_each_others_addresses_through_their_anchor() {
    let (a, b, c) = three().await;
    a.fleet.refresh_hook_labels(Some(HOST), now_ms());
    b.fleet.refresh_hook_labels(Some(OTHER), now_ms());
    for node in [&a, &b, &c] {
        tokio::spawn(crate::fleet::spread::run(node.fleet.clone()));
        tokio::spawn(crate::fleet::hook_labels::run(
            node.state.clone(),
            node.fleet.clone(),
        ));
    }
    let known = |node: &Node, other: &Node, host: &str| {
        hosts_of(node, other).is_some_and(|hosts| hosts == [host])
    };
    // One of the three is the anchor, so between the other two they travel
    // through it.
    until(30, || {
        known(&a, &b, OTHER) && known(&b, &a, HOST) && known(&c, &a, HOST) && known(&c, &b, OTHER)
    })
    .await;
    // One that takes no webhooks says so, which is not silence.
    until(30, || hosts_of(&a, &c) == Some(Vec::new())).await;
    assert!(computers(&c).others.iter().all(|other| other.connected));
    // An address that moves keeps the one before it.
    let moved = "abcdefghij.eeeeffffgggghhhh.zone.test";
    a.fleet.refresh_hook_labels(Some(moved), now_ms());
    until(30, || {
        hosts_of(&b, &a) == Some(vec![moved.to_owned(), HOST.to_owned()])
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn addresses_survive_a_restart_and_leave_with_their_member() {
    let (a, b, _c) = idle().await;
    for node in [&a, &b] {
        node.fleet.refresh_hook_labels(None, now_ms());
    }
    let record = signed(&b, b.fleet.me(), now_ms(), &[OTHER]);
    a.fleet
        .take_hook_labels(fleet_id(&a), vec![record.clone()], now_ms());
    assert_eq!(hosts_of(&a, &b), Some(vec![OTHER.to_owned()]));
    let again = Fleet::load(a.dir.path(), now_ms()).unwrap();
    let other = again
        .hook_computers()
        .others
        .into_iter()
        .find(|computer| computer.id == b.me())
        .unwrap();
    assert_eq!(other.hosts, Some(vec![OTHER.to_owned()]));

    a.ask(Ask::Remove {
        member: b.me(),
        also_members: Vec::new(),
        also_hosts: Vec::new(),
        reason: crate::control::fleet::Reason::Left,
    });
    assert!(computers(&a).others.iter().all(|other| other.id != b.me()));
    let file = std::fs::read_to_string(a.dir.path().join("fleet/hooks.json")).unwrap();
    assert!(!file.contains(&sync::text(&record.payload)));
    // Nor does one that is gone come back by being passed on.
    assert!(
        a.fleet
            .take_hook_labels(fleet_id(&a), vec![record], now_ms())
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_member_sends_is_checked() {
    let (a, b, c) = idle().await;
    a.fleet.refresh_hook_labels(None, now_ms());
    let now = now_ms();
    let me = b.fleet.me();
    let long = vec![OTHER; MAX_HOSTS + 1];
    let mut forged = signed(&b, me, now, &[OTHER]);
    forged.signature[5] ^= 1;
    let mut junk = signed(&b, me, now, &[OTHER]);
    junk.payload = b"{".to_vec();
    let refused = vec![
        // Speaking for another member.
        signed(&c, me, now, &[OTHER]),
        forged,
        junk,
        signed(&b, me, now, &long),
        signed(&b, me, now, &["evil.example.com/\u{1b}[31m"]),
        signed(&b, me, now + MAX_SKEW_MS + 60_000, &[OTHER]),
    ];
    assert!(
        a.fleet
            .take_hook_labels(fleet_id(&a), refused, now)
            .is_empty()
    );
    assert_eq!(hosts_of(&a, &b), None);
    // The newest counts, however they arrive.
    for (at, host) in [(now, HOST), (now - 1, OTHER)] {
        a.fleet
            .take_hook_labels(fleet_id(&a), vec![signed(&b, me, at, &[host])], now);
    }
    assert_eq!(hosts_of(&a, &b), Some(vec![HOST.to_owned()]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scrub_keeps_only_this_computers_own() {
    let (a, b, _c) = idle().await;
    a.fleet.refresh_hook_labels(Some(HOST), now_ms());
    let record = signed(&b, b.fleet.me(), now_ms(), &[OTHER]);
    a.fleet
        .take_hook_labels(fleet_id(&a), vec![record], now_ms());
    a.ask(Ask::Scrub { session: None });
    assert_eq!(
        computers(&a),
        Computers {
            own: vec![HOST.to_owned()],
            others: Vec::new()
        }
    );
}

/// A frame reads whole, with a field a later build adds inside the signed
/// payload or after the records.
#[tokio::test(flavor = "multi_thread")]
async fn a_later_builds_fields_are_read_past() {
    use p256::ecdsa::{Signature, signature::Signer as _};
    let (a, b, _c) = idle().await;
    a.fleet.refresh_hook_labels(None, now_ms());
    let payload = format!(
        r#"{{"member":"{}","at":{},"hosts":["{OTHER}"],"later":{{"x":1}}}}"#,
        b.me(),
        now_ms()
    )
    .into_bytes();
    let message = [
        crate::control::fleet::DOMAIN,
        b"hook-labels",
        &fleet_id(&b).0,
        &payload,
    ]
    .concat();
    let signature: Signature = b.fleet.key().sign(&message);
    let sent = Message::HookLabels(vec![Signed {
        payload,
        signature: signature.to_bytes().into(),
    }]);
    let mut bytes = sent.encode().unwrap();
    bytes.extend_from_slice(b"more");
    let Message::HookLabels(records) = Message::decode(&bytes).unwrap() else {
        panic!("another message");
    };
    assert_eq!(Message::HookLabels(records.clone()), sent);
    a.fleet.take_hook_labels(fleet_id(&a), records, now_ms());
    assert_eq!(hosts_of(&a, &b), Some(vec![OTHER.to_owned()]));
}

/// An older build ends the session on a frame it does not know, so it is
/// never sent one.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_member_is_sent_no_addresses() {
    let (a, b, _c) = idle().await;
    a.fleet.refresh_hook_labels(Some(HOST), now_ms());
    for (level, expected) in [(HOOK_LABELS_LEVEL - 1, false), (HOOK_LABELS_LEVEL, true)] {
        let (mut near, mut far) = tokio::io::duplex(1 << 20);
        let (fleet, serving, peer) = (a.fleet.clone(), fleet_id(&a), b.fleet.me());
        let session = tokio::spawn(async move {
            crate::fleet::spread::follow_for_test(&fleet, serving, peer, &mut near).await;
        });
        let hello = {
            let inner = b.fleet.inner();
            let Message::Hello {
                digest, locators, ..
            } = exchange::hello(inner.log.as_ref().unwrap())
            else {
                panic!("no hello");
            };
            Message::Hello {
                digest,
                level,
                locators,
            }
        };
        far.write_all(&hello.frame().unwrap()).await.unwrap();
        far.write_all(&Message::Ping.frame().unwrap())
            .await
            .unwrap();
        // The answer to the ping comes after whatever the hello brought.
        let mut seen = false;
        loop {
            let mut length = [0; 4];
            far.read_exact(&mut length).await.unwrap();
            let mut bytes = vec![0; u32::from_be_bytes(length) as usize];
            far.read_exact(&mut bytes).await.unwrap();
            match Message::decode(&bytes).unwrap() {
                Message::HookLabels(_) => seen = true,
                Message::Pong => break,
                _ => {}
            }
        }
        assert_eq!(seen, expected, "level {level}");
        drop(far);
        session.await.unwrap();
    }
}
