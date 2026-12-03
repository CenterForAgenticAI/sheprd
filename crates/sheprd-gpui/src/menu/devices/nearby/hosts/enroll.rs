//! Two-phase peer-mediated enrollment for a discovered host:
//!
//! 1. **Read-only inspection ([`inspect_via_peer`]):** queries the target
//!    through the connected peer over SSH without sending any desktop keys or
//!    private relay listen tokens and without modifying the target. Checks the
//!    returned SSH host keys against locally known keys of this computer, the
//!    peer (both relay peers and direct-SSH peers via `ssh-keygen -F`), and
//!    already-saved relay hosts. The UI asks the user to paste the target's
//!    `SHA256:...` fingerprint from `ssh-keygen -lf` out of band without
//!    revealing the peer-reported fingerprint for blind click-through.
//! 2. **Confirmed enrollment ([`enroll_confirmed_via_peer`]):** runs only
//!    after the user's pasted fingerprint matches Phase 1 and the user clicks
//!    **Trust and add**. Enrolls this desktop without sending private relay
//!    listen tokens, verifies exact Phase 1 -> Phase 2 host-key and user
//!    binding, unconditionally verifies the target's P-256 route-key
//!    attestation (signed by `sheprd-remote-control` or `sheprd-relay-agent`),
//!    and writes the pinned relay record locally.

use super::{DiscoveredHost, target_relay_id, target_user};
use crate::{
    i18n::fl,
    remote::nearby::{self, desktop},
    teleport::Host,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use sheprd_client::{ConnectTarget, ScriptLimits, relay_host, shell_quote};
use sheprd_relay::RouteId;
use sheprd_remote_control::control::{
    desktop::{DesktopEnroll, DesktopEnrolled, DesktopKeys, DesktopSaved},
    relays::Offer as RelayOffer,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read as _,
    path::Path,
    process::Stdio,
    sync::atomic::AtomicBool,
    time::Duration,
};

/// Bound on read-only inspection or enrollment answer from a target host.
const MAX_ENROLL_OUTPUT: u64 = 256 * 1024;
/// Idle timeout for inspecting a target host through a peer.
const INSPECT_IDLE: Duration = Duration::from_secs(20);
/// Idle timeout for enrolling a target through a peer (includes daemon start if needed).
const ENROLL_IDLE: Duration = Duration::from_secs(45);
/// OpenSSH server host key files checked locally to detect self-impersonation.
const LOCAL_HOST_KEYS: [&str; 3] = [
    "/etc/ssh/ssh_host_ed25519_key.pub",
    "/etc/ssh/ssh_host_ecdsa_key.pub",
    "/etc/ssh/ssh_host_rsa_key.pub",
];

/// SSH host key metadata and OpenSSH `SHA256:...` digest computed from a
/// `TYPE BASE64` key line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::menu::devices::nearby) struct HostKeyFingerprint {
    pub(in crate::menu::devices::nearby) kind: String,
    pub(in crate::menu::devices::nearby) fingerprint: String,
    pub(in crate::menu::devices::nearby) host_file: String,
}

/// Read-only inspection result for a discovered host, awaiting out-of-band
/// `SHA256:...` fingerprint entry and explicit confirmation before any desktop
/// keys leave this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::menu::devices::nearby) struct PendingInspection {
    pub(in crate::menu::devices::nearby) host: DiscoveredHost,
    pub(in crate::menu::devices::nearby) computer: String,
    pub(in crate::menu::devices::nearby) user: String,
    pub(in crate::menu::devices::nearby) host_keys: Vec<String>,
    pub(in crate::menu::devices::nearby) fingerprints: Vec<HostKeyFingerprint>,
}

/// Parsed answer from Phase 1 read-only inspection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct InspectedHost {
    pub(super) computer: String,
    pub(super) user: String,
    pub(super) host_keys: Vec<String>,
}

