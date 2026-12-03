//! Hosts saved on other connected computers (e.g., `studio` saved on `m4max`):
//! discovered over this computer's existing SSH connection to each connected
//! host, filtered against hosts already saved here and this computer itself,
//! inspected read-only to confirm their SSH host keys, and enrolled through
//! relays via that connected host so this computer reaches the new host
//! without direct SSH to it.

mod enroll;

#[cfg(test)]
pub(super) use enroll::{EnrollService, HostKeyFingerprint};
pub(super) use enroll::{
    PendingInspection, enroll_confirmed_via_peer, inspect_via_peer, matches_confirmed_fingerprint,
};

use crate::{remote::nearby::desktop, teleport::Host};
use serde::Deserialize;
use sheprd_client::{ConnectTarget, SavedHost, ScriptLimits, relay_host};
use std::{collections::BTreeSet, net::IpAddr, sync::atomic::AtomicBool, time::Duration};

/// Most connected peers queried when Add Device > Nearby Sheprd opens.
pub(super) const MAX_PEERS: usize = 16;
/// Most discovered hosts kept in the list.
pub(super) const MAX_HOSTS: usize = 64;
/// Bound on reading a peer's `endpoints.json` (matches `sheprd_client::catalog`).
const MAX_CATALOG_BYTES: u64 = 65_537;
/// Idle timeout for discovering a peer's saved hosts.
const DISCOVER_IDLE: Duration = Duration::from_secs(10);

/// A connected remote host on this computer whose saved devices we can query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PeerHost {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) target: ConnectTarget,
}

/// A saved host found on a connected peer (`via_*`) that can be added here
/// through relays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DiscoveredHost {
    pub(super) via_id: String,
    pub(super) via_label: String,
    pub(super) via_target: ConnectTarget,
    pub(super) profile_id: String,
    pub(super) label: String,
    pub(super) target: String,
    pub(super) session: String,
}

/// Identifying keys of this computer and every host already saved here, used
/// to exclude self and already-added hosts from peer discovery results.
/// Matches strictly by stable host identity (relay route ID or resolved SSH
/// target host) — never by display label, so distinct hosts sharing a label
/// are never hidden.
#[derive(Clone, Debug, Default)]
pub(super) struct KnownLocal {
    /// Relay route IDs (`r-ID.sheprd.invalid` -> `ID`, lowercase hex).
    relay_ids: BTreeSet<String>,
    /// Lowercase host names, IP addresses, and `~short` local labels from
    /// this computer's own hostname and saved direct SSH targets.
    host_keys: BTreeSet<String>,
}

impl KnownLocal {
    /// Snapshot from the window's saved SSH targets and this computer's own name.
    pub(super) fn from_endpoints<'a>(
        local_name: &str,
        targets: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        let mut known = Self::default();
        for key in host_keys(local_name) {
            known.host_keys.insert(key);
        }
        for target in targets {
            known.add_saved(target);
        }
        known
    }

    /// Enriches the snapshot on a background thread with this computer's own
    /// relay route id if present on disk.
    pub(super) fn enrich_blocking(&mut self) {
        if let Ok(keys) = desktop::keys()
            && let Some(id) = keys.self_route_id
        {
            self.add_self_route_id(&id);
        }
    }

    pub(super) fn add_self_route_id(&mut self, id: &str) {
        self.relay_ids.insert(id.to_ascii_lowercase());
    }

    pub(super) fn add_saved(&mut self, target: &str) {
        if let Some(id) = target_relay_id(target) {
            self.relay_ids.insert(id.to_owned());
        } else {
            let host = crate::endpoint::origin::host_name(target);
            for key in host_keys(&host) {
                self.host_keys.insert(key);
            }
        }
    }

    /// Whether a host target reported by a peer is this computer or already
    /// saved here.
    pub(super) fn contains(&self, target: &str) -> bool {
        if let Some(id) = target_relay_id(target) {
            return self.relay_ids.contains(id);
        }
        let host = crate::endpoint::origin::host_name(target);
        host_keys(&host)
            .into_iter()
            .any(|key| self.host_keys.contains(&key))
    }
}

/// Adds `candidates` into `hosts`, skipping anything already in `known` or
/// already listed from another peer.
pub(super) fn merge_discovered(
    hosts: &mut Vec<DiscoveredHost>,
    known: &KnownLocal,
    candidates: Vec<DiscoveredHost>,
) {
    for candidate in candidates {
        if hosts.len() >= MAX_HOSTS {
            break;
        }
        if known.contains(&candidate.target) {
            continue;
        }
        if hosts
            .iter()
            .any(|existing| same_discovered(existing, &candidate))
        {
            continue;
        }
        hosts.push(candidate);
    }
    hosts.sort_by_cached_key(|host| host.label.to_ascii_lowercase());
}

