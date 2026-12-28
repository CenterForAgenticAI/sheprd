use super::*;
use sheprd_remote_control::{control::RelayState, relay_label::RelayLabel};

#[test]
fn status_says_how_each_relay_stands_in_text_and_json() {
    let mut status = status();
    status.relays.insert(
        "https://sfo3.relay.example.org".into(),
        RelayState::Listening { rtt_ms: Some(42) }.into(),
    );
    status.relays.insert(
        "https://fra1.relay.example.org".into(),
        RelayState::Failed {
            error: "the relay could not be reached".into(),
        }
        .into(),
    );
    let output = remote::output(&Reply::Status {
        enabled: true,
        status: Some(Box::new(status)),
        error: None,
    })
    .unwrap();
    assert!(
        output
            .text
            .contains("Relay: https://sfo3.relay.example.org — listening, 42 ms")
    );
    assert!(output.text.contains(
        "Relay: https://fra1.relay.example.org — failed: the relay could not be reached"
    ));
    assert_eq!(
        output.json["status"]["relays"]["https://sfo3.relay.example.org"]["state"],
        "listening"
    );
    assert_eq!(
        output.json["status"]["relays"]["https://sfo3.relay.example.org"]["rtt_ms"],
        42
    );
}

#[test]
fn status_names_a_labelled_relay_with_its_description_and_tags() {
    let mut status = status();
    let mut fra3: sheprd_remote_control::control::RelayStatus =
        RelayState::Listening { rtt_ms: Some(42) }.into();
    fra3.label = RelayLabel {
        description: Some("not for public use".into()),
        name: Some("fra3".into()),
        tags: vec!["eu".into(), "private".into()],
    };
    status
        .relays
        .insert("https://fra3.example.org".into(), fra3);
    let output = remote::output(&Reply::Status {
        enabled: true,
        status: Some(Box::new(status)),
        error: None,
    })
    .unwrap();
    assert!(output.text.ends_with(
        "Relay: fra3 (https://fra3.example.org) — listening, 42 ms\n  not for public use\n  Tags: eu, private"
    ));
    let relay = &output.json["status"]["relays"]["https://fra3.example.org"];
    assert_eq!(relay["state"], "listening");
    assert_eq!(relay["rtt_ms"], 42);
    assert_eq!(relay["name"], "fra3");
    assert_eq!(relay["description"], "not for public use");
    assert_eq!(relay["tags"], serde_json::json!(["eu", "private"]));
}

#[test]
fn status_names_the_web_share_and_why_it_waits() {
    use sheprd_remote_control::control::WebShareState;
    let text = |web: WebShareState| {
        let mut status = status();
        status.web = Some(Box::new(web));
        remote::output(&Reply::Status {
            enabled: true,
            status: Some(Box::new(status)),
            error: None,
        })
        .unwrap()
        .text
        .lines()
        .last()
        .unwrap()
        .to_owned()
    };
    let url = "https://k7q2m9xw.abcdefghijklmnop.fra1.sheprd-relay.dev/".to_owned();
    assert_eq!(
        text(WebShareState::Ready {
            url: url.clone(),
            expires: 1,
            warning: None,
        }),
        format!("Web share: {url}")
    );
    assert_eq!(
        text(WebShareState::Ready {
            url: url.clone(),
            expires: 1,
            warning: Some("1 unexpected certificate in Certificate Transparency".into()),
        }),
        format!("Web share: {url} — warning: 1 unexpected certificate in Certificate Transparency")
    );
    assert_eq!(
        text(WebShareState::Issuing { url: url.clone() }),
        format!("Web share: {url} — getting its certificate")
    );
    assert_eq!(
        text(WebShareState::NoZone {
            relay: "https://relay.example.org".into()
        }),
        "Web share: https://relay.example.org offers no web shares"
    );
    assert_eq!(
        text(WebShareState::Failed {
            url: Some(url.clone()),
            error: "the ACME CA refused or failed".into()
        }),
        format!("Web share: {url} — failed: the ACME CA refused or failed")
    );
}

#[test]
fn webhooks_say_when_the_relay_can_read_them_or_takes_none() {
    use sheprd_remote_control::control::WebShareState;
    let text = |hooks: WebShareState| {
        let mut status = status();
        status.hooks = Some(Box::new(hooks));
        let reply = Reply::Status {
            enabled: true,
            status: Some(Box::new(status)),
            error: None,
        };
        let output = remote::output(&reply).unwrap();
        output.text.lines().last().unwrap().to_owned()
    };
    let url = "https://relay.example.org/hooks/ROUTE/SECRET/h/".to_owned();
    assert_eq!(
        text(WebShareState::Relayed { url: url.clone() }),
        format!("Webhooks: {url} — the relay can read them as it passes them on")
    );
    assert_eq!(
        text(WebShareState::NoZone {
            relay: "https://relay.example.org".into()
        }),
        "Webhooks: https://relay.example.org does not take webhooks"
    );
}

#[test]
fn status_says_when_a_relay_is_reached_without_udp() {
    let mut status = status();
    let mut relay: sheprd_remote_control::control::RelayStatus =
        RelayState::Listening { rtt_ms: None }.into();
    relay.websocket = true;
    status
        .relays
        .insert("https://fra1.relay.example.org".into(), relay);
    let output = remote::output(&Reply::Status {
        enabled: true,
        status: Some(Box::new(status)),
        error: None,
    })
    .unwrap();
    assert!(output.text.contains(
        "Relay: https://fra1.relay.example.org — listening, over WebSockets as QUIC does not get through, checking its web certificate but no pin"
    ));
    assert_eq!(
        output.json["status"]["relays"]["https://fra1.relay.example.org"]["websocket"],
        true
    );
}
