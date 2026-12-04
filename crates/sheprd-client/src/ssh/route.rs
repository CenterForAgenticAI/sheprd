//! SSH route classification, latency probing, relay region lookup, and private
//! known-hosts pins for auto-discovered routes whose SSH host keys were
//! verified against a host's already-trusted keys.

use crate::{Error, Result, StorageOperation, relay_host};
use std::{
    collections::HashMap,
    fs::{self, DirBuilder, File},
    io::{Read, Write},
    net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{LazyLock, PoisonError, RwLock, mpsc},
    time::{Duration, Instant},
};

/// How an SSH route reaches its host, ordered from most local to most indirect
/// so equal latencies break in favor of the more direct transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RouteKind {
    /// Local network (`.local`, RFC 1918 private IP, or link-local).
    Lan,
    /// Tailscale (`*.ts.net`, `100.64.0.0/10`, or `fd7a:115c:a1e0::/48`).
    Tailscale,
    /// Direct SSH host (public address, VPN, or `~/.ssh/config` alias).
    Ssh,
    /// Sheprd relay (`*.sheprd.invalid`).
    Relay,
}

impl RouteKind {
    /// Machine-readable identifier used in CLI JSON and status outputs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lan => "lan",
            Self::Tailscale => "tailscale",
            Self::Ssh => "ssh",
            Self::Relay => "relay",
        }
    }
}

/// The host part of an SSH target, lowercased, without scheme, user, port,
/// IPv6 brackets, or trailing root dot.
#[must_use]
pub fn target_host_name(target: &str) -> String {
    let target = target.trim();
    let target = target.strip_prefix("ssh://").unwrap_or(target);
    let host = target.rsplit_once('@').map_or(target, |(_, host)| host);
    let host = match host.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or(bracketed),
        None if host.matches(':').count() == 1 => host.split(':').next().unwrap_or(host),
        None => host,
    };
    host.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// Classifies an SSH target string by its transport kind without network or
/// disk I/O.
#[must_use]
pub fn classify_ssh_target(target: &str) -> RouteKind {
    if relay_host::is_relay_target(target) {
        return RouteKind::Relay;
    }
    classify_host(&target_host_name(target))
}

/// Classifies an already-normalized host name or IP address.
#[must_use]
pub fn classify_host(host: &str) -> RouteKind {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if relay_host::host_id(&host).is_some() {
        return RouteKind::Relay;
    }
    if host.ends_with(".ts.net") || host.parse::<IpAddr>().is_ok_and(is_tailscale_ip) {
        return RouteKind::Tailscale;
    }
    if host.ends_with(".local") || host.parse::<IpAddr>().is_ok_and(is_lan_ip) {
        return RouteKind::Lan;
    }
    RouteKind::Ssh
}

/// Tailscale's address ranges: `100.64.0.0/10` and `fd7a:115c:a1e0::/48`.
fn is_tailscale_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [first, second, ..] = ip.octets();
            first == 100 && (64..128).contains(&second)
        }
        IpAddr::V6(ip) => ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

/// RFC 1918 private IPv4, IPv4/IPv6 link-local, or non-Tailscale IPv6 ULA.
fn is_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => {
            let seg0 = ip.segments()[0];
            let link_local = (seg0 & 0xffc0) == 0xfe80;
            let unique_local = (seg0 & 0xfe00) == 0xfc00 && !is_tailscale_ip(IpAddr::V6(ip));
            link_local || unique_local
        }
    }
}

/// Short label of the relay currently or last carrying a `*.sheprd.invalid`
/// target, read from `<state_dir>/desktop/paths/<id>` or
/// `<state_dir>/desktop/hosts/<id>.json`. Blocks on bounded disk I/O.
#[must_use]
pub fn relay_region(target: &str) -> Option<String> {
    let host = target_host_name(target);
    let id = relay_host::host_id(&host)?;
    let proxy = relay_host::current_proxy()?;
    relay_region_in(&proxy.state_dir, id)
}

fn relay_region_in(state_dir: &Path, id: &str) -> Option<String> {
    let desktop = relay_host::directory(state_dir);
    let last_path = desktop.join("paths").join(id);
    if let Some(url) = read_bounded_utf8(&last_path, 4 * 1024)
        && let Some(label) = relay_url_label(url.trim())
    {
        return Some(label);
    }
    let record_path = desktop.join("hosts").join(format!("{id}.json"));
    let json = read_bounded_utf8(&record_path, 256 * 1024)?;
    #[derive(serde::Deserialize)]
    struct MinimalRecord {
        #[serde(default)]
        relays: Vec<String>,
    }
    let record: MinimalRecord = serde_json::from_str(&json).ok()?;
    record
        .relays
        .iter()
        .find_map(|url| relay_url_label(url.trim()))
}