/// Derives the 16-hex relay host id (`r-ID.sheprd.invalid`) from a base64url
/// [`RouteId`].
pub(super) fn route_host_id(route: &str) -> Option<String> {
    let parsed = RouteId::parse(route)?;
    Some(
        parsed.as_bytes()[..relay_host::ID_LEN / 2]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}

/// Normalizes a single `TYPE BASE64 [comment]` SSH public key to `TYPE BASE64`.
fn normalize_host_key(line: &str) -> Option<String> {
    if line.len() > 16 * 1024 || line.chars().any(char::is_control) {
        return None;
    }
    let mut parts = line.split_ascii_whitespace();
    let (Some(kind), Some(blob)) = (parts.next(), parts.next()) else {
        return None;
    };
    if !kind.starts_with("ssh-") && !kind.starts_with("ecdsa-") {
        return None;
    }
    STANDARD.decode(blob).ok()?;
    Some(format!("{kind} {blob}"))
}

/// Parses `TYPE BASE64` SSH host key lines and computes their OpenSSH
/// `SHA256:...` fingerprints. Returns `None` if empty or any key is invalid.
pub(super) fn host_key_fingerprints(keys: &[String]) -> Option<Vec<HostKeyFingerprint>> {
    if keys.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(keys.len());
    for line in keys {
        if line.len() > 16 * 1024 || line.chars().any(char::is_control) {
            return None;
        }
        let mut parts = line.split_ascii_whitespace();
        let (Some(raw_kind), Some(blob), None) = (parts.next(), parts.next(), parts.next()) else {
            return None;
        };
        if !raw_kind.starts_with("ssh-") && !raw_kind.starts_with("ecdsa-") {
            return None;
        }
        let decoded = STANDARD.decode(blob).ok()?;
        let digest = Sha256::digest(&decoded);
        // i18n: data
        let fingerprint = format!("SHA256:{}", STANDARD_NO_PAD.encode(digest));
        // i18n: data
        let (kind, host_file) = match raw_kind {
            "ssh-ed25519" => ("ED25519", "/etc/ssh/ssh_host_ed25519_key.pub"),
            k if k.starts_with("ecdsa-") => ("ECDSA", "/etc/ssh/ssh_host_ecdsa_key.pub"),
            "ssh-rsa" => ("RSA", "/etc/ssh/ssh_host_rsa_key.pub"),
            other => (other, "/etc/ssh/ssh_host_ed25519_key.pub"),
        };
        out.push(HostKeyFingerprint {
            kind: kind.to_owned(),
            fingerprint,
            host_file: host_file.to_owned(),
        });
    }
    Some(out)
}

/// Extracts a normalized OpenSSH `SHA256:...` fingerprint from either a raw
/// `SHA256:<base64>` token or a full `ssh-keygen -lf` line (e.g.,
/// `256 SHA256:<base64> root@host (ED25519)`).
pub(super) fn extract_sha256_fingerprint(text: &str) -> Option<String> {
    for token in text.split_ascii_whitespace() {
        // i18n: data
        if let Some(rest) = token
            .strip_prefix("SHA256:")
            .or_else(|| token.strip_prefix("sha256:"))
        {
            let digest = rest.trim_end_matches('=');
            if digest.len() == 43 && STANDARD_NO_PAD.decode(digest).is_ok() {
                // i18n: data
                return Some(format!("SHA256:{digest}"));
            }
        }
    }
    None
}

/// Checks whether the user-entered `SHA256:...` fingerprint matches one of the
/// target host keys inspected in Phase 1, returning the normalized fingerprint.
pub(in crate::menu::devices::nearby) fn matches_confirmed_fingerprint(
    pending: &PendingInspection,
    entered: &str,
) -> Option<String> {
    let normalized = extract_sha256_fingerprint(entered)?;
    pending
        .fingerprints
        .iter()
        .any(|key| key.fingerprint == normalized)
        .then_some(normalized)
}

/// Collects locally trusted SSH host keys (`TYPE BASE64`) that a newly
/// discovered target must never share: this computer's own SSH host keys,
/// every locally saved relay host's pinned keys (including relay peers), and
/// a direct-SSH peer's locally known host keys from `~/.ssh/known_hosts`.
fn forbidden_host_keys(via_target: &ConnectTarget) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for path in LOCAL_HOST_KEYS {
        if let Some(text) = read_small_file(Path::new(path))
            && let Some(first) = text.lines().next()
            && let Some(key) = normalize_host_key(first)
        {
            keys.insert(key);
        }
    }
    if let Ok(state_dir) = crate::remote::state_dir() {
        let dir = relay_host::directory(&state_dir).join("known_hosts.d");
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten().take(128) {
                if let Some(text) = read_small_file(&entry.path()) {
                    collect_known_hosts_keys(&text, &mut keys);
                }
            }
        }
    }
    if let ConnectTarget::Ssh { target, .. } = via_target
        && !relay_host::is_relay_target(target)
        && let Some(lookup) = ssh_keygen_lookup_host(target)
    {
        // Local read-only lookup against `~/.ssh/known_hosts` (supports hashed entries).
        if let Ok(output) = sheprd_client::new_command("ssh-keygen")
            .args(["-F", &lookup])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            && output.status.success()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            collect_known_hosts_keys(&text, &mut keys);
        }
    }
    keys
}

