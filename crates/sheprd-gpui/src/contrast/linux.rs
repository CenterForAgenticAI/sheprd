//! Linux high contrast detection via the freedesktop Settings portal
//! (`org.freedesktop.portal.Settings` on the session bus).
//!
//! Reads `org.freedesktop.appearance` / `contrast` (`u32`: `0` = no preference,
//! `1` = prefer higher contrast) with a fallback to GNOME's
//! `org.gnome.desktop.a11y.interface` / `high-contrast` (`bool`) when the
//! standard key is absent, then watches `SettingChanged` off the UI thread.

use super::portal::{PortalContrast, SettingUpdate, parse_appearance_contrast};
use futures_lite::{StreamExt, future::or};
use gpui::{App, BackgroundExecutor, Global};
use oo7::zbus::{
    self, MatchRule, Message, MessageStream,
    message::Type,
    zvariant::{OwnedValue, Value},
};
use std::{
    future::Future,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub(super) const APPEARANCE_NAMESPACE: &str = "org.freedesktop.appearance";
pub(super) const APPEARANCE_KEY: &str = "contrast";
pub(super) const GNOME_A11Y_NAMESPACE: &str = "org.gnome.desktop.a11y.interface";
pub(super) const GNOME_A11Y_KEY: &str = "high-contrast";

const PORTAL_NAME: &str = "org.freedesktop.portal.Desktop"; // i18n: data
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_INTERFACE: &str = "org.freedesktop.portal.Settings"; // i18n: data
/// Queued portal signals waiting to be applied; older ones are dropped.
const QUEUED_SETTINGS: usize = 16;
/// Upper bound on each startup D-Bus round trip.
const PORTAL_TIMEOUT: Duration = Duration::from_secs(5);
/// Upper bound on nested D-Bus variant unwrapping.
const MAX_VARIANT_DEPTH: usize = 4;

static HIGH_CONTRAST: AtomicBool = AtomicBool::new(false);

struct Watching;
impl Global for Watching {}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("the settings portal could not be reached")]
    Bus(#[from] zbus::Error),
    #[error("the settings portal timed out")]
    Timeout,
    #[error("the settings portal is unavailable on this session")]
    Unavailable,
}

/// Whether the Linux desktop currently prefers higher contrast. Never blocks
/// the UI thread; defaults to `false` until the portal reports otherwise.
pub(super) fn high_contrast() -> bool {
    HIGH_CONTRAST.load(Ordering::Acquire)
}

fn store_high_contrast(flag: &AtomicBool, high: bool) -> bool {
    flag.swap(high, Ordering::AcqRel) != high
}

fn apply_system_contrast(high: bool, cx: &mut App) {
    if !store_high_contrast(&HIGH_CONTRAST, high) {
        return;
    }
    let windows = crate::window::main_window::MainWindow::all(cx);
    for handle in &windows {
        let _ = handle.update(cx, |this, _, cx| {
            this.apply_shared_theme(cx);
            this.apply_system_theme(cx);
            cx.notify();
        });
    }
    if windows.is_empty() {
        refresh_initial_appearance(cx);
    }
    crate::settings_window::themes::refresh_system_appearance(cx);
    cx.refresh_windows();
}

/// Re-resolves `InitialAppearance` off the UI thread when no main window is
/// open to reload and republish it.
fn refresh_initial_appearance(cx: &mut App) {
    let Some(appearance) = cx.try_global::<crate::app::InitialAppearance>().cloned() else {
        return;
    };
    if appearance.theme.contrast == appearance.config.contrast.or_system() {
        return;
    }
    let light = crate::app::light_appearance(cx);
    let config = appearance.config;
    let load = cx
        .background_executor()
        .spawn(async move { config.theme(light).map(|theme| (config, theme)) });
    cx.spawn(async move |cx| {
        let Ok((config, theme)) = load.await else {
            return;
        };
        cx.update(|cx| {
            let Some(mut current) = cx.try_global::<crate::app::InitialAppearance>().cloned()
            else {
                return;
            };
            if current.config.theme != config.theme
                || current.config.contrast != config.contrast
                || theme.contrast != current.config.contrast.or_system()
                || light != crate::app::light_appearance(cx)
            {
                return;
            }
            current.theme = theme;
            crate::log_window::set_appearance(&current.config, &current.theme, cx);
            cx.set_global(current);
            cx.refresh_windows();
        });
    })
    .detach();
}

struct Watcher {
    _connection: zbus::Connection,
    stream: MessageStream,
    state: PortalContrast,
}

impl Watcher {
    async fn connect(executor: &BackgroundExecutor) -> Result<(Self, bool), Error> {
        let connection = with_timeout(executor, PORTAL_TIMEOUT, zbus::Connection::session())
            .await
            .ok_or(Error::Timeout)??;
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .path(PORTAL_PATH)?
            .interface(PORTAL_INTERFACE)?
            .member("SettingChanged")? // i18n: data
            .build();
        // Subscribe before reading so a change racing the initial read is seen.
        let stream = with_timeout(
            executor,
            PORTAL_TIMEOUT,
            MessageStream::for_match_rule(rule, &connection, Some(QUEUED_SETTINGS)),
        )
        .await
        .ok_or(Error::Timeout)??;

        let mut state = PortalContrast::default();
        if let Some(value) =
            read_setting(&connection, executor, APPEARANCE_NAMESPACE, APPEARANCE_KEY).await?
            && let Some(update) = parse_setting_value(APPEARANCE_NAMESPACE, APPEARANCE_KEY, &value)
        {
            let _ = state.apply(update);
        }
        if !state.has_appearance()
            && let Some(value) =
                read_setting(&connection, executor, GNOME_A11Y_NAMESPACE, GNOME_A11Y_KEY).await?
            && let Some(update) = parse_setting_value(GNOME_A11Y_NAMESPACE, GNOME_A11Y_KEY, &value)
        {
            let _ = state.apply(update);
        }
        let initial = state.high_contrast();
        Ok((
            Self {
                _connection: connection,
                stream,
                state,
            },
            initial,
        ))
    }

