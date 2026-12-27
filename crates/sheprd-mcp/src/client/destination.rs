//! OAuth follows URLs from untrusted discovery documents. Keep the user's
//! explicit local origin separate from everything learned during discovery.
use super::{
    Error, Result, http, local_ip, validate_api_url, validate_mcp_url, validate_server_url,
};
use std::{net::IpAddr, time::Duration};
use ureq::{
    config::Config,
    http::Uri,
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};
use url::{Host, Url};

#[derive(Debug)]
pub(super) struct Destination {
    // Only a literal address, explicit localhost or a local network name over
    // HTTP can opt into a private destination. Other DNS names cannot turn into
    // private hosts on a later lookup, nor local names into public ones.
    local: Option<(url::Origin, Local)>,
    // Plain HTTP beyond loopback: anyone on the network can rewrite discovery,
    // so nothing learned there may name another origin, HTTPS included.
    pinned: bool,
}

#[derive(Debug)]
enum Local {
    Loopback,
    Address(IpAddr),
    Network,
}

impl Destination {
    pub(super) fn new(resource: Option<&str>) -> Result<Self> {
        let mut local = None;
        let mut pinned = false;
        if let Some(raw) = resource {
            let url = Url::parse(&validate_mcp_url(raw)?).map_err(|_| Error::InvalidApiUrl)?;
            match url.host() {
                Some(Host::Domain("localhost")) => local = Some((url.origin(), Local::Loopback)),
                Some(Host::Ipv4(ip)) => local = Some((url.origin(), Local::Address(ip.into()))),
                Some(Host::Ipv6(ip)) => local = Some((url.origin(), Local::Address(ip.into()))),
                // Validation let HTTP through only for a local network name.
                Some(Host::Domain(_)) if url.scheme() == "http" => {
                    local = Some((url.origin(), Local::Network));
                }
                _ => {}
            }
            pinned = url.scheme() == "http"
                && match &local {
                    Some((_, Local::Loopback)) => false,
                    Some((_, Local::Address(ip))) => !ip.is_loopback(),
                    _ => true,
                };
        }
        Ok(Self { local, pinned })
    }

    /// Checks a URL learned during discovery. Plain HTTP beyond loopback is
    /// accepted only at the origin the person configured, and discovery read
    /// over it cannot lead anywhere else.
    pub(super) fn endpoint(&self, raw: &str) -> Result<String> {
        let url = Url::parse(raw.trim()).map_err(|_| Error::InvalidApiUrl)?;
        // An endpoint may have a query of its own (RFC 6749 section 3.1), and
        // is used as given: a server can tell a trailing slash apart.
        let mut bare = url.clone();
        bare.set_query(None);
        let own = matches!(&self.local, Some((origin, _)) if *origin == url.origin());
        if self.pinned {
            validate_server_url(bare.as_str())?;
            if !own {
                return Err(Error::ForeignSignIn);
            }
        } else if let Err(error) = validate_api_url(bare.as_str()) {
            validate_server_url(bare.as_str())?;
            if !own {
                return Err(error);
            }
        }
        Ok(url.into())
    }

    pub(super) fn agent(self, custom: bool, timeout: Duration) -> ureq::Agent {
        // Resolving a proxy instead of the destination would bypass the filter.
        let config = http::config(custom, timeout, true);
        ureq::Agent::with_parts(config, DefaultConnector::new(), self)
    }

    fn allows(&self, url: &Url, ip: IpAddr) -> bool {
        if let Some((origin, local)) = &self.local
            && url.origin() == *origin
        {
            return match local {
                Local::Loopback => ip.is_loopback(),
                Local::Address(expected) => *expected == ip,
                Local::Network => local_ip(ip),
            };
        }
        !self.pinned && url.scheme() == "https" && sheprd_relay::endpoint::public(ip)
    }

    // A browser does its own DNS lookup. Check the destination before handing
    // off, and independently enforce the resolver on every request we send.
    pub(super) fn check_browser(&self, url: &str, timeout: Duration) -> Result<()> {
        let uri = url.parse::<Uri>().map_err(|_| Error::InvalidApiUrl)?;
        self.resolve(
            &uri,
            &Config::default(),
            NextTimeout {
                after: timeout.into(),
                reason: ureq::Timeout::Resolve,
                ..Default::default()
            },
        )?;
        Ok(())
    }
}

