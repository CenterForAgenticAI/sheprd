use super::{
    Filter, Found, Watched, is_lan, named_vpn,
    rules::{
        Profile, iptables, macos_app_blocked, macos_state, nftables, ufw, windows, windows_decides,
    },
    subnet,
};
use std::{
    net::Ipv4Addr,
    time::{Duration, SystemTime},
};

#[test]
fn a_local_connection_after_the_rules_changed_proves_the_port_open() {
    let changed = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
    let at = |seconds| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
    let found = |changed, exact| Found {
        filter: Filter::Ufw,
        changed,
        exact,
    };
    assert!(!found(Some(changed), false).disproved(None));
    assert!(!found(Some(changed), false).disproved(at(99)));
    assert!(found(Some(changed), false).disproved(at(101)));
    assert!(found(None, false).disproved(at(1)));
    assert!(!found(None, true).disproved(at(101)));
}

#[test]
fn rules_without_a_time_are_dated_when_they_are_seen_to_change() {
    let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    let mut seen = Watched::new();
    assert_eq!(seen.see("open", at(1)), None);
    assert_eq!(seen.see("open", at(2)), None);
    // A connection at 2 no longer proves anything once a block came at 3.
    assert_eq!(seen.see("blocked", at(3)), Some(at(3)));
    assert_eq!(seen.see("blocked", at(4)), Some(at(3)));
}

#[test]
fn vpn_interfaces_are_no_local_network() {
    for name in [
        "utun4",
        "tun0",
        "wg0",
        "ppp0",
        "tailscale0",
        "OpenVPN TAP-Windows6",
        "NordLynx",
        "WireGuard Tunnel",
    ] {
        assert!(named_vpn(name), "{name}");
    }
    for name in [
        "en0", "eth0", "wlan0", "wlp3s0", "enp5s0", "Ethernet", "Wi-Fi",
    ] {
        assert!(!named_vpn(name), "{name}");
    }
}

#[test]
fn a_point_to_point_interface_is_no_local_network_whatever_its_name() {
    let interface = |is_p2p| if_addrs::Interface {
        name: "office".into(),
        addr: if_addrs::IfAddr::V4(if_addrs::Ifv4Addr {
            ip: Ipv4Addr::new(10, 8, 0, 1),
            netmask: Ipv4Addr::new(255, 255, 255, 0),
            prefixlen: 24,
            broadcast: None,
        }),
        index: None,
        oper_status: if_addrs::IfOperStatus::Up,
        is_p2p,
        #[cfg(windows)]
        adapter_name: String::new(),
    };
    assert!(is_lan(&interface(false)));
    assert!(!is_lan(&interface(true)));
}

#[test]
fn a_local_network_has_neighbors() {
    let subnet = |address: [u8; 4], mask: [u8; 4]| subnet(address.into(), mask.into());
    assert_eq!(
        subnet([192, 168, 1, 42], [255, 255, 255, 0]).as_deref(),
        Some("192.168.1.0/24")
    );
    assert_eq!(subnet([10, 0, 0, 2], [255; 4]), None);
    assert_eq!(super::lan(Ipv4Bind::LOOPBACK), None);
}

struct Ipv4Bind;
impl Ipv4Bind {
    const LOOPBACK: crate::app::config::Bind =
        crate::app::config::Bind::Address(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST));
}

#[test]
fn ufw_warns_only_while_on_and_refusing() {
    let drop = "DEFAULT_INPUT_POLICY=\"DROP\"";
    assert!(ufw("# ENABLED=no\nENABLED=yes\n", drop));
    assert!(ufw("ENABLED=yes", "DEFAULT_INPUT_POLICY=\"REJECT\""));
    assert!(!ufw("ENABLED=no", drop));
    assert!(!ufw("ENABLED=yes", "DEFAULT_INPUT_POLICY=\"ACCEPT\""));
    assert!(!ufw("", drop));
}

#[test]
fn nftables_warns_when_input_drops_and_no_rule_names_the_port() {
    let file = |rule: &str| {
        format!(
            "flush ruleset\ntable inet filter {{\n chain input {{\n  type filter hook input priority 0; policy drop;\n  iif lo accept\n  {rule}\n }}\n chain output {{ type filter hook output priority 0; policy accept; }}\n}}"
        )
    };
    assert!(nftables(&file("tcp dport 22 accept"), 7443));
    assert!(nftables(&file("# tcp dport 7443 accept"), 7443));
    for rule in [
        "tcp dport 7443 accept",
        "tcp dport 7000-8000 accept",
        "tcp dport { 22,\n 7443 } accept",
    ] {
        assert!(!nftables(&file(rule), 7443), "{rule}");
    }
    assert!(!nftables(
        &file("").replace("policy drop", "policy accept"),
        7443
    ));
    for irrelevant in [
        "ct state { established, related } accept",
        "ct state vmap { invalid : drop, established : accept, related : accept }",
        "iifname \"lo\" accept",
        "meta l4proto { icmp, ipv6-icmp } accept",
        "udp dport 5353 accept",
        "tcp dport { 22,\n 80 } accept",
        "tcp dport vmap { 22 : accept, 80 : accept }",
        "ip saddr 192.168.1.0/24 drop",
    ] {
        assert!(nftables(&file(irrelevant), 7443), "{irrelevant}");
    }
    // Open to the network already, or more than can be told from here.
    for quiet in [
        "ip saddr 192.168.1.0/24 accept",
        "iifname \"eth0\" accept",
        "ct state { new, established } accept",
        "tcp dport @open accept",
        "tcp dport vmap @open",
        "tcp dport vmap { 22 : accept, 7443 : accept }",
        "tcp dport != 22 accept",
        "include \"/etc/nftables.d/*.nft\"",
        "jump lan",
    ] {
        assert!(!nftables(&file(quiet), 7443), "{quiet}");
    }
    // Only forwarding drops.
    assert!(!nftables(
        &file("").replace("hook input", "hook forward"),
        7443
    ));
}

