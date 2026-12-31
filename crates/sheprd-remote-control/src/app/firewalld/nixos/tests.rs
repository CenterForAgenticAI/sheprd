use super::{
    Active, CHANGED, LanRule, REFUSED, active_script, decide, default_interface, denied,
    receipt::{self, Entry},
    replace,
};
use crate::app::{
    config::{Bind, RemoteConfig},
    firewalld::{Change, Plan},
};
use std::net::Ipv4Addr;

const ACTIVE: Active = Active {
    invocation: 0xab,
    changed: 7,
};

fn rule(port: u16) -> LanRule {
    LanRule {
        address: Ipv4Addr::new(192, 168, 1, 42),
        network: Ipv4Addr::new(192, 168, 1, 0),
        prefix: 24,
        port,
        active: ACTIVE,
    }
}

fn entry(port: u16, confirmed: bool) -> Entry {
    Entry {
        rule: rule(port),
        confirmed,
    }
}

fn config(enabled: bool, port: u16) -> RemoteConfig {
    RemoteConfig {
        enabled,
        port,
        bind: Bind::All,
        ..RemoteConfig::default()
    }
}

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
        default_interface("eth0 00000000 1 3 0 0 20 00000000\nwlan0 00000000 1 3 0 0 10 00000000"),
        Some("wlan0")
    );
}

#[test]
fn a_rule_remote_control_no_longer_uses_asks_to_be_removed() {
    let on = config(true, 9001);
    let off = config(false, 9001);
    let moved = config(true, 9002);
    let elsewhere = RemoteConfig {
        bind: Bind::Address(Ipv4Addr::LOCALHOST.into()),
        ..on.clone()
    };
    let close = Plan::Approval(Change::Close { port: 9001 });
    for confirmed in [true, false] {
        let standing = [entry(9001, confirmed)];
        assert_eq!(decide(&off, None, &standing), close);
        assert_eq!(decide(&moved, None, &standing), close);
        assert_eq!(decide(&elsewhere, None, &standing), close);
        assert_eq!(
            decide(&moved, Some(rule(9002)), &standing),
            Plan::Approval(Change::Move {
                from: 9001,
                to: 9002
            })
        );
    }
    assert_eq!(decide(&off, None, &[]), Plan::NotApplicable);
    assert_eq!(
        decide(&on, Some(rule(9001)), &[]),
        Plan::Blocked(rule(9001))
    );
    assert_eq!(
        decide(&on, Some(rule(9001)), &[entry(9001, true)]),
        Plan::NotApplicable
    );
    // An attempt nobody saw succeed never silences the warning.
    assert_eq!(
        decide(&on, Some(rule(9001)), &[entry(9001, false)]),
        Plan::Blocked(rule(9001))
    );
}

#[test]
fn the_record_names_every_rule_that_may_stand() {
    let here = tempfile::tempdir().unwrap();
    let old = [entry(9001, true)];
    let attempt = |code| {
        replace(here.path(), &[], &old, Some(rule(9002)), |_| {
            // Recorded before the privileged run could insert it.
            assert_eq!(
                receipt::read(here.path()).unwrap(),
                [entry(9001, true), entry(9002, false)]
            );
            Ok((code, String::new()))
        })
    };
    for code in [CHANGED, REFUSED[0], REFUSED[1]] {
        attempt(Some(code)).unwrap_err();
        assert_eq!(receipt::read(here.path()).unwrap(), old);
    }
    for code in [Some(1), None] {
        attempt(code).unwrap_err();
        assert_eq!(
            receipt::read(here.path()).unwrap(),
            [entry(9001, true), entry(9002, false)]
        );
    }
    attempt(Some(0)).unwrap();
    assert_eq!(receipt::read(here.path()).unwrap(), [entry(9002, true)]);

    let kept = [entry(9003, true)];
    let close = |code| {
        replace(here.path(), &kept, &[entry(9002, true)], None, |_| {
            Ok((Some(code), String::new()))
        })
    };
    receipt::write(here.path(), &[entry(9003, true), entry(9002, true)]).unwrap();
    close(1).unwrap_err();
    assert_eq!(receipt::read(here.path()).unwrap().len(), 2);
    close(0).unwrap();
    assert_eq!(receipt::read(here.path()).unwrap(), kept);
}

/// The privileged script against stand-ins for the system's tools, which keep
/// the rules in a file. It never touches this computer's firewall.
#[cfg(unix)]
mod script {
    use super::*;
    use crate::app::firewalld::nixos::{SCRIPT, arguments};
    use std::{fs, os::unix::fs::PermissionsExt, path::Path};

