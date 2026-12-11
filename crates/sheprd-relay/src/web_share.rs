//! Web shares: a listener publishes its own HTTPS server at
//! `SHARE.HOST.ZONE`, where `ZONE` is a DNS zone the relay answers for and
//! `HOST` is derived from the listener's route ([`HostLabel`]). A browser
//! connects to the relay on TCP; the relay reads only the server name in
//! the TLS ClientHello ([`hello`]) and forwards the raw TLS bytes to the
//! listener, which holds the certificate and key. The relay stays a blind
//! pipe: TLS between the browser and the listener is the end-to-end layer.
//!
//! The listener gets its certificate, a wildcard for `*.HOST.ZONE`, through
//! ACME DNS-01: it gives the relay the challenge value over its
//! authenticated listen socket or stream, and the relay's DNS serves it at
//! `_acme-challenge.HOST.ZONE` for a short while.
//!
//! What this module holds is sans-I/O and built for every client: host
//! labels, names, the ClientHello reader, and the header that opens a web
//! session on a QUIC listener's stream.

#[cfg(feature = "websocket-server")]
pub mod dns;
#[cfg(feature = "websocket-server")]
pub mod edge;
pub mod hello;

use crate::RouteId;
use sha2::{Digest, Sha256};
use std::{
    fmt,
    net::{IpAddr, Ipv6Addr, SocketAddr},
};

/// What a host label hashes ahead of the route.
pub const HOST_CONTEXT: &[u8] = b"sheprd-relay/web/v1\0";
/// A host label's length: 80 bits in base32.
pub const HOST_LEN: usize = 16;
/// The longest DNS label.
pub const MAX_LABEL: usize = 63;
/// The longest DNS name, without the final dot.
pub const MAX_NAME: usize = 253;
/// The DNS-01 challenge value's length: a SHA-256 digest in unpadded
/// base64url (RFC 8555, section 8.4).
pub const ACME_VALUE_LEN: usize = 43;
/// The label ahead of a host where the relay serves its ACME challenge.
pub const ACME_LABEL: &str = "_acme-challenge";

/// The first byte of a stream the relay opens to a QUIC listener for a web
/// visitor, followed by [`VISITOR_LEN`] bytes of its address; then the
/// visitor's TLS bytes, starting with its ClientHello.
pub const INCOMING_WEB: u8 = 0x11;
/// A visitor's address on the wire: IPv6, or IPv4 mapped into it (16), and
/// the port (2, big-endian).
pub const VISITOR_LEN: usize = 18;

const BASE32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// The DNS label of one listener's web shares on one relay: the first 80
/// bits of `SHA-256(HOST_CONTEXT ‖ route)` in lowercase base32. Both sides
/// compute it, so the relay never has to say it; a route is already per
/// relay, so a label does not link a computer across relays.
#[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct HostLabel([u8; HOST_LEN]);

impl HostLabel {
    /// The label of `route`'s web shares.
    #[must_use]
    pub fn of(route: &RouteId) -> Self {
        let digest = Sha256::new()
            .chain_update(HOST_CONTEXT)
            .chain_update(route.as_bytes())
            .finalize();
        let mut label = [0; HOST_LEN];
        // 10 bytes are 80 bits: sixteen 5-bit characters, no padding.
        let mut bits = 0u16;
        let mut held = 0u32;
        let mut out = 0;
        for &byte in &digest[..10] {
            bits = (bits << 8) | u16::from(byte);
            held += 8;
            while held >= 5 {
                held -= 5;
                label[out] = BASE32[usize::from((bits >> held) & 31)];
                out += 1;
            }
        }
        Self(label)
    }

    /// The label from DNS text, when it is one: sixteen base32 characters,
    /// in either case.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let bytes: [u8; HOST_LEN] = text.as_bytes().try_into().ok()?;
        let mut label = [0; HOST_LEN];
        for (slot, byte) in label.iter_mut().zip(bytes) {
            let lower = byte.to_ascii_lowercase();
            if !BASE32.contains(&lower) {
                return None;
            }
            *slot = lower;
        }
        Some(Self(label))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        // Only ever filled from `BASE32`, which is ASCII.
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl fmt::Display for HostLabel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl fmt::Debug for HostLabel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "HostLabel({self})")
    }
}

/// A zone the relay answers for, lowercase and without the final dot:
/// `fra1.sheprd-relay.dev`.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Zone(String);

