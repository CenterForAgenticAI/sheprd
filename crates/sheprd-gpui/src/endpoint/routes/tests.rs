use super::*;
use sheprd_client::SavedHost;
use std::collections::HashMap;

fn saved(id: &str, label: &str, target: &str, enabled: bool) -> SavedHost {
    SavedHost {
        id: id.into(),
        label: label.into(),
        target: target.into(),
        session: "default".into(),
        enabled,
    }
}

fn identity(user: Option<&str>, keys: &[&str]) -> dedup::TargetIdentity {
    dedup::TargetIdentity {
        user: user.map(str::to_owned),
        keys: keys.iter().map(|key| (*key).to_owned()).collect(),
    }
}

#[test]
fn deduplicates_tailscale_and_relay_profiles_by_shared_ssh_host_key_and_user() {
    let hosts = vec![
        saved("aaa", "m4-pro-1", "m4-pro-1.taile9ca9.ts.net", true),
        saved(
            "bbb",
            "m4-pro-1",
            "penso@r-73d6e8be8c302847.sheprd.invalid",
            true,
        ),
        saved("ccc", "other", "other.taile9ca9.ts.net", true),
    ];
    let key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAITestKeyForM4Pro1";
    let other_key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOtherHostKey";
    let identities = HashMap::from([
        (
            "m4-pro-1.taile9ca9.ts.net".into(),
            identity(Some("penso"), &[key]),
        ),
        (
            "penso@r-73d6e8be8c302847.sheprd.invalid".into(),
            identity(Some("penso"), &[key]),
        ),
        (
            "other.taile9ca9.ts.net".into(),
            identity(Some("penso"), &[other_key]),
        ),
    ]);
    let grouped = dedup::deduplicate_hosts(hosts, &identities);
    assert_eq!(grouped.len(), 2);
    assert_eq!(grouped[0].canonical.id, "aaa");
    assert_eq!(grouped[0].canonical.target, "m4-pro-1.taile9ca9.ts.net");
    assert_eq!(grouped[0].ssh_user.as_deref(), Some("penso"));
    assert_eq!(grouped[0].merged.len(), 1);
    assert_eq!(grouped[0].merged[0].id, "bbb");
    assert_eq!(
        grouped[0].merged[0].target,
        "penso@r-73d6e8be8c302847.sheprd.invalid"
    );
    assert_eq!(grouped[1].canonical.id, "ccc");
    assert!(grouped[1].merged.is_empty());
}

#[test]
fn deduplication_never_merges_different_ssh_accounts_or_unknown_users() {
    let hosts = vec![
        saved("alice-id", "box-alice", "alice@box.local", true),
        saved("bob-id", "box-bob", "bob@box.local", true),
        saved("unknown-id", "box-unknown", "box.example.com", true),
    ];
    let key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAISameHostKey";
    let identities = HashMap::from([
        ("alice@box.local".into(), identity(Some("alice"), &[key])),
        ("bob@box.local".into(), identity(Some("bob"), &[key])),
        ("box.example.com".into(), identity(None, &[key])),
    ]);
    let grouped = dedup::deduplicate_hosts(hosts, &identities);
    assert_eq!(grouped.len(), 3);
    assert!(grouped.iter().all(|group| group.merged.is_empty()));
}

#[test]
fn canonical_choice_prefers_enabled_over_paused_and_non_relay_over_relay() {
    let key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAISameKey";
    let identities = HashMap::from([
        (
            "penso@r-73d6e8be8c302847.sheprd.invalid".into(),
            identity(Some("penso"), &[key]),
        ),
        (
            "m4-pro-1.taile9ca9.ts.net".into(),
            identity(Some("penso"), &[key]),
        ),
    ]);

    // Both enabled: non-relay wins even when relay appeared first.
    let both_enabled = vec![
        saved(
            "relay-first",
            "m4-pro-1",
            "penso@r-73d6e8be8c302847.sheprd.invalid",
            true,
        ),
        saved("ts-second", "m4-pro-1", "m4-pro-1.taile9ca9.ts.net", true),
    ];
    let grouped = dedup::deduplicate_hosts(both_enabled, &identities);
    assert_eq!(grouped.len(), 1);
    assert_eq!(grouped[0].canonical.id, "ts-second");
    assert!(grouped[0].canonical.enabled);
    assert_eq!(grouped[0].merged[0].id, "relay-first");

    // Paused direct + enabled relay: enabled relay MUST win so the host stays enabled!
    let paused_direct = vec![
        saved("ts-paused", "m4-pro-1", "m4-pro-1.taile9ca9.ts.net", false),
        saved(
            "relay-active",
            "m4-pro-1",
            "penso@r-73d6e8be8c302847.sheprd.invalid",
            true,
        ),
    ];
    let grouped = dedup::deduplicate_hosts(paused_direct, &identities);
    assert_eq!(grouped.len(), 1);
    assert_eq!(grouped[0].canonical.id, "relay-active");
    assert!(grouped[0].canonical.enabled);
    assert_eq!(grouped[0].merged[0].id, "ts-paused");
}