fn read_bounded_utf8(path: &Path, limit: u64) -> Option<String> {
    let file = File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > limit {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Turns a relay URL such as `https://fra1.relay.sheprd.org` into `"fra1"`, or
/// falls back to the relay's host name.
pub(crate) fn relay_url_label(url: &str) -> Option<String> {
    let stripped = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let authority = stripped.split('/').next()?.trim();
    let host = authority.split(':').next()?.trim().trim_end_matches('.');
    if host.is_empty() {
        return None;
    }
    if let Some(region) = host.strip_suffix(".relay.sheprd.org")
        && !region.is_empty()
        && !region.contains('.')
    {
        return Some(region.to_owned());
    }
    Some(host.to_owned())
}

/// Resolved direct-TCP probe target from `ssh -G`, or `None` if the target
/// routes through a custom `ProxyCommand` or `ProxyJump`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DirectProbeTarget {
    host: String,
    port: u16,
}

/// Measures the round-trip latency of reaching an SSH server at `target`,
/// verifying an `"SSH-"` banner arrives so non-SSH ports and offline relay
/// routes are not reported reachable. Blocks on network/subprocess I/O: call
/// from a background thread.
#[must_use]
pub fn probe_ssh_route_rtt(target: &str, timeout: Duration) -> Option<Duration> {
    if crate::catalog::validate_target(target).is_err() {
        return None;
    }
    if relay_host::is_relay_target(target) {
        return probe_relay_rtt(target, timeout);
    }
    let resolved = resolve_direct_probe(target)?;
    probe_direct_tcp(&resolved.host, resolved.port, timeout)
}

/// Resolves `(hostname, port)` via `ssh -G` for a non-relay target, returning
/// `None` if a custom `ProxyCommand` or `ProxyJump` is configured.
fn resolve_direct_probe(target: &str) -> Option<DirectProbeTarget> {
    let mut command = crate::environment::command("ssh");
    command.args(["-G", "--", target]);
    let (status, output) = super::run(&mut command, Duration::from_secs(3), || false).ok()?;
    if !status.success() {
        return None;
    }
    parse_direct_probe(&output)
}

fn parse_direct_probe(output: &[u8]) -> Option<DirectProbeTarget> {
    let text = std::str::from_utf8(output).ok()?;
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix(' '))
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    if let Some(proxy) = value("proxycommand")
        && !proxy.eq_ignore_ascii_case("none")
    {
        return None;
    }
    if let Some(jump) = value("proxyjump")
        && !jump.eq_ignore_ascii_case("none")
    {
        return None;
    }
    Some(DirectProbeTarget {
        host: value("hostname")?.to_ascii_lowercase(),
        port: value("port")?.parse().ok()?,
    })
}

/// Connects over TCP to `(host, port)` within `timeout`, measures the TCP
/// connect RTT, and confirms the peer speaks SSH (`SSH-` banner).
fn probe_direct_tcp(host: &str, port: u16, timeout: Duration) -> Option<Duration> {
    let deadline = Instant::now() + timeout;
    let addrs = resolve_socket_addrs(host, port, timeout)?;
    for addr in addrs.into_iter().take(4) {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return None;
        };
        if remaining.is_zero() {
            return None;
        }
        let connect_start = Instant::now();
        let Ok(mut stream) = TcpStream::connect_timeout(&addr, remaining) else {
            continue;
        };
        let rtt = connect_start.elapsed();
        let banner_wait = deadline
            .checked_duration_since(Instant::now())
            .unwrap_or(Duration::ZERO)
            .min(Duration::from_millis(1_500));
        if banner_wait.is_zero() {
            return None;
        }
        let _ = stream.set_read_timeout(Some(banner_wait));
        let mut banner = [0u8; 4];
        if stream.read_exact(&mut banner).is_ok() && banner == *b"SSH-" {
            return Some(rtt);
        }
    }
    None
}