impl Zone {
    /// The zone from text, when it is a DNS name of at least two labels
    /// with room under it for `SHARE.HOST.`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().trim_end_matches('.').to_ascii_lowercase();
        let room = MAX_NAME.checked_sub(HOST_LEN + 2 + 1)?;
        if text.len() > room || text.split('.').count() < 2 || !text.split('.').all(is_label) {
            return None;
        }
        Some(Self(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The labels of `name` ahead of this zone, when `name` is in it, or
    /// `None` when it is not. The zone itself gives an empty list. Case
    /// and a final dot do not matter.
    #[must_use]
    pub fn labels_under<'a>(&self, name: &'a str) -> Option<Vec<&'a str>> {
        let name = name.strip_suffix('.').unwrap_or(name);
        // Zones are ASCII, so a name that is not cannot be in one, and
        // cutting it by bytes below could split a character.
        if name.len() > MAX_NAME || !name.is_ascii() {
            return None;
        }
        if name.eq_ignore_ascii_case(&self.0) {
            return Some(Vec::new());
        }
        let cut = name.len().checked_sub(self.0.len() + 1)?;
        let (head, tail) = name.split_at(cut);
        if !tail.starts_with('.') || !tail[1..].eq_ignore_ascii_case(&self.0) {
            return None;
        }
        Some(head.split('.').collect())
    }

    /// Where a browser asking for `name` goes: `SHARE.HOST.ZONE`, with a
    /// valid share label, gives `HOST`; anything else gives `None`.
    #[must_use]
    pub fn host_of(&self, name: &str) -> Option<HostLabel> {
        match self.labels_under(name)?.as_slice() {
            [share, host] if is_label(share) => HostLabel::parse(host),
            _ => None,
        }
    }

    /// The name a listener's share `share` is reached at.
    #[must_use]
    pub fn share_name(&self, share: &str, host: &HostLabel) -> String {
        format!("{share}.{host}.{}", self.0)
    }

    /// The wildcard a listener's certificate covers: `*.HOST.ZONE`.
    #[must_use]
    pub fn wildcard(&self, host: &HostLabel) -> String {
        format!("*.{host}.{}", self.0)
    }

    /// Where the relay serves `host`'s ACME challenge.
    #[must_use]
    pub fn acme_name(&self, host: &HostLabel) -> String {
        format!("{ACME_LABEL}.{host}.{}", self.0)
    }
}

impl fmt::Display for Zone {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Whether `label` is a DNS host label: 1 to 63 letters, digits, and
/// hyphens, not starting or ending with a hyphen.
#[must_use]
pub fn is_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    (1..=MAX_LABEL).contains(&bytes.len())
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
        && bytes.first() != Some(&b'-')
        && bytes.last() != Some(&b'-')
}

/// A DNS-01 challenge value, checked to be the 43 base64url characters of
/// a SHA-256 digest, so a listener cannot make the relay serve arbitrary
/// text.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub struct AcmeValue([u8; ACME_VALUE_LEN]);

impl AcmeValue {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let bytes: [u8; ACME_VALUE_LEN] = text.as_bytes().try_into().ok()?;
        bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            .then_some(Self(bytes))
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8; ACME_VALUE_LEN] {
        &self.0
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl fmt::Debug for AcmeValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AcmeValue(…)")
    }
}

/// A visitor's address as it follows [`INCOMING_WEB`].
#[must_use]
pub fn encode_visitor(visitor: SocketAddr) -> [u8; VISITOR_LEN] {
    let ip = match visitor.ip() {
        IpAddr::V4(ip) => ip.to_ipv6_mapped(),
        IpAddr::V6(ip) => ip,
    };
    let mut bytes = [0; VISITOR_LEN];
    bytes[..16].copy_from_slice(&ip.octets());
    bytes[16..].copy_from_slice(&visitor.port().to_be_bytes());
    bytes
}

/// The visitor's address from the bytes after [`INCOMING_WEB`]. A mapped
/// IPv4 address comes back as IPv4.
#[must_use]
pub fn decode_visitor(bytes: &[u8; VISITOR_LEN]) -> SocketAddr {
    let mut octets = [0; 16];
    octets.copy_from_slice(&bytes[..16]);
    let ip = Ipv6Addr::from(octets);
    let ip = ip.to_ipv4_mapped().map_or(IpAddr::V6(ip), IpAddr::V4);
    SocketAddr::new(ip, u16::from_be_bytes([bytes[16], bytes[17]]))
}