#[test]
fn auto_selection_picks_fastest_ping_and_uses_hysteresis_when_connected() {
    let now = Instant::now();
    let mut routes = HostRoutes::new("m4-pro-1.taile9ca9.ts.net");
    routes.add_discovered(
        "penso@r-73d6e8be8c302847.sheprd.invalid".into(),
        RouteKind::Relay,
        RouteSource::Fleet,
    );
    routes.add_discovered(
        "penso@m4-pro-1.local".into(),
        RouteKind::Lan,
        RouteSource::LocalDiscovery,
    );

    // Offline: immediately pick LAN (1 ms) over Tailscale (8 ms) and Relay (45 ms).
    routes.apply_probe(
        vec![
            ProbeResult {
                target: "penso@m4-pro-1.local".into(),
                probe: RouteProbe::Reachable { rtt_ms: 1 },
                detail: None,
            },
            ProbeResult {
                target: "m4-pro-1.taile9ca9.ts.net".into(),
                probe: RouteProbe::Reachable { rtt_ms: 8 },
                detail: None,
            },
            ProbeResult {
                target: "penso@r-73d6e8be8c302847.sheprd.invalid".into(),
                probe: RouteProbe::Reachable { rtt_ms: 45 },
                detail: Some("fra1".into()),
            },
        ],
        now,
    );
    assert_eq!(
        routes.choose_route(false, now).as_deref(),
        Some("penso@m4-pro-1.local")
    );

    // Connected on Tailscale at 8 ms vs LAN at 1 ms -> does not interrupt
    // healthy low-latency Tailscale session (< 15 ms).
    assert_eq!(routes.choose_route(true, now), None);

    // Connected on Tailscale at 25 ms vs LAN at 1 ms -> upgrades cleanly!
    routes.apply_probe(
        vec![ProbeResult {
            target: "m4-pro-1.taile9ca9.ts.net".into(),
            probe: RouteProbe::Reachable { rtt_ms: 25 },
            detail: None,
        }],
        now,
    );
    assert_eq!(
        routes.choose_route(true, now).as_deref(),
        Some("penso@m4-pro-1.local")
    );

    // Connected on Relay at 45 ms vs Tailscale at 25 ms -> upgrades off Relay!
    routes.active = "penso@r-73d6e8be8c302847.sheprd.invalid".into();
    assert_eq!(
        routes.choose_route(true, now).as_deref(),
        Some("penso@m4-pro-1.local")
    );
}

#[test]
fn connected_unprobeable_proxied_route_is_not_dropped_for_relay() {
    let now = Instant::now();
    let mut routes = HostRoutes::new("bastion-box");
    routes.add_discovered(
        "penso@r-73d6e8be8c302847.sheprd.invalid".into(),
        RouteKind::Relay,
        RouteSource::Fleet,
    );
    routes.apply_probe(
        vec![
            ProbeResult {
                target: "bastion-box".into(),
                probe: RouteProbe::Unknown,
                detail: None,
            },
            ProbeResult {
                target: "penso@r-73d6e8be8c302847.sheprd.invalid".into(),
                probe: RouteProbe::Reachable { rtt_ms: 60 },
                detail: Some("fra1".into()),
            },
        ],
        now,
    );
    assert_eq!(routes.choose_route(true, now), None);
}

