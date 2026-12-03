use super::*;
use std::collections::BTreeMap;

fn peer(id: &str, label: &str, target: &str) -> PeerHost {
    PeerHost {
        id: id.into(),
        label: label.into(),
        target: ConnectTarget::Ssh {
            target: target.into(),
            session: "default".into(),
        },
    }
}

fn catalog_json(hosts: serde_json::Value) -> Vec<u8> {
    serde_json::json!({
        "version": 1,
        "ssh": hosts,
    })
    .to_string()
    .into_bytes()
}

#[test]
fn parses_enabled_saved_hosts_and_drops_disabled_or_malformed() {
    let m4max = peer("ssh:m4", "m4max", "penso@m4max");
    let raw = catalog_json(serde_json::json!([
        {
            "id": "0123456789abcdef0123456789abcdef",
            "label": "Studio",
            "target": "penso@studio",
            "session": "default",
            "enabled": true
        },
        {
            "id": "abcdef0123456789abcdef0123456789",
            "label": "Disabled",
            "target": "penso@disabled",
            "session": "default",
            "enabled": false
        },
        {
            "id": "not-a-valid-id",
            "label": "Bad",
            "target": "penso@bad",
            "session": "default",
            "enabled": true
        },
        {
            "id": "11111111111111111111111111111111",
            "label": "OptionInject",
            "target": "-oProxyCommand=evil",
            "session": "default",
            "enabled": true
        }
    ]));
    let parsed = parse_peer_catalog(&raw, &m4max);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].label, "Studio");
    assert_eq!(parsed[0].target, "penso@studio");
    assert_eq!(parsed[0].via_label, "m4max");
}

#[test]
fn filters_self_and_already_saved_hosts_and_deduplicates_across_peers() {
    let mut known = KnownLocal::from_endpoints(
        "macbook",
        [
            "penso@m4max.local",
            "penso@r-1111222233334444.sheprd.invalid",
            "penso@r-5555666677778888.sheprd.invalid",
        ],
    );
    known.add_self_route_id("aaaa1111bbbb2222");

    let m4max = peer("ssh:m4", "m4max", "penso@m4max.local");
    let work = peer(
        "ssh:work",
        "workbox",
        "penso@r-1111222233334444.sheprd.invalid",
    );

    let from_m4max = vec![
        // Self by hostname -> excluded
        DiscoveredHost {
            via_id: m4max.id.clone(),
            via_label: m4max.label.clone(),
            via_target: m4max.target.clone(),
            profile_id: "a".repeat(32),
            label: "MacBook".into(),
            target: "penso@macbook.local".into(),
            session: "default".into(),
        },
        // Self by relay route id -> excluded
        DiscoveredHost {
            via_id: m4max.id.clone(),
            via_label: m4max.label.clone(),
            via_target: m4max.target.clone(),
            profile_id: "b".repeat(32),
            label: "Laptop".into(),
            target: "penso@r-aaaa1111bbbb2222.sheprd.invalid".into(),
            session: "default".into(),
        },
        // Already saved via relay (matched by exact relay route id) -> excluded
        DiscoveredHost {
            via_id: m4max.id.clone(),
            via_label: m4max.label.clone(),
            via_target: m4max.target.clone(),
            profile_id: "c".repeat(32),
            label: "Dev".into(),
            target: "penso@r-5555666677778888.sheprd.invalid".into(),
            session: "default".into(),
        },
        // New host studio -> included
        DiscoveredHost {
            via_id: m4max.id.clone(),
            via_label: m4max.label.clone(),
            via_target: m4max.target.clone(),
            profile_id: "d".repeat(32),
            label: "Studio".into(),
            target: "penso@studio".into(),
            session: "default".into(),
        },
    ];

    let from_work = vec![
        // Duplicate of studio from another peer (same user + local hostname) -> deduplicated
        DiscoveredHost {
            via_id: work.id.clone(),
            via_label: work.label.clone(),
            via_target: work.target.clone(),
            profile_id: "e".repeat(32),
            label: "Mac Studio".into(),
            target: "penso@studio.local".into(),
            session: "default".into(),
        },
        // Already saved m4max -> excluded
        DiscoveredHost {
            via_id: work.id.clone(),
            via_label: work.label.clone(),
            via_target: work.target.clone(),
            profile_id: "f".repeat(32),
            label: "M4 Max".into(),
            target: "penso@m4max".into(),
            session: "default".into(),
        },
        // Distinct new host -> included
        DiscoveredHost {
            via_id: work.id.clone(),
            via_label: work.label.clone(),
            via_target: work.target.clone(),
            profile_id: "0".repeat(32),
            label: "Alpha".into(),
            target: "penso@alpha.example.com".into(),
            session: "default".into(),
        },
    ];

    let mut merged = Vec::new();
    merge_discovered(&mut merged, &known, from_m4max);
    merge_discovered(&mut merged, &known, from_work);

    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].label, "Alpha");
    assert_eq!(merged[0].via_label, "workbox");
    assert_eq!(merged[1].label, "Studio");
    assert_eq!(merged[1].via_label, "m4max");
}