impl Resolver for Destination {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
        let url = Url::parse(&uri.to_string()).map_err(|_| ureq::Error::HostNotFound)?;
        let resolved = DefaultResolver::default().resolve(uri, config, timeout)?;
        if resolved.is_empty() || resolved.iter().any(|addr| !self.allows(&url, addr.ip())) {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(resolved)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn discovery_cannot_retarget_an_internal_service() {
        let public = Destination::new(Some("https://example.org/mcp")).unwrap();
        let auth = Url::parse("https://auth.example.org/token").unwrap();
        for ip in [
            "127.0.0.1",
            "::1",
            "10.0.0.3",
            "169.254.169.254",
            "::ffff:127.0.0.1",
            "fd00::1",
        ] {
            assert!(!public.allows(&auth, ip.parse().unwrap()));
        }
        assert!(public.allows(&auth, "1.1.1.1".parse().unwrap()));
        for url in ["http://127.0.0.1:1234/auth", "https://[::1]/auth"] {
            assert!(public.check_browser(url, Duration::from_secs(1)).is_err());
        }
        let local = Destination::new(Some("http://127.0.0.1:1234/mcp")).unwrap();
        let ip = "127.0.0.1".parse().unwrap();
        assert!(local.allows(&Url::parse("http://127.0.0.1:1234/auth").unwrap(), ip));
        assert!(!local.allows(&Url::parse("http://127.0.0.1:4321/auth").unwrap(), ip));
        assert!(!local.allows(&auth, ip));
    }

    #[test]
    fn local_network_server_keeps_http_to_its_own_origin() {
        let ip = |raw: &str| raw.parse::<IpAddr>().unwrap();
        let url = |raw| Url::parse(raw).unwrap();
        let named = Destination::new(Some("http://ha.local:8123/api/mcp")).unwrap();
        let token = "http://ha.local:8123/auth/token";
        assert_eq!(named.endpoint(token).unwrap(), token);
        assert!(named.allows(&url(token), ip("192.168.1.20")));
        assert!(!named.allows(&url(token), ip("1.1.1.1")));
        for other in ["http://ha.local/token", "http://nas.local:8123/token"] {
            assert!(named.endpoint(other).is_err());
            assert!(!named.allows(&url(other), ip("192.168.1.20")));
        }
        let literal = Destination::new(Some("http://192.168.1.20:8123/mcp")).unwrap();
        let token = "http://192.168.1.20:8123/token";
        assert!(literal.endpoint(token).is_ok());
        assert!(literal.allows(&url(token), ip("192.168.1.20")));
        // Discovery over plain HTTP can be rewritten on the way, so it cannot
        // send the code to another host, even over HTTPS.
        let foreign = "https://auth.example.org/token";
        for pinned in [&named, &literal] {
            assert!(matches!(
                pinned.endpoint(foreign),
                Err(Error::ForeignSignIn)
            ));
            assert!(!pinned.allows(&url(foreign), ip("1.1.1.1")));
        }
        for loopback in ["http://localhost:3000/mcp", "http://127.0.0.1:3000/mcp"] {
            let loopback = Destination::new(Some(loopback)).unwrap();
            assert!(loopback.endpoint(foreign).is_ok());
        }
        let public = Destination::new(Some("https://example.org/mcp")).unwrap();
        assert!(public.endpoint(token).is_err());
        assert!(public.endpoint("https://auth.example.org/token").is_ok());
    }

    #[test]
    fn discovery_agent_rejects_a_different_loopback_port_before_connecting() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let other = listener.local_addr().unwrap();
        let configured = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let policy = Destination::new(Some(&format!(
            "http://{}/mcp",
            configured.local_addr().unwrap()
        )))
        .unwrap();
        let agent = policy.agent(true, Duration::from_secs(1));
        assert!(matches!(
            agent.get(format!("http://{other}/metadata")).call(),
            Err(ureq::Error::HostNotFound)
        ));
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}
