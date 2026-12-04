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

#[test]
fn deduplicates_tailscale_and_relay_profiles_by_shared_ssh_host_key() {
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
    let keys = HashMap::from([
        ("m4-pro-1.taile9ca9.ts.net".into(), vec![key.into()]),
        (
            "penso@r-73d6e8be8c302847.sheprd.invalid".into(),
            vec![key.into()],
        ),
        ("other.taile9ca9.ts.net".into(), vec![other_key.into()]),
    ]);
    let grouped = dedup::deduplicate_hosts(hosts, &keys);
    assert_eq!(grouped.len(), 2);
    assert_eq!(grouped[0].canonical.id, "aaa");
    assert_eq!(grouped[0].canonical.target, "m4-pro-1.taile9ca9.ts.net");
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
fn canonical_choice_prefers_non_relay_even_when_relay_appeared_first() {
    let hosts = vec![
        saved(
            "relay-first",
            "m4-pro-1",
            "penso@r-73d6e8be8c302847.sheprd.invalid",
            true,
        ),
        saved("ts-second", "m4-pro-1", "m4-pro-1.taile9ca9.ts.net", true),
    ];
    let key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAISameKey";
    let keys = HashMap::from([
        (
            "penso@r-73d6e8be8c302847.sheprd.invalid".into(),
            vec![key.into()],
        ),
        ("m4-pro-1.taile9ca9.ts.net".into(), vec![key.into()]),
    ]);
    let grouped = dedup::deduplicate_hosts(hosts, &keys);
    assert_eq!(grouped.len(), 1);
    assert_eq!(grouped[0].canonical.id, "ts-second");
    assert_eq!(grouped[0].merged[0].id, "relay-first");
}

#[test]
fn auto_selection_picks_fastest_ping_and_uses_hysteresis_when_connected() {
    let now = Instant::now();
    let mut routes = HostRoutes::new("m4-pro-1.taile9ca9.ts.net");
    routes.sync_fleet_route(Some("penso@r-73d6e8be8c302847.sheprd.invalid"), &[]);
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
fn pinned_route_overrides_fastest_and_failure_triggers_failover_when_auto() {
    let now = Instant::now();
    let mut routes = HostRoutes::new("m4-pro-1.taile9ca9.ts.net");
    routes.sync_fleet_route(Some("penso@r-73d6e8be8c302847.sheprd.invalid"), &[]);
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
