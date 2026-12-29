//! Transport-independent egress rules. A private grant names a literal socket,
//! never a name that DNS could move to another machine.

use serde::{Deserialize, Serialize};
use std::{
    fmt,
    net::{Ipv4Addr, SocketAddrV4},
};

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "mode", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Policy {
    #[default]
    Offline,
    Restricted {
        domains: Vec<String>,
    },
    Public,
    Private {
        endpoints: Vec<SocketAddrV4>,
    },
}

impl fmt::Display for Policy {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offline => out.write_str("offline"),
            Self::Public => out.write_str("public"),
            Self::Restricted { domains } => write!(out, "restricted {}", domains.join(" ")),
            Self::Private { endpoints } => {
                out.write_str("private")?;
                for endpoint in endpoints {
                    write!(out, " {endpoint}")?;
                }
                Ok(())
            }
        }
    }
}

impl Policy {
    pub(super) fn parse(args: &[String]) -> Option<Self> {
        let (mode, list) = args.split_first()?;
        if list.len() > 64 {
            return None;
        }
        match mode.as_str() {
            "offline" if list.is_empty() => Some(Self::Offline),
            "public" if list.is_empty() => Some(Self::Public),
            "restricted" if !list.is_empty() && list.iter().all(|s| domain(s)) => {
                Some(Self::Restricted {
                    domains: list.iter().map(|s| s.to_ascii_lowercase()).collect(),
                })
            }
            "private" if !list.is_empty() => {
                let endpoints = list
                    .iter()
                    .map(|s| {
                        let addr = s.parse::<SocketAddrV4>().ok()?;
                        (addr.ip().is_private() && addr.port() != 0 && addr.to_string() == *s)
                            .then_some(addr)
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some(Self::Private { endpoints })
            }
            _ => None,
        }
    }

    /// Run before even starting DNS. Never let a restricted guest use an
    /// arbitrary DNS query as an outbound channel.
    pub(super) fn permits(&self, host: &str, port: u16, tunnel: bool) -> bool {
        let web = port == if tunnel { 443 } else { 80 };
        match self {
            Self::Offline => false,
            Self::Restricted { domains } => web && domains.iter().any(|s| s == host),
            Self::Public => web && (domain(host) || host.parse().is_ok_and(public)),
            Self::Private { endpoints } => host
                .parse()
                .is_ok_and(|ip| endpoints.contains(&SocketAddrV4::new(ip, port))),
        }
    }

    /// Check *every* A record, including literal destinations. The caller
    /// connects to one of these exact addresses without consulting DNS again.
    pub(super) fn permits_ip(
        &self,
        addr: SocketAddrV4,
        interfaces: &[(Ipv4Addr, Ipv4Addr)],
    ) -> bool {
        let ip = *addr.ip();
        if interfaces.is_empty() || interfaces.iter().any(|&(local, _)| local == ip) {
            return false;
        }
        match self {
            Self::Offline => false,
            Self::Private { endpoints } => ip.is_private() && endpoints.contains(&addr),
            _ => {
                public(ip)
                    && !interfaces.iter().any(|&(local, mask)| {
                        u32::from(ip) & u32::from(mask) == u32::from(local) & u32::from(mask)
                    })
            }
        }
    }
}

fn domain(host: &str) -> bool {
    let Some((_, tld)) = host.rsplit_once('.') else {
        return false;
    };
    host.len() <= 253
        && tld.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && !matches!(
            tld.to_ascii_lowercase().as_str(),
            "local" | "localhost" | "internal" | "lan" | "home" | "arpa" | "onion" | "invalid"
        )
        && host.split('.').all(|part| {
            (1..=63).contains(&part.len())
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

// Conservative superset of IANA's non-global IPv4 ranges. Include Azure's
// platform virtual IP, which is globally numbered but host-local.
fn public(ip: Ipv4Addr) -> bool {
    !ip.is_private()
        && !ip.is_link_local()
        && !ip.is_documentation()
        && !matches!(
            ip.octets(),
            [0 | 127 | 224.., ..]
                | [100, 64..=127, ..]
                | [168, 63, 129, 16]
                | [192, 0, 0, _]
                | [192, 88, 99, _]
                | [198, 18 | 19, ..]
        )
}
