//! NixOS's iptables service has no firewalld API. Inspect its active
//! systemd unit's generated rules without requesting elevated privileges.
//! Never interpret an offline peer or a failed SSH handshake as a firewall.
//!
//! The exceptions Sheprd added are kept in a record until they are removed
//! or the firewall reloads, which drops them. One that remote control no
//! longer uses is planned away through the same approval as firewalld's.

mod change;
mod record;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

pub use change::{allow, apply};

use crate::app::{
    config::{Bind, RemoteConfig},
    firewall,
    firewalld::{Change, Error, Plan, Result},
};
use record::Entry;
use std::{
    ffi::OsStr,
    fs,
    net::{IpAddr, Ipv4Addr},
    path::Path,
};

const SYSTEMCTL: &str = "/run/current-system/sw/bin/systemctl";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LanRule {
    address: Ipv4Addr,
    network: Ipv4Addr,
    prefix: u32,
    port: u16,
    generation: u128,
    changed: u64,
}

impl LanRule {
    pub fn subnet(self) -> String {
        format!("{}/{}", self.network, self.prefix)
    }

    pub fn port(self) -> u16 {
        self.port
    }

    /// Whether remote control, as `config` sets it, listens where this
    /// exception lets traffic through.
    fn serves(self, config: &RemoteConfig) -> bool {
        config.enabled && config.port == self.port && listens(config, self.address)
    }

    fn same_network(self, other: Self) -> bool {
        (self.address, self.network, self.prefix) == (other.address, other.network, other.prefix)
    }

    /// Whether both name the same traffic, whenever they were made.
    fn same_traffic(self, other: Self) -> bool {
        self.port == other.port && self.same_network(other)
    }
}

fn listens(config: &RemoteConfig, address: Ipv4Addr) -> bool {
    match config.bind {
        Bind::All => true,
        Bind::Address(bound) => bound.is_unspecified() || bound == IpAddr::V4(address),
    }
}

fn property<'a>(unit: &'a str, key: &str) -> Option<&'a str> {
    unit.lines().find_map(|line| line.strip_prefix(key))
}

fn active_script(unit: &str) -> Option<&Path> {
    if property(unit, "ActiveState=")? != "active" {
        return None;
    }
    let path = property(unit, "ExecStart={ path=")?
        .split_whitespace()
        .next()?;
    let name = path
        .strip_prefix("/nix/store/")?
        .strip_suffix("-firewall-start/bin/firewall-start")?;
    (!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(Path::new(path))
}

fn default_interface(routes: &str) -> Option<&str> {
    routes
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let name = fields.next()?;
            if fields.next()? != "00000000" {
                return None;
            }
            let metric = fields.nth(4)?.parse::<u32>().ok()?;
            (fields.next()? == "00000000").then_some((metric, name))
        })
        .min()
        .map(|(_, name)| name)
}

/// Only recognize the standard default-deny chain. A trusted interface,
/// allowed range or an unfamiliar accept rule is reason to stay quiet.
fn denied(script: &str, interface: &str, port: u16) -> bool {
    let mut refuse = false;
    let mut input = false;
    for line in script
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
    {
        let fields: Vec<_> = line.split_whitespace().collect();
        let pair = |flag: &str| fields.windows(2).find(|w| w[0] == flag).map(|w| w[1]);
        let chain = pair("-A").or_else(|| pair("-I"));
        let target = pair("-j");
        if chain == Some("INPUT") && target == Some("nixos-fw") {
            input = true;
        }
        if chain != Some("nixos-fw") || line.starts_with("ip6tables ") {
            continue;
        }
        if target == Some("nixos-fw-log-refuse") {
            refuse = true;
            continue;
        }
        if pair("-i").is_some_and(|name| name != interface)
            || pair("-p").is_some_and(|proto| matches!(proto, "udp" | "icmp"))
            || matches!(
                pair("--ctstate"),
                Some("ESTABLISHED,RELATED" | "RELATED,ESTABLISHED")
            )
        {
            continue;
        }
        if let Some(range) = pair("--dport") {
            let (start, end) = range.split_once(':').unwrap_or((range, range));
            if let (Ok(start), Ok(end)) = (start.parse::<u16>(), end.parse::<u16>())
                && !(start..=end).contains(&port)
            {
                continue;
            }
        }
        return false;
    }
    input && refuse
}

/// One load of the firewall's rules. A restart gives the unit another
/// invocation, and a reload another time of change; either replaces the
/// chain, and every exception in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Loaded {
    generation: u128,
    changed: u64,
}

impl Loaded {
    fn parse(unit: &str) -> Option<Self> {
        Some(Self {
            generation: u128::from_str_radix(property(unit, "InvocationID=")?, 16).ok()?,
            changed: property(unit, "StateChangeTimestampMonotonic=")?
                .parse()
                .ok()?,
        })
    }

    fn holds(self, rule: LanRule) -> bool {
        (rule.generation, rule.changed) == (self.generation, self.changed)
    }
}

