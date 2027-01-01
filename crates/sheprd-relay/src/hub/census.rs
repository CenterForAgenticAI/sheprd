//! What the hub holds now and what it may hold, for the metrics: counts
//! alone, taken under one lock, never a route, host, or address.

use super::{Hub, INCOMING_QUEUE, WebCounts};
use crate::ops::metrics::{family, single};
use crate::{RouteId, wire::Key};
use std::{fmt::Write as _, net::IpAddr};

/// The hub's holdings at one moment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Census {
    /// Bytes reserved for QUIC peers' windows, against `max_buffer`.
    pub buffered_bytes: u64,
    /// Dials their listeners have not read yet.
    pub incoming: usize,
    /// Static session snapshots held.
    pub snapshots: usize,
    /// Bytes held for them, against `max_static_share_bytes`.
    pub snapshot_bytes: usize,
}

/// How full the limits one computer's next session comes under are: what the
/// log says when there is no room for it. Counts alone, as in [`Census`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Room {
    pub(crate) address_buffer: usize,
    pub(crate) address_sessions: usize,
    pub(crate) buffer: u64,
    pub(crate) key_sessions: usize,
    pub(crate) route_sessions: usize,
    pub(crate) sessions: usize,
}

impl Hub {
    /// What the computer listening on `route` from `address` holds now, and
    /// `key` of it, beside the whole relay.
    pub(crate) fn room(&self, route: &RouteId, key: &Key, address: IpAddr) -> Room {
        let state = self.state();
        Room {
            address_buffer: state.buffer.held(address),
            address_sessions: state.dialers.held(address),
            buffer: state.buffer.total,
            key_sessions: state.keys.get(key),
            route_sessions: state.routes.get(route).copied().unwrap_or(0),
            sessions: state.slots,
        }
    }

    /// What the hub holds now. It looks at each listener's queue length,
    /// at most `max_listeners` of them, and at nothing they hold.
    #[must_use]
    pub fn census(&self) -> Census {
        let state = self.state();
        let (snapshots, snapshot_bytes) = state.snapshots.held();
        Census {
            buffered_bytes: state.buffer.total,
            incoming: state
                .listeners
                .values()
                .map(|listener| INCOMING_QUEUE.saturating_sub(listener.incoming.capacity()))
                .sum(),
            snapshots,
            snapshot_bytes,
        }
    }

    /// The whole Prometheus exposition: the counters, what only the hub and
    /// guard know, and the process.
    #[must_use]
    pub fn exposition(&self) -> String {
        let mut out = self.metrics.render();
        let WebCounts {
            blocked,
            certificates,
            hosts,
        } = self.web_counts();
        let census = self.census();
        let banned = self.guard.active(std::time::Instant::now());
        let count = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
        for (name, help, value) in [
            (
                "sheprd_relay_banned",
                "Addresses banned automatically now.",
                count(banned),
            ),
            (
                "sheprd_relay_web_hosts",
                "Listeners with web shares on.",
                count(hosts),
            ),
            (
                "sheprd_relay_web_blocked_hosts",
                "Hosts whose web shares the operator turned off.",
                count(blocked),
            ),
            (
                "sheprd_relay_web_certificate_hosts",
                "Distinct hosts that set a DNS-01 value in the last 7 days.",
                count(certificates),
            ),
            (
                "sheprd_relay_buffered_bytes",
                "Bytes reserved for QUIC peers' windows now: the most the relay may be holding for them, not what it holds.",
                census.buffered_bytes,
            ),
            (
                "sheprd_relay_snapshots",
                "Static session snapshots held.",
                count(census.snapshots),
            ),
            (
                "sheprd_relay_snapshot_bytes",
                "Bytes held for static session snapshots and uploads under way.",
                count(census.snapshot_bytes),
            ),
        ] {
            single(&mut out, name, "gauge", help, value);
        }
        let name = "sheprd_relay_queue_depth";
        family(
            &mut out,
            name,
            "gauge",
            "Dials waiting: accept, for their listener to accept; notify, for it to read of them.",
        );
        let _ = writeln!(
            out,
            "{name}{{queue=\"accept\"}} {}\n{name}{{queue=\"notify\"}} {}",
            self.metrics.read(crate::metrics::Gauge::Pending),
            census.incoming
        );
        self.capacity(&mut out);
        let mut out = crate::metrics::with_neutral_names(&out);
        out.push_str(&crate::ops::process::Process::now().render());
        out
    }

    /// The configured limits. One that is off has no series, rather than a
    /// zero that would read as no room at all.
    fn capacity(&self, out: &mut String) {
        let limits = &self.limits;
        let count = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
        let name = "sheprd_relay_capacity";
        family(
            out,
            name,
            "gauge",
            "The most the relay is set to hold or carry, by resource; an unlimited one is absent.",
        );
        let web = |value: usize| match self.web_zone() {
            Some(_) => count(value),
            None => 0,
        };
        for (resource, most) in [
            // keep-sorted start
            (
                "session_bandwidth_bytes_per_second",
                limits.session_bandwidth,
            ),
            ("bandwidth_bytes_per_second", limits.total_bandwidth),
            ("buffered_bytes", limits.max_buffer),
            ("buffered_bytes_per_address", limits.buffer_per_ip()),
            ("buffered_bytes_per_block", limits.buffer_per_block()),
            ("connections", count(limits.max_connections)),
            ("listeners", count(limits.max_listeners)),
            ("sessions", count(limits.max_sessions)),
            ("snapshot_bytes", self.snapshot_room()),
            ("web_certificate_hosts", web(limits.max_acme_hosts_per_week)),
            ("web_hosts", web(limits.max_web_hosts)),
            // keep-sorted end
        ] {
            if most > 0 {
                let _ = writeln!(out, "{name}{{resource=\"{resource}\"}} {most}");
            }
        }
    }

    /// Bytes static snapshots may take, zero when they are off.
    fn snapshot_room(&self) -> u64 {
        if self.static_share_max_secs() == 0 {
            return 0;
        }
        u64::try_from(self.limits.max_static_share_bytes).unwrap_or(u64::MAX)
    }
}
