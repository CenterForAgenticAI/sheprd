//! This computer's network interfaces: which of them lead to a local
//! network, and which network that is.

use crate::app::firewalld::bridge_reaches_outside;
use serde::{Deserialize, Serialize};
use std::{fmt, net::Ipv4Addr, path::Path};

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

/// How the names of interfaces that lead to no LAN begin, in lowercase:
/// virtual machines, containers, VPNs, and Apple's device-to-device links.
/// A bridge named like these may still join the LAN ([`is_lan`]).
const VIRTUAL_INTERFACES: &[&str] = &[
    // keep-sorted start
    "anpi",
    "awdl",
    "br-",
    "bridge",
    "cni",
    "docker",
    "flannel",
    "incusbr",
    "ipsec",
    "llw",
    "lxcbr",
    "lxdbr",
    "podman",
    "ppp",
    "tailscale",
    "tap",
    "tun",
    "utun",
    "vboxnet",
    "veth",
    "virbr",
    "vmenet",
    "vmnet",
    "vnet",
    "wg",
    "zerotier",
    "zt",
    // keep-sorted end
];

/// What Windows adapters, which carry their product's name, have in it when
/// they are a VPN's, in lowercase.
const VPN_PRODUCTS: &[&str] = &["nordlynx", "tap-windows", "vpn", "wireguard"];

/// An IPv4 network this computer has an address on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subnet {
    network: Ipv4Addr,
    prefix: u32,
}

impl Subnet {
    /// The network of `address` with `mask`; none for a mask with holes.
    pub fn new(address: Ipv4Addr, mask: Ipv4Addr) -> Option<Self> {
        let prefix = mask.to_bits().leading_ones();
        (mask.to_bits().count_ones() == prefix).then_some(Self {
            network: address & mask,
            prefix,
        })
    }

    /// The network written as `network` and `prefix`, when they fit.
    pub(crate) fn parse(network: Ipv4Addr, prefix: u32) -> Option<Self> {
        let subnet = Self { network, prefix };
        (prefix <= 32 && subnet.contains(network)).then_some(subnet)
    }

    fn mask(self) -> Ipv4Addr {
        let host_bits = 32_u32.saturating_sub(self.prefix);
        u32::MAX.checked_shl(host_bits).unwrap_or(0).into()
    }

    pub(crate) fn contains(self, address: Ipv4Addr) -> bool {
        address & self.mask() == self.network
    }

    pub(crate) fn network(self) -> Ipv4Addr {
        self.network
    }

    pub(crate) fn prefix(self) -> u32 {
        self.prefix
    }
}

impl fmt::Display for Subnet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.network, self.prefix)
    }
}

/// This computer's private IPv4 addresses on local networks, each with its
/// network. Blocking.
pub(crate) fn lan_addresses() -> Vec<(Ipv4Addr, Subnet)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .iter()
        .filter(|interface| !interface.is_p2p())
        .filter_map(|interface| {
            let if_addrs::IfAddr::V4(v4) = &interface.addr else {
                return None;
            };
            let subnet = Subnet::new(v4.ip, v4.netmask)?;
            // A single address has no neighbors: a VPN's, not a local network.
            (v4.ip.is_private()
                && (1..31).contains(&subnet.prefix)
                && is_lan(&interface.name, Path::new(SYSFS))
                && !is_tunnel(&interface.name, Path::new(SYSFS)))
            .then_some((v4.ip, subnet))
        })
        .collect()
}

/// The local network `peer`, another device, is on. This computer, its
/// containers and VMs, and VPN peers are on none: firewalls let them through
/// where they stop the local network. Neither is an IPv6 peer, which has
/// rules of its own. Blocking.
#[cfg(feature = "server")]
pub(crate) fn local_network(peer: std::net::IpAddr) -> Option<Subnet> {
    let std::net::IpAddr::V4(peer) = peer.to_canonical() else {
        return None;
    };
    network_of(peer, &lan_addresses())
}

#[cfg(any(feature = "server", test))]
fn network_of(peer: Ipv4Addr, lan: &[(Ipv4Addr, Subnet)]) -> Option<Subnet> {
    if lan.iter().any(|(own, _)| *own == peer) {
        return None;
    }
    lan.iter()
        .map(|(_, subnet)| *subnet)
        .find(|subnet| subnet.contains(peer))
}

/// Whether Linux, at `sysfs`, says the interface `name` is a tunnel, whatever
/// its name. Ethernet and Wi-Fi are type 1; so are tap devices, which alone
/// have `tun_flags`.
fn is_tunnel(name: &str, sysfs: &Path) -> bool {
    let about = sysfs.join(name);
    std::fs::read_to_string(about.join("type")).is_ok_and(|kind| kind.trim() != "1")
        || about.join("tun_flags").exists()
}

/// Where Linux describes its network interfaces.
pub(crate) const SYSFS: &str = "/sys/class/net";

/// Whether the LAN reaches this computer through the interface called `name`:
/// one not named as virtual, or a bridge that Linux, at `sysfs`, says has a
/// physical port, whatever its name (`bridge0`, `br-lan`).
pub(crate) fn is_lan(name: &str, sysfs: &Path) -> bool {
    !is_virtual(name) || bridge_reaches_outside(&sysfs.join(name))
}

/// Whether `name` is one virtual interfaces are given.
fn is_virtual(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    // Hyper-V names the host's side of every switch `vEthernet (SWITCH)`. An
    // external switch holds the LAN address; these two are internal.
    if let Some(switch) = name.strip_prefix("vethernet (") {
        return switch.starts_with("wsl") || switch.starts_with("default switch");
    }
    VIRTUAL_INTERFACES
        .iter()
        .any(|prefix| name.starts_with(prefix))
        || VPN_PRODUCTS.iter().any(|product| name.contains(product))
}
