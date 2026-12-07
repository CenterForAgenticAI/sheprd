//! The Linux network path monitor: watches `AF_NETLINK` `NETLINK_ROUTE`
//! notifications for link, address, and route changes on a single background
//! thread, counting each transition from no usable non-loopback path to a
//! usable one (`restored`) apart from changes while already online (`changed`).
//!
//! Usability requires both an operationally up non-loopback interface with a
//! usable IP address and an active default (or split-default `/1`) route on such
//! an interface, queried via `RTM_GETROUTE`. That way a default route outage
//! while an interface or local bridge (`docker0`) keeps its IP transitions
//! offline and increments `restored` when connectivity returns.

use super::NetworkChanges;
use if_addrs::Interface;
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
    sync::{
        Once,
        atomic::{AtomicU64, Ordering},
    },
    thread,
};

/// Bounded buffer for reading rtnetlink multicast datagrams and route dumps.
const NETLINK_BUF_LEN: usize = 16 * 1024;
/// Upper bound on `recv` calls when reading a single `RTM_GETROUTE` dump.
const MAX_ROUTE_DUMP_RECVS: usize = 256;
/// Upper bound on default/split-default routes retained per snapshot.
const MAX_DEFAULT_ROUTES: usize = 128;
/// Maximum attempts if the kernel marks a route dump `NLM_F_DUMP_INTR`.
const MAX_ROUTE_DUMP_ATTEMPTS: usize = 2;

/// RTnetlink multicast group bitmasks (`<linux/rtnetlink.h>`).
const RTMGRP_LINK: u32 = 1;
const RTMGRP_IPV4_IFADDR: u32 = 0x10;
const RTMGRP_IPV4_ROUTE: u32 = 0x40;
const RTMGRP_IPV6_IFADDR: u32 = 0x100;
const RTMGRP_IPV6_ROUTE: u32 = 0x400;
const NETLINK_GROUPS: u32 =
    RTMGRP_LINK | RTMGRP_IPV4_IFADDR | RTMGRP_IPV6_IFADDR | RTMGRP_IPV4_ROUTE | RTMGRP_IPV6_ROUTE;

/// Netlink and rtnetlink ABI constants (`<linux/netlink.h>`, `<linux/rtnetlink.h>`, `<linux/if.h>`).
const NLMSG_HDRLEN: usize = 16;
const NLMSG_ERROR: u16 = 2;
const NLMSG_DONE: u16 = 3;
const NLM_F_REQUEST: u16 = 0x01;
const NLM_F_DUMP_INTR: u16 = 0x10;
const NLM_F_DUMP: u16 = 0x300;

const RTM_NEWLINK: u16 = 16;
const RTM_DELLINK: u16 = 17;
const RTM_NEWADDR: u16 = 20;
const RTM_DELADDR: u16 = 21;
const RTM_NEWROUTE: u16 = 24;
const RTM_DELROUTE: u16 = 25;
const RTM_GETROUTE: u16 = 26;

const AF_UNSPEC: u8 = 0;
const AF_INET: u8 = 2;
const AF_INET6: u8 = 10;

const IFINFOMSG_LEN: usize = 16;
const IFADDRMSG_LEN: usize = 8;
const RTMSG_LEN: usize = 12;
const RTATTR_HDRLEN: usize = 4;
const RTNEXTHOP_LEN: usize = 8;

const IFF_LOOPBACK: u32 = 1 << 3;
const RT_TABLE_LOCAL: u8 = 255;
const RT_SCOPE_HOST: u8 = 254;
const RT_SCOPE_NOWHERE: u8 = 255;
const RTN_UNICAST: u8 = 1;
const RTM_F_CLONED: u32 = 0x200;
const RTNH_F_DEAD: u32 = 1;
const RTNH_F_LINKDOWN: u32 = 16;
const RTNH_UNUSABLE_FLAGS: u32 = RTNH_F_DEAD | RTNH_F_LINKDOWN;

