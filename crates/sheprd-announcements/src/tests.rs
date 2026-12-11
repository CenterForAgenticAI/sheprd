//! Tests: parsing the file, which message a client shows, links, versions,
//! and taking a file only when a signer vouched for it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use serde_json::{Value, json};

const NOW: u64 = 1_797_000_000;

fn file(messages: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "kind": KIND,
        "version": 1,
        "serial": NOW - 10,
        "expires": NOW + 86_400,
        "messages": messages,
    }))
    .unwrap()
}

fn message(id: &str, published: u64) -> Value {
    json!({ "id": id, "published": published, "level": "info", "title": format!("Title {id}") })
}

fn mac(version: &str) -> Client<'_> {
    Client {
        platform: Platform::Macos,
        version,
    }
}

/// The id `client` sees, having closed the newest of `closed` by id.
fn shown(bytes: &[u8], client: Client<'_>, closed: &[&str]) -> Option<String> {
    shown_at(bytes, client, NOW, closed_mark(bytes, closed).as_ref())
}

fn shown_at(bytes: &[u8], client: Client<'_>, now: u64, closed: Option<&Closed>) -> Option<String> {
    Announcements::parse(bytes)
        .unwrap()
        .current(client, now, closed)
        .map(|message| message.id.clone())
}

/// What a client keeps after closing each of `ids`: the newest's place.
fn closed_mark(bytes: &[u8], ids: &[&str]) -> Option<Closed> {
    Announcements::parse(bytes)
        .unwrap()
        .messages
        .iter()
        .filter(|message| ids.contains(&message.id.as_str()))
        .map(Message::closed)
        .max()
}

#[test]
fn parses_a_full_message() {
    let bytes = file(json!([{
        "id": "2026-12-09-old-builds", "published": NOW - 5, "expires": NOW + 5,
        "level": "critical", "title": "  Old builds  ", "body": "Line one\nLine two",
        "link": { "label": "Download", "url": "https://sheprd.org/#download" },
        "platforms": ["windows", "toaster"], "min_version": "v20261001.1", "max_version": "20261102.2",
        "future_field": true
    }]));
    let parsed = Announcements::parse(&bytes).unwrap();
    assert_eq!(parsed.serial, NOW - 10);
    let message = &parsed.messages[0];
    assert_eq!(message.title, "Old builds");
    assert_eq!(message.body, "Line one\nLine two");
    assert_eq!(message.level, Level::Critical);
    assert_eq!(message.platforms, Some(vec![Platform::Windows]));
    assert_eq!(message.max_version, Version::parse("20261102.2"));
    assert_eq!(message.link.as_ref().unwrap().label, "Download");
}

#[test]
fn shows_only_the_newest_message_and_never_an_older_one_after_closing_it() {
    let bytes = file(json!([message("old", NOW - 100), message("new", NOW - 50)]));
    assert_eq!(shown(&bytes, mac("1"), &[]).as_deref(), Some("new"));
    assert_eq!(shown(&bytes, mac("1"), &["new"]), None);
    // Closing the older one changes nothing.
    assert_eq!(shown(&bytes, mac("1"), &["old"]).as_deref(), Some("new"));
}

#[test]
fn an_older_message_stays_hidden_once_the_closed_one_expires_or_is_removed() {
    let mut newer = message("new", NOW - 50);
    newer["expires"] = json!(NOW + 10);
    let bytes = file(json!([message("old", NOW - 100), newer]));
    let closed = closed_mark(&bytes, &["new"]);
    assert_eq!(shown_at(&bytes, mac("1"), NOW, closed.as_ref()), None);
    // The closed one expired: the older one still does not come back.
    assert_eq!(shown_at(&bytes, mac("1"), NOW + 10, closed.as_ref()), None);
    // A later file without the closed one: the same.
    let later = file(json!([message("old", NOW - 100)]));
    assert_eq!(shown_at(&later, mac("1"), NOW, closed.as_ref()), None);
    // A message published later still shows.
    let newest = file(json!([
        message("old", NOW - 100),
        message("newest", NOW - 1)
    ]));
    assert_eq!(
        shown_at(&newest, mac("1"), NOW, closed.as_ref()).as_deref(),
        Some("newest")
    );
}

