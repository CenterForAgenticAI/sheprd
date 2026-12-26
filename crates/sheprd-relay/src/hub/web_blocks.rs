//! The operator's kill switch for web shares: host labels turned off by
//! hand, from a file re-read while the relay runs (`--web-block-file`).
//! Taking one down ends its browsers' sessions and stops its DNS-01 value
//! at once; its paired devices, and every other host, are untouched. The
//! listener hears nothing new: it is answered `busy` when it next asks for
//! web shares, which clients already retry, so lifting a block brings a
//! host back without a restart on either side.

use super::Hub;
use crate::{
    hub::web::ACME_HOST_WINDOW,
    web_share::{HostLabel, Zone},
};
use std::{collections::HashSet, time::Instant};

/// What a block file's text says.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct BlockList {
    pub hosts: HashSet<HostLabel>,
    /// Lines, counted from one, that name no host under the zone.
    pub bad_lines: Vec<usize>,
}

impl BlockList {
    /// The hosts in `text`, one per line, `#` starting a comment: a host
    /// label alone, or, as an abuse report gives it, any name or URL under
    /// `zone`, whose host label is taken.
    #[must_use]
    pub fn parse(text: &str, zone: &Zone) -> Self {
        let mut list = Self::default();
        for (index, line) in text.lines().enumerate() {
            let entry = line.split('#').next().unwrap_or_default().trim();
            if entry.is_empty() {
                continue;
            }
            match host_in(entry, zone) {
                Some(host) => {
                    list.hosts.insert(host);
                }
                None => list.bad_lines.push(index + 1),
            }
        }
        list
    }
}

/// The host `entry` names: a bare label, or the last label under `zone` of
/// a name or URL.
fn host_in(entry: &str, zone: &Zone) -> Option<HostLabel> {
    let name = entry.split_once("://").map_or(entry, |(_, rest)| rest);
    let name = name.split(['/', '?']).next().unwrap_or_default();
    let name = name.split(':').next().unwrap_or_default();
    if !name.contains('.') {
        return HostLabel::parse(name);
    }
    HostLabel::parse(zone.labels_under(name)?.last()?)
}

/// How many hosts use web shares now, for the metrics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WebCounts {
    /// Hosts blocked by the operator.
    pub blocked: usize,
    /// Distinct hosts that published a DNS-01 value in the last week,
    /// against `max_acme_hosts_per_week`.
    pub certificates: usize,
    /// Listeners with web shares on, against `max_web_hosts`.
    pub hosts: usize,
}

impl Hub {
    /// Makes `blocked` the only hosts turned off by the operator, ending
    /// the browsers' sessions of those it adds.
    pub fn set_web_blocks(&self, blocked: HashSet<HostLabel>) {
        let mut guard = self.state();
        let state = &mut *guard;
        for host in blocked.difference(&state.web_blocked) {
            let Some(route) = state.web_hosts.get(host).copied() else {
                continue;
            };
            if let Some(listener) = state.listeners.get_mut(&route) {
                listener.acme = None;
            }
            state.end_web_sessions(&route);
        }
        state.web_blocked = blocked;
    }

    /// Whether the operator turned `host`'s web shares off.
    #[must_use]
    pub fn web_blocked(&self, host: &HostLabel) -> bool {
        self.state().web_blocked.contains(host)
    }

    /// How many hosts use web shares now.
    #[must_use]
    pub fn web_counts(&self) -> WebCounts {
        let now = Instant::now();
        let state = self.state();
        WebCounts {
            blocked: state.web_blocked.len(),
            certificates: state.acme_hosts.held(now, ACME_HOST_WINDOW),
            hosts: state.web_hosts.len(),
        }
    }
}
