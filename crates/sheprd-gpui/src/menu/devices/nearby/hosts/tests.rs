use super::enroll::{
    InspectedHost, extract_sha256_fingerprint, hop_enroll_script, hop_inspect_script,
    matches_confirmed_fingerprint, parse_enroll_output, parse_inspect_output,
    ssh_keygen_lookup_host, validate_confirmed_enrolled, validate_inspected,
};
use super::*;
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use sheprd_remote_control::control::desktop::{DesktopAttestation, DesktopEnrolled, DesktopKeys};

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
        // New relay host studio -> included
        DiscoveredHost {
            via_id: m4max.id.clone(),
            via_label: m4max.label.clone(),
            via_target: m4max.target.clone(),
            profile_id: "d".repeat(32),
            label: "Studio".into(),
            target: "penso@r-9999000011112222.sheprd.invalid".into(),
            session: "default".into(),
        },
        // Second session on same peer for same direct SSH host/port -> deduplicated
        DiscoveredHost {
            via_id: m4max.id.clone(),
            via_label: m4max.label.clone(),
            via_target: m4max.target.clone(),
            profile_id: "1".repeat(32),
            label: "Lab".into(),
            target: "penso@192.168.1.10".into(),
            session: "main".into(),
        },
        DiscoveredHost {
            via_id: m4max.id.clone(),
            via_label: m4max.label.clone(),
            via_target: m4max.target.clone(),
            profile_id: "2".repeat(32),
            label: "Lab 2".into(),
            target: "penso@192.168.1.10:22".into(),
            session: "other".into(),
        },
        // Different port on the same peer and IP -> distinct host, kept separate
        DiscoveredHost {
            via_id: m4max.id.clone(),
            via_label: m4max.label.clone(),
            via_target: m4max.target.clone(),
            profile_id: "3".repeat(32),
            label: "Lab Alt".into(),
            target: "penso@192.168.1.10:2222".into(),
            session: "default".into(),
        },
    ];

    let from_work = vec![
        // Duplicate of studio by globally unique relay route id -> deduplicated across peers
        DiscoveredHost {
            via_id: work.id.clone(),
            via_label: work.label.clone(),
            via_target: work.target.clone(),
            profile_id: "e".repeat(32),
            label: "Mac Studio".into(),
            target: "penso@r-9999000011112222.sheprd.invalid".into(),
            session: "default".into(),
        },
        // Same private IP on a different peer's network -> distinct host, kept separate
        DiscoveredHost {
            via_id: work.id.clone(),
            via_label: work.label.clone(),
            via_target: work.target.clone(),
            profile_id: "4".repeat(32),
            label: "Office Lab".into(),
            target: "penso@192.168.1.10".into(),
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

    let labels: Vec<(&str, &str)> = merged
        .iter()
        .map(|h| (h.label.as_str(), h.via_label.as_str()))
        .collect();
    assert_eq!(
        labels,
        vec![
            ("Alpha", "workbox"),
            ("Lab", "m4max"),
            ("Lab Alt", "m4max"),
            ("Office Lab", "workbox"),
            ("Studio", "m4max"),
        ]
    );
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
        EnrollService::Daemon,
        "DIAL",
        "TUNNEL",
        "ssh-ed25519 AAAA",
        "Laptop",
    );
    assert!(!direct.contains("relay-connect"));
    assert!(direct.contains("StrictHostKeyChecking=yes"));
    assert!(direct.contains("'penso@studio'"));
    assert!(direct.contains("desktop-enroll"));

    let relay = hop_enroll_script(
        "penso@r-0123456789abcdef.sheprd.invalid",
        EnrollService::Daemon,
        "DIAL",
        "TUNNEL",
        "ssh-ed25519 AAAA",
        "Laptop",
    );
    assert!(relay.contains("relay-connect"));
    assert!(relay.contains("known_hosts.d/%h"));
    assert!(relay.contains("'penso@r-0123456789abcdef.sheprd.invalid'"));
    assert!(relay.contains("desktop-enroll"));
    assert!(!relay.contains("sheprd-relay-agent"));

    let agent_relay = hop_enroll_script(
        "penso@r-0123456789abcdef.sheprd.invalid",
        EnrollService::Agent,
        "DIAL",
        "TUNNEL",
        "ssh-ed25519 AAAA",
        "Laptop",
    );
    assert!(agent_relay.contains("relay-connect"));
    assert!(agent_relay.contains("sheprd-relay-agent"));
    assert!(!agent_relay.contains("desktop-enroll"));
}