#[test]
fn iptables_warns_when_input_drops_and_no_rule_names_the_port() {
    let file = |rule: &str| format!("*filter\n:INPUT DROP [0:0]\n{rule}\nCOMMIT");
    assert!(iptables(
        &file("-A INPUT -p tcp --dport 22 -j ACCEPT"),
        7443
    ));
    for rule in [
        "-A INPUT -p tcp --dport 7443 -j ACCEPT",
        "-A INPUT -p tcp --dport 7000:8000 -j ACCEPT",
        "-A INPUT -p tcp -m multiport --dports 22,7443 -j ACCEPT",
    ] {
        assert!(!iptables(&file(rule), 7443), "{rule}");
    }
    for irrelevant in [
        "-A INPUT -i lo -j ACCEPT",
        "-A INPUT -m conntrack --ctstate RELATED,ESTABLISHED -j ACCEPT",
        "-A INPUT -p icmp -j ACCEPT",
        "-A INPUT -s 192.168.1.0/24 -j DROP",
        "-A FORWARD -s 192.168.1.0/24 -j ACCEPT",
    ] {
        assert!(iptables(&file(irrelevant), 7443), "{irrelevant}");
    }
    // Open to the network already, or more than can be told from here.
    for quiet in [
        "-A INPUT -s 192.168.1.0/24 -j ACCEPT",
        "-A INPUT -i eth0 -p tcp -j ACCEPT",
        "-A INPUT -m state --state NEW,ESTABLISHED -j ACCEPT",
        "-A INPUT -j lan",
    ] {
        assert!(!iptables(&file(quiet), 7443), "{quiet}");
    }
    assert!(!iptables(&file("").replace("DROP", "ACCEPT"), 7443));
}

#[test]
fn macos_says_what_it_blocks() {
    assert_eq!(macos_state("Firewall is disabled. (State = 0)"), Some(0));
    assert_eq!(macos_state("Firewall is enabled. (State = 1)"), Some(1));
    assert_eq!(macos_state("something new"), None);
    assert!(macos_app_blocked(
        "Incoming connection to the application is blocked"
    ));
    assert!(!macos_app_blocked(
        "Incoming connection to the application is permitted"
    ));
    assert!(!macos_app_blocked(
        "The application is not part of the firewall"
    ));
}

#[test]
fn windows_warns_when_no_profile_lets_the_program_in() {
    const PROGRAM: &str = r"C:\Program Files\Sheprd\sheprd-remote-control.exe";
    let profiles = |enabled, allows| {
        ["Domain", "Private", "Public"].map(|name| Profile {
            name,
            enabled,
            allows,
        })
    };
    let blocked =
        |rules: &[&str]| windows(rules.iter().copied(), &profiles(true, false), PROGRAM, 7443);
    let rule = |rest: &str| format!("v2.31|Active=TRUE|Dir=In|{rest}|Name=x|");
    let app = format!("App={}", PROGRAM.to_uppercase());

    assert!(blocked(&[]));
    assert!(!blocked(&[&rule(&format!(
        "Action=Allow|Protocol=6|{app}"
    ))]));
    assert!(!blocked(&[&rule("Action=Allow|Protocol=6|LPort=7443")]));
    assert!(!blocked(&[&rule(
        "Action=Allow|Protocol=6|LPort=22|LPort2_10=7000-8000"
    )]));
    for other in [
        "Action=Allow|Protocol=17|LPort=7443",
        "Action=Allow|Protocol=6|LPort=22",
        r"Action=Allow|Protocol=6|App=C:\other.exe",
        "Action=Allow|Protocol=6|LPort=7443|Svc=iphlpsvc",
    ] {
        assert!(blocked(&[&rule(other)]), "{other}");
    }
    let allowed = rule(&format!("Action=Allow|{app}"));
    // Only rules that decide for the daemon are watched for a change.
    assert!(windows_decides(&allowed, PROGRAM, 7443));
    let other = rule(r"Action=Block|App=C:\other.exe");
    assert!(!windows_decides(&other, PROGRAM, 7443));
    assert!(blocked(&[&allowed.replace("TRUE", "FALSE")]));
    assert!(blocked(&[&allowed.replace("Dir=In", "Dir=Out")]));

    // Cancelling Windows' own question leaves a block, which wins; allowing
    // private networks alone leaves one for public ones, and is quiet.
    assert!(blocked(&[&allowed, &rule(&format!("Action=Block|{app}"))]));
    assert!(!blocked(&[
        &rule(&format!("Action=Allow|Profile=Private|{app}")),
        &rule(&format!("Action=Block|Profile=Public|{app}")),
    ]));
    let none = || std::iter::empty();
    assert!(!windows(none(), &profiles(false, false), PROGRAM, 7443));
    assert!(!windows(none(), &profiles(true, true), PROGRAM, 7443));
}