#[test]
fn pinned_route_overrides_fastest_and_failure_triggers_failover_when_auto() {
    let now = Instant::now();
    let mut routes = HostRoutes::new("m4-pro-1.taile9ca9.ts.net");
    routes.add_discovered(
        "penso@r-73d6e8be8c302847.sheprd.invalid".into(),
        RouteKind::Relay,
        RouteSource::Fleet,
    );
    routes.apply_probe(
        vec![
            ProbeResult {
                target: "m4-pro-1.taile9ca9.ts.net".into(),
                probe: RouteProbe::Reachable { rtt_ms: 5 },
                detail: None,
            },
            ProbeResult {
                target: "penso@r-73d6e8be8c302847.sheprd.invalid".into(),
                probe: RouteProbe::Reachable { rtt_ms: 40 },
                detail: Some("fra1".into()),
            },
        ],
        now,
    );

    // Pinned to Relay overrides faster Tailscale.
    routes.selection = RouteSelection::Pinned("penso@r-73d6e8be8c302847.sheprd.invalid".into());
    assert_eq!(
        routes.choose_route(true, now).as_deref(),
        Some("penso@r-73d6e8be8c302847.sheprd.invalid")
    );

    // Back to Auto: auth failure on Tailscale immediately fails over to Relay.
    routes.selection = RouteSelection::Auto;
    routes.active = "m4-pro-1.taile9ca9.ts.net".into();
    routes.record_failure("m4-pro-1.taile9ca9.ts.net", true, now);
    assert_eq!(
        routes.choose_route(false, now).as_deref(),
        Some("penso@r-73d6e8be8c302847.sheprd.invalid")
    );
}

#[test]
fn editing_saved_target_resets_old_routes_keys_pin_and_bumps_generation() {
    let mut routes = HostRoutes::new("old-box.local");
    routes.sync_catalog(
        "old-box.local",
        Some("alice".into()),
        vec!["ssh-ed25519 AAAAold".into()],
        Vec::new(),
    );
    routes.add_discovered(
        "alice@old-box.ts.net".into(),
        RouteKind::Tailscale,
        RouteSource::TailscaleDiscovery,
    );
    routes.selection = RouteSelection::Pinned("alice@old-box.ts.net".into());
    routes.active = "alice@old-box.ts.net".into();
    let old_gen = routes.generation;

    routes.sync_catalog(
        "new-box.example.com",
        Some("bob".into()),
        vec!["ssh-ed25519 AAAAnew".into()],
        Vec::new(),
    );
    assert_ne!(routes.generation, old_gen);
    assert_eq!(routes.saved_target, "new-box.example.com");
    assert_eq!(routes.active, "new-box.example.com");
    assert_eq!(routes.selection, RouteSelection::Auto);
    assert_eq!(routes.host_keys, vec!["ssh-ed25519 AAAAnew".to_owned()]);
    assert_eq!(routes.candidates.len(), 1);
    assert_eq!(routes.candidates[0].target, "new-box.example.com");
}

#[test]
fn fleet_sync_requires_verification_and_prunes_stale_or_rotated_routes() {
    let mut routes = HostRoutes::new("m4-pro-1.taile9ca9.ts.net");
    routes.host_keys = vec!["ssh-ed25519 AAAAtrusted".into()];

    // Unverified Fleet target is queued in pending, NOT admitted to candidates,
    // and never alters `routes.host_keys`.
    let old_relay = "penso@r-1111111111111111.sheprd.invalid".to_owned();
    let outcome = routes.sync_fleet_candidates(std::slice::from_ref(&old_relay));
    assert!(!outcome.candidates_changed);
    assert!(outcome.allowed_changed);
    assert_eq!(routes.pending_fleet_targets, vec![old_relay.clone()]);
    assert_eq!(routes.candidates.len(), 1);
    assert_eq!(routes.host_keys, vec!["ssh-ed25519 AAAAtrusted".to_owned()]);

    // Once verified on the probe thread, it is admitted.
    assert!(routes.add_verified_fleet_route(old_relay.clone()));
    assert!(routes.pending_fleet_targets.is_empty());
    assert!(routes.candidates.iter().any(|c| c.target == old_relay));

    // Pin and activate it, then rotate the Fleet target to a new relay ID.
    routes.selection = RouteSelection::Pinned(old_relay.clone());
    routes.active = old_relay.clone();
    let new_relay = "penso@r-2222222222222222.sheprd.invalid".to_owned();
    let rotated = routes.sync_fleet_candidates(std::slice::from_ref(&new_relay));
    assert!(rotated.candidates_changed);
    assert!(rotated.active_removed);
    assert_eq!(routes.selection, RouteSelection::Auto);
    assert!(!routes.candidates.iter().any(|c| c.target == old_relay));
    assert_eq!(routes.pending_fleet_targets, vec![new_relay.clone()]);

    // Stale verification of `old_relay` after rotation is rejected.
    assert!(!routes.add_verified_fleet_route(old_relay));

    // Leaving the fleet clears all Fleet routes.
    assert!(routes.add_verified_fleet_route(new_relay.clone()));
    let left = routes.sync_fleet_candidates(&[]);
    assert!(left.candidates_changed);
    assert!(!routes.candidates.iter().any(|c| c.target == new_relay));
}

