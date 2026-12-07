//! RTnetlink wire-format decoding and `RTM_GETROUTE` route-table dumping for
//! the Linux network monitor.

use super::is_usable_ip;
use nix::{
    errno::Errno,
    sys::{
        socket::{
            AddressFamily, MsgFlags, NetlinkAddr, SockFlag, SockProtocol, SockType, bind, recv,
            send, setsockopt, socket, sockopt,
        },
        time::{TimeVal, TimeValLike},
    },
};
use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    os::fd::{AsRawFd, OwnedFd},
};

/// Upper bound on `recv` calls when reading a single `RTM_GETROUTE` dump.
const MAX_ROUTE_DUMP_RECVS: usize = 256;
/// Separate cap for default (`/0`, `/1`) routes so large routing tables never
/// evict default routes from the snapshot.
const MAX_DEFAULT_ROUTES: usize = 128;
/// Cap for non-default unicast routes retained per snapshot.
const MAX_SUBNET_ROUTES: usize = 512;
/// Maximum attempts if the kernel marks a route dump `NLM_F_DUMP_INTR`.
const MAX_ROUTE_DUMP_ATTEMPTS: usize = 2;

/// RTnetlink multicast group bitmasks (`<linux/rtnetlink.h>`).
const RTMGRP_LINK: u32 = 1;
const RTMGRP_IPV4_IFADDR: u32 = 0x10;
const RTMGRP_IPV4_ROUTE: u32 = 0x40;
const RTMGRP_IPV6_IFADDR: u32 = 0x100;
const RTMGRP_IPV6_ROUTE: u32 = 0x400;
pub(super) const NETLINK_GROUPS: u32 =
    RTMGRP_LINK | RTMGRP_IPV4_IFADDR | RTMGRP_IPV6_IFADDR | RTMGRP_IPV4_ROUTE | RTMGRP_IPV6_ROUTE;

/// Netlink and rtnetlink ABI constants (`<linux/netlink.h>`, `<linux/rtnetlink.h>`, `<linux/if.h>`).
pub(super) const NLMSG_HDRLEN: usize = 16;
pub(super) const NLMSG_ERROR: u16 = 2;
pub(super) const NLMSG_DONE: u16 = 3;
const NLM_F_REQUEST: u16 = 0x01;
pub(super) const NLM_F_DUMP_INTR: u16 = 0x10;
const NLM_F_DUMP: u16 = 0x300;

pub(super) const RTM_NEWLINK: u16 = 16;
const RTM_DELLINK: u16 = 17;
pub(super) const RTM_NEWADDR: u16 = 20;
const RTM_DELADDR: u16 = 21;
pub(super) const RTM_NEWROUTE: u16 = 24;
pub(super) const RTM_DELROUTE: u16 = 25;
const RTM_GETROUTE: u16 = 26;

const AF_UNSPEC: u8 = 0;
pub(super) const AF_INET: u8 = 2;
pub(super) const AF_INET6: u8 = 10;

pub(super) const IFINFOMSG_LEN: usize = 16;
pub(super) const IFADDRMSG_LEN: usize = 8;
pub(super) const RTMSG_LEN: usize = 12;
pub(super) const RTATTR_HDRLEN: usize = 4;
pub(super) const RTNEXTHOP_LEN: usize = 8;

pub(super) const IFF_LOOPBACK: u32 = 1 << 3;
pub(super) const RT_TABLE_LOCAL: u8 = 255;
pub(super) const RT_SCOPE_HOST: u8 = 254;
const RT_SCOPE_NOWHERE: u8 = 255;
pub(super) const RTN_UNICAST: u8 = 1;
pub(super) const RTM_F_CLONED: u32 = 0x200;
const RTNH_F_DEAD: u32 = 1;
pub(super) const RTNH_F_LINKDOWN: u32 = 16;
const RTNH_UNUSABLE_FLAGS: u32 = RTNH_F_DEAD | RTNH_F_LINKDOWN;

pub(super) const RTA_DST: u16 = 1;
pub(super) const RTA_OIF: u16 = 4;
pub(super) const RTA_GATEWAY: u16 = 5;
pub(super) const RTA_PRIORITY: u16 = 6;
pub(super) const RTA_MULTIPATH: u16 = 9;
pub(super) const RTA_TABLE: u16 = 15;
const RTA_TYPE_MASK: u16 = 0x3fff;