/// The unit's properties and load while it is NixOS's own active firewall.
/// An answer that could not be read is an error, never an absent firewall:
/// exceptions may still stand in it.
fn unit() -> Result<Option<(String, Loaded)>> {
    if !Path::new(SYSTEMCTL).is_file() {
        return Ok(None);
    }
    let (status, unit) = firewall::output(
        SYSTEMCTL,
        [
            "show",
            "firewall.service",
            "--property=ActiveState,ExecStart,InvocationID,StateChangeTimestampMonotonic",
        ]
        .map(OsStr::new),
        firewall::DEADLINE,
    )?;
    loaded_unit(status.success(), unit)
}

fn loaded_unit(success: bool, unit: String) -> Result<Option<(String, Loaded)>> {
    let unread = |unit: &str| Error::Failed {
        program: SYSTEMCTL,
        message: unit.trim().chars().take(512).collect(),
    };
    if !success || property(&unit, "ActiveState=").is_none() {
        return Err(unread(&unit));
    }
    if active_script(&unit).is_none() {
        return Ok(None);
    }
    match Loaded::parse(&unit) {
        Some(loaded) => Ok(Some((unit, loaded))),
        None => Err(unread(&unit)),
    }
}

/// The exception that would let the LAN reach remote control, if the
/// firewall's own rules refuse it, whether or not Sheprd added it already.
fn needed(unit: &str, loaded: Loaded, config: &RemoteConfig) -> Option<LanRule> {
    if !config.enabled || config.port == 0 {
        return None;
    }
    let script = active_script(unit)?;
    if fs::metadata(script).ok()?.len() > 512 * 1024 {
        return None;
    }
    let routes = fs::read_to_string("/proc/net/route").ok()?;
    let name = default_interface(&routes)?;
    if !denied(&fs::read_to_string(script).ok()?, name, config.port) {
        return None;
    }
    let iface = if_addrs::get_if_addrs().ok()?.into_iter().find(|i| {
        i.name == name && matches!(i.ip(), IpAddr::V4(v4) if v4.is_private() && listens(config, v4))
    })?;
    let if_addrs::IfAddr::V4(v4) = iface.addr else {
        return None;
    };
    let prefix = v4.netmask.to_bits().leading_ones();
    if !(16..=30).contains(&prefix) || v4.netmask.to_bits().count_ones() != prefix {
        return None;
    }
    Some(LanRule {
        address: v4.ip,
        network: v4.ip & v4.netmask,
        prefix,
        port: config.port,
        generation: loaded.generation,
        changed: loaded.changed,
    })
}

/// The recorded exceptions the firewall loaded now may still hold.
fn standing(state: &Path, loaded: Loaded) -> Result<Vec<Entry>> {
    let mut entries = record::read(state)?;
    entries.retain(|entry| loaded.holds(entry.rule));
    Ok(entries)
}

/// What the settings need of the exceptions that stand. One remote control
/// no longer listens behind is removed, or replaced where the new port needs
/// one of its own on the same network: the approval of a move does not name
/// the network, so another one is only ever opened from Settings, which does.
/// Moving to another network asks nothing by itself: the old
/// exception names an address this computer gave up, and the next Allow
/// replaces it.
fn decide(entries: &[Entry], needed: Option<LanRule>, config: &RemoteConfig) -> Plan {
    let unused = entries.iter().find(|entry| !entry.rule.serves(config));
    match (unused, needed) {
        (Some(old), Some(new)) if old.rule.port != new.port && old.rule.same_network(new) => {
            Plan::Approval(Change::Move {
                from: old.rule.port,
                to: new.port,
            })
        }
        (Some(old), _) => Plan::Approval(Change::Close {
            port: old.rule.port,
        }),
        (None, Some(new))
            if !entries
                .iter()
                .any(|entry| entry.granted && entry.rule.same_traffic(new)) =>
        {
            Plan::Blocked(new)
        }
        (None, _) => Plan::Unchanged,
    }
}

/// Decides what `config` needs of the NixOS firewall. Elevates nothing.
pub(super) fn plan(state: &Path, config: &RemoteConfig) -> Result<Plan> {
    let (unit, loaded) = match unit() {
        Ok(Some(found)) => found,
        Ok(None) => return Ok(Plan::NotApplicable),
        // Only worth a warning while an exception may still stand.
        Err(error) if record::read(state)?.is_empty() => {
            tracing::debug!(%error, "Cannot read the NixOS firewall's state");
            return Ok(Plan::NotApplicable);
        }
        Err(cause) => {
            return Err(Error::Nixos {
                cause: Box::new(cause),
            });
        }
    };
    let entries = standing(state, loaded)?;
    Ok(decide(&entries, needed(&unit, loaded, config), config))
}

/// The exception Settings offers now, if remote control is blocked.
pub fn blocked(state: &Path, config: &RemoteConfig) -> Option<LanRule> {
    match plan(state, config) {
        Ok(Plan::Blocked(rule)) => Some(rule),
        Ok(_) => None,
        Err(error) => {
            tracing::debug!(%error, "Cannot read the NixOS firewall exceptions");
            None
        }
    }
}
