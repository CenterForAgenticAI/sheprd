//! Linux dock and taskbar badge via the freedesktop/Unity LauncherEntry D-Bus
//! signal (`com.canonical.Unity.LauncherEntry.Update`).
//!
//! One shared session-bus connection is opened off the UI thread and kept for
//! the lifetime of the app: docks track the sender's unique bus name and clear
//! the badge if the connection closes. Rapid count changes coalesce into a
//! single pending slot so at most one emission is in flight at a time, and a
//! missing session bus degrades silently without errors or leaks.

use gpui::{App, Global};
use oo7::zbus::{self, zvariant::Value};
use std::{collections::HashMap, future::Future};

pub(super) const OBJECT_PATH: &str = "/org/sheprd/Sheprd"; // i18n: data
pub(super) const INTERFACE: &str = "com.canonical.Unity.LauncherEntry"; // i18n: data
pub(super) const SIGNAL: &str = "Update"; // i18n: data

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("the launcher entry bus refused the request")]
    Bus(#[from] zbus::Error),
}

/// The Unity LauncherEntry `app_uri` naming Sheprd's `.desktop` entry.
pub(super) fn app_uri() -> String {
    format!("application://{}.desktop", crate::constants::LINUX_APP_ID)
}

/// Unity LauncherEntry properties for `count`: a signed 64-bit count and
/// whether the dock should draw the badge.
pub(super) fn properties(count: usize) -> HashMap<&'static str, Value<'static>> {
    let count = i64::try_from(count).unwrap_or(i64::MAX);
    HashMap::from([
        ("count", Value::from(count)),
        ("count-visible", Value::from(count > 0)),
    ])
}

/// How badge updates reach the Linux session bus.
#[derive(Default)]
enum Bus {
    /// Not started yet (or headless tests that never connect to the real bus).
    #[default]
    Idle,
    /// Connecting to the session bus off the UI thread.
    Connecting,
    /// Shared session-bus connection ready to emit `Update` signals.
    Connected(zbus::Connection),
    /// Session bus could not be reached: badge updates degrade silently.
    Unavailable,
}

/// Bounded single-slot coalescing outbox: at most one signal emission is in
/// flight, and newer counts overwrite any waiting count.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Outbox {
    pending: Option<usize>,
    last_sent: Option<usize>,
    running: bool,
}

impl Outbox {
    /// Records `count` as the latest desired badge count. Returns `true` if
    /// there is work waiting and no delivery task is currently running.
    pub(super) fn queue(&mut self, count: usize) -> bool {
        if self.pending.is_none() && !self.running && self.last_sent == Some(count) {
            return false;
        }
        self.pending = Some(count);
        !self.running
    }

    /// Claims the single delivery-task slot if work is pending and idle.
    pub(super) fn start(&mut self) -> bool {
        if self.running || self.pending.is_none() {
            return false;
        }
        self.running = true;
        true
    }

    /// Takes the next pending count that differs from `last_sent`, or marks the
    /// delivery task idle and returns `None` when caught up.
    pub(super) fn next_count(&mut self) -> Option<usize> {
        while let Some(count) = self.pending.take() {
            if self.last_sent != Some(count) {
                return Some(count);
            }
        }
        self.running = false;
        None
    }

    /// Notes that `count` was emitted on the bus.
    pub(super) fn mark_sent(&mut self, count: usize) {
        self.last_sent = Some(count);
    }

    /// Drops queued work when the bus is unavailable.
    pub(super) fn clear(&mut self) {
        self.pending = None;
        self.running = false;
    }

    #[cfg(test)]
    pub(super) fn is_running(&self) -> bool {
        self.running
    }

    #[cfg(test)]
    pub(super) fn pending(&self) -> Option<usize> {
        self.pending
    }

    #[cfg(test)]
    pub(super) fn last_sent(&self) -> Option<usize> {
        self.last_sent
    }
}

