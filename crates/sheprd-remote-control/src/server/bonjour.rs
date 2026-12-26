//! Bonjour: advertises `_herdr-remote._tcp` so the iOS app finds this
//! computer on the local network, to pair with it nearby and to reach it
//! again after its address changes (`docs/ios-app-plan.md`). The TXT
//! record says whether a pairing dialog is open, so a phone offers to pair
//! only then. Advertising is a convenience: a failure is logged and the
//! daemon carries on.

use crate::{app::firewalld::bridge_reaches_outside, auth::nearby::fingerprint_bytes, web::State};
use mdns_sd::{IfKind, IfPredicate, ServiceDaemon, ServiceInfo};
use std::{net::IpAddr, path::Path, sync::Arc, time::Duration};
use tokio::sync::watch;

pub(super) const SERVICE: &str = "_herdr-remote._tcp.local.";
/// How often the pairing dialog's state is checked for the TXT record.
const CHECK: Duration = Duration::from_secs(1);

/// The TXT record: the format's version, the fingerprint's first 16 hex
/// digits (enough to tell paired computers apart, not to pin one), and
/// whether a pairing dialog is open.
pub(super) fn txt(fingerprint: &str, pairing: bool) -> Vec<(&'static str, String)> {
    let prefix: String = fingerprint_bytes(fingerprint)
        .map(|bytes| {
            bytes[..8]
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect()
        })
        .unwrap_or_default();
    vec![
        ("v", "1".to_owned()),
        ("fp", prefix),
        ("pairing", if pairing { "1" } else { "0" }.to_owned()),
    ]
}

/// Ends the advertised host name's label, so it is never the name the system's
/// own responder (Avahi, mDNSResponder, Windows) answers for. Two responders
/// on one name conflict, and the system's renames the computer.
const HOST_SUFFIX: &str = "-sheprd";
/// The longest label DNS allows.
const MAX_LABEL: usize = 63;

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
    "llw",
    "lxcbr",
    "lxdbr",
    "podman",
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

/// The host name advertised for `computer`, Sheprd's own: its letters,
/// digits, and hyphens, then [`HOST_SUFFIX`].
pub(super) fn host_name(computer: &str) -> String {
    let label: String = computer
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(MAX_LABEL - HOST_SUFFIX.len())
        .collect();
    let label = match label.trim_end_matches('-') {
        "" => "herdr",
        label => label,
    };
    format!("{label}{HOST_SUFFIX}.local.")
}

/// Where Linux describes its network interfaces.
const SYSFS: &str = "/sys/class/net";

/// Whether the LAN reaches this computer through the interface called `name`:
/// one not named as virtual, or a bridge that Linux, at `sysfs`, says has a
/// physical port, whatever its name (`bridge0`, `br-lan`).
pub(super) fn is_lan(name: &str, sysfs: &Path) -> bool {
    !is_virtual(name) || bridge_reaches_outside(&sysfs.join(name))
}

/// Whether `name` is one virtual interfaces are given.
pub(super) fn is_virtual(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    // Hyper-V names the host's side of every switch `vEthernet (SWITCH)`. An
    // external switch holds the LAN address; these two are internal.
    if let Some(switch) = name.strip_prefix("vethernet (") {
        return switch.starts_with("wsl") || switch.starts_with("default switch");
    }
    VIRTUAL_INTERFACES
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// Whether another computer can connect to `ip` as a DNS record gives it.
/// Link-local IPv6 needs a scope ID no record carries, so clients that try it
/// hang; `mdns-sd` would also publish every interface's on all of them, since
/// they share `fe80::/64`. Self-assigned IPv4 is left out as the certificate
/// leaves it out.
pub(super) fn is_routable(ip: IpAddr) -> bool {
    !ip.is_loopback()
        && !ip.is_unspecified()
        && match ip {
            IpAddr::V4(ip) => !ip.is_link_local(),
            IpAddr::V6(ip) => !ip.is_unicast_link_local(),
        }
}

/// A responder that takes no part in mDNS on virtual interfaces.
fn responder() -> mdns_sd::Result<ServiceDaemon> {
    let daemon = ServiceDaemon::new()?;
    daemon.disable_interface(IfKind::Predicate(IfPredicate::new(|interface| {
        !is_lan(&interface.name, Path::new(SYSFS))
    })))?;
    Ok(daemon)
}

/// `info` with this computer's LAN addresses, followed as they change. Only
/// the addresses are filtered here: a LAN interface with no routable IPv6
/// still answers questions asked over IPv6, with its IPv4 address.
fn with_lan_addresses(info: ServiceInfo) -> ServiceInfo {
    let mut info = info.enable_addr_auto();
    info.set_interfaces(vec![IfKind::Predicate(IfPredicate::new(|interface| {
        is_lan(&interface.name, Path::new(SYSFS)) && is_routable(interface.ip())
    }))]);
    info
}

/// Advertises until `stopped`, updating the record when the pairing
/// dialog opens or closes.
pub(super) async fn advertise(state: Arc<State>, mut stopped: watch::Receiver<bool>) {
    let daemon = match responder() {
        Ok(daemon) => daemon,
        Err(error) => {
            tracing::warn!(%error, "Bonjour is unavailable; phones pair by QR code");
            return;
        }
    };
    let mut advertised = None;
    let mut fullname = None;
    let mut ticker = tokio::time::interval(CHECK);
    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            _ = stopped.wait_for(|stop| *stop) => break,
        }
        let pairing = state.auth().pairing_open(crate::web::now_ms());
        if advertised == Some(pairing) {
            continue;
        }
        let properties = txt(&state.fingerprint, pairing);
        let pairs: Vec<(&str, &str)> = properties
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        let info = ServiceInfo::new(
            SERVICE,
            &state.computer,
            &host_name(&state.computer),
            (),
            state.port,
            pairs.as_slice(),
        )
        .map(with_lan_addresses);
        match info.and_then(|info| {
            let name = info.get_fullname().to_owned();
            daemon.register(info).map(|()| name)
        }) {
            Ok(name) => {
                advertised = Some(pairing);
                fullname = Some(name);
            }
            Err(error) => {
                tracing::warn!(%error, "Could not advertise over Bonjour");
                // Not retried every second: the next dialog change tries again.
                advertised = Some(pairing);
            }
        }
    }
    if let Some(name) = fullname {
        let _ = daemon.unregister(&name);
    }
    let _ = daemon.shutdown();
}
