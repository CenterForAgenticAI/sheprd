use super::{
    Evidence, Filter, Filtered, Found, Watched, dismiss, is_dismissed, lans,
    rules::{
        Profile, iptables, macos_app_blocked, macos_state, nftables, ufw, windows, windows_decides,
    },
};
use crate::{
    app::{config::Bind, interfaces::Subnet},
    control::LocalReach,
};
use std::{
    net::Ipv4Addr,
    time::{Duration, SystemTime},
};

fn home() -> Subnet {
    Subnet::parse(Ipv4Addr::new(192, 168, 1, 0), 24).unwrap()
}

#[test]
fn a_local_connection_after_the_rules_changed_proves_the_port_open() {
    let changed = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(100));
    let disproved = |evidence, seconds: &[u64]| {
        let reached: Vec<_> = seconds
            .iter()
            .map(|at| LocalReach {
                at_ms: at * 1_000,
                subnet: home(),
            })
            .collect();
        let found = Found {
            filter: Filter::Ufw,
            evidence,
        };
        found.disproved(&[home()], &reached)
    };
    assert!(!disproved(Evidence::Rules { changed }, &[]));
    assert!(!disproved(Evidence::Rules { changed }, &[99]));
    assert!(disproved(Evidence::Rules { changed }, &[101]));
    assert!(disproved(Evidence::Rules { changed: None }, &[1]));
    assert!(!disproved(Evidence::Exact, &[101]));
}

