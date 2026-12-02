//! Hosts saved on other connected computers (e.g., `studio` saved on `m4max`):
//! discovered over this computer's existing SSH connection to each connected
//! host, filtered against hosts already saved here and this computer itself,
//! and enrolled directly through relays via that connected host so this
//! computer reaches the new host without direct SSH to it.

use crate::{
    i18n::fl,
    remote::nearby::{self, desktop},
    teleport::Host,
};
use serde::Deserialize;
use sheprd_client::{ConnectTarget, SavedHost, ScriptLimits, relay_host, shell_quote};
use sheprd_relay_agent::status::{RelayState, Report as AgentReport};
use sheprd_remote_control::control::{
    desktop::{DesktopEnroll, DesktopEnrolled, DesktopSaved},
    relays::Offer as RelayOffer,
};
use std::{collections::BTreeSet, net::IpAddr, sync::atomic::AtomicBool, time::Duration};

/// Most connected peers queried when Add Device > Nearby Sheprd opens.
pub(super) const MAX_PEERS: usize = 16;
/// Most discovered hosts kept in the list.
pub(super) const MAX_HOSTS: usize = 64;
/// Bound on reading a peer's `endpoints.json` (matches `sheprd_client::catalog`).
const MAX_CATALOG_BYTES: u64 = 65_537;
/// Bound on enrollment answer from a target host.
const MAX_ENROLL_OUTPUT: u64 = 256 * 1024;
/// Idle timeout for discovering a peer's saved hosts.
const DISCOVER_IDLE: Duration = Duration::from_secs(10);
/// Idle timeout for enrolling a target through a peer (includes daemon start if needed).
const ENROLL_IDLE: Duration = Duration::from_secs(45);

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
#[derive(Clone, Debug, Default)]
pub(super) struct KnownLocal {
    /// Relay route IDs (`r-ID.sheprd.invalid` -> `ID`, lowercase hex).
    relay_ids: BTreeSet<String>,
    /// Lowercase host names, IP addresses, and `~short` local labels.
    host_keys: BTreeSet<String>,
    /// Short local labels from relay endpoints (whose target is opaque `r-ID`),
    /// so `studio` saved via relay hides `penso@studio` reported by `m4max`.
    relay_labels: BTreeSet<String>,
}

