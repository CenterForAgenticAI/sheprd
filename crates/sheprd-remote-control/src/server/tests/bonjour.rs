//! What the daemon advertises over Bonjour, and turning it off.

use super::*;
use crate::server::bonjour::{SERVICE, host_name, is_lan, is_routable, is_virtual, txt};

const FP: &str = "9E:92:A0:DF:1C:E0:96:7E:C3:4C:0C:01:46:00:5F:BC:51:65:43:30:E7:D2:6E:C9:B5:80:50:55:75:5E:24:F6";

#[test]
fn the_record_names_the_version_a_fingerprint_prefix_and_the_pairing_dialog() {
    assert_eq!(SERVICE, "_herdr-remote._tcp.local.");
    assert_eq!(
        txt(FP, true),
        vec![
            ("v", "1".to_owned()),
            ("fp", "9E92A0DF1CE0967E".to_owned()),
            ("pairing", "1".to_owned()),
        ]
    );
    assert_eq!(txt(FP, false)[2], ("pairing", "0".to_owned()));
}

#[test]
fn host_names_keep_to_letters_digits_and_hyphens() {
    assert_eq!(
        host_name("Fabien's MacBook Pro"),
        "fabien-s-macbook-pro-sheprd.local."
    );
    assert_eq!(host_name("∆"), "herdr-sheprd.local.");
}

#[test]
fn the_host_name_is_never_the_systems_own() {
    assert_eq!(host_name("9950x3d"), "9950x3d-sheprd.local.");
    // Cut to a DNS label, a long name keeps the suffix and no doubled hyphen.
    for computer in [
        "a".repeat(80),
        format!("{}-{}", "a".repeat(55), "b".repeat(20)),
    ] {
        let host = host_name(&computer);
        let label = host.strip_suffix(".local.").unwrap();
        assert!(label.len() <= 63, "{label}");
        assert!(label.ends_with("a-sheprd"), "{label}");
    }
}

#[test]
fn virtual_interfaces_are_not_advertised_on() {
    for name in [
        "anpi0",
        "awdl0",
        "br-3f2a91c07d1e",
        "bridge100",
        "docker0",
        "llw0",
        "Tailscale",
        "tailscale0",
        "tap0",
        "tun0",
        "utun4",
        "vEthernet (Default Switch)",
        "vEthernet (WSL (Hyper-V firewall))",
        "veth12ab34c",
        "virbr0",
        "vnet1",
        "wg0",
        "ztabcdef12",
    ] {
        assert!(is_virtual(name), "{name}");
    }
    for name in [
        "br0",
        "en0",
        "enp6s0",
        "eth0",
        "Ethernet",
        "vEthernet (External Switch)",
        "Wi-Fi",
        "wlan0",
        "wlp5s0",
    ] {
        assert!(!is_virtual(name), "{name}");
    }
}

#[test]
fn a_bridge_with_a_physical_port_is_the_lan_whatever_its_name() {
    let sysfs = tempfile::tempdir().unwrap();
    let port = |bridge: &str, port: &str, physical: bool| {
        let port = sysfs.path().join(bridge).join("brif").join(port);
        std::fs::create_dir_all(&port).unwrap();
        if physical {
            std::fs::write(port.join("device"), "").unwrap();
        }
    };
    port("bridge0", "enp6s0", true);
    port("bridge0", "vnet1", false);
    port("br-lan", "eth0", true);
    port("br-3f2a91c07d1e", "veth12ab34c", false);
    for name in ["bridge0", "br-lan", "eth0"] {
        assert!(is_lan(name, sysfs.path()), "{name}");
    }
    for name in ["br-3f2a91c07d1e", "virbr0", "vnet1"] {
        assert!(!is_lan(name, sysfs.path()), "{name}");
    }
}

#[test]
fn only_addresses_that_need_no_scope_are_published() {
    for ip in ["192.168.1.20", "10.0.0.4", "2001:db8::5", "fd12:3456::7"] {
        assert!(is_routable(ip.parse().unwrap()), "{ip}");
    }
    for ip in [
        "127.0.0.1",
        "::1",
        "169.254.3.4",
        "fe80::1",
        "0.0.0.0",
        "::",
    ] {
        assert!(!is_routable(ip.parse().unwrap()), "{ip}");
    }
}

#[test]
fn certificates_keep_the_systems_name_beside_the_advertised_one() {
    let everywhere = IpAddr::from([0, 0, 0, 0]);
    let host = host_name("studio");
    let before = current_names(everywhere, None);
    let advertised = current_names(everywhere, Some(&host));
    let listed = |names: &Names| names.dns.iter().any(|name| name == "studio-sheprd.local");
    assert!(!listed(&before));
    assert!(listed(&advertised));
    assert!(before.dns.iter().all(|name| advertised.dns.contains(name)));
    // A server on one address does not answer at names for all of them.
    let one = current_names(IpAddr::from([192, 0, 2, 1]), Some(&host));
    assert!(!listed(&one));
}

#[test]
fn bonjour_is_on_unless_turned_off() {
    assert!(serve(&["serve", "--state-dir", "/s"]).bonjour);
    assert!(!serve(&["serve", "--state-dir", "/s", "--no-bonjour"]).bonjour);
    assert!(USAGE.contains("--no-bonjour"));
}
