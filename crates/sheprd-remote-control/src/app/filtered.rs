//! Whether this computer's firewall keeps devices on the local network from
//! the remote control port, as far as an ordinary user may read. The NixOS
//! and firewalld paths ([`super::firewalld`]) can also change the rules; this
//! only warns and says what to allow.
//!
//! Some of it cannot be read: ufw's rules are root's alone. A device that did
//! connect over the local network since the rules last changed is proof the
//! port is open, whatever they look like, and ends the warning. What cannot be
//! read or recognized warns of nothing. Everything here blocks briefly.

// Each platform reads its own firewall; the parsers are tested on all.
#![allow(dead_code)]

mod rules;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

use crate::app::config::{Bind, RemoteConfig};
use std::{
    net::{IpAddr, Ipv4Addr},
    path::Path,
    time::SystemTime,
};

/// The firewall in the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    // keep-sorted start
    Iptables,
    /// macOS blocks every incoming connection.
    MacosAll,
    /// macOS blocks those to the daemon.
    MacosApp,
    Nftables,
    Ufw,
    Windows,
    // keep-sorted end
}

/// A port devices on `subnet` probably cannot reach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filtered {
    pub filter: Filter,
    pub port: u16,
    pub subnet: String,
}

impl Filtered {
    /// The command that has ufw let the local network reach the port.
    pub fn ufw_command(&self) -> String {
        format!(
            "sudo ufw allow proto tcp from {} to any port {}",
            self.subnet, self.port
        )
    }
}

/// What a platform found: the firewall, and when its rules last changed, if
/// that can be told. `exact` answers are the firewall's own, which no earlier
/// connection disproves.
struct Found {
    filter: Filter,
    changed: Option<SystemTime>,
    exact: bool,
}

impl Found {
    /// Whether a local connection at `reached` proves the port open.
    fn disproved(&self, reached: Option<SystemTime>) -> bool {
        !self.exact
            && reached.is_some_and(|reached| self.changed.is_none_or(|changed| reached > changed))
    }
}

/// Something read again and again, and when it was first seen to differ: for
/// rules that carry no time of change.
#[derive(Default)]
struct Watched<T>(Option<(T, Option<SystemTime>)>);

impl<T: PartialEq> Watched<T> {
    const fn new() -> Self {
        Self(None)
    }

    /// Takes what was read at `now`, and says when it last changed, if it did
    /// since the first look.
    fn see(&mut self, read: T, now: SystemTime) -> Option<SystemTime> {
        let changed = match &self.0 {
            Some((last, changed)) if *last == read => *changed,
            Some(_) => Some(now),
            None => None,
        };
        self.0 = Some((read, changed));
        changed
    }
}

/// The firewall that keeps the local network from `config`'s port, served by
/// `program`. `reached` is when a device last connected from there.
pub fn check(
    config: &RemoteConfig,
    program: &Path,
    reached: Option<SystemTime>,
) -> Option<Filtered> {
    if !config.enabled || config.port == 0 {
        return None;
    }
    let subnet = lan(config.bind)?;
    let found = platform::find(program, config.port)?;
    (!found.disproved(reached)).then_some(Filtered {
        filter: found.filter,
        port: config.port,
        subnet,
    })
}

/// The local IPv4 network `bind` serves, if any.
fn lan(bind: Bind) -> Option<String> {
    if_addrs::get_if_addrs()
        .ok()?
        .into_iter()
        .find_map(|interface| {
            let if_addrs::IfAddr::V4(v4) = &interface.addr else {
                return None;
            };
            let served = match bind {
                Bind::All => true,
                Bind::Address(address) => address.is_unspecified() || address == v4.ip,
            };
            if !served || !v4.ip.is_private() || !is_lan(&interface) {
                return None;
            }
            subnet(v4.ip, v4.netmask)
        })
}

fn subnet(address: Ipv4Addr, mask: Ipv4Addr) -> Option<String> {
    let prefix = mask.to_bits().leading_ones();
    // A single address has no neighbors: a VPN's, not a local network.
    (prefix < 31 && mask.to_bits().count_ones() == prefix)
        .then(|| format!("{}/{prefix}", address & mask))
}

