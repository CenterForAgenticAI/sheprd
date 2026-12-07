//! The Linux network path monitor: watches `AF_NETLINK` `NETLINK_ROUTE`
//! notifications for link, address, and route changes on a single background
//! thread, counting each transition from no usable non-loopback path to a
//! usable one (`restored`) apart from changes while already online (`changed`).
//!
//! Both operationally up non-loopback interface addresses (`if_addrs`) and
//! active non-loopback unicast routes (`RTM_GETROUTE`) are tracked:
//! - Returning from completely offline to any usable path (internet or a
//!   private LAN with only subnet routes) increments `restored`.
//! - Regaining a default (or `/1` split-default) route after a default-route
//!   outage increments `restored` even if an interface IP or active local
//!   bridge (`docker0`) remained up.
//! - Interface, address, or route changes while staying online increment
//!   `changed`.

mod netlink;

use super::NetworkChanges;
use if_addrs::Interface;
use netlink::{
    AF_INET, AF_INET6, NETLINK_GROUPS, NetlinkSignal, UsableRoute, classify_netlink_packet,
    dump_usable_routes, open_netlink_socket,
};
use nix::{
    errno::Errno,
    sys::{
        socket::{MsgFlags, recv, setsockopt, sockopt},
        time::{TimeVal, TimeValLike},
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

/// Bounded buffer for reading rtnetlink multicast datagrams and route dumps.
const NETLINK_BUF_LEN: usize = 16 * 1024;
/// Bounded retries after a transient snapshot read failure so a missed final
/// notification still recovers once the routing table or interfaces settle.
const MAX_REFRESH_RETRIES: u8 = 3;
const REFRESH_RETRY_MS: i64 = 500;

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

fn apply_recv_timeout(fd: &OwnedFd, armed: bool) -> bool {
    let timeout = if armed {
        TimeVal::milliseconds(REFRESH_RETRY_MS)
    } else {
        TimeVal::seconds(0)
    };
    if let Err(error) = setsockopt(fd, sockopt::ReceiveTimeout, &timeout) {
        tracing::debug!(
            category = "network",
            %error,
            armed,
            "could not update netlink receive timeout"
        );
        return false;
    }
    true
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
    let mut retries = RetrySchedule::default();
    let mut dump_buf = vec![0u8; NETLINK_BUF_LEN];
    if let Some(initial) = take_snapshot(&mut dump_buf, false) {
        let _ = tracker.observe(initial, false);
    } else {
        retries.record_failure(false);
        sync_retry_timeout(&fd, &mut retries);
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
                let route_changed = retries.merge_route_changed(signal == NetlinkSignal::Route);
                if refresh(&mut tracker, &mut dump_buf, route_changed) {
                    retries.record_success();
                } else {
                    retries.record_failure(route_changed);
                }
                sync_retry_timeout(&fd, &mut retries);
            }
            Err(Errno::EINTR) => continue,
            Err(Errno::EAGAIN) => {
                let Some(route_changed) = retries.on_timeout() else {
                    sync_retry_timeout(&fd, &mut retries);
                    continue;
                };
                if refresh(&mut tracker, &mut dump_buf, route_changed) {
                    retries.record_success();
                }
                sync_retry_timeout(&fd, &mut retries);
            }
            Err(Errno::ENOBUFS) => {
                tracing::debug!(
                    category = "network",
                    "netlink receive buffer overflowed; refreshing network state"
                );
                if refresh(&mut tracker, &mut dump_buf, true) {
                    retries.record_success();
                } else {
                    retries.record_failure(true);
                }
                sync_retry_timeout(&fd, &mut retries);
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

fn sync_retry_timeout(fd: &OwnedFd, retries: &mut RetrySchedule) {
    let want_timeout = retries.is_pending();
    if want_timeout == retries.timeout_armed {
        return;
    }
    if apply_recv_timeout(fd, want_timeout) {
        retries.timeout_armed = want_timeout;
    } else if want_timeout {
        // Avoid leaving pending retries armed if the socket refuses timeouts.
        retries.record_success();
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
    let routes = match dump_usable_routes(dump_buf, &loopback_indices) {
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

fn refresh(tracker: &mut NetworkTracker, dump_buf: &mut [u8], route_changed: bool) -> bool {
    let Some(snapshot) = take_snapshot(dump_buf, tracker.tracks_routes()) else {
        return false;
    };
    if let Some(change) = tracker.observe(snapshot, route_changed) {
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
    true
}

/// Bounded retry state for transient interface or route snapshot failures.
#[derive(Debug, Default)]
struct RetrySchedule {
    remaining: u8,
    route_changed: bool,
    timeout_armed: bool,
}

impl RetrySchedule {
    fn is_pending(&self) -> bool {
        self.remaining > 0
    }

    fn merge_route_changed(&self, route_changed: bool) -> bool {
        self.route_changed || route_changed
    }

    fn record_failure(&mut self, route_changed: bool) {
        self.remaining = MAX_REFRESH_RETRIES;
        self.route_changed |= route_changed;
    }

    fn record_success(&mut self) {
        self.remaining = 0;
        self.route_changed = false;
    }

    /// Consumes one scheduled retry when `SO_RCVTIMEO` fires, returning the
    /// accumulated `route_changed` flag to replay on the retry.
    fn on_timeout(&mut self) -> Option<bool> {
        if self.remaining == 0 {
            return None;
        }
        self.remaining -= 1;
        let route_changed = self.route_changed;
        if self.remaining == 0 {
            self.route_changed = false;
        }
        Some(route_changed)
    }
}

/// Which counter an observed network transition increments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChangeKind {
    Restored,
    Changed,
}

/// A usable, non-loopback address bound to an operationally up interface.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct UsableAddress {
    interface: String,
    ip: IpAddr,
}

/// Usable non-loopback interface and route state, plus known loopback
/// interface indices used to filter loopback-only netlink messages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct NetworkSnapshot {
    addresses: BTreeSet<UsableAddress>,
    /// Active non-loopback unicast routes bound to usable interfaces, or
    /// `None` when routing table inspection is unavailable.
    routes: Option<BTreeSet<UsableRoute>>,
    loopback_indices: BTreeSet<u32>,
}

impl NetworkSnapshot {
    fn from_interfaces_and_routes(
        interfaces: &[Interface],
        routes: Option<&[UsableRoute]>,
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

        let routes = routes.map(|routes| {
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
            routes,
            loopback_indices,
        }
    }

    fn is_usable(&self) -> bool {
        if self.addresses.is_empty() {
            return false;
        }
        self.routes.as_ref().is_none_or(|routes| !routes.is_empty())
    }

    fn has_default_route(&self) -> bool {
        self.routes
            .as_ref()
            .is_some_and(|routes| routes.iter().any(UsableRoute::is_default))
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
struct NetworkTracker {
    state: Option<NetworkSnapshot>,
}

impl NetworkTracker {
    fn new() -> Self {
        Self { state: None }
    }

    fn loopback_indices(&self) -> &BTreeSet<u32> {
        static EMPTY: BTreeSet<u32> = BTreeSet::new();
        self.state
            .as_ref()
            .map_or(&EMPTY, |snapshot| &snapshot.loopback_indices)
    }

    fn tracks_routes(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|snapshot| snapshot.routes.is_some())
    }

    /// Applies a new snapshot and returns whether `restored` or `changed`
    /// should increment. The first observation only establishes the baseline.
    fn observe(&mut self, snapshot: NetworkSnapshot, route_changed: bool) -> Option<ChangeKind> {
        let previous = self.state.replace(snapshot)?;
        let current = self.state.as_ref()?;
        let was_usable = previous.is_usable();
        let is_usable = current.is_usable();
        let had_default = previous.has_default_route();
        let has_default = current.has_default_route();
        let path_changed =
            previous.addresses != current.addresses || previous.routes != current.routes;

        match (was_usable, is_usable, had_default, has_default) {
            // Completely offline -> usable (internet or private LAN), or a
            // default route returning after a default-route outage even when an
            // interface IP or local bridge stayed up.
            (false, true, _, _) | (_, true, false, true) => Some(ChangeKind::Restored),
            // Losing the last default route is a connectivity loss, not a
            // restored or switched path to recover over.
            (_, _, true, false) => None,
            // Remaining online (either both with a default route, or both on a
            // private LAN) with changed addresses or routes probes live links.
            (true, true, _, _) if path_changed || route_changed => Some(ChangeKind::Changed),
            _ => None,
        }
    }
}

fn is_usable_ip(ip: IpAddr) -> bool {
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

#[cfg(test)]
mod tests;
