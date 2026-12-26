//! GitHub's published webhook addresses (`GET /meta`, `hooks`), for
//! triggers with `from_github = true`. Defense in depth beside the
//! signature: until the ranges are known, such a trigger takes nothing.

use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, PoisonError, RwLock},
};

/// One `address/bits` block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    net: IpAddr,
    bits: u8,
}

impl Cidr {
    pub fn parse(text: &str) -> Option<Self> {
        let (address, bits) = text.split_once('/')?;
        let net: IpAddr = address.parse().ok()?;
        let bits: u8 = bits.parse().ok()?;
        let most = if net.is_ipv4() { 32 } else { 128 };
        (bits <= most).then_some(Self { net, bits })
    }

    pub fn contains(&self, address: IpAddr) -> bool {
        let address = match address {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(address, IpAddr::V4),
            v4 => v4,
        };
        match (self.net, address) {
            (IpAddr::V4(net), IpAddr::V4(address)) => same_prefix(
                u32::from(net).into(),
                u32::from(address).into(),
                self.bits,
                32,
            ),
            (IpAddr::V6(net), IpAddr::V6(address)) => {
                same_prefix(u128::from(net), u128::from(address), self.bits, 128)
            }
            _ => false,
        }
    }
}

fn same_prefix(net: u128, address: u128, bits: u8, width: u32) -> bool {
    if bits == 0 {
        return true;
    }
    let shift = width - u32::from(bits);
    (net >> shift) == (address >> shift)
}

/// The ranges as last fetched; `None` until the first fetch.
#[derive(Debug, Default)]
pub struct Ranges(RwLock<Option<Vec<Cidr>>>);

impl Ranges {
    pub fn replace(&self, ranges: Vec<Cidr>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = Some(ranges);
    }

    /// Whether the ranges were fetched yet.
    pub fn known(&self) -> bool {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Whether `sender` (`address:port`, as remote control gives it) is
    /// GitHub's. An unknown sender or unknown ranges are not.
    pub fn is_github(&self, sender: Option<&str>) -> bool {
        let Some(address) = sender.and_then(|text| text.parse::<SocketAddr>().ok()) else {
            return false;
        };
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|ranges| ranges.iter().any(|cidr| cidr.contains(address.ip())))
    }
}

pub type Shared = Arc<Ranges>;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn blocks_hold_the_addresses_under_their_prefix() {
        let v4 = Cidr::parse("192.30.252.0/22").unwrap();
        assert!(v4.contains("192.30.255.7".parse().unwrap()));
        assert!(!v4.contains("192.30.248.1".parse().unwrap()));
        assert!(v4.contains("::ffff:192.30.253.1".parse().unwrap()));
        let v6 = Cidr::parse("2a0a:a440::/29").unwrap();
        assert!(v6.contains("2a0a:a447::1".parse().unwrap()));
        assert!(!v6.contains("2a0a:a448::1".parse().unwrap()));
        assert!(!v6.contains("192.30.252.1".parse().unwrap()));
        assert!(Cidr::parse("10.0.0.0/33").is_none());
        assert!(Cidr::parse("nonsense").is_none());
    }

    #[test]
    fn a_sender_is_githubs_only_once_the_ranges_are_known() {
        let ranges = Ranges::default();
        assert!(!ranges.is_github(Some("192.30.252.1:443")));
        ranges.replace(vec![Cidr::parse("192.30.252.0/22").unwrap()]);
        assert!(ranges.is_github(Some("192.30.252.1:443")));
        assert!(!ranges.is_github(Some("10.0.0.1:443")));
        assert!(!ranges.is_github(None));
        assert!(!ranges.is_github(Some("not an address")));
    }
}
