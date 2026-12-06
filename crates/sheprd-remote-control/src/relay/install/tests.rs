#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn relays() -> (tempfile::TempDir, Relays) {
    let dir = tempfile::tempdir().unwrap();
    let relays = Relays::load(dir.path(), Vec::new()).unwrap();
    (dir, relays)
}

#[test]
fn a_files_link_is_its_own_and_lasts_across_restarts() {
    let (dir, relays) = relays();
    let one = relays.install_secret("a-Sheprd.ipa");
    assert_eq!(one, relays.install_secret("a-Sheprd.ipa"));
    assert_ne!(one, relays.install_secret("b-Sheprd.ipa"));
    let again = Relays::load(dir.path(), Vec::new()).unwrap();
    assert_eq!(one, again.install_secret("a-Sheprd.ipa"));
    // Another computer's links to the same file differ.
    let (_other_dir, other) = self::relays();
    assert_ne!(one, other.install_secret("a-Sheprd.ipa"));
}

#[test]
fn an_open_link_names_its_dial_key_until_more_close_it() {
    let (_dir, relays) = relays();
    assert!(relays.install_keys().is_empty());
    let changed = relays.changed.subscribe();
    let (route, secret) = relays.open_install("a-Sheprd.ipa");
    assert_eq!(route, relays.keys.route());
    assert!(changed.has_changed().unwrap());
    let key = sheprd_relay::client::public(&sheprd_relay::route::install_dial_key(&secret));
    assert_eq!(relays.install_keys(), vec![key]);
    assert_eq!(relays.install_file(&key).as_deref(), Some("a-Sheprd.ipa"));
    // Asking again keeps one link.
    relays.open_install("a-Sheprd.ipa");
    assert_eq!(relays.install_keys().len(), 1);
    for n in 0..MAX_OPEN {
        relays.open_install(&format!("{n}-Other.ipa"));
    }
    assert_eq!(relays.install_keys().len(), MAX_OPEN);
    assert_eq!(relays.install_file(&key), None);
    assert!(!relays.install_keys().contains(&key));
}

#[test]
fn links_are_given_on_the_nearest_relay_that_serves_them() {
    let (_dir, relays) = relays();
    let app = App {
        bundle: "so.pen.app".into(),
        version: "1.0".into(),
        title: "App".into(),
    };
    assert_eq!(relays.install_link("a-App.ipa", &app, Duration::ZERO), None);
    // A link no relay could serve does not stay open.
    assert!(relays.install_keys().is_empty());
    let far = Endpoint::parse("https://far.example").unwrap();
    let near = Endpoint::parse("https://near.example/relay").unwrap();
    let plain = Endpoint::parse("https://plain.example").unwrap();
    relays.set_install_links(&far, Some(true));
    relays.set_install_links(&near, Some(true));
    relays.set_install_links(&plain, Some(false));
    relays.set_rtt(&far, Some(Duration::from_millis(80)));
    relays.set_rtt(&near, Some(Duration::from_millis(20)));
    relays.set_rtt(&plain, Some(Duration::from_millis(1)));
    let link = relays
        .install_link("a-App.ipa", &app, Duration::ZERO)
        .unwrap();
    let secret = URL_SAFE_NO_PAD.encode(relays.install_secret("a-App.ipa"));
    let route = relays.keys.route();
    assert_eq!(
        link.page,
        format!("https://near.example/relay/install/{route}/{secret}?b=so.pen.app&v=1.0&t=App")
    );
    let manifest = format!(
        "https://near.example/relay/install/{route}/{secret}/manifest.plist?b=so.pen.app&v=1.0&t=App"
    );
    assert_eq!(
        link.install,
        sheprd_relay::install::itms_services(&manifest)
    );
    relays.set_install_links(&near, None);
    assert!(
        relays
            .install_link("a-App.ipa", &app, Duration::ZERO)
            .unwrap()
            .page
            .starts_with("https://far.example/install/")
    );
}

#[tokio::test]
async fn a_fetch_gets_the_files_length_and_bytes_or_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Sheprd.ipa");
    std::fs::write(&source, b"PK an app").unwrap();
    let url = crate::app::shared_files::publish(dir.path(), &source).unwrap();
    let key = crate::app::shared_files::link_key(&url).unwrap().to_owned();
    let (mut ours, theirs) = tokio::io::duplex(1024);
    send(dir.path(), &key, theirs).await.unwrap();
    let mut got = Vec::new();
    ours.read_to_end(&mut got).await.unwrap();
    assert_eq!(&got[..8], &9u64.to_be_bytes());
    assert_eq!(&got[8..], b"PK an app");

    let (mut ours, theirs) = tokio::io::duplex(1024);
    let gone = "00000000-0000-0000-0000-000000000000-Gone.ipa";
    send(dir.path(), gone, theirs).await.unwrap();
    let mut got = Vec::new();
    ours.read_to_end(&mut got).await.unwrap();
    assert_eq!(got, 0u64.to_be_bytes());
}
