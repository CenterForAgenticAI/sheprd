//! `http://127.0.0.1:PORT/metrics` for Prometheus, while `[features]
//! prometheus` is on (`docs/metrics.md`): this app's devices, workspaces,
//! tabs, agents, plan usage and phones, as numbers.
//!
//! Every window counts what it already holds about once a second, on its
//! tick; nothing is asked of a daemon or a host for a scrape. Windows showing
//! the same device are counted once. A thread of its own answers scrapes from
//! the last counts, so a scrape never waits for the UI or holds it up.
//!
//! No label names a device, a workspace, a repository or a person: each has a
//! fixed set of values.

mod count;
mod server;
mod tally;
mod text;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

use crate::window::SheprdWindow;
use count::Counted;
use gpui::{App, Context, EntityId, Global, WeakEntity};
use server::Server;
use std::{
    collections::HashMap,
    num::NonZeroU16,
    sync::Arc,
    time::{Duration, Instant},
};
use tally::Totals;

/// How often a window counts again; scrapes come every 15 seconds or so.
const EVERY: Duration = Duration::from_secs(1);

struct Shown {
    view: WeakEntity<SheprdWindow>,
    counted: Counted,
    at: Instant,
    /// The port this window's config asks for, or `None` when it is off.
    port: Option<NonZeroU16>,
}

/// The app's one exporter.
#[derive(Default)]
struct Exporter {
    windows: HashMap<EntityId, Shown>,
    /// What the config last asked for. Windows reload settings separately,
    /// so the window whose wish changed last decides.
    port: Option<NonZeroU16>,
    server: Option<Server>,
    totals: Totals,
}

impl Global for Exporter {}

impl Exporter {
    /// Whether `window` is due to be counted, having taken in the port it
    /// asks for. A window with the exporter off is never counted.
    fn due(&mut self, window: EntityId, port: Option<NonZeroU16>, now: Instant) -> bool {
        let Some(shown) = self.windows.get_mut(&window) else {
            if port.is_some() {
                self.port = port;
            }
            return port.is_some();
        };
        if shown.port != port {
            shown.port = port;
            self.port = port;
            return true;
        }
        port.is_some() && now.saturating_duration_since(shown.at) >= EVERY
    }

    /// Starts, moves or stops the server to match the port asked for.
    fn follow(&mut self) {
        if self.server.as_ref().map(Server::port) == self.port {
            return;
        }
        // The old one lets go of its port before the new one asks for it.
        self.server = None;
        self.server = self.port.and_then(Server::start);
        self.totals = Totals::default();
    }
}

/// Whether this app serves metrics at all: the demo's numbers are made up,
/// and a second app beside the primary would find the port taken.
fn serves() -> bool {
    !crate::demo::active() && !crate::instance::is_secondary()
}

impl SheprdWindow {
    /// Runs every window tick, and counts at most every [`EVERY`].
    pub(crate) fn poll_prometheus(&mut self, cx: &mut Context<Self>) {
        let port =
            (self.config.features.prometheus && serves()).then_some(self.config.prometheus.port);
        if port.is_none() && !cx.has_global::<Exporter>() {
            return;
        }
        let (id, now) = (cx.entity_id(), Instant::now());
        if !cx.default_global::<Exporter>().due(id, port, now) {
            return;
        }
        let shown = Shown {
            view: cx.weak_entity(),
            counted: if port.is_some() {
                self.count_for_prometheus(cx)
            } else {
                Counted::default()
            },
            at: now,
            port,
        };
        publish(id, shown, now, cx);
    }
}

fn publish(id: EntityId, shown: Shown, now: Instant, cx: &mut App) {
    let app = count::App::read(cx);
    let exporter = cx.default_global::<Exporter>();
    exporter.windows.insert(id, shown);
    // Closed windows count for nothing.
    exporter
        .windows
        .retain(|_, shown| shown.view.upgrade().is_some());
    exporter.follow();
    if let Some(server) = &exporter.server {
        let windows = exporter
            .windows
            .values()
            .map(|shown| (shown.at, &shown.counted));
        server.publish(Arc::new(exporter.totals.merge(windows, app, now)));
    }
}