fn read_small_file(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut text = String::new();
    file.take(64 * 1024).read_to_string(&mut text).ok()?;
    Some(text)
}

fn collect_known_hosts_keys(text: &str, out: &mut BTreeSet<String>) {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_ascii_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        let (kind, blob) = if first.starts_with('@') {
            let (_host, Some(kind), Some(blob)) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            (kind, blob)
        } else {
            let (Some(kind), Some(blob)) = (parts.next(), parts.next()) else {
                continue;
            };
            (kind, blob)
        };
        if let Some(key) = normalize_host_key(&format!("{kind} {blob}")) {
            out.insert(key);
        }
    }
}

/// Formats `[ssh://][USER@]HOST[:PORT]` for `ssh-keygen -F`: bare `HOST` for
/// port 22 or omitted port, `[HOST]:PORT` for non-default ports.
pub(super) fn ssh_keygen_lookup_host(target: &str) -> Option<String> {
    let authority = target.strip_prefix("ssh://").unwrap_or(target);
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, rest)| rest);
    let (host, port) = if let Some(rest) = host_port.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = after.strip_prefix(':');
        (host, port)
    } else if let Some((host, port)) = host_port.rsplit_once(':')
        && !host.contains(':')
        && port.bytes().all(|b| b.is_ascii_digit())
    {
        (host, Some(port))
    } else {
        (host_port, None)
    };
    if host.is_empty() || host.starts_with('-') || host.chars().any(char::is_control) {
        return None;
    }
    match port {
        Some(port) if !port.is_empty() && port != "22" => Some(format!("[{host}]:{port}")),
        _ => Some(host.to_owned()),
    }
}

/// Validates a Phase 1 read-only inspection answer against the target host and
/// locally known forbidden host keys (self, peer, and already-saved hosts).
pub(super) fn validate_inspected(
    host: &DiscoveredHost,
    inspected: &InspectedHost,
    forbidden_keys: &BTreeSet<String>,
) -> Result<PendingInspection, String> {
    let mismatch = || {
        fl!(
            "devices-nearby-enroll-mismatch",
            computer = host.label.as_str(),
            via = host.via_label.as_str()
        )
    };
    let user = inspected.user.trim();
    if user.is_empty() {
        return Err(mismatch());
    }
    if let Some(expected_user) = target_user(&host.target)
        && user != expected_user
    {
        return Err(mismatch());
    }
    let mut normalized = Vec::new();
    for raw in &inspected.host_keys {
        let key = normalize_host_key(raw).ok_or_else(mismatch)?;
        if forbidden_keys.contains(&key) {
            return Err(mismatch());
        }
        if !normalized.contains(&key) {
            normalized.push(key);
        }
    }
    let fingerprints = host_key_fingerprints(&normalized).ok_or_else(mismatch)?;
    let computer_name = crate::notifications::safe_text(inspected.computer.trim(), 64);
    let computer = if computer_name.is_empty() {
        host.label.clone()
    } else {
        computer_name
    };
    Ok(PendingInspection {
        host: host.clone(),
        computer,
        user: user.to_owned(),
        host_keys: normalized,
        fingerprints,
    })
}