#[test]
fn hop_inspect_script_is_read_only_and_never_enrolls_or_writes_keys() {
    let direct = hop_inspect_script("penso@studio");
    assert!(!direct.contains("relay-connect"));
    assert!(direct.contains("StrictHostKeyChecking=yes"));
    assert!(direct.contains("ssh_host_ed25519_key.pub"));
    assert!(!direct.contains("authorize"));
    assert!(!direct.contains("authorized_keys"));
    assert!(!direct.contains("desktop-enroll 2>"));

    let relay = hop_inspect_script("penso@r-0123456789abcdef.sheprd.invalid");
    assert!(relay.contains("relay-connect"));
    assert!(relay.contains("known_hosts.d/%h"));
}

#[test]
fn ssh_keygen_lookup_host_formats_direct_targets_with_and_without_ports() {
    assert_eq!(
        ssh_keygen_lookup_host("penso@m4max.local").as_deref(),
        Some("m4max.local")
    );
    assert_eq!(
        ssh_keygen_lookup_host("ssh://penso@m4max.local:22").as_deref(),
        Some("m4max.local")
    );
    assert_eq!(
        ssh_keygen_lookup_host("penso@10.0.0.5:2222").as_deref(),
        Some("[10.0.0.5]:2222")
    );
    assert_eq!(
        ssh_keygen_lookup_host("penso@[2001:db8::1]:2222").as_deref(),
        Some("[2001:db8::1]:2222")
    );
    assert_eq!(ssh_keygen_lookup_host("-oProxyCommand=bad"), None);
}

