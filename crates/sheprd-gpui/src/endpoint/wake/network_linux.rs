//! The Linux network path monitor: watches `AF_NETLINK` `NETLINK_ROUTE`
//! notifications for link, address, and route changes on a single background
//! thread, counting each transition from no usable non-loopback path to a
//! usable one (`restored`) apart from changes while already online (`changed`).
//!
//! Loopback-only events and local/broadcast/multicast route noise are ignored
//! both while decoding netlink messages and when comparing usable interface
//! snapshots from `if_addrs`.

use super::NetworkChanges;
use if_addrs::Interface;
use nix::{
    errno::Errno,
    sys::socket::{
        AddressFamily, MsgFlags, NetlinkAddr, SockFlag, SockProtocol, SockType, bind, recv, socket,
    },
};
use std::{
    collections::BTreeSet,
    net::IpAddr,
    os::fd::{AsRawFd, OwnedFd},
    sync::{
        Once,
        atomic::{AtomicU64, Ordering},
    },
    thread,
};

/// Bounded buffer for reading rtnetlink multicast datagrams.
const NETLINK_BUF_LEN: usize = 16 * 1024;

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
const RTM_NEWLINK: u16 = 16;
const RTM_DELLINK: u16 = 17;
const RTM_NEWADDR: u16 = 20;
const RTM_DELADDR: u16 = 21;
const RTM_NEWROUTE: u16 = 24;
const RTM_DELROUTE: u16 = 25;

const IFINFOMSG_LEN: usize = 16;
const IFADDRMSG_LEN: usize = 8;
const RTMSG_LEN: usize = 12;
const RTATTR_HDRLEN: usize = 4;

const IFF_LOOPBACK: u32 = 1 << 3;
const RT_TABLE_LOCAL: u8 = 255;
const RT_SCOPE_HOST: u8 = 254;
const RT_SCOPE_NOWHERE: u8 = 255;
const RTN_UNICAST: u8 = 1;
const RTM_F_CLONED: u32 = 0x200;

const RTA_OIF: u16 = 4;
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

fn open_netlink_socket() -> nix::Result<OwnedFd> {
    let fd = socket(
        AddressFamily::Netlink,
        SockType::Raw,
        SockFlag::SOCK_CLOEXEC,
        Some(SockProtocol::NetlinkRoute),
    )?;
    // Port ID 0 asks the kernel to assign a unique netlink port ID.
    let addr = NetlinkAddr::new(0, NETLINK_GROUPS);
    bind(fd.as_raw_fd(), &addr)?;
    Ok(fd)
}

fn run_monitor() {
    let fd = match open_netlink_socket() {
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
    match snapshot_interfaces() {
        Ok(initial) => {
            let _ = tracker.observe(initial, false);
        }
        Err(error) => {
            tracing::debug!(
                category = "network",
                %error,
                "could not read initial network interfaces"
            );
        }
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
                refresh(&mut tracker, signal == NetlinkSignal::Route);
            }
            Err(Errno::EINTR) => continue,
            Err(Errno::ENOBUFS) => {
                tracing::debug!(
                    category = "network",
                    "netlink receive buffer overflowed; refreshing network state"
                );
                refresh(&mut tracker, true);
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

fn snapshot_interfaces() -> std::io::Result<NetworkSnapshot> {
    let interfaces = if_addrs::get_if_addrs()?;
    Ok(NetworkSnapshot::from_interfaces(&interfaces))
}

fn refresh(tracker: &mut NetworkTracker, route_changed: bool) {
    let snapshot = match snapshot_interfaces() {
        Ok(snapshot) => snapshot,
        Err(error) => {
            tracing::debug!(
                category = "network",
                %error,
                "could not refresh network interfaces after netlink event"
            );
            return;
        }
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

/// Usable non-loopback interface state plus known loopback interface indices
/// used to filter loopback-only netlink messages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct NetworkSnapshot {
    pub(super) addresses: BTreeSet<UsableAddress>,
    pub(super) loopback_indices: BTreeSet<u32>,
}

impl NetworkSnapshot {
    pub(super) fn from_interfaces(interfaces: &[Interface]) -> Self {
        let mut addresses = BTreeSet::new();
        let mut loopback_indices = BTreeSet::new();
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
            addresses.insert(UsableAddress {
                interface: iface.name.clone(),
                ip,
            });
        }
        Self {
            addresses,
            loopback_indices,
        }
    }

    pub(super) fn is_usable(&self) -> bool {
        !self.addresses.is_empty()
    }
}

/// Tracks online/offline transitions and usable interface changes.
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
        let addresses_changed = previous.addresses != current.addresses;
        match (was_usable, is_usable) {
            (false, true) => Some(ChangeKind::Restored),
            (true, true) if addresses_changed || route_changed => Some(ChangeKind::Changed),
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

    let mut attr_offset = RTMSG_LEN;
    while let Some(attr_hdr_end) = attr_offset.checked_add(RTATTR_HDRLEN) {
        let Some(attr_hdr) = payload.get(attr_offset..attr_hdr_end) else {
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
        let Some(attr_end) = attr_offset.checked_add(rta_len) else {
            break;
        };
        let Some(attr_data) = payload.get(attr_hdr_end..attr_end) else {
            break;
        };
        if rta_type == RTA_TABLE
            && let Some(table) = read_u32_ne(attr_data, 0)
            && table == u32::from(RT_TABLE_LOCAL)
        {
            return NetlinkSignal::Ignore;
        }
        if rta_type == RTA_OIF
            && let Some(oif) = read_u32_ne(attr_data, 0)
            && loopback_indices.contains(&oif)
        {
            return NetlinkSignal::Ignore;
        }
        let Some(step) = align4(rta_len) else {
            break;
        };
        let Some(next) = attr_offset.checked_add(step) else {
            break;
        };
        attr_offset = next;
    }

    NetlinkSignal::Route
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

fn align4(len: usize) -> Option<usize> {
    Some(len.checked_add(3)? & !3)
}

#[cfg(test)]
mod tests;
