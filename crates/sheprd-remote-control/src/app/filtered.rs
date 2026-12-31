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

mod dismissed;
mod rules;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

pub use dismissed::{dismiss, is_dismissed};

use crate::{
    app::{
        config::{Bind, RemoteConfig},
        interfaces::{self, Subnet},
    },
    control::LocalReach,
};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// The firewall in the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
    pub subnet: Subnet,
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

/// What a platform found.
struct Found {
    evidence: Evidence,
    filter: Filter,
}

/// How sure it is that the firewall is in the way.
enum Evidence {
    /// The firewall's own answer, which no earlier connection disproves.
    Exact,
    /// Read from its rules, which last changed then, if that can be told.
    Rules { changed: Option<SystemTime> },
}

impl Found {
    /// Whether a connection from one of `lans`, as `reached` lists them,
    /// proves the port open. One from a network this computer has left does
    /// not: a rule often names the network it lets in.
    fn disproved(&self, lans: &[Subnet], reached: &[LocalReach]) -> bool {
        let Evidence::Rules { changed } = self.evidence else {
            return false;
        };
        reached
            .iter()
            .filter(|reach| lans.contains(&reach.subnet))
            .filter_map(|reach| UNIX_EPOCH.checked_add(Duration::from_millis(reach.at_ms)))
            .any(|at| changed.is_none_or(|changed| at > changed))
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
/// `program`. `reached` is when devices last connected from each network.
pub fn check(config: &RemoteConfig, program: &Path, reached: &[LocalReach]) -> Option<Filtered> {
    if !config.enabled || config.port == 0 {
        return None;
    }
    let lans = lans(config.bind);
    let subnet = *lans.first()?;
    let found = platform::find(program, config.port)?;
    (!found.disproved(&lans, reached)).then_some(Filtered {
        filter: found.filter,
        port: config.port,
        subnet,
    })
}

/// The local networks `bind` serves.
fn lans(bind: Bind) -> Vec<Subnet> {
    interfaces::lan_addresses()
        .into_iter()
        .filter(|(own, _)| match bind {
            Bind::All => true,
            Bind::Address(address) => address.is_unspecified() || address == *own,
        })
        .map(|(_, subnet)| subnet)
        .collect()
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{Evidence, Filter, Found, rules};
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
            evidence: Evidence::Rules {
                changed: [
                    "/etc/ufw/user.rules",
                    "/etc/ufw/ufw.conf",
                    "/etc/default/ufw",
                ]
                .into_iter()
                .filter_map(changed)
                .max(),
            },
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
                evidence: Evidence::Rules {
                    changed: changed(file),
                },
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
    use super::{Evidence, Filter, Found, rules};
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
            evidence: Evidence::Exact,
        })
    }
}

#[cfg(windows)]
mod platform {
    use super::{Evidence, Filter, Found, Watched, rules};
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
            evidence: Evidence::Rules { changed },
        })
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    pub(super) fn find(_program: &std::path::Path, _port: u16) -> Option<super::Found> {
        None
    }
}
