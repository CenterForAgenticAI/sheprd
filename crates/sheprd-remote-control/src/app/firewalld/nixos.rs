//! NixOS's iptables service has no firewalld API. Inspect its active
//! systemd unit's generated rules without requesting elevated privileges.
//! Never interpret an offline peer or a failed SSH handshake as a firewall.
use crate::app::{
    config::{Bind, RemoteConfig},
    firewall,
    firewalld::{Error, Result},
};
use std::{
    ffi::OsStr,
    fs,
    net::{IpAddr, Ipv4Addr},
    path::Path,
    time::Duration,
};

const SYSTEMCTL: &str = "/run/current-system/sw/bin/systemctl";
const IPTABLES: &str = "/run/current-system/sw/bin/iptables";
const PKEXEC: &str = "/run/wrappers/bin/pkexec";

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

    fn arguments(self) -> Vec<String> {
        [
            IPTABLES,
            "-w",
            "3",
            "-I",
            "nixos-fw",
            "-s",
            &self.subnet(),
            "-d",
            &self.address.to_string(),
            "-p",
            "tcp",
            "--dport",
            &self.port.to_string(),
            "-j",
            "nixos-fw-accept",
        ]
        .into_iter()
        .map(String::from)
        .collect()
    }

    fn receipt(self) -> String {
        format!(
            "{} {} {} {} {}",
            self.generation,
            self.changed,
            self.subnet(),
            self.address,
            self.port
        )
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

pub fn blocked(state: &Path, config: &RemoteConfig) -> Option<LanRule> {
    if !config.enabled || config.port == 0 || !Path::new(SYSTEMCTL).is_file() {
        return None;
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
    )
    .ok()?;
    if !status.success() {
        return None;
    }
    let script = active_script(&unit)?;
    if fs::metadata(script).ok()?.len() > 512 * 1024 {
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
            && match config.bind {
                Bind::All => true,
                Bind::Address(addr) => addr.is_unspecified() || addr == i.ip(),
            }
    })?;
    let if_addrs::IfAddr::V4(v4) = iface.addr else {
        return None;
    };
    let prefix = v4.netmask.to_bits().leading_ones();
    if !(16..=30).contains(&prefix) || v4.netmask.to_bits().count_ones() != prefix {
        return None;
    }
    let rule = LanRule {
        address: v4.ip,
        network: v4.ip & v4.netmask,
        prefix,
        port: config.port,
        generation: u128::from_str_radix(property(&unit, "InvocationID=")?, 16).ok()?,
        changed: property(&unit, "StateChangeTimestampMonotonic=")?
            .parse()
            .ok()?,
    };
    // A restart/reload replaces the chain. A previous approval then no
    // longer describes the active rules, even on the same network.
    (fs::read_to_string(state.join("nixos-lan-rule"))
        .ok()
        .as_deref()
        != Some(&rule.receipt()))
    .then_some(rule)
}

/// Called only from the explicit Settings action. No shell, user-provided
/// executable, or privileged write to configuration files.
pub fn allow(state: &Path, config: &RemoteConfig, rule: LanRule) -> Result<()> {
    if blocked(state, config) != Some(rule) {
        return Err(Error::Failed {
            program: SYSTEMCTL,
            message: "Firewall or network changed. Check the current settings.".into(),
        });
    }
    let args = rule.arguments();
    let (status, text) =
        firewall::output(PKEXEC, args.iter().map(OsStr::new), Duration::from_secs(30))?;
    if !status.success() {
        return Err(Error::Failed {
            program: PKEXEC,
            message: text.chars().take(512).collect(),
        });
    }
    let path = state.join("nixos-lan-rule");
    fs::write(&path, rule.receipt()).map_err(|source| Error::Io {
        operation: "record firewall change in",
        path,
        source,
    })
}

#[cfg(test)]
mod tests {
    use crate::app::firewalld::nixos::{LanRule, active_script, default_interface, denied};
    use std::net::Ipv4Addr;

    #[test]
    fn default_deny_respects_trust_ports_and_ranges() {
        let rules = "ip46tables -A nixos-fw -i lo -j nixos-fw-accept
ip46tables -A nixos-fw -m conntrack --ctstate ESTABLISHED,RELATED -j nixos-fw-accept
ip46tables -A nixos-fw -p tcp --dport 22 -j nixos-fw-accept
ip46tables -A nixos-fw -p udp --dport 7443 -j nixos-fw-accept
ip46tables -A nixos-fw -j nixos-fw-log-refuse
ip46tables -A INPUT -j nixos-fw";
        assert!(denied(rules, "wlan0", 7443));
        assert!(!denied(rules, "lo", 7443));
        assert!(!denied(rules, "wlan0", 22));
        assert!(!denied("", "wlan0", 7443));
        for extra in [
            "-p tcp --dport 7443",
            "-p tcp --dport 7400:7450",
            "-i wlan0",
            "-m multiport --dports 22,7443",
        ] {
            assert!(!denied(
                &format!("iptables -I nixos-fw {extra} -j nixos-fw-accept\n{rules}"),
                "wlan0",
                7443
            ));
        }
    }

    #[test]
    fn only_an_active_nixos_service_and_default_lan_are_considered() {
        let unit = "ActiveState=active\nExecStart={ path=/nix/store/abc123-firewall-start/bin/firewall-start ; argv[]=...";
        assert!(active_script(unit).is_some());
        assert!(active_script(&unit.replace("=active", "=inactive")).is_none());
        assert!(active_script(&unit.replace("abc123", "../tmp")).is_none());
        assert_eq!(
            default_interface(
                "eth0 00000000 1 3 0 0 20 00000000\nwlan0 00000000 1 3 0 0 10 00000000"
            ),
            Some("wlan0")
        );
    }

    #[test]
    fn fix_is_limited_to_the_displayed_lan_local_address_and_tcp_port() {
        let rule = LanRule {
            address: Ipv4Addr::new(192, 168, 1, 42),
            network: Ipv4Addr::new(192, 168, 1, 0),
            prefix: 24,
            port: 9001,
            generation: 1,
            changed: 2,
        };
        assert_eq!(
            rule.arguments().join(" "),
            "/run/current-system/sw/bin/iptables -w 3 -I nixos-fw -s 192.168.1.0/24 -d 192.168.1.42 -p tcp --dport 9001 -j nixos-fw-accept"
        );
        assert_ne!(rule.receipt(), LanRule { changed: 3, ..rule }.receipt());
    }
}