const RTA_DST: u16 = 1;
const RTA_OIF: u16 = 4;
const RTA_GATEWAY: u16 = 5;
const RTA_PRIORITY: u16 = 6;
const RTA_MULTIPATH: u16 = 9;
const RTA_TABLE: u16 = 15;
const RTA_TYPE_MASK: u16 = 0x3fff;

static START: Once = Once::new();
static RESTORED: AtomicU64 = AtomicU64::new(0);
static CHANGED: AtomicU64 = AtomicU64::new(0);

/// Starts the monitor once for the life of the process. Until it is started,
/// no change is ever counted.
pub(super) fn watch() {
    START.call_once(start);
}

/// The changes counted since the monitor started.
pub(super) fn changes() -> NetworkChanges {
    NetworkChanges {
        restored: RESTORED.load(Ordering::Acquire),
        changed: CHANGED.load(Ordering::Acquire),
    }
}

fn start() {
    if let Err(error) = thread::Builder::new()
        .name("sheprd-network-monitor".into())
        .spawn(run_monitor)
    {
        tracing::warn!(
            category = "network",
            %error,
            "could not start Linux network monitor thread"
        );
    }
}

fn open_netlink_socket(groups: u32) -> nix::Result<OwnedFd> {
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

fn run_monitor() {
    let fd = match open_netlink_socket(NETLINK_GROUPS) {
        Ok(fd) => fd,
        Err(error) => {
            tracing::warn!(
                category = "network",
                %error,
                "could not watch Linux network changes"
            );
            return;
        }
    };

    let mut tracker = NetworkTracker::new();
    let mut dump_buf = vec![0u8; NETLINK_BUF_LEN];
    if let Some(initial) = take_snapshot(&mut dump_buf, false) {
        let _ = tracker.observe(initial, false);
    }

    let mut buf = vec![0u8; NETLINK_BUF_LEN];
    loop {
        match recv(fd.as_raw_fd(), &mut buf, MsgFlags::empty()) {
            Ok(0) => {
                tracing::debug!(category = "network", "netlink socket closed");
                break;
            }
            Ok(read) => {
                let signal = classify_netlink_packet(&buf[..read], tracker.loopback_indices());
                if signal == NetlinkSignal::Ignore {
                    continue;
                }
                refresh(&mut tracker, &mut dump_buf, signal == NetlinkSignal::Route);
            }
            Err(Errno::EINTR) => continue,
            Err(Errno::ENOBUFS) => {
                tracing::debug!(
                    category = "network",
                    "netlink receive buffer overflowed; refreshing network state"
                );
                refresh(&mut tracker, &mut dump_buf, true);
            }
            Err(error) => {
                tracing::warn!(
                    category = "network",
                    %error,
                    "stopping Linux network monitor after netlink receive error"
                );
                break;
            }
        }
    }
}

fn take_snapshot(dump_buf: &mut [u8], require_routes: bool) -> Option<NetworkSnapshot> {
    let interfaces = match if_addrs::get_if_addrs() {
        Ok(interfaces) => interfaces,
        Err(error) => {
            tracing::debug!(
                category = "network",
                %error,
                "could not read network interfaces"
            );
            return None;
        }
    };
    let loopback_indices = collect_loopback_indices(&interfaces);
    let routes = match dump_default_routes(dump_buf, &loopback_indices) {
        Ok(routes) => Some(routes),
        Err(error) => {
            tracing::debug!(
                category = "network",
                %error,
                "could not read routing table"
            );
            if require_routes {
                return None;
            }
            None
        }
    };
    Some(NetworkSnapshot::from_interfaces_and_routes(
        &interfaces,
        routes.as_deref(),
    ))
}

fn refresh(tracker: &mut NetworkTracker, dump_buf: &mut [u8], route_changed: bool) {
    let Some(snapshot) = take_snapshot(dump_buf, tracker.tracks_routes()) else {
        return;
    };
    let Some(change) = tracker.observe(snapshot, route_changed) else {
        return;
    };
    match change {
        ChangeKind::Restored => {
            RESTORED.fetch_add(1, Ordering::AcqRel);
            tracing::debug!(
                category = "network",
                restored = true,
                "network path changed"
            );
        }
        ChangeKind::Changed => {
            CHANGED.fetch_add(1, Ordering::AcqRel);
            tracing::debug!(
                category = "network",
                restored = false,
                "network path changed"
            );
        }
    }
}

/// Dumps active non-loopback default and split-default (`/1`) routes via
/// `RTM_GETROUTE` on a dedicated non-multicast netlink socket.
fn dump_default_routes(
    buf: &mut [u8],
    loopback_indices: &BTreeSet<u32>,
) -> nix::Result<Vec<DefaultRoute>> {
    let fd = open_netlink_socket(0)?;
    setsockopt(&fd, sockopt::ReceiveTimeout, &TimeVal::seconds(1))?;

    for attempt in 0..MAX_ROUTE_DUMP_ATTEMPTS {
        let req = build_getroute_request((attempt + 1) as u32);
        send(fd.as_raw_fd(), &req, MsgFlags::empty())?;

        let mut routes = Vec::new();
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
        if !interrupted || attempt + 1 == MAX_ROUTE_DUMP_ATTEMPTS {
            return Ok(routes);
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RouteDumpStep {
    Continue { dump_intr: bool },
    Done { dump_intr: bool },
    Error(Errno),
}

/// Parses one received datagram from an `RTM_GETROUTE` dump, appending any
/// usable default or split-default (`/1`) routes into `routes`.
pub(super) fn parse_route_dump_packet(
    buf: &[u8],
    loopback_indices: &BTreeSet<u32>,
    routes: &mut Vec<DefaultRoute>,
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
            RTM_NEWROUTE if routes.len() < MAX_DEFAULT_ROUTES => {
                extract_default_routes(payload, loopback_indices, routes);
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

/// Which counter an observed network transition increments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChangeKind {
    Restored,
    Changed,
}

/// A usable, non-loopback address bound to an operationally up interface.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct UsableAddress {
    pub(super) interface: String,
    pub(super) ip: IpAddr,
}

/// An active non-loopback unicast default (or `/1` split-default) route.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct DefaultRoute {
    pub(super) family: u8,
    pub(super) dst_len: u8,
    pub(super) dst: Option<IpAddr>,
    pub(super) table: u32,
    pub(super) oif: u32,
    pub(super) gateway: Option<IpAddr>,
    pub(super) priority: u32,
}

/// Usable non-loopback interface and default-route state, plus known loopback
/// interface indices used to filter loopback-only netlink messages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct NetworkSnapshot {
    pub(super) addresses: BTreeSet<UsableAddress>,
    /// Active default/split-default routes bound to usable interfaces, or
    /// `None` when routing table inspection is unavailable.
    pub(super) default_routes: Option<BTreeSet<DefaultRoute>>,
    pub(super) loopback_indices: BTreeSet<u32>,
}

impl NetworkSnapshot {
    pub(super) fn from_interfaces_and_routes(
        interfaces: &[Interface],
        routes: Option<&[DefaultRoute]>,
    ) -> Self {
        let mut addresses = BTreeSet::new();
        let mut loopback_indices = BTreeSet::new();
        let mut usable_v4_indices = BTreeSet::new();
        let mut usable_v6_indices = BTreeSet::new();

        for iface in interfaces {
            let is_loopback = iface.is_loopback() || iface.name == "lo";
            if is_loopback {
                if let Some(index) = iface.index {
                    loopback_indices.insert(index);
                }
                continue;
            }
            if !iface.is_oper_up() {
                continue;
            }
            let ip = iface.ip();
            if !is_usable_ip(ip) {
                continue;
            }
            if let Some(index) = iface.index {
                match ip {
                    IpAddr::V4(_) => {
                        usable_v4_indices.insert(index);
                    }
                    IpAddr::V6(_) => {
                        usable_v6_indices.insert(index);
                    }
                }
            }
            addresses.insert(UsableAddress {
                interface: iface.name.clone(),
                ip,
            });
        }

        let default_routes = routes.map(|routes| {
            routes
                .iter()
                .filter(|route| {
                    !loopback_indices.contains(&route.oif)
                        && match route.family {
                            AF_INET => usable_v4_indices.contains(&route.oif),
                            AF_INET6 => usable_v6_indices.contains(&route.oif),
                            _ => false,
                        }
                })
                .cloned()
                .collect()
        });

        Self {
            addresses,
            default_routes,
            loopback_indices,
        }
    }

    pub(super) fn is_usable(&self) -> bool {
        if self.addresses.is_empty() {
            return false;
        }
        self.default_routes
            .as_ref()
            .is_none_or(|routes| !routes.is_empty())
    }
}

fn collect_loopback_indices(interfaces: &[Interface]) -> BTreeSet<u32> {
    interfaces
        .iter()
        .filter(|iface| iface.is_loopback() || iface.name == "lo")
        .filter_map(|iface| iface.index)
        .collect()
}

/// Tracks online/offline transitions and usable interface/route changes.
#[derive(Debug, Default)]
pub(super) struct NetworkTracker {
    state: Option<NetworkSnapshot>,
}

impl NetworkTracker {
    pub(super) fn new() -> Self {
        Self { state: None }
    }

    pub(super) fn loopback_indices(&self) -> &BTreeSet<u32> {
        static EMPTY: BTreeSet<u32> = BTreeSet::new();
        self.state
            .as_ref()
            .map_or(&EMPTY, |snapshot| &snapshot.loopback_indices)
    }

    pub(super) fn tracks_routes(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|snapshot| snapshot.default_routes.is_some())
    }

    /// Applies a new snapshot and returns whether `restored` or `changed`
    /// should increment. The first observation only establishes the baseline.
    pub(super) fn observe(
        &mut self,
        snapshot: NetworkSnapshot,
        route_changed: bool,
    ) -> Option<ChangeKind> {
        let previous = self.state.replace(snapshot)?;
        let current = self.state.as_ref()?;
        let was_usable = previous.is_usable();
        let is_usable = current.is_usable();
        let path_changed = previous.addresses != current.addresses
            || previous.default_routes != current.default_routes;
        match (was_usable, is_usable) {
            (false, true) => Some(ChangeKind::Restored),
            (true, true) if path_changed || route_changed => Some(ChangeKind::Changed),
            _ => None,
        }
    }
}

pub(super) fn is_usable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            !v4.is_loopback()
                && !v4.is_link_local()
                && !v4.is_unspecified()
                && !v4.is_broadcast()
                && !v4.is_multicast()
        }
        IpAddr::V6(v6) => {
            !v6.is_loopback()
                && !v6.is_unicast_link_local()
                && !v6.is_unspecified()
                && !v6.is_multicast()
        }
    }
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

fn extract_default_routes(
    payload: &[u8],
    loopback_indices: &BTreeSet<u32>,
    out: &mut Vec<DefaultRoute>,
) {
    if payload.len() < RTMSG_LEN {
        return;
    }
    let family = payload[0];
    if family != AF_INET && family != AF_INET6 {
        return;
    }
    let dst_len = payload[1];
    // Default (`0.0.0.0/0`, `::/0`) and VPN split-default (`/1`) routes.
    if dst_len > 1 {
        return;
    }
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

    if !multipath.is_empty() {
        for (nh_oif, nh_gateway) in multipath {
            if out.len() >= MAX_DEFAULT_ROUTES {
                break;
            }
            out.push(DefaultRoute {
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
    if oif == 0 || loopback_indices.contains(&oif) || out.len() >= MAX_DEFAULT_ROUTES {
        return;
    }
    out.push(DefaultRoute {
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

fn align4(len: usize) -> Option<usize> {
    Some(len.checked_add(3)? & !3)
}

#[cfg(test)]
mod tests;