    async fn next_change(&mut self) -> Option<bool> {
        while let Some(message) = self.stream.next().await {
            let Ok(message) = message else {
                continue;
            };
            if let Some(update) = parse_signal(&message)
                && let Some(high) = self.state.apply(update)
            {
                return Some(high);
            }
        }
        None
    }
}

/// Starts observing the freedesktop Settings portal off the UI thread,
/// updating the cached high-contrast flag and refreshing open windows whenever
/// the setting changes.
pub(super) fn follow(cx: &mut App) {
    if cx.has_global::<Watching>() {
        return;
    }
    cx.set_global(Watching);
    let executor = cx.background_executor().clone();
    cx.spawn(async move |cx| {
        let mut watcher = match cx
            .background_executor()
            .spawn(async move { Watcher::connect(&executor).await })
            .await
        {
            Ok((watcher, initial)) => {
                cx.update(|cx| apply_system_contrast(initial, cx));
                watcher
            }
            Err(error) => {
                tracing::debug!(error = ?error, "High Contrast portal unavailable");
                return;
            }
        };
        loop {
            let (next_watcher, next) = cx
                .background_executor()
                .spawn(async move {
                    let next = watcher.next_change().await;
                    (watcher, next)
                })
                .await;
            watcher = next_watcher;
            match next {
                Some(high) => cx.update(|cx| apply_system_contrast(high, cx)),
                None => return,
            }
        }
    })
    .detach();
}

async fn read_setting(
    connection: &zbus::Connection,
    executor: &BackgroundExecutor,
    namespace: &str,
    key: &str,
) -> Result<Option<OwnedValue>, Error> {
    let reply = match call_portal_read(connection, executor, "ReadOne", namespace, key).await? // i18n: data
    {
        Ok(reply) => Ok(reply),
        Err(error) if is_unknown_method(&error) => {
            call_portal_read(connection, executor, "Read", namespace, key).await? // i18n: data
        }
        Err(error) => Err(error),
    };
    match reply {
        Ok(reply) => Ok(reply.body().deserialize::<OwnedValue>().ok()),
        Err(error) if is_service_missing(&error) => Err(Error::Unavailable),
        Err(error) => {
            tracing::debug!(namespace, key, error = ?error, "Portal contrast setting not read");
            Ok(None)
        }
    }
}

async fn call_portal_read(
    connection: &zbus::Connection,
    executor: &BackgroundExecutor,
    method: &str,
    namespace: &str,
    key: &str,
) -> Result<Result<Message, zbus::Error>, Error> {
    with_timeout(
        executor,
        PORTAL_TIMEOUT,
        connection.call_method(
            Some(PORTAL_NAME),
            PORTAL_PATH,
            Some(PORTAL_INTERFACE),
            method,
            &(namespace, key),
        ),
    )
    .await
    .ok_or(Error::Timeout)
}

async fn with_timeout<T>(
    executor: &BackgroundExecutor,
    limit: Duration,
    work: impl Future<Output = T>,
) -> Option<T> {
    let timer = executor.timer(limit);
    or(async { Some(work.await) }, async {
        timer.await;
        None
    })
    .await
}

fn is_unknown_method(error: &zbus::Error) -> bool {
    match error {
        zbus::Error::FDO(fdo) => matches!(fdo.as_ref(), zbus::fdo::Error::UnknownMethod(_)),
        zbus::Error::MethodError(name, _, _) => {
            name.as_str() == "org.freedesktop.DBus.Error.UnknownMethod" // i18n: data
        }
        _ => false,
    }
}

fn is_service_missing(error: &zbus::Error) -> bool {
    match error {
        zbus::Error::FDO(fdo) => matches!(
            fdo.as_ref(),
            zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_)
        ),
        zbus::Error::MethodError(name, _, _) => matches!(
            name.as_str(),
            "org.freedesktop.DBus.Error.ServiceUnknown" // i18n: data
                | "org.freedesktop.DBus.Error.NameHasNoOwner" // i18n: data
        ),
        _ => false,
    }
}

/// Unwraps nested D-Bus variants (`Read` v1 double-wraps its reply; `ReadOne`
/// and `SettingChanged` do not).
fn unwrap_value<'a>(mut value: &'a Value<'a>) -> &'a Value<'a> {
    for _ in 0..MAX_VARIANT_DEPTH {
        match value {
            Value::Value(inner) => value = inner,
            _ => break,
        }
    }
    value
}

pub(super) fn parse_setting_value(
    namespace: &str,
    key: &str,
    value: &Value<'_>,
) -> Option<SettingUpdate> {
    let value = unwrap_value(value);
    match (namespace, key) {
        (APPEARANCE_NAMESPACE, APPEARANCE_KEY) => match value {
            Value::U32(raw) => Some(SettingUpdate::Appearance(parse_appearance_contrast(*raw))),
            _ => None,
        },
        (GNOME_A11Y_NAMESPACE, GNOME_A11Y_KEY) => match value {
            Value::Bool(enabled) => Some(SettingUpdate::GnomeFallback(*enabled)),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn parse_signal(message: &Message) -> Option<SettingUpdate> {
    let (namespace, key, value) = message
        .body()
        .deserialize::<(String, String, OwnedValue)>()
        .ok()?;
    parse_setting_value(&namespace, &key, &value)
}

#[cfg(test)]
mod tests;