/// Validates a Phase 2 enrollment answer against the Phase 1 verified
/// [`PendingInspection`], the user-entered `confirmed_fingerprint`, this
/// computer's keys, locally known forbidden keys, and an unconditional P-256
/// route-key attestation.
///
/// Returns the single normalized SSH host key whose `SHA256:...` digest matches
/// `confirmed_fingerprint`, so callers pin only the key the user verified out
/// of band and never unverified sibling keys smuggled by a compromised peer.
pub(super) fn validate_confirmed_enrolled(
    pending: &PendingInspection,
    confirmed_fingerprint: &str,
    enrolled: &DesktopEnrolled,
    local_keys: &DesktopKeys,
    forbidden_keys: &BTreeSet<String>,
) -> Result<String, String> {
    let mismatch = || {
        fl!(
            "devices-nearby-enroll-mismatch",
            computer = pending.host.label.as_str(),
            via = pending.host.via_label.as_str()
        )
    };
    let enrolled_id = route_host_id(&enrolled.route).ok_or_else(mismatch)?;
    if local_keys
        .self_route_id
        .as_deref()
        .is_some_and(|id| id.eq_ignore_ascii_case(&enrolled_id))
    {
        return Err(mismatch());
    }
    if let ConnectTarget::Ssh { target, .. } = &pending.host.via_target
        && target_relay_id(target).is_some_and(|peer_id| peer_id.eq_ignore_ascii_case(&enrolled_id))
    {
        return Err(mismatch());
    }
    if let Some(expected_id) = target_relay_id(&pending.host.target)
        && !expected_id.eq_ignore_ascii_case(&enrolled_id)
    {
        return Err(mismatch());
    }
    if enrolled.user != pending.user {
        return Err(mismatch());
    }
    if let Some(expected_user) = target_user(&pending.host.target)
        && enrolled.user != expected_user
    {
        return Err(mismatch());
    }
    // Every host key returned by enrollment must match the exact set inspected
    // in Phase 1, must never match a forbidden key, and must include the exact
    // SHA256 fingerprint the user entered out of band.
    let expected_keys: BTreeSet<&str> = pending.host_keys.iter().map(String::as_str).collect();
    let mut actual_keys = BTreeSet::new();
    for raw in &enrolled.host_keys {
        let key = normalize_host_key(raw).ok_or_else(mismatch)?;
        if forbidden_keys.contains(&key) {
            return Err(mismatch());
        }
        actual_keys.insert(key);
    }
    if actual_keys.len() != expected_keys.len()
        || !actual_keys
            .iter()
            .all(|key| expected_keys.contains(key.as_str()))
    {
        return Err(mismatch());
    }
    let normalized_list: Vec<String> = actual_keys.into_iter().collect();
    let actual_fps = host_key_fingerprints(&normalized_list).ok_or_else(mismatch)?;
    let verified_key = normalized_list
        .into_iter()
        .zip(actual_fps)
        .find_map(|(key, fp)| (fp.fingerprint == confirmed_fingerprint).then_some(key))
        .ok_or_else(mismatch)?;
    // Unconditionally require a valid P-256 route-key attestation for every
    // peer-mediated enrollment (both daemon and relay-agent targets).
    if !enrolled.verify_attestation(&local_keys.dial, &local_keys.tunnel) {
        return Err(mismatch());
    }
    Ok(verified_key)
}

