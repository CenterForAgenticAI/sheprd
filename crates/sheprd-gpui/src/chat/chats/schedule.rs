//! Focus-first remote dial gating and background pacing.
//!
//! On remote routes (SSH, relay, cloud, WSL), on-screen chats always dial
//! immediately so the focused pane gets the pipe first. Background chats on
//! the same route wait until every on-screen chat on that route is live (or
//! backed off/permanently ended), and are then staggered with a small
//! concurrency cap and pacing interval so they never flood the multiplexer
//! pipe ahead of visible panes.

use super::{ChatPane, Chats, Connect};
use crate::chat::Route;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

/// Maximum background remote chats connecting at once on a single route.
pub(in crate::chat) const MAX_REMOTE_BG_CONNECTING: usize = 2;
/// Minimum spacing between starting background remote dials on one route.
pub(in crate::chat) const REMOTE_BG_PACE: Duration = Duration::from_millis(150);

/// Per-route pacing state for background remote dials.
#[derive(Default)]
pub(super) struct RemoteDialGate {
    last_bg_dial: HashMap<Route, Instant>,
}

impl RemoteDialGate {
    fn can_dial_bg(&self, route: &Route, now: Instant) -> bool {
        self.last_bg_dial
            .get(route)
            .is_none_or(|last| now.saturating_duration_since(*last) >= REMOTE_BG_PACE)
    }

    fn note_bg_dial(&mut self, route: &Route, now: Instant) {
        self.last_bg_dial.insert(route.clone(), now);
    }

    pub(super) fn retain(&mut self, keep: impl Fn(&Route) -> bool) {
        self.last_bg_dial.retain(|route, _| keep(route));
    }
}

impl ChatPane {
    /// Whether this on-screen remote pane should hold off background dials on
    /// its route until it reaches live state (or backs off/gives up).
    pub(super) fn blocks_remote_background(&self, now: Instant) -> bool {
        if self.permanent || self.session.live() {
            return false;
        }
        self.link.is_some() || self.cache_pending() || self.retry_at.is_none_or(|at| at <= now)
    }

    /// Whether this pane currently has an attach or cache lookup in flight.
    pub(super) fn is_connecting(&self) -> bool {
        !self.permanent && !self.session.live() && (self.link.is_some() || self.cache_pending())
    }
}

impl Chats {
    /// Dials due panes in rank order, gating and pacing background connects
    /// on remote routes behind on-screen panes on the same route.
    pub(super) fn dial_due(
        &mut self,
        now: Instant,
        on_screen: impl Fn(&str) -> bool,
        connect: &mut Connect<'_>,
    ) -> bool {
        let mut blocked_routes: HashSet<Route> = HashSet::new();
        let mut bg_connecting: HashMap<Route, usize> = HashMap::new();
        for pane in &self.panes {
            if pane.target.is_local() {
                continue;
            }
            if on_screen(&pane.target.pane_id) {
                if pane.blocks_remote_background(now) {
                    blocked_routes.insert(pane.target.route.clone());
                }
            } else if pane.is_connecting() {
                *bg_connecting.entry(pane.target.route.clone()).or_default() += 1;
            }
        }
        let mut changed = false;
        let total = self.panes.len();
        for (order, pane) in self.panes.iter_mut().enumerate() {
            if pane.target.existing.is_some() && self.existing.take_dismissed(&pane.target.pane_id)
            {
                self.raw.insert(pane.target.clone());
            }
            let due = pane.link.is_none()
                && !pane.permanent
                && !pane.cache_pending()
                && pane.retry_at.is_none_or(|at| at <= now);
            if !due {
                continue;
            }
            let visible = on_screen(&pane.target.pane_id);
            if !pane.target.is_local() && !visible {
                let route = &pane.target.route;
                if blocked_routes.contains(route) {
                    continue;
                }
                let in_flight = bg_connecting.get(route).copied().unwrap_or(0);
                if in_flight >= MAX_REMOTE_BG_CONNECTING
                    || !self.remote_dial.can_dial_bg(route, now)
                {
                    continue;
                }
            }
            let loading = pane.loading_at(now);
            pane.start(now, order, total, connect);
            changed |= loading != pane.loading_at(now);
            if !pane.target.is_local() {
                if visible {
                    if pane.blocks_remote_background(now) {
                        blocked_routes.insert(pane.target.route.clone());
                    }
                } else {
                    self.remote_dial.note_bg_dial(&pane.target.route, now);
                    if pane.is_connecting() {
                        *bg_connecting.entry(pane.target.route.clone()).or_default() += 1;
                    }
                }
            }
        }
        changed
    }
}
