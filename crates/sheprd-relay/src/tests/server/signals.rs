//! What the metrics say of real sessions and refusals, and what they
//! never say.

use super::*;
use std::collections::{HashMap, HashSet};

/// The value of the series `name`, labels included.
fn value(text: &str, name: &str) -> f64 {
    let line = text
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(' '));
    let line = line.unwrap_or_else(|| panic!("missing {name}"));
    line.parse().unwrap()
}

/// Waits until the relay has cleared a session, which it does just after
/// its sockets close.
async fn settled(hub: &Hub) -> String {
    for _ in 0..200 {
        let text = hub.exposition();
        if value(&text, "sheprd_relay_session_duration_seconds_count") > 0.0 {
            return text;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the session never ended");
}

#[tokio::test]
async fn a_session_is_measured_and_nobody_in_it_is_named() {
    let (address, hub) = start(&options(Limits::default())).await;
    let (mut listener, route) = listen(address, &signing_key(1), None).await;
    let (mut dialer, mut accepted) = session(address, &mut listener, &route).await;
    dialer
        .send(Frame::Binary(b"a private payload".to_vec().into()))
        .await
        .unwrap();
    assert!(next(&mut accepted).await.is_some());
    dialer.close(None).await.unwrap();
    let text = settled(&hub).await;
    for (name, expected) in [
        ("sheprd_relay_sessions_started_total", 1.0),
        ("sheprd_relay_session_setup_duration_seconds_count", 1.0),
        (
            "sheprd_relay_session_bytes_sum{direction=\"from_dialer\"}",
            17.0,
        ),
        (
            "sheprd_relay_session_bytes_count{direction=\"from_listener\"}",
            1.0,
        ),
        // The listener's and the dialer's challenges.
        (
            "sheprd_relay_handshake_duration_seconds_count{outcome=\"completed\"}",
            2.0,
        ),
        (
            "sheprd_relay_connections_total{kind=\"dial\",outcome=\"accepted\"}",
            1.0,
        ),
        ("sheprd_relay_web_sessions", 0.0),
        ("sheprd_relay_capacity{resource=\"sessions\"}", 5_000.0),
        ("sheprd_relay_queue_depth{queue=\"accept\"}", 0.0),
        ("sheprd_relay_queue_depth{queue=\"notify\"}", 0.0),
    ] {
        assert_eq!(value(&text, name), expected, "{name}");
    }
    let key = URL_SAFE_NO_PAD.encode(public(&phone()));
    for private in ["127.0.0.1", &route, &key, "private payload", TOKEN] {
        assert!(!text.contains(private), "{private} is in the metrics");
    }
}

#[tokio::test]
async fn refusals_say_why() {
    let limits = Limits {
        max_sessions_per_route: 1,
        ..Limits::default()
    };
    let (address, hub) = start(&options(limits)).await;
    let (mut listener, route) = listen(address, &signing_key(2), None).await;
    let held = session(address, &mut listener, &route).await;
    let (_, busy) = dial_as(address, &route, &phone()).await;
    assert_eq!(busy, Status::Busy);
    let (_, unknown) = dial_as(address, &route, &signing_key(3)).await;
    assert_eq!(unknown, Status::Offline);
    // Bytes that are no hello.
    let mut stranger = connect(address, "/v1/listen").await.unwrap();
    challenge(&mut stranger).await;
    stranger.send(Frame::Text("{".into())).await.unwrap();
    close_code(&mut stranger).await;
    let text = hub.exposition();
    for name in [
        "sheprd_relay_refusals_total{reason=\"sessions_per_route\"}",
        "sheprd_relay_auth_failures_total{reason=\"dial_key\"}",
        "sheprd_relay_handshake_failures_total{reason=\"malformed\"}",
        "sheprd_relay_handshake_duration_seconds_count{outcome=\"failed\"}",
    ] {
        assert_eq!(value(&text, name), 1.0, "{name}");
    }
    drop(held);
}

#[test]
fn an_unlimited_resource_has_no_capacity() {
    let limits = Limits {
        total_bandwidth: 0,
        ..Limits::default()
    };
    let text = Hub::new(limits, crate::hub::Access::Open).exposition();
    assert!(!text.contains("capacity{resource=\"bandwidth_bytes_per_second\"}"));
    assert!(text.contains("capacity{resource=\"connections\"} 10000"));
}

/// Every label a series may carry, with how many values it may take. A new
/// label is added here only when its values are fixed in the code.
const LABELS: &[(&str, usize)] = &[
    ("commit", 1),
    ("direction", 2),
    ("kind", 9),
    ("le", 60),
    ("limit", 6),
    ("offense", 6),
    ("outcome", 30),
    ("queue", 2),
    ("reason", 40),
    ("resource", 12),
    ("scope", 3),
    ("stage", 8),
    ("version", 1),
    ("window", 2),
];

#[test]
fn the_exposition_is_well_formed_and_its_labels_are_bounded() {
    let text = Hub::new(Limits::default(), crate::hub::Access::Open).exposition();
    let mut kinds = HashMap::new();
    let mut series = HashSet::new();
    let mut values: HashMap<&str, HashSet<&str>> = HashMap::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("# TYPE ") {
            let (name, kind) = rest.split_once(' ').unwrap();
            assert!(kinds.insert(name, kind).is_none(), "{name} is typed twice");
            assert_eq!(name.ends_with("_total"), kind == "counter", "{name}");
            continue;
        }
        if line.starts_with("# HELP ") {
            continue;
        }
        let (key, number) = line.rsplit_once(' ').unwrap();
        assert!(number.parse::<f64>().unwrap() >= 0.0, "{line}");
        assert!(series.insert(key), "{key} is given twice");
        let (name, labels) = key.split_once('{').unwrap_or((key, "}"));
        let family = ["_bucket", "_sum", "_count"]
            .iter()
            .filter_map(|end| name.strip_suffix(end))
            .find(|name| kinds.get(name) == Some(&"histogram"))
            .unwrap_or(name);
        assert!(kinds.contains_key(family), "{name} has no type");
        for label in labels.trim_end_matches('}').split(',') {
            if let Some((label, value)) = label.split_once('=') {
                values.entry(label).or_default().insert(value);
            }
        }
    }
    for (label, seen) in values {
        let most = LABELS.iter().find(|(known, _)| *known == label);
        let (_, most) = most.unwrap_or_else(|| panic!("{label} is not a known label"));
        assert!(seen.len() <= *most, "{label} takes {} values", seen.len());
    }
}

/// Each family's name is in the catalog people build dashboards from. A crate
/// taken out of its repository has no catalog to check.
#[test]
fn every_family_is_in_the_catalog() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/metrics.md");
    let Ok(catalog) = std::fs::read_to_string(path) else {
        return;
    };
    let text = Hub::new(Limits::default(), crate::hub::Access::Open).exposition();
    for line in text.lines() {
        let Some(name) = line
            .strip_prefix("# TYPE ")
            .and_then(|rest| rest.split(' ').next())
        else {
            continue;
        };
        // The deprecated names are described by the ones they alias.
        let name = name.replace("sheprd_relay_", "relay_");
        assert!(
            catalog.contains(&format!("`{name}`")),
            "docs/metrics.md lacks {name}"
        );
    }
}
