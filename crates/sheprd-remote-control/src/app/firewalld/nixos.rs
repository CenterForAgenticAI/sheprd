//! NixOS's iptables service has no firewalld API. Inspect its active
//! systemd unit's generated rules without requesting elevated privileges.
//! Never interpret an offline peer or a failed SSH handshake as a firewall.
mod receipt;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

use crate::app::{
    config::{Bind, RemoteConfig},
    firewall,
    firewalld::{Change, Error, Plan, Result},
};
use receipt::Entry;
use std::{
    ffi::OsStr,
    fs,
    net::{IpAddr, Ipv4Addr},
    path::{Path, PathBuf},
    time::Duration,
};

const SYSTEMCTL: &str = "/run/current-system/sw/bin/systemctl";
const IPTABLES: &str = "/run/current-system/sw/bin/iptables";
const IP: &str = "/run/current-system/sw/bin/ip";
const PKEXEC: &str = "/run/wrappers/bin/pkexec";
/// Checks what was approved and changes the rules, as root. Fixed text: every
/// value reaches it as an argument, never as part of the script.
const SCRIPT: &str = include_str!("nixos/change.sh");
/// [`SCRIPT`]'s exit when the firewall or network is not the approved one.
const CHANGED: i32 = 75;
/// `pkexec`'s exits when the person dismissed the dialog or was refused:
/// nothing ran.
const REFUSED: [i32; 2] = [126, 127];

/// One start or reload of the firewall. Either replaces the chain, and every
/// rule inserted into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Active {
    invocation: u128,
    changed: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LanRule {
    address: Ipv4Addr,
    network: Ipv4Addr,
    prefix: u32,
    port: u16,
    active: Active,
}

impl LanRule {
    pub fn subnet(self) -> String {
        format!("{}/{}", self.network, self.prefix)
    }

    pub fn port(self) -> u16 {
        self.port
    }

    /// Whether remote control as configured can still be reached through it.
    fn serves(self, config: &RemoteConfig) -> bool {
        config.enabled && self.port == config.port && listens(config.bind, self.address.into())
    }
}