#[test]
fn a_message_hides_at_its_own_or_the_files_expiry_whichever_is_first() {
    let mut early = message("early", NOW);
    early["expires"] = json!(NOW + 5);
    let bytes = file(json!([early, message("plain", NOW)]));
    let parsed = Announcements::parse(&bytes).unwrap();
    assert_eq!(parsed.messages[0].hides_at(parsed.expires), NOW + 5);
    assert_eq!(parsed.messages[1].hides_at(parsed.expires), parsed.expires);
    assert_eq!(parsed.messages[0].hides_at(NOW + 1), NOW + 1);
}

#[test]
fn a_newer_message_shows_after_an_older_one_was_closed() {
    let bytes = file(json!([message("old", NOW - 100), message("new", NOW - 50)]));
    assert_eq!(shown(&bytes, mac("1"), &["old"]).as_deref(), Some("new"));
}

#[test]
fn scheduled_and_expired_messages_do_not_show() {
    let mut expired = message("expired", NOW - 200);
    expired["expires"] = json!(NOW);
    let bytes = file(json!([
        message("future", NOW + 1),
        expired,
        message("live", NOW - 300)
    ]));
    assert_eq!(shown(&bytes, mac("1"), &[]).as_deref(), Some("live"));
}

#[test]
fn messages_for_other_platforms_or_versions_do_not_show_or_hide_newer_ones() {
    let mut windows = message("windows", NOW - 10);
    windows["platforms"] = json!(["windows"]);
    let mut old_builds = message("old-builds", NOW - 20);
    old_builds["max_version"] = json!("20261102.2");
    let everyone = message("everyone", NOW - 30);
    let bytes = file(json!([windows, old_builds, everyone]));
    assert_eq!(
        shown(&bytes, mac("20261028.1"), &[]).as_deref(),
        Some("old-builds")
    );
    assert_eq!(
        shown(&bytes, mac("20261103.1"), &[]).as_deref(),
        Some("everyone")
    );
    // A version that does not read as one never matches a range.
    assert_eq!(shown(&bytes, mac("dev"), &[]).as_deref(), Some("everyone"));
    let windows_client = Client {
        platform: Platform::Windows,
        version: "20261209.1",
    };
    assert_eq!(
        shown(&bytes, windows_client, &[]).as_deref(),
        Some("windows")
    );
}

#[test]
fn unknown_levels_are_skipped_so_older_clients_keep_working() {
    let mut future = message("future-level", NOW - 1);
    future["level"] = json!("urgent");
    let bytes = file(json!([future, message("known", NOW - 2)]));
    assert_eq!(shown(&bytes, mac("1"), &[]).as_deref(), Some("known"));
}

#[test]
fn refuses_files_that_are_not_announcements() {
    let relays = br#"{"version":1,"serial":1,"expires":2,"relays":[]}"#;
    assert!(matches!(Announcements::parse(relays), Err(Error::Json)));
    let mut other = serde_json::from_slice::<Value>(&file(json!([]))).unwrap();
    other["kind"] = json!("relays");
    let bytes = serde_json::to_vec(&other).unwrap();
    assert!(matches!(Announcements::parse(&bytes), Err(Error::Kind)));
    other["kind"] = json!(KIND);
    other["version"] = json!(2);
    let bytes = serde_json::to_vec(&other).unwrap();
    assert!(matches!(
        Announcements::parse(&bytes),
        Err(Error::FormatVersion { version: 2 })
    ));
}

#[test]
fn refuses_oversized_or_unprintable_content() {
    let too_many: Vec<_> = (0..=MAX_MESSAGES)
        .map(|index| message(&format!("m{index}"), NOW))
        .collect();
    assert!(matches!(
        Announcements::parse(&file(json!(too_many))),
        Err(Error::TooMany)
    ));
    assert!(matches!(
        Announcements::parse(&vec![b' '; MAX_BYTES + 1]),
        Err(Error::TooLarge)
    ));
    for (field, value) in [
        ("title", json!("x".repeat(MAX_TITLE + 1))),
        ("title", json!("   ")),
        ("title", json!("bell\u{7}")),
        ("body", json!("x".repeat(MAX_BODY + 1))),
        ("body", json!("escape \u{1b}[31m")),
    ] {
        let mut bad = message("bad", NOW);
        bad[field] = value;
        assert!(
            matches!(
                Announcements::parse(&file(json!([bad]))),
                Err(Error::Text { index: 0, .. })
            ),
            "{field}"
        );
    }
    for id in ["", "has space", "slash/es", &"x".repeat(MAX_ID + 1)] {
        let bad = message(id, NOW);
        assert!(
            matches!(
                Announcements::parse(&file(json!([bad]))),
                Err(Error::Id { index: 0 })
            ),
            "{id:?}"
        );
    }
    let mut bad = message("bad", NOW);
    bad["max_version"] = json!("latest");
    assert!(matches!(
        Announcements::parse(&file(json!([bad]))),
        Err(Error::Version { index: 0, .. })
    ));
}

