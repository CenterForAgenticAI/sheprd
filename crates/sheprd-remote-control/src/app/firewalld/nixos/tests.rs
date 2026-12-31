use crate::app::firewalld::nixos::{
    LanRule, Loaded, active_script,
    change::{Stopped, close, replace},
    decide, default_interface, denied, loaded_unit,
    record::{self, Entry, Grant},
};
use crate::app::{
    config::{Bind, RemoteConfig},
    firewalld::{Change, Error, Plan},
    interfaces::Subnet,
};
use std::net::Ipv4Addr;

const LOADED: Loaded = Loaded {
    generation: 0xabc,
    changed: 2,
};

fn rule(port: u16) -> LanRule {
    LanRule {
        address: Ipv4Addr::new(192, 168, 1, 42),
        subnet: Subnet::parse(Ipv4Addr::new(192, 168, 1, 0), 24).unwrap(),
        port,
        loaded: LOADED,
    }
}

fn entry(port: u16, granted: bool) -> Entry {
    Entry {
        grant: if granted {
            Grant::Confirmed
        } else {
            Grant::Pending
        },
        rule: rule(port),
    }
}

fn config(enabled: bool, port: u16) -> RemoteConfig {
    RemoteConfig {
        enabled,
        port,
        ..RemoteConfig::default()
    }
}

fn failed() -> Error {
    Error::Failed {
        program: "pkexec",
        message: "dismissed".into(),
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
fn a_state_that_cannot_be_read_is_not_an_absent_firewall() {
    let unit = "ActiveState=active\nExecStart={ path=/nix/store/abc123-firewall-start/bin/firewall-start ; }\nInvocationID=abc\nStateChangeTimestampMonotonic=2\n";
    let read = |success, unit: &str| loaded_unit(success, unit.to_owned());
    assert_eq!(read(true, unit).unwrap().unwrap().1, LOADED);
    assert!(
        read(true, &unit.replace("=active", "=inactive"))
            .unwrap()
            .is_none()
    );
    assert!(read(false, unit).is_err());
    assert!(read(true, "").is_err());
    assert!(read(true, &unit.replace("=abc\n", "=\n")).is_err());
}

#[test]
fn an_exception_remote_control_stopped_using_is_planned_away() {
    let stands = [entry(7443, true)];
    let on = config(true, 7443);
    assert_eq!(decide(&stands, Some(rule(7443)), &on), Plan::Unchanged);
    assert_eq!(
        decide(&stands, None, &config(false, 7443)),
        Plan::Approval(Change::Close { port: 7443 })
    );
    let moved = config(true, 9000);
    assert_eq!(
        decide(&stands, Some(rule(9000)), &moved),
        Plan::Approval(Change::Move {
            from: 7443,
            to: 9000
        })
    );
    // On another network too, the move's approval would not say which one it
    // opens: only the removal is asked for.
    let elsewhere = LanRule {
        address: Ipv4Addr::new(10, 0, 0, 5),
        subnet: Subnet::parse(Ipv4Addr::new(10, 0, 0, 0), 24).unwrap(),
        ..rule(9000)
    };
    assert_eq!(
        decide(&stands, Some(elsewhere), &moved),
        Plan::Approval(Change::Close { port: 7443 })
    );
    // The new port is open by the firewall's own rules.
    assert_eq!(
        decide(&stands, None, &moved),
        Plan::Approval(Change::Close { port: 7443 })
    );
    let loopback = RemoteConfig {
        bind: Bind::Address(Ipv4Addr::LOCALHOST.into()),
        ..on.clone()
    };
    assert_eq!(
        decide(&stands, None, &loopback),
        Plan::Approval(Change::Close { port: 7443 })
    );
    // One that may have landed is removed too, and not taken as access.
    let unsure = [entry(7443, false)];
    assert_eq!(
        decide(&unsure, Some(rule(7443)), &on),
        Plan::Blocked(rule(7443))
    );
    assert_eq!(
        decide(&unsure, None, &config(false, 7443)),
        Plan::Approval(Change::Close { port: 7443 })
    );
}

#[test]
fn the_record_names_an_exception_before_it_can_exist() {
    let state = tempfile::tempdir().unwrap();
    let old = [entry(7443, true)];
    record::write(state.path(), &old).unwrap();

    // A partial move may have removed the old rule or added the new one.
    let result = replace(state.path(), &old, rule(9000), |remove, add| {
        assert_eq!(remove, [rule(7443)]);
        assert_eq!(add, Some(rule(9000)));
        let during = [entry(7443, false), entry(9000, false)];
        assert_eq!(record::read(state.path()).unwrap(), during);
        Err(Stopped::Partial(failed()))
    });
    assert!(result.is_err());
    let during = record::read(state.path()).unwrap();
    assert_eq!(during, [entry(7443, false), entry(9000, false)]);
    // Back on the old port, access is offered again rather than assumed.
    assert_eq!(
        decide(&[entry(7443, false)], Some(rule(7443)), &config(true, 7443)),
        Plan::Blocked(rule(7443))
    );

    // Refused: nothing was added.
    let result = replace(state.path(), &old, rule(9000), |_, _| {
        Err(Stopped::Untouched(failed()))
    });
    assert!(result.is_err());
    assert_eq!(record::read(state.path()).unwrap(), old);

    replace(state.path(), &during, rule(9000), |_, _| Ok(())).unwrap();
    assert_eq!(record::read(state.path()).unwrap(), [entry(9000, true)]);
}

#[test]
fn an_exception_is_forgotten_only_once_removed() {
    let state = tempfile::tempdir().unwrap();
    let stands = [entry(7443, true), entry(9000, true)];
    record::write(state.path(), &stands).unwrap();
    let on = config(true, 9000);
    let refused = close(state.path(), &stands, &on, |_, _| {
        Err(Stopped::Untouched(failed()))
    });
    assert!(refused.is_err());
    assert_eq!(record::read(state.path()).unwrap(), stands);
    let stopped = close(state.path(), &stands, &on, |_, _| {
        Err(Stopped::Partial(failed()))
    });
    assert!(stopped.is_err());
    assert_eq!(
        record::read(state.path()).unwrap(),
        [entry(9000, true), entry(7443, false)]
    );
    close(state.path(), &stands, &on, |remove, add| {
        assert_eq!((remove, add), (&[rule(7443)][..], None));
        Ok(())
    })
    .unwrap();
    assert_eq!(record::read(state.path()).unwrap(), [entry(9000, true)]);
}

/// Runs the real script against stand-ins for `systemctl` and `iptables`,
/// the latter keeping its rules in a file.
#[cfg(unix)]
mod script {
    use crate::app::firewalld::nixos::{
        LanRule,
        change::arguments,
        tests::{LOADED, rule},
    };
    use sheprd_client::new_command;
    use std::{fs, path::Path};

    /// Written by a child: a file this process has open for writing can be
    /// inherited by another test's child, and then refuses to run.
    fn tool(path: &Path, body: &str) -> String {
        let path = path.to_str().unwrap().to_owned();
        let write = r#"printf '#!/bin/sh\n%s' "$2" > "$1" && chmod 755 "$1""#;
        let status = new_command("/bin/sh")
            .args(["-c", write, "sh", &path, body])
            .status()
            .unwrap();
        assert!(status.success());
        path
    }

    /// The exit code and the rules left. The firewall reports `changed` as
    /// its load, and one later once a rule for port 9999 is in.
    fn run(before: &str, changed: u64, remove: &[LanRule], add: Option<LanRule>) -> (i32, String) {
        let dir = tempfile::tempdir().unwrap();
        let rules = dir.path().join("rules");
        fs::write(&rules, before).unwrap();
        let systemctl = tool(
            &dir.path().join("systemctl"),
            &format!(
                "case $3 in
*InvocationID) echo {:032x} ;;
*) if grep -q 'dport 9999 ' \"${{0%/*}}/rules\"; then echo {}; else echo {changed}; fi ;;
esac\n",
                LOADED.generation,
                changed + 1
            ),
        );
        let iptables = tool(
            &dir.path().join("iptables"),
            r#"rules=${0%/*}/rules
operation=$3; shift 3
case $operation in
-C) grep -qxF -- "$*" "$rules" ;;
-I) echo "$*" >> "$rules" ;;
-D) n=$(grep -nxF -- "$*" "$rules" | head -1 | cut -d: -f1)
    sed "${n}d" "$rules" > "$rules.new" && mv "$rules.new" "$rules" ;;
