//! Dials refused for a key a listener did not name, told to that listener
//! alone once it asks ([`crate::wire::Message::Refusals`]). The relay logs
//! none of it: the route's own computer is the one that can tell a phone
//! it forgot from a stranger.

use super::Hub;
use crate::{
    RouteId,
    wire::{Key, MAX_REFUSED_KEYS, Refused, Status},
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

/// Notices waiting for the listener's connection; more are dropped. Each
/// key is told at doublings only, so a full queue means a burst of new
/// keys, which the next doubling of each reports again.
pub(super) const NOTICE_QUEUE: usize = 8;
/// How long refused keys are counted before the counts start over.
const WINDOW: Duration = Duration::from_secs(60 * 60);

/// One listener's refused keys this hour, while it asked to hear of them.
#[derive(Debug)]
pub(super) struct Refusals {
    on: bool,
    counts: HashMap<Key, u32>,
    since: Instant,
    notices: mpsc::Sender<Refused>,
}

impl Refusals {
    pub(super) fn new(notices: mpsc::Sender<Refused>) -> Self {
        Self {
            on: false,
            counts: HashMap::new(),
            since: Instant::now(),
            notices,
        }
    }

    fn set(&mut self, on: bool) {
        self.on = on;
        if !on {
            self.counts.clear();
        }
    }

    /// Counts a dial refused for `key`, telling the listener at the first
    /// and at each doubling. Past [`MAX_REFUSED_KEYS`] keys this hour, new
    /// keys go untold, so a stranger with many keys cannot make the relay
    /// open streams without end.
    pub(super) fn note(&mut self, key: Key, now: Instant) {
        if !self.on {
            return;
        }
        if now.duration_since(self.since) >= WINDOW {
            self.counts.clear();
            self.since = now;
        }
        if !self.counts.contains_key(&key) && self.counts.len() >= MAX_REFUSED_KEYS {
            return;
        }
        let count = self.counts.entry(key).or_insert(0);
        *count = count.saturating_add(1);
        if count.is_power_of_two() {
            let _ = self.notices.try_send(Refused { key, count: *count });
        }
    }
}

impl Hub {
    /// Turns refusal notices on or off for `route`'s listener `generation`.
    pub(super) fn set_refusals(&self, route: RouteId, generation: u64, on: bool) -> Status {
        let mut state = self.state();
        match state.listeners.get_mut(&route) {
            Some(listener) if listener.generation == generation => {
                listener.refusals.set(on);
                Status::Ok
            }
            _ => Status::Offline,
        }
    }
}

#[cfg(test)]
mod tests;