#[test]
fn a_connection_on_one_network_proves_nothing_of_another() {
    let office = Subnet::parse(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap();
    let reached = [LocalReach {
        at_ms: 1_000,
        subnet: home(),
    }];
    let found = Found {
        filter: Filter::Ufw,
        evidence: Evidence::Rules { changed: None },
    };
    assert!(!found.disproved(&[office], &reached));
    // On both at once, as over Wi-Fi and a cable, one is enough.
    assert!(found.disproved(&[office, home()], &reached));
}

#[test]
fn a_dismissed_warning_stays_so_for_its_firewall_and_port() {
    let state = tempfile::tempdir().unwrap();
    let found = Filtered {
        filter: Filter::Ufw,
        port: 7443,
        subnet: home(),
    };
    assert!(!is_dismissed(state.path(), &found));
    dismiss(state.path(), &found).unwrap();
    dismiss(state.path(), &found).unwrap();
    let elsewhere = Filtered {
        subnet: Subnet::parse(Ipv4Addr::new(10, 0, 0, 0), 8).unwrap(),
        ..found.clone()
    };
    assert!(is_dismissed(state.path(), &elsewhere));
    let other_port = Filtered {
        port: 9000,
        ..found.clone()
    };
    assert!(!is_dismissed(state.path(), &other_port));
    let other_firewall = Filtered {
        filter: Filter::Nftables,
        ..found
    };
    assert!(!is_dismissed(state.path(), &other_firewall));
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
fn a_daemon_on_the_loopback_serves_no_local_network() {
    assert!(lans(Bind::Address(Ipv4Addr::LOCALHOST.into())).is_empty());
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
        "meta l4proto { tcp, udp } th dport 7443 accept",
        "meta nfproto { ipv6, ipv4 } tcp dport 7443 accept",
        "comment \"issue #3\" tcp dport 7443 accept",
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
        "iifname \"lo\" tcp dport 7443 accept",
        "iif lo tcp dport @open accept",
        "tcp dport 7443 ct state { established, related } accept",
        "meta l4proto { icmp, ipv6-icmp } accept",
        "udp dport 5353 accept",
        "udp dport 7443 accept",
        "tcp dport 22 accept comment \"not tcp dport 7443 accept\"",
        "ip6 saddr fe80::/10 accept",
        "meta nfproto ipv6 tcp dport 7443 accept",
        "tcp dport { 22,\n 80 } accept",
        "tcp dport vmap { 22 : accept, 80 : accept }",
        "ip saddr 192.168.1.0/24 drop",
        "tcp dport 7443 drop",
        "tcp dport { 22, 7443 } reject",
        "tcp dport vmap { 22 : accept, 7443 : drop }",
    ] {
        assert!(nftables(&file(irrelevant), 7443), "{irrelevant}");
    }
    // Open to the network already, or more than can be told from here.
    for quiet in [
        "ip saddr 192.168.1.0/24 accept",
        "iifname \"eth0\" accept",
        "ct state { new, established } accept",
        "tcp dport 7443 ct state { new, established } accept",
        "iifname { \"lo\", \"eth0\" } tcp dport 7443 accept",
        "tcp dport @open accept",
        "tcp dport vmap @open",
        "tcp dport vmap { 22 : accept, 7443 : accept }",
        "tcp dport != 22 accept",
        "meta l4proto != udp accept",
        "iifname != \"lo\" accept",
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
fn nftables_looks_only_at_tables_that_see_ipv4() {
    let table = |family: &str, policy: &str| {
        format!(
            "table {family} filter {{\n chain input {{\n  type filter hook input priority 0; policy {policy};\n }}\n chain forward {{\n  type filter hook forward priority 0; policy drop;\n }}\n}}\n"
        )
    };
    for family in ["ip", "inet"] {
        assert!(nftables(&table(family, "drop"), 7443), "{family}");
    }
    for family in ["ip6", "arp", "bridge", "netdev"] {
        assert!(!nftables(&table(family, "drop"), 7443), "{family}");
        // Each table is judged on its own, in either order.
        let open = table("ip", "accept") + &table(family, "drop");
        assert!(!nftables(&open, 7443), "{family}");
        let blocked = table(family, "drop") + &table("ip", "drop");
        assert!(nftables(&blocked, 7443), "{family}");
        let blocked = table("ip", "drop") + &table(family, "accept");
        assert!(nftables(&blocked, 7443), "{family}");
    }
    let flushed = format!("flush table ip6 filter\n{}", table("inet", "drop"));
    assert!(nftables(&flushed, 7443));
    assert!(nftables(&table("", "drop"), 7443));
    let remarked = table("ip", "drop").replacen(
        "chain input",
        "chain output {\n  accept comment \"see table ip6 rules\"\n }\n chain input",
        1,
    );
    assert!(nftables(&remarked, 7443));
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
        "-A INPUT -i lo -p tcp -m tcp --dport 7443 -j ACCEPT",
        "-A INPUT -p tcp --dport 7443 -m conntrack --ctstate ESTABLISHED -j ACCEPT",
        "-A INPUT -m conntrack --ctstate RELATED,ESTABLISHED -j ACCEPT",
        "-A INPUT -p icmp -j ACCEPT",
        "-A INPUT -p udp -m udp --dport 7443 -j ACCEPT",
        "-A INPUT -s 192.168.1.0/24 -j DROP",
        "-A INPUT ! -i lo -d 127.0.0.0/8 -j DROP",
        "-A FORWARD -s 192.168.1.0/24 -j ACCEPT",
        "-A INPUT -p tcp --dport 7443 -j DROP",
        "-A INPUT -p tcp -m multiport --dports 22,7443 -j REJECT",
        "-A FORWARD -p tcp --dport 7443 -j ACCEPT",
    ] {
        assert!(iptables(&file(irrelevant), 7443), "{irrelevant}");
    }
    // Open to the network already, or more than can be told from here.
    for quiet in [
        "-A INPUT -s 192.168.1.0/24 -j ACCEPT",
        "-A INPUT -i eth0 -p tcp -j ACCEPT",
        "-A INPUT -m state --state NEW,ESTABLISHED -j ACCEPT",
        "-A INPUT -p tcp --dport 7443 -m state --state NEW,ESTABLISHED -j ACCEPT",
        "-A INPUT -i eth0 -p tcp --dport 7443 -j ACCEPT",
        "-A INPUT -j lan",
        "-A INPUT -p tcp -m tcp ! --dport 22 -j ACCEPT",
        "-A INPUT -p tcp -m multiport ! --dports 22,80 -j ACCEPT",
        "-A INPUT ! -i lo -j ACCEPT",
        "-A INPUT ! -p udp -j ACCEPT",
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
    // Its path may begin with a variable.
    let variable = r"App=%ProgramFiles%\Sheprd\sheprd-remote-control.exe";
    assert!(!blocked(&[&rule(&format!("Action=Allow|{variable}"))]));
    let other = r"App=%ProgramFiles%\Other\sheprd-remote-control.exe";
    assert!(blocked(&[&rule(&format!("Action=Allow|{other}"))]));

    // A block of some addresses alone is not one of the local network.
    for limit in [
        "RA4=203.0.113.7",
        "RA6=fd12::1",
        "LA4=10.0.0.5",
        "IFType=RAS",
    ] {
        let block = rule(&format!("Action=Block|{limit}|{app}"));
        assert!(!blocked(&[&allowed, &block]), "{limit}");
    }
    let local = "Action=Block|RA4=LocalSubnet|RA6=LocalSubnet";
    assert!(blocked(&[&allowed, &rule(&format!("{local}|{app}"))]));

    let none = || std::iter::empty();
    assert!(!windows(none(), &profiles(false, false), PROGRAM, 7443));
    assert!(!windows(none(), &profiles(true, true), PROGRAM, 7443));
}