/// Whether two peer-discovered entries are proven to refer to the same target
/// host.
///
/// - Relay targets (`r-ID.sheprd.invalid`) carry a globally unique route ID
///   and deduplicate across peers.
/// - Direct SSH targets depend on the reporting peer's network and SSH config
///   context (such as private IPs, `.local` names, aliases, or port-forwarded
///   servers), so they never collapse across different peers and deduplicate
///   within the same peer only when user, port, and host all match.
fn same_discovered(a: &DiscoveredHost, b: &DiscoveredHost) -> bool {
    match (target_relay_id(&a.target), target_relay_id(&b.target)) {
        (Some(id_a), Some(id_b)) => id_a == id_b,
        (Some(_), None) | (None, Some(_)) => false,
        (None, None) => {
            a.via_id == b.via_id
                && target_user(&a.target) == target_user(&b.target)
                && target_port(&a.target) == target_port(&b.target)
                && crate::endpoint::origin::host_name(&a.target)
                    .eq_ignore_ascii_case(&crate::endpoint::origin::host_name(&b.target))
        }
    }
}

/// Extracts the SSH port from `[ssh://][USER@]HOST[:PORT]`, defaulting to 22.
fn target_port(target: &str) -> u16 {
    let authority = target.strip_prefix("ssh://").unwrap_or(target);
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, rest)| rest);
    let port = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split_once(']')
            .and_then(|(_, after)| after.strip_prefix(':'))
    } else if let Some((host, port)) = host_port.rsplit_once(':')
        && !host.contains(':')
    {
        Some(port)
    } else {
        None
    };
    port.and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(22)
}

/// Extracts the SSH user from `[ssh://]USER@HOST[:PORT]`, if present.
fn target_user(target: &str) -> Option<&str> {
    let authority = target.strip_prefix("ssh://").unwrap_or(target);
    let (user, _) = authority.rsplit_once('@')?;
    (!user.is_empty()).then_some(user)
}

/// Extracts the 16-hex relay host id when `target` is `USER@r-ID.sheprd.invalid`.
fn target_relay_id(target: &str) -> Option<&str> {
    let authority = target.strip_prefix("ssh://").unwrap_or(target);
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = host.split_once(':').map_or(host, |(host, _)| host);
    relay_host::host_id(host)
}

/// Identifying host keys, matching `discover::host_keys`: lowercase host name
/// plus `~label` for local/Tailscale/bare hostnames.
fn host_keys(host: &str) -> Vec<String> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return Vec::new();
    }
    let mut keys = vec![host.clone()];
    if host.parse::<IpAddr>().is_err() {
        let short = match host.split_once('.') {
            None => Some(host.as_str()),
            Some((label, domain))
                if !label.is_empty() && (domain == "local" || domain.ends_with(".ts.net")) =>
            {
                Some(label)
            }
            _ => None,
        };
        if let Some(label) = short {
            keys.push(format!("~{label}"));
        }
    }
    keys
}

/// Read-only script run on a connected peer to read its Sheprd saved hosts.
// i18n: data
const DISCOVER_SCRIPT: &str = "\
state=\"${XDG_STATE_HOME:-$HOME/.local/state}/herdr/client/endpoints.json\"
if [ -f \"$state\" ] && [ ! -L \"$state\" ]; then
  head -c 65537 \"$state\"
fi
";

/// Queries `peer` over SSH for its saved Sheprd hosts. Blocking.
pub(super) fn discover_peer(peer: &PeerHost, cancelled: &AtomicBool) -> Vec<DiscoveredHost> {
    let Ok(host) = Host::new(&peer.target) else {
        return Vec::new();
    };
    let mut output = Vec::new();
    if let Err(error) = host.stream(
        DISCOVER_SCRIPT,
        &b""[..],
        &mut output,
        ScriptLimits {
            output: MAX_CATALOG_BYTES,
            idle: DISCOVER_IDLE,
        },
        cancelled,
    ) {
        tracing::debug!(peer = %peer.label, %error, "Could not read saved hosts from peer");
        return Vec::new();
    }
    parse_peer_catalog(&output, peer)
}

/// Parses a peer's `endpoints.json` bytes with the same schema and bounds as
/// `sheprd_client::catalog`.
pub(super) fn parse_peer_catalog(bytes: &[u8], peer: &PeerHost) -> Vec<DiscoveredHost> {
    #[derive(Deserialize)]
    struct PeerCatalog {
        version: u32,
        #[serde(default)]
        ssh: Vec<SavedHost>,
    }
    if bytes.is_empty() || bytes.len() > 65_536 {
        return Vec::new();
    }
    let Ok(catalog) = serde_json::from_slice::<PeerCatalog>(bytes) else {
        return Vec::new();
    };
    if catalog.version != 1 || catalog.ssh.len() > MAX_HOSTS {
        return Vec::new();
    }
    catalog
        .ssh
        .into_iter()
        .filter(|host| host.enabled)
        .filter(|host| sheprd_client::valid_profile_id(&host.id) && valid_target(&host.target))
        .filter_map(|host| {
            let label = crate::notifications::safe_text(&host.label, 64);
            if label.is_empty() {
                return None;
            }
            Some(DiscoveredHost {
                via_id: peer.id.clone(),
                via_label: peer.label.clone(),
                via_target: peer.target.clone(),
                profile_id: host.id,
                label,
                target: host.target,
                session: host.session,
            })
        })
        .collect()
}

fn valid_target(target: &str) -> bool {
    let authority = target.strip_prefix("ssh://").unwrap_or(target);
    !target.is_empty()
        && !target.starts_with('-')
        && target.len() <= 1024
        && !target.chars().any(char::is_control)
        && !authority
            .rsplit_once('@')
            .is_some_and(|(user, _)| user.contains(':'))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