/// Phase 1: read-only SSH probe through `host.via_target` to fetch `host`'s
/// SSH host keys and login user without sending desktop keys or relay tokens.
/// Blocking.
pub(in crate::menu::devices::nearby) fn inspect_via_peer(
    host: &DiscoveredHost,
    cancelled: &AtomicBool,
) -> Result<PendingInspection, String> {
    let script = hop_inspect_script(&host.target);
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
        &b""[..],
        &mut output,
        ScriptLimits {
            output: MAX_ENROLL_OUTPUT,
            idle: INSPECT_IDLE,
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
    let inspected = parse_inspect_output(&output, &host.label, &host.via_label)?;
    let forbidden = forbidden_host_keys(&host.via_target);
    validate_inspected(host, &inspected, &forbidden)
}

/// Phase 2: runs only after the user enters a matching out-of-band `SHA256`
/// host key fingerprint and explicitly clicks **Trust and add**. Enrolls this
/// desktop through the peer without sending private relay listen tokens,
/// validates the route-key-attested answer against the confirmed fingerprint,
/// and writes the pinned relay record locally. Blocking.
pub(in crate::menu::devices::nearby) fn enroll_confirmed_via_peer(
    pending: &PendingInspection,
    confirmed_fingerprint: &str,
    configured_relays: &[String],
    cancelled: &AtomicBool,
) -> Result<DesktopSaved, String> {
    let host = &pending.host;
    let local_keys = desktop::keys().map_err(|error| {
        fl!(
            "devices-nearby-enroll-failed",
            computer = host.label.as_str(),
            via = host.via_label.as_str(),
            error = error
        )
    })?;
    let name = nearby::host_name();
    // Never send private relay listen tokens through an intermediary peer:
    // share only relay endpoint URLs (with empty tokens) so a compromised peer
    // cannot harvest private relay credentials.
    let relay_offer = (!configured_relays.is_empty()).then(|| RelayOffer {
        source: name.clone(),
        relays: configured_relays.to_vec(),
        tokens: BTreeMap::new(),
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
    let forbidden = forbidden_host_keys(&host.via_target);
    let verified_key = validate_confirmed_enrolled(
        pending,
        confirmed_fingerprint,
        &enrolled,
        &local_keys,
        &forbidden,
    )?;
    // Pin only the single SSH host key whose fingerprint the user verified out
    // of band: never write unverified sibling keys to `known_hosts.d/`.
    let pinned = DesktopEnrolled {
        host_keys: vec![verified_key],
        ..enrolled
    };
    let mut saved = desktop::save_enrolled(&pinned).map_err(|error| {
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

/// Wraps `target_script` in a peer-side SSH hop to `target`, using the peer's
/// `relay-connect` when `target` is itself a relay host.
fn hop_ssh_script(target: &str, target_script: &str) -> String {
    let remote_cmd = format!("/bin/sh -c {}", shell_quote(target_script));
    let q_target = shell_quote(target);
    let q_cmd = shell_quote(&remote_cmd);
    // i18n: data
    let ssh_agent_setup = "\
if [ -z \"${SSH_AUTH_SOCK:-}\" ] && command -v launchctl >/dev/null 2>&1; then
  sock=$(launchctl getenv SSH_AUTH_SOCK 2>/dev/null || true)
  if [ -n \"$sock\" ] && [ -S \"$sock\" ]; then SSH_AUTH_SOCK=\"$sock\"; export SSH_AUTH_SOCK; fi
fi
";
    if relay_host::is_relay_target(target) {
        let find = crate::remote::program::find_program!();
        format!(
            // i18n: data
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
            // i18n: data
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

/// Phase 1 read-only inspection script run on the peer: reads only the target's
/// SSH host keys, user, hostname, and whether an attestation-capable daemon or
/// relay agent is installed. Modifies nothing and carries no tokens or keys.
pub(super) fn hop_inspect_script(target: &str) -> String {
    let find = crate::remote::program::find_program!();
    let target_script = format!(
        // i18n: data
        "{find}\
mode=\"no_relay\"
if [ -n \"$program\" ] && [ -x \"$program\" ]; then
  usage=$(\"$program\" --help 2>&1 || true)
  case \"$usage\" in
    *'desktop-enroll'*) mode=\"daemon\" ;;
    *) mode=\"outdated\" ;;
  esac
fi
if [ \"$mode\" != \"daemon\" ]; then
  agent=\"$HOME/.local/bin/sheprd-relay-agent\"
  if [ ! -x \"$agent\" ]; then
    agent=$(command -v sheprd-relay-agent || true)
  fi
  if [ -n \"$agent\" ] && [ -x \"$agent\" ]; then
    agent_usage=$(\"$agent\" --help 2>&1 || true)
    case \"$agent_usage\" in
      *'--ssh-key'*'--json'*) mode=\"agent\" ;;
      *) mode=\"outdated\" ;;
    esac
  fi
fi
if [ \"$mode\" = \"outdated\" ] || [ \"$mode\" = \"no_relay\" ]; then
  printf '{{\"error\":\"%s\"}}\\n' \"$mode\"
  exit 0
fi
user=$( (id -un 2>/dev/null || printf '%s' \"${{USER:-}}\") | tr '\\r\\n\"\\\\' '    ')
host=$( (hostname -s 2>/dev/null || hostname 2>/dev/null || true) | tr '\\r\\n\"\\\\' '    ')
keys=\"\"
for f in /etc/ssh/ssh_host_ed25519_key.pub /etc/ssh/ssh_host_ecdsa_key.pub /etc/ssh/ssh_host_rsa_key.pub; do
  if [ -r \"$f\" ]; then
    line=$(head -n 1 \"$f\" 2>/dev/null | awk '{{if (NF >= 2) print $1 \" \" $2}}' | tr '\\r\\n\"\\\\' '    ')
    if [ -n \"$line\" ]; then
      if [ -n \"$keys\" ]; then keys=\"$keys,\"; fi
      keys=\"$keys\\\"$line\\\"\"
    fi
  fi
done
printf '{{\"mode\":\"%s\",\"user\":\"%s\",\"computer\":\"%s\",\"host_keys\":[%s]}}\\n' \"$mode\" \"$user\" \"$host\" \"$keys\"
"
    );
    hop_ssh_script(target, &target_script)
}

/// Phase 2 script run on the peer after out-of-band fingerprint confirmation:
/// enrolls this desktop into the target's daemon (`desktop-enroll`) or
/// `sheprd-relay-agent authorize --ssh-key --json` (both produce P-256
/// route-key-attested `DesktopEnrolled` JSON).
pub(super) fn hop_enroll_script(
    target: &str,
    dial: &str,
    tunnel: &str,
    ssh_key: &str,
    label: &str,
) -> String {
    let target_script = target_enroll_script(dial, tunnel, ssh_key, label);
    hop_ssh_script(target, &target_script)
}

/// Script executed on the target host (`studio`): tries `sheprd-remote-control
/// desktop-enroll` first, then `sheprd-relay-agent authorize --ssh-key --json`.
/// Refuses older agents that cannot sign a route-key attestation.
pub(super) fn target_enroll_script(dial: &str, tunnel: &str, ssh_key: &str, label: &str) -> String {
    let find = crate::remote::program::find_program!();
    let q_dial = shell_quote(dial);
    let q_tunnel = shell_quote(tunnel);
    let q_label = shell_quote(label);
    let q_ssh_key = shell_quote(ssh_key);
    format!(
        // i18n: data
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
    *'--ssh-key'*'--json'*)
      errfile=$(mktemp)
      if out=$(\"$agent\" authorize {q_dial} {q_tunnel} {q_label} --ssh-key {q_ssh_key} --json 2>\"$errfile\"); then
        rm -f \"$errfile\"
        printf '%s\\n' \"$out\"
        exit 0
      fi
      err=$(head -c 512 \"$errfile\" | tr '\\r\\n\"\\\\' '    ')
      rm -f \"$errfile\"
      printf '{{\"error\":\"agent_authorize\",\"message\":\"%s\"}}\\n' \"$err\"
      exit 0
      ;;
    *)
      printf '{{\"error\":\"outdated\"}}\\n'
      exit 0
      ;;
  esac
fi
if [ -n \"$program\" ] && [ -x \"$program\" ]; then
  printf '{{\"error\":\"outdated\"}}\\n'
else
  printf '{{\"error\":\"no_relay\"}}\\n'
fi
"
    )
}

#[derive(Deserialize)]
struct ErrorAnswer {
    error: String,
    #[serde(default)]
    message: String,
}

fn format_error_answer(err: ErrorAnswer, computer: &str, via: &str) -> String {
    let message = crate::notifications::safe_text(err.message.trim(), 300);
    match err.error.as_str() {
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
        "no_login" => fl!(
            "devices-nearby-enroll-failed",
            computer = computer,
            via = via,
            error = fl!("devices-nearby-enroll-missing-login")
        ),
        "peer_no_program" => fl!(
            "devices-nearby-enroll-peer-missing",
            computer = computer,
            via = via
        ),
        // i18n: data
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
    }
}

/// Parses the JSON line printed by [`hop_inspect_script`].
pub(super) fn parse_inspect_output(
    bytes: &[u8],
    computer: &str,
    via: &str,
) -> Result<InspectedHost, String> {
    #[derive(Deserialize)]
    struct InspectAnswer {
        mode: String,
        #[serde(default)]
        user: String,
        #[serde(default)]
        computer: String,
        #[serde(default)]
        host_keys: Vec<String>,
    }

    let trimmed = String::from_utf8_lossy(bytes);
    let trimmed = trimmed.trim();
    if trimmed.is_empty() {
        return Err(fl!(
            "devices-nearby-enroll-failed",
            computer = computer,
            via = via,
            error = fl!("devices-nearby-enroll-empty")
        ));
    }
    if let Ok(err) = serde_json::from_str::<ErrorAnswer>(trimmed) {
        return Err(format_error_answer(err, computer, via));
    }
    let answer: InspectAnswer = serde_json::from_str(trimmed).map_err(|error| {
        fl!(
            "devices-nearby-enroll-failed",
            computer = computer,
            via = via,
            error = error.to_string()
        )
    })?;
    if !matches!(answer.mode.as_str(), "daemon" | "agent") {
        return Err(fl!(
            "devices-nearby-enroll-mismatch",
            computer = computer,
            via = via
        ));
    }
    if answer.host_keys.is_empty() || answer.user.trim().is_empty() {
        return Err(fl!(
            "devices-nearby-enroll-failed",
            computer = computer,
            via = via,
            error = fl!("devices-nearby-enroll-missing-login")
        ));
    }
    Ok(InspectedHost {
        computer: answer.computer,
        user: answer.user,
        host_keys: answer.host_keys,
    })
}

/// Parses the attested `DesktopEnrolled` JSON line printed by
/// [`hop_enroll_script`].
pub(super) fn parse_enroll_output(
    bytes: &[u8],
    computer: &str,
    via: &str,
) -> Result<DesktopEnrolled, String> {
    let trimmed = String::from_utf8_lossy(bytes);
    let trimmed = trimmed.trim();
    if trimmed.is_empty() {
        return Err(fl!(
            "devices-nearby-enroll-failed",
            computer = computer,
            via = via,
            error = fl!("devices-nearby-enroll-empty")
        ));
    }
    if let Ok(err) = serde_json::from_str::<ErrorAnswer>(trimmed) {
        return Err(format_error_answer(err, computer, via));
    }
    serde_json::from_str::<DesktopEnrolled>(trimmed).map_err(|error| {
        fl!(
            "devices-nearby-enroll-failed",
            computer = computer,
            via = via,
            error = error.to_string()
        )
    })
}
