//! `http://127.0.0.1:PORT/metrics` for Prometheus, while `[features]
//! prometheus` is on (`docs/metrics.md`): this app's devices, workspaces,
//! tabs, agents, plan usage and phones, as numbers.
//!
//! While it is on, a timer counts what the open windows already hold once a
//! second; nothing is asked of a daemon or a host for a scrape. Windows
//! showing the same device are counted once. It follows the settings by
//! itself, so it also counts, and can be turned off, with only Settings open. A thread of its own answers scrapes from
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

use crate::window::main_window::MainWindow;
use gpui::{App, Global, Task};
use server::Server;
use std::{
    num::NonZeroU16,
    sync::Arc,
    time::{Duration, Instant},
};
use tally::Totals;

/// How often the windows are counted; scrapes come every 15 seconds or so.
const EVERY: Duration = Duration::from_secs(1);

/// The app's one exporter, there only while it is on.
struct Exporter {
    server: Server,
    totals: Totals,
    _counting: Task<()>,
}

impl Global for Exporter {}

/// The port `config` asks for, or `None` while the switch is off.
fn port(config: &crate::config::Config) -> Option<NonZeroU16> {
    (config.features.prometheus).then_some(config.prometheus.port)
}

/// Follows the settings for as long as the app runs. Only the primary app
/// calls this, and never the demo: a second app would find the port taken,
/// and the demo's numbers are made up.
pub(crate) fn install(cx: &mut App) {
    let initial = port(&cx.global::<crate::app::InitialAppearance>().config);
    configure(cx, initial);
    crate::config::watch::follow(cx, "prometheus", |config| port(&config), configure).detach();
}

/// Starts, moves or stops the exporter to match `port`.
fn configure(cx: &mut App, port: Option<NonZeroU16>) {
    let running = cx
        .try_global::<Exporter>()
        .map(|exporter| exporter.server.port());
    if running == port {
        return;
    }
    // The old one lets go of its port before the new one asks for it.
    if running.is_some() {
        cx.remove_global::<Exporter>();
    }
    let Some(server) = port.and_then(Server::start) else {
        return;
    };
    let counting = cx.spawn(async move |cx| {
        loop {
            cx.update(publish);
            cx.background_executor().timer(EVERY).await;
        }
    });
    cx.set_global(Exporter {
        server,
        totals: Totals::default(),
        _counting: counting,
    });
}

/// Counts the open windows for the next scrapes.
fn publish(cx: &mut App) {
    if !cx.has_global::<Exporter>() {
        return;
    }
    let app = count::App::read(cx);
    let windows: Vec<_> = MainWindow::all(cx)
        .iter()
        .filter_map(|window| window.read(cx).ok())
        .map(|view| view.count_for_prometheus())
        .collect();
    let exporter = cx.global_mut::<Exporter>();
    let tally = exporter.totals.merge(&windows, app, Instant::now());
    exporter.server.publish(Arc::new(tally));
}