impl KnownLocal {
    /// Snapshot from the window's saved endpoints and this computer's own name.
    pub(super) fn from_endpoints<'a>(
        local_name: &str,
        endpoints: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        let mut known = Self::default();
        for key in host_keys(local_name) {
            known.host_keys.insert(key);
        }
        for (label, target) in endpoints {
            known.add_saved(label, target, None);
        }
        known
    }

    /// Enriches the snapshot on a background thread with this computer's own
    /// relay route id and the `computer` names of saved relay records on disk.
    pub(super) fn enrich_blocking(&mut self) {
        if let Ok(keys) = desktop::keys()
            && let Some(id) = keys.self_route_id
        {
            self.add_self_route_id(&id);
        }
        let ids: Vec<String> = self.relay_ids.iter().cloned().collect();
        for id in ids {
            if let Some(computer) = desktop::relay_host_computer(&id) {
                for key in host_keys(&computer) {
                    self.relay_labels.insert(key);
                }
            }
        }
    }

    pub(super) fn add_self_route_id(&mut self, id: &str) {
        self.relay_ids.insert(id.to_ascii_lowercase());
    }

    pub(super) fn add_saved(&mut self, label: &str, target: &str, record_computer: Option<&str>) {
        if let Some(id) = target_relay_id(target) {
            self.relay_ids.insert(id.to_owned());
            for key in host_keys(label) {
                self.relay_labels.insert(key);
            }
            if let Some(computer) = record_computer {
                for key in host_keys(computer) {
                    self.relay_labels.insert(key);
                }
            }
        } else {
            let host = crate::endpoint::origin::host_name(target);
            for key in host_keys(&host) {
                self.host_keys.insert(key);
            }
        }
    }

    /// Whether a host reported by a peer is this computer or already saved here.
    pub(super) fn contains(&self, label: &str, target: &str) -> bool {
        if let Some(id) = target_relay_id(target) {
            if self.relay_ids.contains(id) {
                return true;
            }
            // A relay target on a peer whose label matches a known direct host
            // or relay host on this computer.
            return host_keys(label)
                .into_iter()
                .any(|key| self.host_keys.contains(&key) || self.relay_labels.contains(&key));
        }
        let host = crate::endpoint::origin::host_name(target);
        if host_keys(&host)
            .into_iter()
            .any(|key| self.host_keys.contains(&key) || self.relay_labels.contains(&key))
        {
            return true;
        }
        host_keys(label)
            .into_iter()
            .any(|key| self.relay_labels.contains(&key))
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
        if known.contains(&candidate.label, &candidate.target) {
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

fn same_discovered(a: &DiscoveredHost, b: &DiscoveredHost) -> bool {
    if let (Some(id_a), Some(id_b)) = (target_relay_id(&a.target), target_relay_id(&b.target)) {
        return id_a == id_b;
    }
    let keys_a = candidate_keys(a);
    let keys_b = candidate_keys(b);
    keys_a.iter().any(|key| keys_b.contains(key))
}

fn candidate_keys(host: &DiscoveredHost) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(id) = target_relay_id(&host.target) {
        keys.push(format!("relay:{id}"));
    } else {
        let hostname = crate::endpoint::origin::host_name(&host.target);
        keys.extend(host_keys(&hostname));
    }
    for key in host_keys(&host.label) {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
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

/// Enrolls this computer on `host` (e.g. `studio`) through `host.via_target`
/// (e.g. `m4max`) over SSH, saves the relay record and pinned SSH host keys
/// locally, and returns the saved `USER@r-ID.sheprd.invalid` target. Blocking.
pub(super) fn enroll_via_peer(
    host: &DiscoveredHost,
    configured_relays: &[String],
    cancelled: &AtomicBool,
) -> Result<DesktopSaved, String> {
    let local_keys = desktop::keys().map_err(|error| {
        fl!(
            "devices-nearby-enroll-failed",
            computer = host.label.as_str(),
            via = host.via_label.as_str(),
            error = error
        )
    })?;
    let name = nearby::host_name();
    let relay_offer = (!configured_relays.is_empty()).then(|| RelayOffer {
        source: name.clone(),
        relays: configured_relays.to_vec(),
        tokens: crate::remote::relay_token::shared(configured_relays),
    });
    let request = DesktopEnroll {
        name: name.clone(),
        via: host.via_label.clone(),
        dial: local_keys.dial.clone(),
        tunnel: local_keys.tunnel.clone(),
        ssh_key: local_keys.ssh_key.clone(),
        relay_offer,
    };
    let input = serde_json::to_vec(&request).map_err(|error| {
        fl!(
            "devices-nearby-enroll-failed",
            computer = host.label.as_str(),
            via = host.via_label.as_str(),
            error = error.to_string()
        )
    })?;
    let script = hop_enroll_script(
        &host.target,
        &local_keys.dial,
        &local_keys.tunnel,
        &local_keys.ssh_key,
        &name,
    );
    let peer = Host::new(&host.via_target).map_err(|error| {
        fl!(
            "devices-nearby-enroll-failed",
            computer = host.label.as_str(),
            via = host.via_label.as_str(),
            error = error.to_string()
        )
    })?;
    let mut output = Vec::new();
    peer.stream(
        &script,
        input.as_slice(),
        &mut output,
        ScriptLimits {
            output: MAX_ENROLL_OUTPUT,
            idle: ENROLL_IDLE,
        },
        cancelled,
    )
    .map_err(|error| {
        fl!(
            "devices-nearby-enroll-ssh",
            computer = host.label.as_str(),
            via = host.via_label.as_str(),
            error = error.to_string()
        )
    })?;
    let enrolled = parse_enroll_output(&output, &host.label, &host.via_label)?;
    let mut saved = desktop::save_enrolled(&enrolled).map_err(|error| {
        fl!(
            "devices-nearby-enroll-failed",
            computer = host.label.as_str(),
            via = host.via_label.as_str(),
            error = error
        )
    })?;
    if saved.label.is_empty() {
        saved.label = host.label.clone();
    }
    Ok(saved)
}

/// Builds the script run on the peer (`m4max`) that SSHes to `target`
/// (`studio`) — using the peer's `relay-connect` when `target` is itself a
/// relay host — and enrolls this computer into the target's daemon or relay
/// agent.
pub(super) fn hop_enroll_script(
    target: &str,
    dial: &str,
    tunnel: &str,
    ssh_key: &str,
    label: &str,
) -> String {
    let target_script = target_enroll_script(dial, tunnel, ssh_key, label);
    let remote_cmd = format!("/bin/sh -c {}", shell_quote(&target_script));
    let q_target = shell_quote(target);
    let q_cmd = shell_quote(&remote_cmd);
    let ssh_agent_setup = "\
if [ -z \"${SSH_AUTH_SOCK:-}\" ] && command -v launchctl >/dev/null 2>&1; then
  sock=$(launchctl getenv SSH_AUTH_SOCK 2>/dev/null || true)
  if [ -n \"$sock\" ] && [ -S \"$sock\" ]; then SSH_AUTH_SOCK=\"$sock\"; export SSH_AUTH_SOCK; fi
fi
";
    if relay_host::is_relay_target(target) {
        let find = crate::remote::program::find_program!();
        format!(
            "{ssh_agent_setup}{find}\
if [ -z \"$program\" ] || [ ! -x \"$program\" ]; then
  cat >/dev/null
  printf '{{\"error\":\"peer_no_program\"}}\\n'
  exit 0
fi
state=\"${{XDG_STATE_HOME:-$HOME/.local/state}}/herdr/gpui/remote\"
case \"$program$state\" in *'\"'*|*'$'*|*'`'*|*'\\'*|*'%'*)
  cat >/dev/null
  printf '{{\"error\":\"peer_no_program\"}}\\n'
  exit 0
  ;;
esac
errfile=$(mktemp)
if ssh -T -a -o BatchMode=yes \
  -o \"ProxyCommand=\\\"$program\\\" relay-connect --state-dir \\\"$state\\\" %h\" \
  -o \"IdentityFile=\\\"$state/desktop/id_ed25519\\\"\" \
  -o IdentitiesOnly=yes \
  -o IdentityAgent=none \
  -o AddKeysToAgent=no \
  -o \"UserKnownHostsFile=\\\"$state/desktop/known_hosts.d/%h\\\"\" \
  -o GlobalKnownHostsFile=/dev/null \
  -o StrictHostKeyChecking=yes \
  -o CheckHostIP=no \
  -o ProxyJump=none \
  -o ConnectTimeout=15 \
  -o ControlPersist=no \
  -- {q_target} {q_cmd} 2>\"$errfile\"; then
  rm -f \"$errfile\"
  exit 0
fi
err=$(head -c 512 \"$errfile\" | tr '\\r\\n\"\\\\' '    ')
rm -f \"$errfile\"
cat >/dev/null
printf '{{\"error\":\"ssh\",\"message\":\"%s\"}}\\n' \"$err\"
"
        )
    } else {
        format!(
            "{ssh_agent_setup}\
errfile=$(mktemp)
if ssh -T -a -o BatchMode=yes \
  -o ConnectTimeout=10 \
  -o StrictHostKeyChecking=yes \
  -- {q_target} {q_cmd} 2>\"$errfile\"; then
  rm -f \"$errfile\"
  exit 0
fi
err=$(head -c 512 \"$errfile\" | tr '\\r\\n\"\\\\' '    ')
rm -f \"$errfile\"
cat >/dev/null
printf '{{\"error\":\"ssh\",\"message\":\"%s\"}}\\n' \"$err\"
"
        )
    }
}

/// Script executed on the target host (`studio`): tries `sheprd-remote-control
/// desktop-enroll` first, then falls back to `sheprd-relay-agent` for plain
/// SSH hosts.
pub(super) fn target_enroll_script(dial: &str, tunnel: &str, ssh_key: &str, label: &str) -> String {
    let find = crate::remote::program::find_program!();
    let q_dial = shell_quote(dial);
    let q_tunnel = shell_quote(tunnel);
    let q_label = shell_quote(label);
    let q_ssh_key = shell_quote(ssh_key);
    let dial_tag: String = dial
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(16)
        .collect();
    let loopback_line = sheprd_relay_agent::authorized_keys::desktop_line(&dial_tag, ssh_key);
    let q_loopback_line = shell_quote(&loopback_line);
    format!(
        "{find}\
if [ -n \"$program\" ] && [ -x \"$program\" ]; then
  usage=$(\"$program\" --help 2>&1 || true)
  case \"$usage\" in
    *'desktop-enroll'*)
      errfile=$(mktemp)
      if out=$(\"$program\" desktop-enroll 2>\"$errfile\"); then
        rm -f \"$errfile\"
        printf '%s\\n' \"$out\"
        exit 0
      fi
      err=$(head -c 512 \"$errfile\" | tr '\\r\\n\"\\\\' '    ')
      rm -f \"$errfile\"
      printf '{{\"error\":\"daemon\",\"message\":\"%s\"}}\\n' \"$err\"
      exit 0
      ;;
  esac
fi
cat >/dev/null
agent=\"$HOME/.local/bin/sheprd-relay-agent\"
if [ ! -x \"$agent\" ]; then
  agent=$(command -v sheprd-relay-agent || true)
fi
if [ -n \"$agent\" ] && [ -x \"$agent\" ]; then
  usage=$(\"$agent\" --help 2>&1 || true)
  case \"$usage\" in
    *'--ssh-key'*)
      if ! \"$agent\" authorize {q_dial} {q_tunnel} {q_label} --ssh-key {q_ssh_key} >/dev/null 2>&1; then
        printf '{{\"error\":\"agent_authorize\"}}\\n'
        exit 0
      fi
      ;;
    *)
      if ! \"$agent\" authorize {q_dial} {q_tunnel} {q_label} >/dev/null 2>&1; then
        printf '{{\"error\":\"agent_authorize\"}}\\n'
        exit 0
      fi
      ak=\"$HOME/.ssh/authorized_keys\"
      if [ -L \"$ak\" ]; then
        printf '{{\"error\":\"authorized_keys_linked\"}}\\n'
        exit 0
      fi
      mkdir -p \"$HOME/.ssh\" && chmod 700 \"$HOME/.ssh\"
      line={q_loopback_line}
      if [ ! -f \"$ak\" ] || ! grep -Fqx \"$line\" \"$ak\" 2>/dev/null; then
        (umask 077; printf '%s\\n' \"$line\" >> \"$ak\") || {{ printf '{{\"error\":\"authorized_keys\"}}\\n'; exit 0; }}
      fi
      ;;
  esac
  status=$(\"$agent\" status --json 2>/dev/null || true)
  user=$( (id -un 2>/dev/null || printf '%s' \"${{USER:-}}\") | tr '\\r\\n\"\\\\' '    ')
  host=$( (hostname -s 2>/dev/null || hostname 2>/dev/null || true) | tr '\\r\\n\"\\\\' '    ')
  printf '{{\"agent_status\":%s,\"user\":\"%s\",\"computer\":\"%s\"}}\\n' \"${{status:-null}}\" \"$user\" \"$host\"
  exit 0
fi
if [ -n \"$program\" ] && [ -x \"$program\" ]; then
  printf '{{\"error\":\"outdated\"}}\\n'
else
  printf '{{\"error\":\"no_relay\"}}\\n'
fi
"
    )
}

/// Parses the JSON line printed by [`hop_enroll_script`].
pub(super) fn parse_enroll_output(
    bytes: &[u8],
    computer: &str,
    via: &str,
) -> Result<DesktopEnrolled, String> {
    #[derive(Deserialize)]
    struct ErrorAnswer {
        error: String,
        #[serde(default)]
        message: String,
    }
    #[derive(Deserialize)]
    struct AgentAnswer {
        agent_status: Option<AgentReport>,
        #[serde(default)]
        user: String,
        #[serde(default)]
        computer: String,
    }

    let trimmed = String::from_utf8_lossy(bytes);
    let trimmed = trimmed.trim();
    if trimmed.is_empty() {
        return Err(fl!(
            "devices-nearby-enroll-failed",
            computer = computer,
            via = via,
            error = "empty answer"
        ));
    }
    // Check structured error first.
    if let Ok(err) = serde_json::from_str::<ErrorAnswer>(trimmed) {
        let message = crate::notifications::safe_text(err.message.trim(), 300);
        return Err(match err.error.as_str() {
            "ssh" => fl!(
                "devices-nearby-enroll-ssh",
                computer = computer,
                via = via,
                error = message
            ),
            "outdated" => fl!(
                "devices-nearby-enroll-outdated",
                computer = computer,
                via = via
            ),
            "no_relay" => fl!("devices-nearby-enroll-no-relay", computer = computer),
            "peer_no_program" => fl!(
                "devices-nearby-enroll-peer-missing",
                computer = computer,
                via = via
            ),
            "daemon" if message.contains("listens on no relay") => {
                fl!("devices-nearby-enroll-no-relay", computer = computer)
            }
            "daemon" => fl!(
                "devices-nearby-enroll-failed",
                computer = computer,
                via = via,
                error = message
            ),
            other => fl!(
                "devices-nearby-enroll-failed",
                computer = computer,
                via = via,
                error = if message.is_empty() { other } else { &message }
            ),
        });
    }
    // Plain host via `sheprd-relay-agent`.
    if let Ok(agent) = serde_json::from_str::<AgentAnswer>(trimmed)
        && let Some(report) = agent.agent_status
    {
        return enrolled_from_agent(report, &agent.user, &agent.computer, computer, via);
    }
    // Sheprd daemon (`desktop-enroll`).
    serde_json::from_str::<DesktopEnrolled>(trimmed).map_err(|error| {
        fl!(
            "devices-nearby-enroll-failed",
            computer = computer,
            via = via,
            error = error.to_string()
        )
    })
}

fn enrolled_from_agent(
    report: AgentReport,
    user: &str,
    reported_computer: &str,
    fallback_label: &str,
    via: &str,
) -> Result<DesktopEnrolled, String> {
    if !report.running || report.relays.is_empty() {
        return Err(fl!(
            "devices-nearby-enroll-no-relay",
            computer = fallback_label
        ));
    }
    let mut relays: Vec<String> = report
        .relays
        .iter()
        .filter(|(_, state)| matches!(state, RelayState::Listening))
        .map(|(url, _)| url.clone())
        .collect();
    if relays.is_empty() {
        relays = report.relays.keys().cloned().collect();
    }
    if report.ssh_host_keys.is_empty() || user.trim().is_empty() {
        return Err(fl!(
            "devices-nearby-enroll-failed",
            computer = fallback_label,
            via = via,
            error = "missing SSH login or host keys"
        ));
    }
    let name = reported_computer.trim();
    let computer = if name.is_empty() {
        fallback_label.to_owned()
    } else {
        name.to_owned()
    };
    Ok(DesktopEnrolled {
        computer,
        identity: report.identity,
        relays,
        route: report.route,
        user: user.trim().to_owned(),
        host_keys: report.ssh_host_keys,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