/// Resolves `(host, port)` off the caller's thread so a stalled DNS lookup
/// respects `timeout`.
fn resolve_socket_addrs(host: &str, port: u16, timeout: Duration) -> Option<Vec<SocketAddr>> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Some(vec![SocketAddr::new(ip, port)]);
    }
    let owned = host.to_owned();
    let (tx, rx) = mpsc::sync_channel(1);
    let _ = std::thread::Builder::new()
        .name("sheprd-route-dns".into())
        .spawn(move || {
            let resolved = (owned.as_str(), port)
                .to_socket_addrs()
                .ok()
                .map(|iter| iter.collect::<Vec<_>>());
            let _ = tx.send(resolved);
        });
    rx.recv_timeout(timeout).ok().flatten()
}

/// Probes a `USER@r-ID.sheprd.invalid` host by running `relay-connect` and
/// timing until the remote SSH server's `"SSH-"` banner arrives.
fn probe_relay_rtt(target: &str, timeout: Duration) -> Option<Duration> {
    let host = target_host_name(target);
    let _id = relay_host::host_id(&host)?;
    let proxy = relay_host::current_proxy()?;
    let start = Instant::now();
    let mut command = crate::new_command(&proxy.program);
    command
        .arg("relay-connect")
        .arg("--state-dir")
        .arg(&proxy.state_dir)
        .arg(&host)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::sync_channel(1);
    let _ = std::thread::Builder::new()
        .name("sheprd-relay-probe".into())
        .spawn(move || {
            let mut banner = [0u8; 4];
            let ok = stdout.read_exact(&mut banner).is_ok() && banner == *b"SSH-";
            let _ = tx.send(ok);
        });
    let matched = rx.recv_timeout(timeout).unwrap_or(false);
    let elapsed = start.elapsed();
    let _ = child.kill();
    let _ = child.wait();
    matched.then_some(elapsed)
}

/// Private `known_hosts` files pinned for auto-discovered routes whose SSH host
/// key was cryptographically confirmed against a saved host's trusted key.
static VERIFIED_ROUTES: LazyLock<RwLock<HashMap<String, PathBuf>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Registers a verified private `known_hosts` file for `target`.
pub fn register_verified_route(target: &str, known_hosts: PathBuf) {
    VERIFIED_ROUTES
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(target.to_owned(), known_hosts);
}

/// SSH options pinning `target` to its verified private `known_hosts` file, if
/// registered. Empty for ordinary targets.
pub(crate) fn options(target: &str) -> Vec<String> {
    let path = VERIFIED_ROUTES
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(target)
        .cloned();
    let Some(path) = path else {
        return Vec::new();
    };
    let Some(quoted) = relay_host::quoted(&path) else {
        return Vec::new();
    };
    [
        format!("UserKnownHostsFile={quoted}"),
        "GlobalKnownHostsFile=/dev/null".to_owned(),
        "StrictHostKeyChecking=yes".to_owned(),
        "CheckHostIP=no".to_owned(),
    ]
    .into_iter()
    .flat_map(|option| ["-o".to_owned(), option])
    .collect()
}

/// Writes `<known_name> <key>` privately under `<state_dir>/routes/known_hosts.d/`
/// and registers it so `ssh` strictly checks `target` against `key` without
/// modifying the user's `~/.ssh/known_hosts`. Blocks on `ssh -G` and disk I/O.
pub fn write_verified_route_known_hosts(
    state_dir: &Path,
    target: &str,
    key: &str,
) -> Result<PathBuf> {
    crate::catalog::validate_target(target)?;
    let key = key.trim();
    if key.is_empty() || key.chars().any(char::is_control) {
        return Err(Error::RemoteOutput);
    }
    let destination = super::resolve_destination(target)?;
    let name = if destination.port == 22 {
        destination.host
    } else {
        format!("[{}]:{}", destination.host, destination.port)
    };
    let folder = state_dir.join("routes").join("known_hosts.d");
    let mut dir = DirBuilder::new();
    dir.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        dir.mode(0o700);
    }
    dir.create(&folder)
        .map_err(|error| Error::storage(StorageOperation::CreateDirectory, &folder, error))?;
    let path = folder.join(target_file_id(target));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options
        .open(&path)
        .map_err(|error| Error::storage(StorageOperation::Create, &path, error))?;
    let line = format!("{name} {key}\n");
    file.write_all(line.as_bytes())
        .map_err(|error| Error::storage(StorageOperation::Write, &path, error))?;
    file.sync_all()
        .map_err(|error| Error::storage(StorageOperation::Sync, &path, error))?;
    register_verified_route(target, path.clone());
    Ok(path)
}

/// Deterministic 32-hex-char filename for `target` (128-bit FNV-1a).
fn target_file_id(target: &str) -> String {
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    let mut hash = OFFSET;
    for byte in target.as_bytes() {
        hash ^= u128::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:032x}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