    const RULE: &str =
        "nixos-fw -s 192.168.1.0/24 -d 192.168.1.42 -p tcp --dport 9001 -j nixos-fw-accept";
    const OLD: &str =
        "nixos-fw -s 192.168.1.0/24 -d 192.168.1.42 -p tcp --dport 9000 -j nixos-fw-accept";

    struct Tools(tempfile::TempDir);

    impl Tools {
        fn new(rules: &str) -> Self {
            let tools = Self(tempfile::tempdir().unwrap());
            tools.firewall(7);
            tools.write("address", "2: wlan0    inet 192.168.1.42/24 brd x\n");
            tools.write("rules", rules);
            tools.tool("systemctl", "cat unit");
            tools.tool("ip", "cat address");
            tools.tool(
                "iptables",
                r#"shift 2; op=$1; shift
case $op in
-C) grep -qxF -- "$*" rules ;;
-I) echo "$*" >> rules; [ ! -f after-insert ] || . ./after-insert ;;
-D) n=$(grep -nxF -- "$*" rules | head -n 1 | cut -d: -f1); sed "${n}d" rules > next && mv next rules ;;
esac"#,
            );
            tools
        }

        fn path(&self) -> &Path {
            self.0.path()
        }

        fn write(&self, name: &str, text: &str) {
            fs::write(self.path().join(name), text).unwrap();
        }

        fn tool(&self, name: &str, body: &str) {
            self.write(name, &format!("#!/bin/sh\n{body}\n"));
            let mode = fs::Permissions::from_mode(0o755);
            fs::set_permissions(self.path().join(name), mode).unwrap();
        }

        fn firewall(&self, changed: u64) {
            self.write(
                "unit",
                &format!(
                    "ActiveState=active\nInvocationID={:032x}\nStateChangeTimestampMonotonic={changed}\n",
                    ACTIVE.invocation
                ),
            );
        }

        fn rules(&self) -> String {
            fs::read_to_string(self.path().join("rules")).unwrap()
        }

        fn run(&self, old: &[Entry], new: Option<LanRule>) -> Option<i32> {
            let tools = ["systemctl", "iptables", "ip"].map(|name| format!("./{name}"));
            sheprd_client::new_command("/bin/sh")
                .args(["-c", SCRIPT, "sheprd-firewall"])
                .args(arguments(
                    tools.each_ref().map(String::as_str),
                    ACTIVE,
                    old,
                    new,
                ))
                .current_dir(self.path())
                .status()
                .unwrap()
                .code()
        }
    }

    #[test]
    fn inserts_only_the_displayed_lan_address_and_port() {
        let tools = Tools::new("");
        assert_eq!(tools.run(&[], Some(rule(9001))), Some(0));
        assert_eq!(tools.rules(), format!("{RULE}\n"));
    }

    #[test]
    fn an_approval_for_an_earlier_firewall_or_network_changes_nothing() {
        let tools = Tools::new("");
        tools.firewall(8);
        assert_eq!(tools.run(&[], Some(rule(9001))), Some(CHANGED));
        assert_eq!(tools.rules(), "");

        tools.firewall(7);
        tools.write("address", "2: wlan0    inet 10.0.0.2/24 brd x\n");
        assert_eq!(tools.run(&[], Some(rule(9001))), Some(CHANGED));
        assert_eq!(tools.rules(), "");
    }

    #[test]
    fn a_reload_during_the_insert_takes_the_rule_back() {
        let tools = Tools::new("other\n");
        tools.write(
            "after-insert",
            "sed s/Monotonic=7/Monotonic=8/ unit > next && mv next unit",
        );
        assert_eq!(tools.run(&[], Some(rule(9001))), Some(CHANGED));
        assert_eq!(tools.rules(), "other\n");
    }

    #[test]
    fn a_move_or_close_removes_every_copy_of_the_old_rule_only() {
        let tools = Tools::new(&format!("{OLD}\nother\n{OLD}\n"));
        let old = [entry(9000, true)];
        assert_eq!(tools.run(&old, Some(rule(9001))), Some(0));
        assert_eq!(tools.rules(), format!("other\n{RULE}\n"));
        assert_eq!(tools.run(&[entry(9001, false)], None), Some(0));
        assert_eq!(tools.rules(), "other\n");
        // Already gone is done, as is a chain a reload replaced.
        assert_eq!(tools.run(&old, None), Some(0));
        tools.firewall(8);
        assert_eq!(tools.run(&old, None), Some(0));
        assert_eq!(tools.rules(), "other\n");
    }

    #[test]
    fn a_firewall_that_cannot_be_read_is_an_error_not_a_removal() {
        let tools = Tools::new(&format!("{OLD}\n"));
        tools.tool("systemctl", "exit 1");
        assert_eq!(tools.run(&[entry(9000, true)], None), Some(1));
        assert_eq!(tools.rules(), format!("{OLD}\n"));
    }
}