esac
"#,
        );
        let status = new_command("/bin/sh")
            .args(arguments(&systemctl, &iptables, LOADED, remove, add))
            .status()
            .unwrap();
        (status.code().unwrap(), fs::read_to_string(&rules).unwrap())
    }

    fn line(port: u16) -> String {
        format!(
            "nixos-fw -s 192.168.1.0/24 -d 192.168.1.42 -p tcp --dport {port} -j nixos-fw-accept\n"
        )
    }

    #[test]
    fn a_firewall_reloaded_during_the_prompt_is_left_alone() {
        let reloaded = LOADED.changed + 1;
        assert_eq!(
            run("other\n", reloaded, &[], Some(rule(9000))),
            (75, "other\n".to_owned())
        );
    }

    #[test]
    fn an_exception_that_lands_in_a_reloaded_firewall_is_taken_out() {
        assert_eq!(
            run("other\n", LOADED.changed, &[], Some(rule(9999))),
            (75, "other\n".to_owned())
        );
    }

    #[test]
    fn only_the_approved_exception_is_added_and_old_ones_go() {
        let before = format!("other\n{}{}", line(7443), line(7443));
        assert_eq!(
            run(&before, LOADED.changed, &[rule(7443)], Some(rule(9000))),
            (0, format!("other\n{}", line(9000)))
        );
        // A retry of one that had landed leaves a single rule.
        let landed = line(9000);
        assert_eq!(
            run(&landed, LOADED.changed, &[rule(9000)], Some(rule(9000))),
            (0, landed)
        );
        assert_eq!(
            run(&before, LOADED.changed, &[rule(7443)], None),
            (0, "other\n".to_owned())
        );
    }
}