#[derive(Default)]
pub(super) struct Publisher {
    bus: Bus,
    pub(super) outbox: Outbox,
}

impl Global for Publisher {}

impl Publisher {
    fn mark_unavailable(&mut self) {
        self.bus = Bus::Unavailable;
        self.outbox.clear();
    }

    #[cfg(test)]
    pub(super) fn set_connecting(&mut self) {
        self.bus = Bus::Connecting;
    }

    #[cfg(test)]
    pub(super) fn fail_connect(&mut self) {
        self.mark_unavailable();
    }

    #[cfg(test)]
    pub(super) fn is_unavailable(&self) -> bool {
        matches!(self.bus, Bus::Unavailable)
    }
}

/// Opens the shared session-bus connection off the UI thread and flushes any
/// count queued while connecting.
pub(super) fn connect(cx: &mut App) {
    let publisher = cx.default_global::<Publisher>();
    if !matches!(publisher.bus, Bus::Idle) {
        return;
    }
    publisher.bus = Bus::Connecting;
    let session = cx
        .background_executor()
        .spawn(async { zbus::Connection::session().await.map_err(Error::from) });
    cx.spawn(async move |cx| {
        let result = session.await;
        cx.update(|cx| {
            let publisher = cx.default_global::<Publisher>();
            match result {
                Ok(connection) => {
                    publisher.bus = Bus::Connected(connection.clone());
                    if publisher.outbox.start() {
                        run(connection, cx);
                    }
                }
                Err(error) => {
                    tracing::debug!(error = ?error, "Linux dock badge is off: no session bus");
                    publisher.mark_unavailable();
                }
            }
        });
    })
    .detach();
}

/// Schedules `count` to be published on the session bus, coalescing with any
/// pending or in-flight update.
pub(super) fn publish(count: usize, cx: &mut App) {
    let publisher = cx.default_global::<Publisher>();
    let start_with = match &publisher.bus {
        Bus::Idle | Bus::Unavailable => None,
        Bus::Connecting => {
            publisher.outbox.queue(count);
            None
        }
        Bus::Connected(connection) => {
            if publisher.outbox.queue(count) && publisher.outbox.start() {
                Some(connection.clone())
            } else {
                None
            }
        }
    };
    if let Some(connection) = start_with {
        run(connection, cx);
    }
}

fn run(connection: zbus::Connection, cx: &mut App) {
    let executor = cx.background_executor().clone();
    run_with(cx, move |count| {
        let connection = connection.clone();
        executor.spawn(async move { emit(&connection, count).await })
    });
}

/// The single delivery task, with the signal emitter injected for tests.
pub(super) fn run_with<F>(cx: &mut App, mut send: impl FnMut(usize) -> F + 'static)
where
    F: Future<Output = Result<(), Error>> + 'static,
{
    cx.spawn(async move |cx| {
        while let Some(count) = cx.update(|cx| cx.default_global::<Publisher>().outbox.next_count())
        {
            match send(count).await {
                Ok(()) => {
                    cx.update(|cx| cx.default_global::<Publisher>().outbox.mark_sent(count));
                }
                Err(error) => {
                    tracing::debug!(error = ?error, count, "Linux dock badge update failed");
                }
            }
        }
    })
    .detach();
}

async fn emit(connection: &zbus::Connection, count: usize) -> Result<(), Error> {
    let uri = app_uri();
    let props = properties(count);
    connection
        .emit_signal(None::<&str>, OBJECT_PATH, INTERFACE, SIGNAL, &(uri, props))
        .await?;
    Ok(())
}

#[cfg(test)]
pub(super) fn build_signal(count: usize) -> Result<zbus::Message, Error> {
    let uri = app_uri();
    let props = properties(count);
    let message = zbus::Message::signal(OBJECT_PATH, INTERFACE, SIGNAL)?.build(&(uri, props))?;
    Ok(message)
}