#[test]
fn matching_display_labels_never_hide_distinct_targets() {
    // A saved relay host must not hide an unsaved direct host or a different
    // relay host just because they share a display label like "Production".
    let known = KnownLocal::from_endpoints("macbook", ["penso@r-1111222233334444.sheprd.invalid"]);
    let peer_a = peer("ssh:a", "m4max", "penso@m4max.local");
    let peer_b = peer("ssh:b", "workbox", "penso@workbox.local");

    let mut merged = Vec::new();
    merge_discovered(
        &mut merged,
        &known,
        vec![
            DiscoveredHost {
                via_id: peer_a.id.clone(),
                via_label: peer_a.label.clone(),
                via_target: peer_a.target.clone(),
                profile_id: "1".repeat(32),
                label: "Production".into(),
                target: "deploy@prod-us.example.com".into(),
                session: "default".into(),
            },
            DiscoveredHost {
                via_id: peer_a.id.clone(),
                via_label: peer_a.label.clone(),
                via_target: peer_a.target.clone(),
                profile_id: "2".repeat(32),
                label: "Production".into(),
                target: "deploy@r-9999888877776666.sheprd.invalid".into(),
                session: "default".into(),
            },
        ],
    );
    merge_discovered(
        &mut merged,
        &known,
        vec![
            DiscoveredHost {
                via_id: peer_b.id.clone(),
                via_label: peer_b.label.clone(),
                via_target: peer_b.target.clone(),
                profile_id: "3".repeat(32),
                label: "Production".into(),
                target: "deploy@prod-eu.example.com".into(),
                session: "default".into(),
            },
            // Same target host but different SSH user -> distinct account, kept.
            DiscoveredHost {
                via_id: peer_b.id.clone(),
                via_label: peer_b.label.clone(),
                via_target: peer_b.target.clone(),
                profile_id: "4".repeat(32),
                label: "Production".into(),
                target: "admin@prod-us.example.com".into(),
                session: "default".into(),
            },
        ],
    );
    assert_eq!(merged.len(), 4);
}

#[test]
fn hop_script_uses_relay_connect_only_for_relay_targets() {
    let direct = hop_enroll_script(
        "penso@studio",
        "DIAL",
        "TUNNEL",
        "ssh-ed25519 AAAA",
        "Laptop",
    );
    assert!(!direct.contains("relay-connect"));
    assert!(direct.contains("StrictHostKeyChecking=yes"));
    assert!(direct.contains("'penso@studio'"));

    let relay = hop_enroll_script(
        "penso@r-0123456789abcdef.sheprd.invalid",
        "DIAL",
        "TUNNEL",
        "ssh-ed25519 AAAA",
        "Laptop",
    );
    assert!(relay.contains("relay-connect"));
    assert!(relay.contains("known_hosts.d/%h"));
    assert!(relay.contains("'penso@r-0123456789abcdef.sheprd.invalid'"));
}

#[test]
fn parses_daemon_enrolled_and_agent_status_and_errors() {
    let daemon_json = serde_json::json!({
        "computer": "Studio",
        "identity": "id",
        "relays": ["https://relay.example"],
        "route": "route",
        "user": "penso",
        "host_keys": ["ssh-ed25519 AAAA"]
    })
    .to_string();
    let enrolled = parse_enroll_output(daemon_json.as_bytes(), "studio", "m4max").unwrap();
    assert_eq!(enrolled.computer, "Studio");
    assert_eq!(enrolled.user, "penso");

    let mut relays = BTreeMap::new();
    relays.insert("https://a.example".to_owned(), RelayState::Listening);
    relays.insert(
        "https://b.example".to_owned(),
        RelayState::Failed {
            error: "down".into(),
        },
    );
    let agent_report = AgentReport {
        authorized: 1,
        fleet: None,
        identity: "id".into(),
        relays,
        route: "route".into(),
        running: true,
        ssh_host_keys: vec!["ssh-ed25519 AAAA".into()],
        version: "0.1.0".into(),
    };
    let agent_json = serde_json::json!({
        "agent_status": agent_report,
        "user": "penso",
        "computer": "studio-box"
    })
    .to_string();
    let enrolled = parse_enroll_output(agent_json.as_bytes(), "studio", "m4max").unwrap();
    assert_eq!(enrolled.computer, "studio-box");
    assert_eq!(enrolled.relays, vec!["https://a.example"]);

    let outdated = parse_enroll_output(br#"{"error":"outdated"}"#, "studio", "m4max").unwrap_err();
    assert!(outdated.contains("studio"));
    assert!(outdated.contains("m4max"));

    let no_relay = parse_enroll_output(
        br#"{"error":"daemon","message":"this computer listens on no relay"}"#,
        "studio",
        "m4max",
    )
    .unwrap_err();
    assert!(no_relay.contains("studio"));
}