/// Whether `peer` is another device on one of this computer's local networks.
/// This computer, its containers and VMs, and VPN peers are not: they pass
/// where the firewall stops the local network.
pub(crate) fn local_peer(peer: IpAddr) -> bool {
    let peer = peer.to_canonical();
    if peer.is_loopback() {
        return false;
    }
    let interfaces = if_addrs::get_if_addrs().unwrap_or_default();
    !interfaces.iter().any(|interface| interface.ip() == peer)
        && interfaces.iter().any(|interface| {
            let (ip, mask) = match &interface.addr {
                if_addrs::IfAddr::V4(v4) => (IpAddr::V4(v4.ip), IpAddr::V4(v4.netmask)),
                if_addrs::IfAddr::V6(v6) => (IpAddr::V6(v6.ip), IpAddr::V6(v6.netmask)),
            };
            // IPv6 has rules of its own, so it proves nothing about IPv4.
            matches!(ip, IpAddr::V4(ip) if ip.is_private())
                && is_lan(interface)
                && same_network(peer, ip, mask)
        })
}

/// Whether `peer` is on the network of the interface address `ip` with
/// `mask`, and not that address itself.
pub(crate) fn same_network(peer: IpAddr, ip: IpAddr, mask: IpAddr) -> bool {
    match (peer, ip, mask) {
        (IpAddr::V4(peer), IpAddr::V4(ip), IpAddr::V4(mask)) => {
            let mask = u32::from(mask);
            mask != 0 && peer != ip && u32::from(peer) & mask == u32::from(ip) & mask
        }
        (IpAddr::V6(peer), IpAddr::V6(ip), IpAddr::V6(mask)) => {
            let mask = u128::from(mask);
            mask != 0 && peer != ip && u128::from(peer) & mask == u128::from(ip) & mask
        }
        _ => false,
    }
}

/// Whether `interface` leads to a local network: not to containers
/// and VMs, nor into a VPN, which firewalls let through by rules of its own.
fn is_lan(interface: &if_addrs::Interface) -> bool {
    !interface.is_p2p() && !is_bridge(&interface.name) && !is_vpn(&interface.name)
}

/// Whether the interface `name` is a VPN's. Linux says what kind each is,
/// whatever its name; elsewhere the name has to do, and on Windows, where
/// adapters are named freely, one may be missed.
fn is_vpn(name: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        let about = Path::new("/sys/class/net").join(name);
        // Ethernet and Wi-Fi are type 1; so are tap devices, which alone
        // have `tun_flags`.
        if let Ok(kind) = std::fs::read_to_string(about.join("type")) {
            return kind.trim() != "1" || about.join("tun_flags").exists();
        }
    }
    named_vpn(name)
}