#[test]
fn links_go_only_to_sheprd_hosts_over_https() {
    for url in [
        "https://sheprd.org",
        "https://sheprd.org/docs/relays/",
        "https://SHEPRD.org/?a=b",
        "https://docs.sheprd.org/x",
        "https://github.com/sheprd-labs/sheprd/releases",
        "https://github.com/sheprd-labs/sheprd/releases?q=a/../b#x/../y",
        "https://github.com/sheprd-labs/sheprd/blob/main/a.b..c",
    ] {
        assert!(allowed_link(url), "{url}");
    }
    for url in [
        "http://sheprd.org/",
        "https://sheprd.org.evil.com/",
        "https://evilsheprd.org/",
        "https://sheprd.org@evil.com/",
        "https://evil.com/#sheprd.org",
        "https://github.com/evil/sheprd",
        "https://github.com/sheprd-labs",
        "https://github.com/sheprd-labs/../attacker/phish",
        "https://github.com/sheprd-labs/./../attacker",
        "https://github.com/sheprd-labs/sheprd/../../attacker",
        "https://github.com/sheprd-labs/%2e%2e/attacker",
        "https://github.com/sheprd-labs/%2E./attacker",
        "https://github.com/sheprd-labs/..%2fattacker",
        "https://github.com/sheprd-labs/..\\attacker",
        "https://github.com/sheprd-labs\\..\\attacker",
        "https://.sheprd.org/",
        "https://sheprd.org:8443/",
        "https://sheprd.org/a b",
        "javascript:alert(1)",
    ] {
        assert!(!allowed_link(url), "{url}");
    }
    let mut bad = message("bad", NOW);
    bad["link"] = json!({ "label": "Go", "url": "https://evil.com/" });
    assert!(matches!(
        Announcements::parse(&file(json!([bad]))),
        Err(Error::Link { index: 0 })
    ));
}

#[test]
fn versions_compare_number_by_number() {
    let v = |text| Version::parse(text).unwrap();
    assert!(v("20261102.2") < v("20261103.1"));
    assert!(v("20261103.10") > v("20261103.9"));
    assert_eq!(v("1.0"), v("1"));
    assert_eq!(v("v20261209.1").to_string(), "20261209.1");
    for bad in ["", "dev", "1..2", "1.2.3.4.5", "-1", "1.x"] {
        assert_eq!(Version::parse(bad), None, "{bad:?}");
    }
}

#[test]
fn takes_a_file_only_when_signed_unexpired_and_not_replayed() {
    let bytes = file(json!([message("a", NOW - 1)]));
    let signed = Announcements::vouched(&bytes, Some(Signer::Actions), NOW, None).unwrap();
    assert_eq!(signed.signer, Signer::Actions);
    assert_eq!(signed.announcements.serial, NOW - 10);
    // Kept serials at or below this file's are fine; a newer one is not.
    assert!(Announcements::vouched(&bytes, Some(Signer::Actions), NOW, Some(NOW - 10)).is_ok());
    assert!(matches!(
        Announcements::vouched(&bytes, Some(Signer::Actions), NOW, Some(NOW - 9)),
        Err(Error::Stale { .. })
    ));
    assert!(matches!(
        Announcements::vouched(&bytes, Some(Signer::Maintainer), NOW + 86_400, None),
        Err(Error::Expired { .. })
    ));
    assert!(matches!(
        Announcements::vouched(&bytes, None, NOW, None),
        Err(Error::Unsigned)
    ));
}

#[test]
fn unsigned_or_forged_signatures_are_refused() {
    let bytes = file(json!([message("a", NOW - 1)]));
    let forged = [7u8; 64];
    for signatures in [
        Signatures::default(),
        Signatures {
            ed25519: Some(&forged),
            openpgp: Some(b"-----BEGIN PGP SIGNATURE-----\nnope\n-----END PGP SIGNATURE-----\n"),
        },
    ] {
        assert!(matches!(
            Announcements::verify(&bytes, signatures, NOW, None),
            Err(Error::Unsigned)
        ));
    }
}
