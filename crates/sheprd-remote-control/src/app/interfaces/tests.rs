use super::{Subnet, is_lan, is_tunnel, is_virtual, network_of};
use std::net::Ipv4Addr;

fn subnet(network: [u8; 4], prefix: u32) -> Subnet {
    Subnet::parse(network.into(), prefix).unwrap()
}

#[test]
fn a_subnet_holds_its_network_alone() {
    let home = Subnet::new([192, 168, 1, 42].into(), [255, 255, 255, 0].into()).unwrap();
    assert_eq!(home, subnet([192, 168, 1, 0], 24));
    assert_eq!(home.to_string(), "192.168.1.0/24");
    assert!(home.contains([192, 168, 1, 7].into()));
    assert!(!home.contains([192, 168, 2, 7].into()));
    assert_eq!(
        Subnet::new([10, 0, 0, 1].into(), [255, 0, 255, 0].into()),
        None
    );
    assert_eq!(Subnet::parse([192, 168, 1, 42].into(), 24), None);
    assert_eq!(Subnet::parse([192, 168, 1, 0].into(), 33), None);
    assert!(subnet([0, 0, 0, 0], 0).contains(Ipv4Addr::LOCALHOST));
    assert!(subnet([10, 0, 0, 2], 32).contains([10, 0, 0, 2].into()));
}

#[test]
fn a_peer_is_on_the_network_of_another_device_only() {
    let own = Ipv4Addr::new(192, 168, 1, 42);
    let lan = [(own, subnet([192, 168, 1, 0], 24))];
    assert_eq!(network_of([192, 168, 1, 7].into(), &lan), Some(lan[0].1));
    assert_eq!(network_of(own, &lan), None);
    assert_eq!(network_of([172, 17, 0, 2].into(), &lan), None);
}

#[test]
fn a_tunnel_is_told_by_its_kind_whatever_its_name() {
    let sysfs = tempfile::tempdir().unwrap();
    let interface = |name: &str, kind: &str| {
        let about = sysfs.path().join(name);
        std::fs::create_dir(&about).unwrap();
        std::fs::write(about.join("type"), kind).unwrap();
        about
    };
    interface("eth0", "1\n");
    interface("office", "65534\n");
    std::fs::write(interface("home", "1\n").join("tun_flags"), "0x1002").unwrap();
    assert!(!is_tunnel("eth0", sysfs.path()));
    assert!(!is_tunnel("unknown", sysfs.path()));
    assert!(is_tunnel("office", sysfs.path()));
    assert!(is_tunnel("home", sysfs.path()));
}

#[test]
fn virtual_interfaces_are_no_local_network() {
    for name in [
        "anpi0",
        "awdl0",
        "br-3f2a91c07d1e",
        "bridge100",
        "docker0",
        "lxdbr0",
        "NordLynx",
        "OpenVPN TAP-Windows6",
        "podman0",
        "ppp0",
        "WireGuard Tunnel",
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