fn listens(bind: Bind, address: IpAddr) -> bool {
    match bind {
        Bind::All => true,
        Bind::Address(bound) => bound.is_unspecified() || bound == address,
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

/// The active firewall and its start script; `None` when this is not NixOS
/// or its firewall is off.
fn active() -> Result<Option<(Active, PathBuf)>> {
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
    if !status.success() {
        return Err(failed(SYSTEMCTL, &unit));
    }
    Ok(parse_active(&unit))
}

fn parse_active(unit: &str) -> Option<(Active, PathBuf)> {
    let script = active_script(unit)?.to_owned();
    let active = Active {
        invocation: u128::from_str_radix(property(unit, "InvocationID=")?, 16).ok()?,
        changed: property(unit, "StateChangeTimestampMonotonic=")?
            .parse()
            .ok()?,
    };
    Some((active, script))
}

/// The exception `config` needs in the active firewall, whether or not it was
/// inserted already.
fn needed(config: &RemoteConfig, active: Active, script: &Path) -> Option<LanRule> {
    if !config.enabled || config.port == 0 || fs::metadata(script).ok()?.len() > 512 * 1024 {
        return None;
    }
    let routes = fs::read_to_string("/proc/net/route").ok()?;
    let name = default_interface(&routes)?;
    if !denied(&fs::read_to_string(script).ok()?, name, config.port) {
        return None;
    }
    let iface = if_addrs::get_if_addrs().ok()?.into_iter().find(|i| {
        i.name == name
            && matches!(i.ip(), IpAddr::V4(v4) if v4.is_private())
            && listens(config.bind, i.ip())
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
        active,
    })
}

/// The recorded rules that may stand in the active firewall.
fn standing(state: &Path, active: Active) -> Result<Vec<Entry>> {
    let mut entries = receipt::read(state)?;
    entries.retain(|entry| entry.rule.active == active);
    Ok(entries)
}

fn missing(needed: Option<LanRule>, standing: &[Entry]) -> Option<LanRule> {
    needed.filter(|rule| {
        !standing
            .iter()
            .any(|entry| entry.confirmed && entry.rule == *rule)
    })
}

/// The LAN exception that remote control needs and the firewall lacks.
/// Advisory: what cannot be read warns of nothing.
pub fn blocked(state: &Path, config: &RemoteConfig) -> Option<LanRule> {
    if !config.enabled {
        return None;
    }
    let (active, script) = active().ok()??;
    let standing = standing(state, active).ok()?;
    missing(needed(config, active, &script), &standing)
}

/// What the settings need. A rule remote control no longer uses, since it was
/// turned off or listens elsewhere, asks to be removed.
pub(super) fn plan(state: &Path, config: &RemoteConfig) -> Result<Plan> {
    // Without a record there is no rule to lose track of, and a firewall
    // that cannot be read stays an advisory silence.
    let recorded = !receipt::read(state)?.is_empty();
    let (active, script) = match active() {
        Ok(Some(found)) => found,
        Err(error) if recorded => return Err(error),
        Ok(None) | Err(_) => return Ok(Plan::NotApplicable),
    };
    let standing = standing(state, active)?;
    Ok(decide(config, needed(config, active, &script), &standing))
}

fn decide(config: &RemoteConfig, needed: Option<LanRule>, standing: &[Entry]) -> Plan {
    let missing = missing(needed, standing);
    let unused = standing.iter().find(|entry| !entry.rule.serves(config));
    match (unused, missing) {
        (Some(old), Some(new)) if old.rule.port != new.port => Plan::Approval(Change::Move {
            from: old.rule.port,
            to: new.port,
        }),
        (Some(old), None) => Plan::Approval(Change::Close {
            port: old.rule.port,
        }),
        // Allowing the new rule removes the recorded ones with it.
        (_, Some(new)) => Plan::Blocked(new),
        (None, None) => Plan::NotApplicable,
    }
}

/// Carries out an approved move or close, if it is still what is needed.
pub(super) fn apply(state: &Path, config: &RemoteConfig, approved: &Change) -> Result<()> {
    let change = match plan(state, config)? {
        Plan::Approval(change) => change,
        Plan::NotApplicable | Plan::Unchanged | Plan::Blocked(_) => return Ok(()),
    };
    if change != *approved {
        return Err(moved());
    }
    let Some((active, script)) = active()? else {
        return Ok(());
    };
    let standing = standing(state, active)?;
    let needed = needed(config, active, &script);
    match change {
        Change::Move { to, .. } => {
            let rule = needed.filter(|rule| rule.port == to).ok_or_else(moved)?;
            replace(state, &[], &standing, Some(rule), elevate)
        }
        // A rule still in use stays; only the others go.
        Change::Close { .. } => {
            let (kept, unused): (Vec<_>, Vec<_>) = standing
                .into_iter()
                .partition(|entry| entry.rule.serves(config));
            replace(state, &kept, &unused, None, elevate)
        }
        Change::Open { .. } | Change::Rezone { .. } => Err(moved()),
    }
}

/// Called only from the explicit Settings action. No user-provided
/// executable, and no privileged write to configuration files.
pub fn allow(state: &Path, config: &RemoteConfig, rule: LanRule) -> Result<()> {
    if blocked(state, config) != Some(rule) {
        return Err(moved());
    }
    let old = standing(state, rule.active)?;
    replace(state, &[], &old, Some(rule), elevate)
}

/// Removes `old` and inserts `new` in one privileged run, leaving `kept`. The new rule is
/// recorded before it can exist, so one that lands without an answer is still
/// removed later.
fn replace(
    state: &Path,
    kept: &[Entry],
    old: &[Entry],
    new: Option<LanRule>,
    run: impl FnOnce(&[String]) -> Result<(Option<i32>, String)>,
) -> Result<()> {
    let Some(active) = new
        .or(old.first().map(|entry| entry.rule))
        .map(|r| r.active)
    else {
        return Ok(());
    };
    let record = |old: &[Entry], confirmed: Option<bool>| {
        let new = new.zip(confirmed);
        let new = new.map(|(rule, confirmed)| Entry { rule, confirmed });
        receipt::write(state, &[kept, old, new.as_slice()].concat())
    };
    if new.is_some() {
        record(old, Some(false))?;
    }
    let (code, text) = run(&arguments([SYSTEMCTL, IPTABLES, IP], active, old, new))?;
    match code {
        Some(0) => record(&[], Some(true)),
        Some(code) if code == CHANGED || REFUSED.contains(&code) => {
            // No new rule was left, and the old ones may stand.
            record(old, None)?;
            Err(if code == CHANGED {
                moved()
            } else {
                failed(PKEXEC, &text)
            })
        }
        _ => Err(failed(PKEXEC, &text)),
    }
}

/// [`SCRIPT`]'s arguments, in the order it documents.
fn arguments(tools: [&str; 3], active: Active, old: &[Entry], new: Option<LanRule>) -> Vec<String> {
    let mut arguments = tools.map(String::from).to_vec();
    arguments.push(format!("{:032x}", active.invocation));
    arguments.push(active.changed.to_string());
    arguments.extend(match new {
        Some(rule) => [
            rule.subnet(),
            rule.address.to_string(),
            rule.port.to_string(),
            format!("{}/{}", rule.address, rule.prefix),
        ],
        None => Default::default(),
    });
    for Entry { rule, .. } in old {
        arguments.extend([
            rule.subnet(),
            rule.address.to_string(),
            rule.port.to_string(),
        ]);
    }
    arguments
}

fn elevate(arguments: &[String]) -> Result<(Option<i32>, String)> {
    let script = ["/bin/sh", "-c", SCRIPT, "sheprd-firewall"];
    let (status, text) = firewall::output(
        PKEXEC,
        script
            .into_iter()
            .chain(arguments.iter().map(String::as_str))
            .map(OsStr::new),
        Duration::from_secs(30),
    )?;
    Ok((status.code(), text))
}

fn moved() -> Error {
    Error::Failed {
        program: SYSTEMCTL,
        message: "Firewall or network changed. Check the current settings.".into(),
    }
}

fn failed(program: &'static str, text: &str) -> Error {
    Error::Failed {
        program,
        message: text.trim().chars().take(512).collect(),
    }
}
