//! Background discovery of alternative Local (Bonjour `_ssh._tcp`) and
//! Tailscale (`tailscale status --json`) routes for saved SSH hosts.
//! Every discovered candidate is cryptographically verified against the host's
//! trusted SSH host keys before it is ever accepted as a route.

use super::RouteSource;
use sheprd_client::RouteKind;
use std::{path::Path, time::Duration};

/// How long background Bonjour discovery listens for `_ssh._tcp.local.` peers.
const BONJOUR_WINDOW: Duration = Duration::from_secs(2);

/// One peer advertised on Tailscale or the local network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PeerHint {
    pub(crate) name: String,
    pub(crate) target: String,
    pub(crate) kind: RouteKind,
    pub(crate) source: RouteSource,
}

/// Snapshot of currently visible Tailscale and local-network SSH peers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DiscoverySnapshot {
    pub(crate) peers: Vec<PeerHint>,
}

/// Discovers online Tailscale peers and local Bonjour `_ssh._tcp` hosts in
/// parallel. Blocking: call only from a background thread.
pub(crate) fn discover_peers() -> DiscoverySnapshot {
    std::thread::scope(|scope| {
        let tailscale = scope.spawn(crate::menu::devices::discover::tailscale_route_peers);
        let bonjour =
            scope.spawn(|| crate::menu::devices::discover::bonjour_route_peers(BONJOUR_WINDOW));
        let mut peers = Vec::new();
        if let Ok(found) = bonjour.join() {
            for (name, target) in found {
                peers.push(PeerHint {
                    name,
                    target,
                    kind: RouteKind::Lan,
                    source: RouteSource::LocalDiscovery,
                });
            }
        }
        if let Ok(found) = tailscale.join() {
            for (name, target) in found {
                peers.push(PeerHint {
                    name,
                    target,
                    kind: RouteKind::Tailscale,
                    source: RouteSource::TailscaleDiscovery,
                });
            }
        }
        DiscoverySnapshot { peers }
    })
}

/// One auto-discovered candidate that passed cryptographic SSH host-key
/// verification against the host's trusted keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VerifiedRoute {
    pub(crate) target: String,
    pub(crate) kind: RouteKind,
    pub(crate) source: RouteSource,
}

/// Normalizes a display label or host name to its short machine identifier for
/// matching Bonjour and Tailscale peer names (e.g. `"m4-pro-1.taile9ca9.ts.net"`
/// -> `"m4-pro-1"`, `"m4-pro-1.local"` -> `"m4-pro-1"`).
pub(crate) fn short_name(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        return None;
    }
    let lowered = trimmed.to_ascii_lowercase();
    let short = lowered
        .strip_suffix(".local")
        .or_else(|| lowered.split('.').next())
        .unwrap_or(&lowered)
        .trim();
    (!short.is_empty()).then(|| short.to_owned())
}

/// Returns the peer hints in `snapshot` whose short name matches `label` or
/// `saved_target`'s host name. Pure matching only — callers must still verify
/// SSH host keys before connecting!
pub(crate) fn matching_peers<'a>(
    label: &str,
    saved_target: &str,
    snapshot: &'a DiscoverySnapshot,
) -> Vec<&'a PeerHint> {
    let label_key = short_name(label);
    let host_name = sheprd_client::target_host_name(saved_target);
    let target_key = if sheprd_client::relay_host::host_id(&host_name).is_some()
        || host_name.parse::<std::net::IpAddr>().is_ok()
    {
        None
    } else {
        short_name(&host_name)
    };
    if label_key.is_none() && target_key.is_none() {
        return Vec::new();
    }
    snapshot
        .peers
        .iter()
        .filter(|peer| {
            let peer_name = short_name(&peer.name);
            let peer_host = short_name(&sheprd_client::target_host_name(&peer.target));
            let matches = |needle: &Option<String>| {
                needle.is_some() && (peer_name == *needle || peer_host == *needle)
            };
            matches(&label_key) || matches(&target_key)
        })
        .collect()
}

/// Builds a candidate SSH target from a discovered `peer` using the user from
/// `saved_target` (when `peer.target` does not already specify one).
pub(crate) fn candidate_target(saved_user: Option<&str>, peer_target: &str) -> String {
    if peer_target.contains('@') {
        return peer_target.to_owned();
    }
    match saved_user {
        Some(user) if !user.is_empty() => format!("{user}@{peer_target}"),
        _ => peer_target.to_owned(),
    }
}

/// Finds and cryptographically verifies any discovered LAN or Tailscale routes
/// for a host against its trusted `host_keys`. Blocking: call off the UI thread.
pub(crate) fn verify_discovered_routes(
    label: &str,
    saved_target: &str,
    host_keys: &[String],
    existing_targets: &[String],
    snapshot: &DiscoverySnapshot,
    state_dir: Option<&Path>,
) -> Vec<VerifiedRoute> {
    if host_keys.is_empty() || snapshot.peers.is_empty() {
        return Vec::new();
    }
    let matched = matching_peers(label, saved_target, snapshot);
    if matched.is_empty() {
        return Vec::new();
    }
    let saved_user = explicit_user(saved_target).map(str::to_owned).or_else(|| {
        sheprd_client::resolve_destination(saved_target)
            .ok()
            .map(|destination| destination.user)
    });
    let mut verified = Vec::new();
    for peer in matched {
        let candidate = candidate_target(saved_user.as_deref(), &peer.target);
        if existing_targets
            .iter()
            .any(|existing| existing == &candidate || same_host_port(existing, &candidate))
            || verified
                .iter()
                .any(|route: &VerifiedRoute| route.target == candidate)
        {
            continue;
        }
        // First check if the user's known_hosts already trusts this exact key
        // under `candidate`.
        if let Ok(known) = sheprd_client::known_host_keys(&candidate)
            && crate::fleet::saved::keys_intersect(&known, host_keys)
        {
            verified.push(VerifiedRoute {
                target: candidate,
                kind: peer.kind,
                source: peer.source,
            });
            continue;
        }
        // Otherwise prove the peer cryptographically holds one of `host_keys`,
        // and pin that key privately under Sheprd's state directory.
        let Some(state_dir) = state_dir else {
            continue;
        };
        for key in host_keys {
            if sheprd_client::confirm_host_key(&candidate, key).unwrap_or(false) {
                if sheprd_client::write_verified_route_known_hosts(state_dir, &candidate, key)
                    .is_ok()
                {
                    verified.push(VerifiedRoute {
                        target: candidate,
                        kind: peer.kind,
                        source: peer.source,
                    });
                }
                break;
            }
        }
    }
    verified
}

fn explicit_user(target: &str) -> Option<&str> {
    let authority = target
        .trim()
        .strip_prefix("ssh://")
        .unwrap_or(target.trim());
    let (user, _) = authority.rsplit_once('@')?;
    (!user.is_empty()).then_some(user)
}

fn same_host_port(left: &str, right: &str) -> bool {
    sheprd_client::target_host_name(left) == sheprd_client::target_host_name(right)
}