fn named_vpn(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    // Windows adapters carry their product's name.
    let product = ["vpn", "wireguard", "zerotier", "nordlynx", "tap-windows"]
        .iter()
        .any(|product| name.contains(product));
    product
        || [
            "utun",
            "tun",
            "tap",
            "wg",
            "ppp",
            "ipsec",
            "tailscale",
            "zt",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// Whether the interface `name` joins only this computer's containers or VMs.
pub(crate) fn is_bridge(name: &str) -> bool {
    [
        "bridge", "br-", "docker", "veth", "vmnet", "vboxnet", "virbr",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{Filter, Found, rules};
    use crate::app::firewall;
    use std::{ffi::OsStr, fs, path::Path, time::SystemTime};

    const SYSTEMCTL: &str = "/usr/bin/systemctl";
    /// The largest rules file worth reading.
    const LIMIT: u64 = 512 * 1024;

    pub(super) fn find(_program: &Path, port: u16) -> Option<Found> {
        ufw().or_else(|| {
            saved(
                Filter::Nftables,
                &["nftables"],
                &[
                    "/etc/nftables.conf",
                    "/etc/sysconfig/nftables.conf",
                    "/etc/nftables.nft",
                ],
                |text| rules::nftables(text, port),
            )
            .or_else(|| {
                saved(
                    Filter::Iptables,
                    &["netfilter-persistent", "iptables"],
                    &[
                        "/etc/iptables/rules.v4",
                        "/etc/iptables/iptables.rules",
                        "/etc/sysconfig/iptables",
                    ],
                    |text| rules::iptables(text, port),
                )
            })
        })
    }

    fn ufw() -> Option<Found> {
        let on = rules::ufw(
            &read("/etc/ufw/ufw.conf")?,
            &read("/etc/default/ufw").unwrap_or_default(),
        );
        // Its rules are root's to read, but not when they last changed.
        on.then(|| Found {
            filter: Filter::Ufw,
            changed: [
                "/etc/ufw/user.rules",
                "/etc/ufw/ufw.conf",
                "/etc/default/ufw",
            ]
            .into_iter()
            .filter_map(changed)
            .max(),
            exact: false,
        })
    }

    /// The rules one of `services` loads at boot from the first of `files`.
    fn saved(
        filter: Filter,
        services: &[&str],
        files: &[&str],
        drops: impl Fn(&str) -> bool,
    ) -> Option<Found> {
        let file = files
            .iter()
            .find(|file| read(file).is_some_and(|text| drops(&text)))?;
        services
            .iter()
            .any(|service| active(service))
            .then(|| Found {
                filter,
                changed: changed(file),
                exact: false,
            })
    }

    fn active(service: &str) -> bool {
        let arguments = ["is-active", "--quiet", service].map(OsStr::new);
        firewall::output(SYSTEMCTL, arguments, firewall::DEADLINE)
            .is_ok_and(|(status, _)| status.success())
    }

    fn read(path: &str) -> Option<String> {
        (fs::metadata(path).ok()?.len() <= LIMIT)
            .then(|| fs::read_to_string(path).ok())
            .flatten()
    }

    fn changed(path: &str) -> Option<SystemTime> {
        fs::metadata(path).ok()?.modified().ok()
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{Filter, Found, rules};
    use crate::app::firewall::{DEADLINE, SOCKETFILTERFW, output};
    use std::path::Path;

    pub(super) fn find(program: &Path, _port: u16) -> Option<Found> {
        let (_, state) = output(SOCKETFILTERFW, ["--getglobalstate".as_ref()], DEADLINE).ok()?;
        let filter = match rules::macos_state(&state)? {
            0 => return None,
            2 => Filter::MacosAll,
            _ => {
                let arguments = ["--getappblocked".as_ref(), program.as_os_str()];
                let (_, app) = output(SOCKETFILTERFW, arguments, DEADLINE).ok()?;
                rules::macos_app_blocked(&app).then_some(Filter::MacosApp)?
            }
        };
        Some(Found {
            filter,
            changed: None,
            exact: true,
        })
    }
}

#[cfg(windows)]
mod platform {
    use super::{Filter, Found, Watched, rules};
    use std::{
        path::Path,
        sync::{Mutex, PoisonError},
        time::SystemTime,
    };
    use windows_registry::LOCAL_MACHINE;

    /// The rules that decide for the daemon. The registry's own time of change
    /// moves with every other program's rules.
    static SEEN: Mutex<Watched<(Vec<String>, [rules::Profile; 3])>> = Mutex::new(Watched::new());

    const POLICY: &str =
        r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";
    /// Rules an administrator deploys, which are merged with the local ones.
    const DEPLOYED: &str = r"SOFTWARE\Policies\Microsoft\WindowsFirewall\FirewallRules";

    pub(super) fn find(program: &Path, port: u16) -> Option<Found> {
        if LOCAL_MACHINE.open(DEPLOYED).is_ok() {
            return None;
        }
        let profiles = [
            ("Domain", "DomainProfile"),
            ("Private", "StandardProfile"),
            ("Public", "PublicProfile"),
        ]
        .map(|(name, key)| {
            let value = |value: &str| {
                LOCAL_MACHINE
                    .open(format!(r"{POLICY}\{key}"))
                    .and_then(|key| key.get_u32(value))
                    .ok()
            };
            rules::Profile {
                name,
                enabled: value("EnableFirewall") != Some(0),
                allows: value("DefaultInboundAction") == Some(0),
            }
        });
        let key = LOCAL_MACHINE
            .open(format!(r"{POLICY}\FirewallRules"))
            .ok()?;
        let program = program.to_string_lossy();
        let mut texts: Vec<String> = key
            .values()
            .ok()?
            .filter_map(|(_, value)| String::try_from(value).ok())
            .filter(|rule| rules::windows_decides(rule, &program, port))
            .collect();
        texts.sort_unstable();
        let blocked = rules::windows(texts.iter().map(String::as_str), &profiles, &program, port);
        // Seen while open too, so a block added later is known to be newer.
        let changed = SEEN
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .see((texts, profiles), SystemTime::now());
        blocked.then_some(Found {
            filter: Filter::Windows,
            changed,
            exact: false,
        })
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    pub(super) fn find(_program: &std::path::Path, _port: u16) -> Option<super::Found> {
        None
    }
}
