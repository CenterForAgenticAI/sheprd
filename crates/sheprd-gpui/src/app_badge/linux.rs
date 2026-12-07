//! Linux dock and taskbar badge via the freedesktop/Unity LauncherEntry D-Bus
//! signal (`com.canonical.Unity.LauncherEntry.Update`).
//!
//! One shared session-bus connection is opened off the UI thread and kept for
//! the lifetime of the app: docks track the sender's unique bus name and clear
//! the badge if the connection closes. Rapid count changes coalesce into a
//! single pending slot so at most one emission is in flight at a time, a failed
//! send gets one bounded reconnect-and-retry attempt without relying on the
//! caller's cache, and an unavailable session bus degrades silently without
//! errors or leaks.

use gpui::{App, Global};
use oo7::zbus::{self, zvariant::Value};
use std::{collections::HashMap, future::Future};

pub(super) const OBJECT_PATH: &str = "/org/sheprd/Sheprd"; // i18n: data
pub(super) const INTERFACE: &str = "com.canonical.Unity.LauncherEntry"; // i18n: data
pub(super) const SIGNAL: &str = "Update"; // i18n: data

/// Maximum consecutive reconnect-and-retry attempts after a failed send so a
/// broken session bus never spins.
pub(super) const MAX_RETRIES: u8 = 1;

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

/// What the delivery loop should do after a failed signal emission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FailureAction {
    /// Reconnect to the session bus and retry the latest pending count.
    ReconnectAndRetry,
    /// Retry budget exhausted; stop the loop without spinning.
    GiveUp,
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
    /// Test transport installed by unit tests to exercise the real `app_badge`
    /// publishing path without reaching a live D-Bus session.
    #[cfg(test)]
    Test(std::rc::Rc<dyn Fn(&mut App)>),
}

/// Bounded single-slot coalescing outbox: at most one signal emission is in
/// flight, and newer counts overwrite any waiting count.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Outbox {
    pending: Option<usize>,
    last_sent: Option<usize>,
    retries: u8,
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
        self.retries = 0;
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
        self.retries = 0;
        self.running = false;
        None
    }

    /// Notes that `count` was emitted on the current bus connection.
    pub(super) fn mark_sent(&mut self, count: usize) {
        self.last_sent = Some(count);
        self.retries = 0;
    }

    /// Clears `last_sent` after reconnecting: a fresh D-Bus connection has a
    /// new unique sender name, so docks no longer hold the old badge state.
    pub(super) fn on_reconnected(&mut self) {
        self.last_sent = None;
    }

    /// Records a failed send of `count`. While retry budget remains, keeps
    /// `count` pending (unless a newer count already superseded it) and
    /// requests a reconnect; otherwise stops the loop cleanly.
    pub(super) fn record_failure(&mut self, count: usize) -> FailureAction {
        if self.retries < MAX_RETRIES {
            self.retries += 1;
            if self.pending.is_none() {
                self.pending = Some(count);
            }
            return FailureAction::ReconnectAndRetry;
        }
        self.pending = None;
        self.retries = 0;
        self.running = false;
        FailureAction::GiveUp
    }

    /// Drops queued work when the bus is unavailable.
    pub(super) fn clear(&mut self) {
        self.pending = None;
        self.retries = 0;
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
    pub(super) fn install_test_transport(&mut self, starter: impl Fn(&mut App) + 'static) {
        self.bus = Bus::Test(std::rc::Rc::new(starter));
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
    enum Start {
        None,
        Session(zbus::Connection),
        #[cfg(test)]
        Test(std::rc::Rc<dyn Fn(&mut App)>),
    }

    let publisher = cx.default_global::<Publisher>();
    let start = match &publisher.bus {
        Bus::Idle | Bus::Unavailable => Start::None,
        Bus::Connecting => {
            publisher.outbox.queue(count);
            Start::None
        }
        Bus::Connected(connection) => {
            if publisher.outbox.queue(count) && publisher.outbox.start() {
                Start::Session(connection.clone())
            } else {
                Start::None
            }
        }
        #[cfg(test)]
        Bus::Test(starter) => {
            if publisher.outbox.queue(count) && publisher.outbox.start() {
                Start::Test(starter.clone())
            } else {
                Start::None
            }
        }
    };
    match start {
        Start::None => {}
        Start::Session(connection) => run(connection, cx),
        #[cfg(test)]
        Start::Test(starter) => starter(cx),
    }
}

fn run(connection: zbus::Connection, cx: &mut App) {
    let send_executor = cx.background_executor().clone();
    let reconnect_executor = send_executor.clone();
    run_with(
        cx,
        connection,
        move |connection, count| {
            let connection = connection.clone();
            send_executor.spawn(async move { emit(&connection, count).await })
        },
        move || {
            reconnect_executor
                .spawn(async { zbus::Connection::session().await.map_err(Error::from) })
        },
        |publisher, fresh| {
            publisher.bus = Bus::Connected(fresh);
        },
    );
}

/// The single delivery task, with the signal emitter and session reconnector
/// injected for tests.
pub(super) fn run_with<C, F, R>(
    cx: &mut App,
    mut connection: C,
    mut send: impl FnMut(&C, usize) -> F + 'static,
    mut reconnect: impl FnMut() -> R + 'static,
    mut store_connection: impl FnMut(&mut Publisher, C) + 'static,
) where
    C: Clone + 'static,
    F: Future<Output = Result<(), Error>> + 'static,
    R: Future<Output = Result<C, Error>> + 'static,
{
    cx.spawn(async move |cx| {
        while let Some(count) = cx.update(|cx| cx.default_global::<Publisher>().outbox.next_count())
        {
            match send(&connection, count).await {
                Ok(()) => {
                    cx.update(|cx| cx.default_global::<Publisher>().outbox.mark_sent(count));
                }
                Err(error) => {
                    tracing::debug!(error = ?error, count, "Linux dock badge update failed");
                    let action = cx.update(|cx| {
                        cx.default_global::<Publisher>()
                            .outbox
                            .record_failure(count)
                    });
                    match action {
                        FailureAction::ReconnectAndRetry => match reconnect().await {
                            Ok(fresh) => {
                                connection = fresh.clone();
                                cx.update(|cx| {
                                    let publisher = cx.default_global::<Publisher>();
                                    store_connection(publisher, fresh);
                                    publisher.outbox.on_reconnected();
                                });
                            }
                            Err(reconnect_error) => {
                                tracing::debug!(
                                    error = ?reconnect_error,
                                    "Linux dock badge is off: could not reconnect to session bus"
                                );
                                cx.update(|cx| {
                                    cx.default_global::<Publisher>().mark_unavailable();
                                });
                                break;
                            }
                        },
                        FailureAction::GiveUp => break,
                    }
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