#[test]
fn parses_inspect_and_enroll_outputs_and_errors() {
    let inspect_json = serde_json::json!({
        "daemon": "ready",
        "agent": "ready",
        "agent_route": "AGENT_ROUTE",
        "user": "penso",
        "computer": "Studio",
        "host_keys": ["ssh-ed25519 AAAA"]
    })
    .to_string();
    let inspected = parse_inspect_output(inspect_json.as_bytes(), "studio", "m4max").unwrap();
    assert_eq!(inspected.computer, "Studio");
    assert_eq!(inspected.user, "penso");
    assert_eq!(inspected.host_keys, vec!["ssh-ed25519 AAAA"]);
    assert!(inspected.daemon_ready);
    assert!(inspected.agent_ready);
    assert_eq!(inspected.agent_route.as_deref(), Some("AGENT_ROUTE"));

    assert!(parse_inspect_output(br#"{"error":"outdated"}"#, "studio", "m4max").is_err());
    assert!(parse_inspect_output(br#"{"error":"no_relay"}"#, "studio", "m4max").is_err());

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

    // Unattested legacy `agent_status` JSON shape is no longer accepted.
    let legacy_agent_json = serde_json::json!({
        "agent_status": {"running": true},
        "user": "penso",
        "computer": "studio-box"
    })
    .to_string();
    assert!(parse_enroll_output(legacy_agent_json.as_bytes(), "studio", "m4max").is_err());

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

#[test]
fn fingerprint_extraction_and_matching_accept_raw_and_ssh_keygen_lines() {
    let valid_digest = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    assert_eq!(
        extract_sha256_fingerprint(valid_digest).as_deref(),
        Some(valid_digest)
    );
    assert_eq!(
        extract_sha256_fingerprint(&format!("256 {valid_digest}= root@studio (ED25519)"))
            .as_deref(),
        Some(valid_digest)
    );
    assert_eq!(extract_sha256_fingerprint("SHA256:too-short"), None);
    assert_eq!(extract_sha256_fingerprint("not a fingerprint"), None);
}

#[test]
fn two_phase_validation_requires_confirmed_fingerprint_and_route_attestation() {
    let route_bytes = |prefix: [u8; 8]| -> (String, String) {
        let mut raw = [0u8; 32];
        raw[..8].copy_from_slice(&prefix);
        let id: String = prefix.iter().map(|b| format!("{b:02x}")).collect();
        (URL_SAFE_NO_PAD.encode(raw), id)
    };
    let ssh_key = |seed: u8| -> String {
        let blob = [
            &11u32.to_be_bytes()[..],
            b"ssh-ed25519",
            &32u32.to_be_bytes(),
            &[seed; 32],
        ]
        .concat();
        format!("ssh-ed25519 {}", STANDARD.encode(blob))
    };

    let (target_route, target_id) = route_bytes([0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]);
    let (peer_route, peer_id) = route_bytes([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x00, 0x11]);
    let (other_route, _) = route_bytes([0x99, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22]);
    let target_key = ssh_key(1);
    let peer_key = ssh_key(2);
    let other_key = ssh_key(3);

    let host = DiscoveredHost {
        via_id: "ssh:m4max".into(),
        via_label: "m4max".into(),
        via_target: ConnectTarget::Ssh {
            target: format!("penso@r-{peer_id}.sheprd.invalid"),
            session: "default".into(),
        },
        profile_id: "0123456789abcdef0123456789abcdef".into(),
        label: "Studio".into(),
        target: format!("penso@r-{target_id}.sheprd.invalid"),
        session: "default".into(),
    };
    let forbidden_keys: BTreeSet<String> = [peer_key.clone()].into_iter().collect();

    // Phase 1: valid inspection produces fingerprints; peer key or wrong user is refused.
    let inspected = InspectedHost {
        computer: "Studio".into(),
        user: "penso".into(),
        host_keys: vec![target_key.clone()],
        daemon_ready: true,
        agent_ready: true,
        agent_route: Some(other_route.clone()),
    };
    let pending = validate_inspected(&host, &inspected, &forbidden_keys).unwrap();
    assert_eq!(pending.service, EnrollService::Daemon);
    assert_eq!(pending.fingerprints.len(), 1);

    // When both daemon and agent are installed and the agent owns the requested
    // relay route, Phase 1 selects the agent so Phase 2 enrolls the matching route.
    let agent_owned = InspectedHost {
        agent_route: Some(target_route.clone()),
        ..inspected.clone()
    };
    assert_eq!(
        validate_inspected(&host, &agent_owned, &forbidden_keys)
            .unwrap()
            .service,
        EnrollService::Agent
    );
    // If the agent owns the requested route but is outdated, refuse rather than
    // enrolling the daemon's unrelated route.
    let agent_outdated = InspectedHost {
        agent_ready: false,
        agent_route: Some(target_route.clone()),
        ..inspected.clone()
    };
    assert!(validate_inspected(&host, &agent_outdated, &forbidden_keys).is_err());
    let confirmed_fp = pending.fingerprints[0].fingerprint.clone();
    assert!(confirmed_fp.starts_with("SHA256:"));
    assert_eq!(
        matches_confirmed_fingerprint(
            &pending,
            &format!("256 {confirmed_fp} root@studio (ED25519)")
        )
        .as_deref(),
        Some(confirmed_fp.as_str())
    );
    assert_eq!(
        matches_confirmed_fingerprint(
            &pending,
            "SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB"
        ),
        None
    );

    let peer_key_inspect = InspectedHost {
        host_keys: vec![peer_key.clone()],
        ..inspected.clone()
    };
    assert!(validate_inspected(&host, &peer_key_inspect, &forbidden_keys).is_err());

    let wrong_user_inspect = InspectedHost {
        user: "attacker".into(),
        ..inspected
    };
    assert!(validate_inspected(&host, &wrong_user_inspect, &forbidden_keys).is_err());

    // Phase 2: unsigned answers are unconditionally refused even when
    // fingerprints and route match.
    let local_keys = DesktopKeys {
        dial: "dial-key".into(),
        tunnel: "tunnel-key".into(),
        ssh_key: ssh_key(9),
        self_route_id: None,
    };
    let base = DesktopEnrolled {
        computer: "Studio".into(),
        identity: "id".into(),
        relays: vec!["https://relay.example".into()],
        route: target_route,
        user: "penso".into(),
        host_keys: vec![target_key],
        attestation: None,
    };
    assert!(
        validate_confirmed_enrolled(&pending, &confirmed_fp, &base, &local_keys, &forbidden_keys)
            .is_err()
    );

    // Tampered attestation is refused.
    let mut bad_att = base.clone();
    bad_att.attestation = Some(DesktopAttestation {
        route_key: URL_SAFE_NO_PAD.encode([0u8; 33]),
        signature: URL_SAFE_NO_PAD.encode([0u8; 64]),
    });
    assert!(
        validate_confirmed_enrolled(
            &pending,
            &confirmed_fp,
            &bad_att,
            &local_keys,
            &forbidden_keys
        )
        .is_err()
    );

    // Mismatched confirmed fingerprint is refused.
    assert!(
        validate_confirmed_enrolled(
            &pending,
            "SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB",
            &base,
            &local_keys,
            &forbidden_keys
        )
        .is_err()
    );

    // Substituting a different SSH host key between Phase 1 and Phase 2 is refused.
    let mut substituted_key = base.clone();
    substituted_key.host_keys = vec![other_key];
    assert!(
        validate_confirmed_enrolled(
            &pending,
            &confirmed_fp,
            &substituted_key,
            &local_keys,
            &forbidden_keys
        )
        .is_err()
    );

    // Wrong relay route for a relay-targeted host is refused.
    let mut wrong_route = base.clone();
    wrong_route.route = other_route;
    assert!(
        validate_confirmed_enrolled(
            &pending,
            &confirmed_fp,
            &wrong_route,
            &local_keys,
            &forbidden_keys
        )
        .is_err()
    );

    // Peer substituting its own route is refused even for a direct-SSH target.
    let mut direct_pending = pending.clone();
    direct_pending.host.target = "penso@studio.local".into();
    let mut peer_spoof = base.clone();
    peer_spoof.route = peer_route;
    assert!(
        validate_confirmed_enrolled(
            &direct_pending,
            &confirmed_fp,
            &peer_spoof,
            &local_keys,
            &forbidden_keys
        )
        .is_err()
    );

    // Returning this computer's own route id is refused.
    let mut self_keys = local_keys.clone();
    self_keys.self_route_id = Some(target_id);
    assert!(
        validate_confirmed_enrolled(
            &direct_pending,
            &confirmed_fp,
            &base,
            &self_keys,
            &forbidden_keys
        )
        .is_err()
    );

    // Returning a different SSH user than Phase 1 verified is refused.
    let mut wrong_user = base.clone();
    wrong_user.user = "attacker".into();
    assert!(
        validate_confirmed_enrolled(
            &direct_pending,
            &confirmed_fp,
            &wrong_user,
            &local_keys,
            &forbidden_keys
        )
        .is_err()
    );

    // Returning the peer's own SSH host key is refused.
    let mut peer_key_spoof = base;
    peer_key_spoof.host_keys = vec![peer_key];
    assert!(
        validate_confirmed_enrolled(
            &direct_pending,
            &confirmed_fp,
            &peer_key_spoof,
            &local_keys,
            &forbidden_keys
        )
        .is_err()
    );
}

#[test]
fn validate_confirmed_enrolled_pins_only_the_verified_host_key() {
    let signing = sheprd_relay_agent::attestation::SigningKey::from_slice(&[0x42u8; 32]).unwrap();
    let route = sheprd_relay::RouteId::of(signing.verifying_key()).to_string();
    let target_id = enroll::route_host_id(&route).unwrap();

    let verified_key = format!("ssh-ed25519 {}", STANDARD.encode([0x11u8; 32]));
    let unverified_sibling_key = format!("ecdsa-sha2-nistp256 {}", STANDARD.encode([0x22u8; 32]));
    let host = DiscoveredHost {
        via_id: "m4max".into(),
        via_label: "M4 Max".into(),
        via_target: ConnectTarget::Ssh {
            target: "penso@m4max.local".into(),
            session: "default".into(),
        },
        profile_id: "0123456789abcdef0123456789abcdef".into(),
        label: "Studio".into(),
        target: format!("penso@r-{target_id}.sheprd.invalid"),
        session: "default".into(),
    };
    let inspected = InspectedHost {
        computer: "Studio".into(),
        user: "penso".into(),
        host_keys: vec![verified_key.clone(), unverified_sibling_key.clone()],
        daemon_ready: true,
        agent_ready: false,
        agent_route: None,
    };
    let forbidden_keys = BTreeSet::new();
    let pending = validate_inspected(&host, &inspected, &forbidden_keys).unwrap();
    let confirmed_fp = pending.fingerprints[0].fingerprint.clone();

    let local_keys = DesktopKeys {
        dial: "dial-key".into(),
        tunnel: "tunnel-key".into(),
        ssh_key: format!("ssh-ed25519 {}", STANDARD.encode([0x33u8; 32])),
        self_route_id: None,
    };
    let relays = vec!["https://relay.example".to_owned()];
    let host_keys = vec![verified_key.clone(), unverified_sibling_key];
    let attestation = sheprd_relay_agent::attestation::sign(
        &signing,
        &route,
        "studio-tunnel-identity",
        "penso",
        &local_keys.dial,
        &local_keys.tunnel,
        &relays,
        &host_keys,
    );
    let enrolled = DesktopEnrolled {
        computer: "Studio".into(),
        identity: "studio-tunnel-identity".into(),
        relays,
        route,
        user: "penso".into(),
        host_keys,
        attestation,
    };

    // Valid P-256 attestation passes and returns only the single key whose
    // fingerprint the user verified out of band.
    let pinned_key = validate_confirmed_enrolled(
        &pending,
        &confirmed_fp,
        &enrolled,
        &local_keys,
        &forbidden_keys,
    )
    .unwrap();
    assert_eq!(pinned_key, verified_key);

    // Tampering with an attested field (e.g. tunnel identity) invalidates the
    // signature and is refused.
    let mut tampered = enrolled;
    tampered.identity = "attacker-tunnel-identity".into();
    assert!(
        validate_confirmed_enrolled(
            &pending,
            &confirmed_fp,
            &tampered,
            &local_keys,
            &forbidden_keys
        )
        .is_err()
    );
}