#[test]
fn verify_discovered_routes_requires_key_proof_pin_and_matching_user() {
    let snapshot = discover::DiscoverySnapshot {
        peers: vec![discover::PeerHint {
            name: "m4-pro-1".into(),
            target: "m4-pro-1.local".into(),
            kind: RouteKind::Lan,
            source: RouteSource::LocalDiscovery,
        }],
    };
    let host_keys = vec!["ssh-ed25519 AAAAintended".to_owned()];

    // Without state_dir, fails closed even with keys present.
    assert!(
        discover::verify_discovered_routes(
            "m4-pro-1",
            "alice@m4-pro-1.ts.net",
            Some("alice"),
            &host_keys,
            &["alice@m4-pro-1.ts.net".into()],
            &snapshot,
            None,
        )
        .is_empty()
    );

    // Candidate whose resolved SSH user differs (e.g. ~/.ssh/config wildcard) is rejected.
    let wrong_user = discover::verify_discovered_routes_with(
        "m4-pro-1",
        "alice@m4-pro-1.ts.net",
        "alice",
        &host_keys,
        &["alice@m4-pro-1.ts.net".into()],
        &snapshot,
        |_| Some("bob".into()),
        |_, _| true,
        |_, _| true,
    );
    assert!(wrong_user.is_empty());

    // Peer that fails cryptographic confirmation (e.g. another machine in known_hosts) is rejected.
    let unconfirmed = discover::verify_discovered_routes_with(
        "m4-pro-1",
        "alice@m4-pro-1.ts.net",
        "alice",
        &host_keys,
        &["alice@m4-pro-1.ts.net".into()],
        &snapshot,
        |_| Some("alice".into()),
        |_, _| false,
        |_, _| true,
    );
    assert!(unconfirmed.is_empty());

    // Pin failure rejects the route (never accepts an unpinned candidate).
    let unpinned = discover::verify_discovered_routes_with(
        "m4-pro-1",
        "alice@m4-pro-1.ts.net",
        "alice",
        &host_keys,
        &["alice@m4-pro-1.ts.net".into()],
        &snapshot,
        |_| Some("alice".into()),
        |_, _| true,
        |_, _| false,
    );
    assert!(unpinned.is_empty());

    // Matching user + cryptographic proof + successful pin accepts the route.
    let ok = discover::verify_discovered_routes_with(
        "m4-pro-1",
        "alice@m4-pro-1.ts.net",
        "alice",
        &host_keys,
        &["alice@m4-pro-1.ts.net".into()],
        &snapshot,
        |_| Some("alice".into()),
        |target, key| target == "alice@m4-pro-1.local" && key == "ssh-ed25519 AAAAintended",
        |target, key| target == "alice@m4-pro-1.local" && key == "ssh-ed25519 AAAAintended",
    );
    assert_eq!(ok.len(), 1);
    assert_eq!(ok[0].target, "alice@m4-pro-1.local");
}

#[test]
fn verify_fleet_targets_rejects_impersonator_and_accepts_proven_peer() {
    let pending = vec![
        "alice@r-evil000000000000.sheprd.invalid".to_owned(),
        "alice@r-real111111111111.sheprd.invalid".to_owned(),
    ];
    let host_keys = vec!["ssh-ed25519 AAAAtrusted".to_owned()];
    let verified = discover::verify_fleet_targets_with(
        &pending,
        "alice",
        &host_keys,
        |_| Some("alice".into()),
        |target, key| {
            target == "alice@r-real111111111111.sheprd.invalid" && key == "ssh-ed25519 AAAAtrusted"
        },
        |target, key| {
            target == "alice@r-real111111111111.sheprd.invalid" && key == "ssh-ed25519 AAAAtrusted"
        },
    );
    assert_eq!(
        verified,
        vec!["alice@r-real111111111111.sheprd.invalid".to_owned()]
    );
}

#[test]
fn peer_matching_matches_label_or_short_hostname() {
    let snapshot = discover::DiscoverySnapshot {
        peers: vec![
            discover::PeerHint {
                name: "m4-pro-1".into(),
                target: "m4-pro-1.local".into(),
                kind: RouteKind::Lan,
                source: RouteSource::LocalDiscovery,
            },
            discover::PeerHint {
                name: "m4-pro-2".into(),
                target: "m4-pro-2.taile9ca9.ts.net".into(),
                kind: RouteKind::Tailscale,
                source: RouteSource::TailscaleDiscovery,
            },
        ],
    };
    let found = discover::matching_peers(
        "m4-pro-1",
        "penso@r-73d6e8be8c302847.sheprd.invalid",
        &snapshot,
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].target, "m4-pro-1.local");
}
