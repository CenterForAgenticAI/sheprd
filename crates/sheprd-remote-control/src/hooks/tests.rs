#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn only_a_sheprd_hooks_url_names_a_computer() {
    let token = "t".repeat(TOKEN_LEN);
    let host = "abcdefghij.aaaabbbbccccdddd.zone.test";
    assert_eq!(
        url_host(&format!(
            "https://ABCDEFGHIJ.aaaabbbbccccdddd.zone.test/h/{token}"
        )),
        Some(host.to_owned())
    );
    for url in [
        format!("http://{host}/h/{token}"),
        format!("https://{host}/h/{token}?x=1"),
        format!("https://{host}/h/short"),
        format!("https://{host}:8443/h/{token}"),
        format!("https://me:pass@{host}/h/{token}"),
        format!("https://ci.example.com/h/{token}"),
        format!("https://abcdefghij.example.com/h/{token}"),
        format!("https://abcdefghij.aaaabbbbccccdddd/h/{token}"),
    ] {
        assert_eq!(url_host(&url), None, "{url}");
    }
}

#[test]
fn a_hooks_url_on_a_relay_names_the_computer_without_its_secret() {
    let (route, secret, token) = ("R".repeat(42) + "A", "s".repeat(43), "t".repeat(43));
    let url = |relay: &str| format!("https://{relay}/hooks/{route}/{secret}/h/{token}");
    for relay in [
        "relay.test",
        "relay.test:8443",
        "relay.test/acme",
        // A relay may sit under a path that reads like a webhooks address.
        "relay.test/hooks",
        "relay.test/hooks/team",
    ] {
        let host = url_host(&url(relay)).unwrap();
        assert_eq!(host, format!("{relay}/hooks/{route}"));
        assert!(valid_host(&host));
    }
    // A route's letters keep their case; a relay's name has none.
    assert_eq!(url_host(&url("RELAY.test")), url_host(&url("relay.test")));
    for url in [
        format!("http://relay.test/hooks/{route}/{secret}/h/{token}"),
        format!("https://relay.test/hooks/{route}/h/{token}"),
        format!("https://relay.test/hooks/{route}/short/h/{token}"),
        format!("https://relay.test/hooks/short/{secret}/h/{token}"),
        format!("https://me:pass@relay.test/hooks/{route}/{secret}/h/{token}"),
        format!("https://relay.test/hooks/{route}/{secret}/h/{token}?x=1"),
    ] {
        assert_eq!(url_host(&url), None, "{url}");
    }
    assert!(!valid_host(&format!("relay.test/hooks/{route}/{secret}")));
}