/// What a received netlink datagram means for network state.
/// Ordered from weakest to strongest so multi-message datagrams keep the most
/// informative signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum NetlinkSignal {
    /// Loopback-only, local-table, multicast, or unrelated message.
    Ignore,
    /// Non-loopback link or address change; compare interface snapshots.
    InterfaceOrAddress,
    /// Non-loopback unicast route change; even if interface addresses stayed
    /// identical, a route switch while online counts as a path change.
    Route,
}

/// An active non-loopback unicast route (default, split-default `/1`, or subnet).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct UsableRoute {
    pub(super) family: u8,
    pub(super) dst_len: u8,
    pub(super) dst: Option<IpAddr>,
    pub(super) table: u32,
    pub(super) oif: u32,
    pub(super) gateway: Option<IpAddr>,
    pub(super) priority: u32,
}

impl UsableRoute {
    pub(super) fn is_default(&self) -> bool {
        self.dst_len <= 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RouteDumpStep {
    Continue { dump_intr: bool },
    Done { dump_intr: bool },
    Error(Errno),
}

/// Bounded accumulator that keeps separate room for default (`/0`, `/1`) and
/// subnet routes so large tables cannot crowd out default routes.
#[derive(Debug, Default)]
pub(super) struct RouteBatch {
    defaults: Vec<UsableRoute>,
    subnets: Vec<UsableRoute>,
}

impl RouteBatch {
    fn push(&mut self, route: UsableRoute) {
        if route.is_default() {
            if self.defaults.len() < MAX_DEFAULT_ROUTES {
                self.defaults.push(route);
            }
        } else if self.subnets.len() < MAX_SUBNET_ROUTES {
            self.subnets.push(route);
        }
    }

    pub(super) fn into_vec(mut self) -> Vec<UsableRoute> {
        self.defaults.extend(self.subnets);
        self.defaults
    }
}

pub(super) fn open_netlink_socket(groups: u32) -> nix::Result<OwnedFd> {
    let fd = socket(
        AddressFamily::Netlink,
        SockType::Raw,
        SockFlag::SOCK_CLOEXEC,
        Some(SockProtocol::NetlinkRoute),
    )?;
    // Port ID 0 asks the kernel to assign a unique netlink port ID.
    let addr = NetlinkAddr::new(0, groups);
    bind(fd.as_raw_fd(), &addr)?;
    Ok(fd)
}

/// Dumps active non-loopback unicast routes via `RTM_GETROUTE` on a dedicated
/// non-multicast netlink socket.
pub(super) fn dump_usable_routes(
    buf: &mut [u8],
    loopback_indices: &BTreeSet<u32>,
) -> nix::Result<Vec<UsableRoute>> {
    let fd = open_netlink_socket(0)?;
    setsockopt(&fd, sockopt::ReceiveTimeout, &TimeVal::seconds(1))?;

    for attempt in 0..MAX_ROUTE_DUMP_ATTEMPTS {
        let req = build_getroute_request((attempt + 1) as u32);
        send(fd.as_raw_fd(), &req, MsgFlags::empty())?;

        let mut routes = RouteBatch::default();
        let mut interrupted = false;
        let mut done = false;

        for _ in 0..MAX_ROUTE_DUMP_RECVS {
            let read = match recv(fd.as_raw_fd(), buf, MsgFlags::empty()) {
                Ok(0) => return Err(Errno::ECONNRESET),
                Ok(read) => read,
                Err(Errno::EINTR) => continue,
                Err(error) => return Err(error),
            };
            match parse_route_dump_packet(&buf[..read], loopback_indices, &mut routes) {
                RouteDumpStep::Continue { dump_intr } => {
                    interrupted |= dump_intr;
                }
                RouteDumpStep::Done { dump_intr } => {
                    interrupted |= dump_intr;
                    done = true;
                    break;
                }
                RouteDumpStep::Error(errno) => return Err(errno),
            }
        }

        if !done {
            return Err(Errno::EMSGSIZE);
        }
        if !interrupted {
            return Ok(routes.into_vec());
        }
    }

    Err(Errno::EAGAIN)
}

fn build_getroute_request(seq: u32) -> [u8; NLMSG_HDRLEN + RTMSG_LEN] {
    let mut req = [0u8; NLMSG_HDRLEN + RTMSG_LEN];
    req[0..4].copy_from_slice(&((NLMSG_HDRLEN + RTMSG_LEN) as u32).to_ne_bytes());
    req[4..6].copy_from_slice(&RTM_GETROUTE.to_ne_bytes());
    req[6..8].copy_from_slice(&(NLM_F_REQUEST | NLM_F_DUMP).to_ne_bytes());
    req[8..12].copy_from_slice(&seq.to_ne_bytes());
    req[NLMSG_HDRLEN] = AF_UNSPEC;
    req
}

/// Parses one received datagram from an `RTM_GETROUTE` dump, appending any
/// usable non-loopback unicast routes into `routes`.
pub(super) fn parse_route_dump_packet(
    buf: &[u8],
    loopback_indices: &BTreeSet<u32>,
    routes: &mut RouteBatch,
) -> RouteDumpStep {
    let mut offset = 0usize;
    let mut dump_intr = false;

    while let Some(header_end) = offset.checked_add(NLMSG_HDRLEN) {
        let Some(header) = buf.get(offset..header_end) else {
            break;
        };
        let Some(nlmsg_len) = read_u32_ne(header, 0).map(|len| len as usize) else {
            break;
        };
        let Some(nlmsg_type) = read_u16_ne(header, 4) else {
            break;
        };
        let Some(nlmsg_flags) = read_u16_ne(header, 6) else {
            break;
        };
        if (nlmsg_flags & NLM_F_DUMP_INTR) != 0 {
            dump_intr = true;
        }
        if nlmsg_len < NLMSG_HDRLEN {
            break;
        }
        let Some(msg_end) = offset.checked_add(nlmsg_len) else {
            break;
        };
        if msg_end > buf.len() {
            break;
        }
        let payload = &buf[header_end..msg_end];

        match nlmsg_type {
            NLMSG_DONE => return RouteDumpStep::Done { dump_intr },
            NLMSG_ERROR => {
                let code = read_i32_ne(payload, 0).unwrap_or(-1);
                if code == 0 {
                    return RouteDumpStep::Done { dump_intr };
                }
                return RouteDumpStep::Error(Errno::from_raw(code.saturating_neg()));
            }
            RTM_NEWROUTE => {
                extract_usable_routes(payload, loopback_indices, routes);
            }
            _ => {}
        }

        let Some(step) = align4(nlmsg_len) else {
            break;
        };
        let Some(next) = offset.checked_add(step) else {
            break;
        };
        offset = next;
    }

    RouteDumpStep::Continue { dump_intr }
}

/// Classifies all packed `nlmsghdr` frames in a received netlink datagram.
pub(super) fn classify_netlink_packet(
    buf: &[u8],
    loopback_indices: &BTreeSet<u32>,
) -> NetlinkSignal {
    let mut offset = 0usize;
    let mut strongest = NetlinkSignal::Ignore;

    while let Some(header_end) = offset.checked_add(NLMSG_HDRLEN) {
        let Some(header) = buf.get(offset..header_end) else {
            break;
        };
        let Some(nlmsg_len) = read_u32_ne(header, 0).map(|len| len as usize) else {
            break;
        };
        let Some(nlmsg_type) = read_u16_ne(header, 4) else {
            break;
        };
        if nlmsg_len < NLMSG_HDRLEN {
            break;
        }
        let Some(msg_end) = offset.checked_add(nlmsg_len) else {
            break;
        };
        let payload_end = msg_end.min(buf.len());
        let payload = &buf[header_end..payload_end];

        let signal = classify_netlink_message(nlmsg_type, payload, loopback_indices);
        strongest = strongest.max(signal);

        if msg_end > buf.len() {
            break;
        }
        let Some(step) = align4(nlmsg_len) else {
            break;
        };
        let Some(next) = offset.checked_add(step) else {
            break;
        };
        offset = next;
    }

    strongest
}

fn classify_netlink_message(
    nlmsg_type: u16,
    payload: &[u8],
    loopback_indices: &BTreeSet<u32>,
) -> NetlinkSignal {
    match nlmsg_type {
        RTM_NEWLINK | RTM_DELLINK => classify_link_message(payload, loopback_indices),
        RTM_NEWADDR | RTM_DELADDR => classify_addr_message(payload, loopback_indices),
        RTM_NEWROUTE | RTM_DELROUTE => classify_route_message(payload, loopback_indices),
        _ => NetlinkSignal::Ignore,
    }
}

fn classify_link_message(payload: &[u8], loopback_indices: &BTreeSet<u32>) -> NetlinkSignal {
    if payload.len() < IFINFOMSG_LEN {
        return NetlinkSignal::Ignore;
    }
    let Some(ifi_index) = read_u32_ne(payload, 4) else {
        return NetlinkSignal::Ignore;
    };
    let Some(ifi_flags) = read_u32_ne(payload, 8) else {
        return NetlinkSignal::Ignore;
    };
    if (ifi_flags & IFF_LOOPBACK) != 0 || loopback_indices.contains(&ifi_index) {
        return NetlinkSignal::Ignore;
    }
    NetlinkSignal::InterfaceOrAddress
}

fn classify_addr_message(payload: &[u8], loopback_indices: &BTreeSet<u32>) -> NetlinkSignal {
    if payload.len() < IFADDRMSG_LEN {
        return NetlinkSignal::Ignore;
    }
    let Some(&ifa_scope) = payload.get(3) else {
        return NetlinkSignal::Ignore;
    };
    let Some(ifa_index) = read_u32_ne(payload, 4) else {
        return NetlinkSignal::Ignore;
    };
    if ifa_scope == RT_SCOPE_HOST || loopback_indices.contains(&ifa_index) {
        return NetlinkSignal::Ignore;
    }
    NetlinkSignal::InterfaceOrAddress
}

fn classify_route_message(payload: &[u8], loopback_indices: &BTreeSet<u32>) -> NetlinkSignal {
    if payload.len() < RTMSG_LEN {
        return NetlinkSignal::Ignore;
    }
    let rtm_table = payload[4];
    let rtm_scope = payload[6];
    let rtm_type = payload[7];
    let Some(rtm_flags) = read_u32_ne(payload, 8) else {
        return NetlinkSignal::Ignore;
    };
    if rtm_table == RT_TABLE_LOCAL
        || rtm_type != RTN_UNICAST
        || rtm_scope == RT_SCOPE_HOST
        || rtm_scope == RT_SCOPE_NOWHERE
        || (rtm_flags & RTM_F_CLONED) != 0
    {
        return NetlinkSignal::Ignore;
    }

    let mut ignored = false;
    for_each_rtattr(&payload[RTMSG_LEN..], |rta_type, attr_data| {
        if rta_type == RTA_TABLE
            && let Some(table) = read_u32_ne(attr_data, 0)
            && table == u32::from(RT_TABLE_LOCAL)
        {
            ignored = true;
        }
        if rta_type == RTA_OIF
            && let Some(oif) = read_u32_ne(attr_data, 0)
            && loopback_indices.contains(&oif)
        {
            ignored = true;
        }
    });

    if ignored {
        return NetlinkSignal::Ignore;
    }
    NetlinkSignal::Route
}

fn extract_usable_routes(payload: &[u8], loopback_indices: &BTreeSet<u32>, out: &mut RouteBatch) {
    if payload.len() < RTMSG_LEN {
        return;
    }
    let family = payload[0];
    if family != AF_INET && family != AF_INET6 {
        return;
    }
    let dst_len = payload[1];
    let rtm_table = payload[4];
    let rtm_scope = payload[6];
    let rtm_type = payload[7];
    let Some(rtm_flags) = read_u32_ne(payload, 8) else {
        return;
    };
    if rtm_table == RT_TABLE_LOCAL
        || rtm_type != RTN_UNICAST
        || rtm_scope == RT_SCOPE_HOST
        || rtm_scope == RT_SCOPE_NOWHERE
        || (rtm_flags & (RTM_F_CLONED | RTNH_UNUSABLE_FLAGS)) != 0
    {
        return;
    }

    let mut table = u32::from(rtm_table);
    let mut dst = None;
    let mut oif = None;
    let mut gateway = None;
    let mut priority = 0u32;
    let mut multipath = Vec::new();

    for_each_rtattr(
        &payload[RTMSG_LEN..],
        |rta_type, attr_data| match rta_type {
            RTA_TABLE => {
                if let Some(value) = read_u32_ne(attr_data, 0) {
                    table = value;
                }
            }
            RTA_DST => {
                dst = read_ip_addr(family, attr_data);
            }
            RTA_OIF => {
                oif = read_u32_ne(attr_data, 0);
            }
            RTA_GATEWAY => {
                gateway = read_ip_addr(family, attr_data);
            }
            RTA_PRIORITY => {
                if let Some(value) = read_u32_ne(attr_data, 0) {
                    priority = value;
                }
            }
            RTA_MULTIPATH => {
                parse_multipath_nexthops(family, attr_data, loopback_indices, &mut multipath);
            }
            _ => {}
        },
    );

    if table == u32::from(RT_TABLE_LOCAL) {
        return;
    }
    // Non-default routes must target a usable non-loopback, non-link-local prefix.
    if dst_len > 1 && !dst.is_some_and(is_usable_ip) {
        return;
    }

    if !multipath.is_empty() {
        for (nh_oif, nh_gateway) in multipath {
            out.push(UsableRoute {
                family,
                dst_len,
                dst,
                table,
                oif: nh_oif,
                gateway: nh_gateway,
                priority,
            });
        }
        return;
    }

    let Some(oif) = oif else {
        return;
    };
    if oif == 0 || loopback_indices.contains(&oif) {
        return;
    }
    out.push(UsableRoute {
        family,
        dst_len,
        dst,
        table,
        oif,
        gateway,
        priority,
    });
}

fn parse_multipath_nexthops(
    family: u8,
    bytes: &[u8],
    loopback_indices: &BTreeSet<u32>,
    out: &mut Vec<(u32, Option<IpAddr>)>,
) {
    let mut offset = 0usize;
    while let Some(hdr_end) = offset.checked_add(RTNEXTHOP_LEN) {
        let Some(hdr) = bytes.get(offset..hdr_end) else {
            break;
        };
        let Some(rtnh_len) = read_u16_ne(hdr, 0).map(usize::from) else {
            break;
        };
        let rtnh_flags = u32::from(hdr[2]);
        let Some(ifindex) = read_i32_ne(hdr, 4) else {
            break;
        };
        if rtnh_len < RTNEXTHOP_LEN {
            break;
        }
        let Some(nh_end) = offset.checked_add(rtnh_len) else {
            break;
        };
        let Some(nested_attrs) = bytes.get(hdr_end..nh_end) else {
            break;
        };
        if (rtnh_flags & RTNH_UNUSABLE_FLAGS) == 0 && ifindex > 0 {
            let oif = ifindex as u32;
            if !loopback_indices.contains(&oif) {
                let mut gateway = None;
                for_each_rtattr(nested_attrs, |rta_type, attr_data| {
                    if rta_type == RTA_GATEWAY {
                        gateway = read_ip_addr(family, attr_data);
                    }
                });
                out.push((oif, gateway));
            }
        }
        let Some(step) = align4(rtnh_len) else {
            break;
        };
        let Some(next) = offset.checked_add(step) else {
            break;
        };
        offset = next;
    }
}

fn for_each_rtattr(attrs: &[u8], mut f: impl FnMut(u16, &[u8])) {
    let mut offset = 0usize;
    while let Some(hdr_end) = offset.checked_add(RTATTR_HDRLEN) {
        let Some(attr_hdr) = attrs.get(offset..hdr_end) else {
            break;
        };
        let Some(rta_len) = read_u16_ne(attr_hdr, 0).map(usize::from) else {
            break;
        };
        let Some(rta_type) = read_u16_ne(attr_hdr, 2).map(|kind| kind & RTA_TYPE_MASK) else {
            break;
        };
        if rta_len < RTATTR_HDRLEN {
            break;
        }
        let Some(attr_end) = offset.checked_add(rta_len) else {
            break;
        };
        let Some(attr_data) = attrs.get(hdr_end..attr_end) else {
            break;
        };
        f(rta_type, attr_data);
        let Some(step) = align4(rta_len) else {
            break;
        };
        let Some(next) = offset.checked_add(step) else {
            break;
        };
        offset = next;
    }
}

fn read_ip_addr(family: u8, bytes: &[u8]) -> Option<IpAddr> {
    match family {
        AF_INET => {
            let octets: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
            Some(IpAddr::V4(Ipv4Addr::from(octets)))
        }
        AF_INET6 => {
            let octets: [u8; 16] = bytes.get(..16)?.try_into().ok()?;
            Some(IpAddr::V6(Ipv6Addr::from(octets)))
        }
        _ => None,
    }
}

fn read_u16_ne(bytes: &[u8], offset: usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    let slice = bytes.get(offset..end)?;
    Some(u16::from_ne_bytes([slice[0], slice[1]]))
}

fn read_u32_ne(bytes: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let slice = bytes.get(offset..end)?;
    Some(u32::from_ne_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_i32_ne(bytes: &[u8], offset: usize) -> Option<i32> {
    read_u32_ne(bytes, offset).map(|value| value as i32)
}

pub(super) fn align4(len: usize) -> Option<usize> {
    Some(len.checked_add(3)? & !3)
}
