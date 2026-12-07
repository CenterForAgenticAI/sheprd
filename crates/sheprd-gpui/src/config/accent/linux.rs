//! The Linux desktop accent color from the Freedesktop Settings portal
//! (`org.freedesktop.portal.Settings`), namespace `org.freedesktop.appearance`,
//! key `accent-color`.
//!
//! All D-Bus I/O runs on GPUI's background executor and updates an atomic
//! cache so [`super::Accent::color`] never blocks the UI thread.

use std::sync::atomic::{AtomicU32, Ordering};

/// Sentinel value indicating no cached system accent color. Valid packed RGB
/// values occupy `0x0000_0000..=0x00ff_ffff`, so `u32::MAX` never collides.
const UNSET: u32 = u32::MAX;
const RGB_MASK: u32 = 0xff_ffff;

/// Lock-free cache of the latest desktop accent color (`0x00RRGGBB`), or
/// [`UNSET`] when unavailable/unset.
pub(super) struct AccentCache(AtomicU32);

impl AccentCache {
    pub(super) const fn new() -> Self {
        Self(AtomicU32::new(UNSET))
    }

    pub(super) fn get(&self) -> Option<u32> {
        let raw = self.0.load(Ordering::Relaxed);
        (raw <= RGB_MASK).then_some(raw)
    }

    /// Stores `color` and returns `true` when the cached value changed.
    pub(super) fn set(&self, color: Option<u32>) -> bool {
        let next = color.map_or(UNSET, |rgb| rgb & RGB_MASK);
        self.0.swap(next, Ordering::Relaxed) != next
    }
}

#[cfg(target_os = "linux")]
static CACHE: AccentCache = AccentCache::new();

/// The cached Linux desktop accent as packed `0xRRGGBB`, or `None` when
/// unavailable or unset. Never blocks the UI thread.
#[cfg(target_os = "linux")]
pub(super) fn accent() -> Option<u32> {
    CACHE.get()
}

/// Packs sRGB components in `0.0..=1.0` into `0x00RRGGBB`.
///
/// Per the XDG Desktop Portal `org.freedesktop.appearance` specification, any
/// component outside `0.0..=1.0` (including NaN or infinity) indicates no
/// accent preference and must be ignored.
pub(super) fn pack_rgb(red: f64, green: f64, blue: f64) -> Option<u32> {
    let channel = |component: f64| -> Option<u32> {
        (component.is_finite() && (0.0..=1.0).contains(&component))
            .then(|| (component * 255.0).round().clamp(0.0, 255.0) as u32)
    };
    let r = channel(red)?;
    let g = channel(green)?;
    let b = channel(blue)?;
    Some((r << 16) | (g << 8) | b)
}

/// Propagates a new desktop accent color to open windows and shared appearance
/// globals when `accent = "system"` is active, then refreshes all windows.
pub(super) fn apply_system_accent(accent: Option<u32>, cx: &mut gpui::App) {
    crate::settings_window::refresh_system_accent(accent, cx);
    if let Some(mut appearance) = cx.try_global::<crate::app::InitialAppearance>().cloned()
        && appearance.config.accent == super::Accent::System
        && appearance.theme.system_accent != accent
    {
        appearance.theme = appearance.theme.with_accent(accent);
        cx.set_global(appearance);
    }
    if let Some(appearance) = cx.try_global::<crate::log_window::Appearance>().cloned()
        && appearance.config.accent == super::Accent::System
        && appearance.theme.system_accent != accent
    {
        let theme = appearance.theme.with_accent(accent);
        crate::log_window::set_appearance(&appearance.config, &theme, cx);
    }
    for handle in crate::window::main_window::MainWindow::all(cx) {
        let _ = handle.update(cx, |view, _, cx| {
            if view.config.accent == super::Accent::System && view.theme.system_accent != accent {
                view.theme = view.theme.clone().with_accent(accent);
                cx.notify();
            }
        });
    }
    cx.refresh_windows();
}

/// Follows `org.freedesktop.appearance` / `accent-color` via the Freedesktop
/// Settings portal on the session D-Bus.
#[cfg(target_os = "linux")]
pub(super) fn follow(cx: &mut gpui::App) {
    portal::follow(cx);
}

#[cfg(target_os = "linux")]
mod portal {
    use super::{CACHE, apply_system_accent, pack_rgb};
    use futures_lite::{StreamExt, future::or};
    use gpui::{App, BackgroundExecutor};
    use oo7::zbus::{
        self, MatchRule, Message, MessageStream,
        message::Type,
        zvariant::{OwnedValue, Value},
    };
    use std::{future::Future, time::Duration};

    pub(super) const APPEARANCE_NAMESPACE: &str = "org.freedesktop.appearance";
    pub(super) const ACCENT_COLOR_KEY: &str = "accent-color";

    const PORTAL_NAME: &str = "org.freedesktop.portal.Desktop"; // i18n: data
    const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
    const PORTAL_INTERFACE: &str = "org.freedesktop.portal.Settings"; // i18n: data
    /// Queued portal signals waiting to be applied; older ones are dropped.
    const QUEUED_SETTINGS: usize = 16;
    /// Upper bound on each startup D-Bus round trip.
    const PORTAL_TIMEOUT: Duration = Duration::from_secs(5);
    /// Upper bound on nested D-Bus variant unwrapping.
    const MAX_VARIANT_DEPTH: usize = 4;

    #[derive(Debug, thiserror::Error)]
    enum Error {
        #[error("the settings portal could not be reached")]
        Bus(#[from] zbus::Error),
        #[error("the settings portal timed out")]
        Timeout,
        #[error("the settings portal is unavailable on this session")]
        Unavailable,
    }

    struct Watcher {
        _connection: zbus::Connection,
        stream: MessageStream,
    }

    impl Watcher {
        async fn connect(executor: &BackgroundExecutor) -> Result<(Self, Option<u32>), Error> {
            let connection = with_timeout(executor, PORTAL_TIMEOUT, zbus::Connection::session())
                .await
                .ok_or(Error::Timeout)??;
            let rule = MatchRule::builder()
                .msg_type(Type::Signal)
                .path(PORTAL_PATH)?
                .interface(PORTAL_INTERFACE)?
                .member("SettingChanged")? // i18n: data
                .arg(0, APPEARANCE_NAMESPACE)?
                .arg(1, ACCENT_COLOR_KEY)?
                .build();
            // Subscribe before reading so a change racing the initial read is seen.
            let stream = with_timeout(
                executor,
                PORTAL_TIMEOUT,
                MessageStream::for_match_rule(rule, &connection, Some(QUEUED_SETTINGS)),
            )
            .await
            .ok_or(Error::Timeout)??;

            let initial = read_setting(&connection, executor)
                .await?
                .and_then(|value| {
                    parse_setting_value(APPEARANCE_NAMESPACE, ACCENT_COLOR_KEY, &value)
                })
                .flatten();

            Ok((
                Self {
                    _connection: connection,
                    stream,
                },
                initial,
            ))
        }

        async fn next_change(&mut self) -> Option<Option<u32>> {
            while let Some(message) = self.stream.next().await {
                let Ok(message) = message else {
                    continue;
                };
                if let Some(color) = parse_signal(&message) {
                    return Some(color);
                }
            }
            None
        }
    }

    pub(super) fn follow(cx: &mut App) {
        let executor = cx.background_executor().clone();
        cx.spawn(async move |cx| {
            let mut watcher = match cx
                .background_executor()
                .spawn(async move { Watcher::connect(&executor).await })
                .await
            {
                Ok((watcher, initial)) => {
                    if CACHE.set(initial) {
                        cx.update(|cx| apply_system_accent(initial, cx));
                    }
                    watcher
                }
                Err(error) => {
                    tracing::debug!(error = ?error, "System accent portal unavailable");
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
                    Some(color) => {
                        if CACHE.set(color) {
                            cx.update(|cx| apply_system_accent(color, cx));
                        }
                    }
                    None => return,
                }
            }
        })
        .detach();
    }

    async fn read_setting(
        connection: &zbus::Connection,
        executor: &BackgroundExecutor,
    ) -> Result<Option<OwnedValue>, Error> {
        let reply = match call_portal_read(connection, executor, "ReadOne").await? // i18n: data
        {
            Ok(reply) => Ok(reply),
            Err(error) if is_unknown_method(&error) => {
                call_portal_read(connection, executor, "Read").await? // i18n: data
            }
            Err(error) => Err(error),
        };
        match reply {
            Ok(reply) => Ok(reply.body().deserialize::<OwnedValue>().ok()),
            Err(error) if is_service_missing(&error) => Err(Error::Unavailable),
            Err(error) => {
                tracing::debug!(error = ?error, "Portal accent-color setting not read");
                Ok(None)
            }
        }
    }

    async fn call_portal_read(
        connection: &zbus::Connection,
        executor: &BackgroundExecutor,
        method: &str,
    ) -> Result<Result<Message, zbus::Error>, Error> {
        with_timeout(
            executor,
            PORTAL_TIMEOUT,
            connection.call_method(
                Some(PORTAL_NAME),
                PORTAL_PATH,
                Some(PORTAL_INTERFACE),
                method,
                &(APPEARANCE_NAMESPACE, ACCENT_COLOR_KEY),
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

    /// Unwraps nested D-Bus variants (`Read` v1 double-wraps its reply;
    /// `ReadOne` and `SettingChanged` do not).
    fn unwrap_value<'a>(mut value: &'a Value<'a>) -> &'a Value<'a> {
        for _ in 0..MAX_VARIANT_DEPTH {
            match value {
                Value::Value(inner) => value = inner,
                _ => break,
            }
        }
        value
    }

    /// Parses an `org.freedesktop.appearance` / `accent-color` value.
    ///
    /// Returns:
    /// - `None` when the key does not match or the payload is not a `(ddd)`
    ///   struct (ignore unrelated or malformed updates).
    /// - `Some(Some(rgb))` for a valid in-range sRGB triple.
    /// - `Some(None)` for a `(ddd)` struct with any out-of-range or non-finite
    ///   component, which per spec means the accent preference is unset.
    pub(super) fn parse_setting_value(
        namespace: &str,
        key: &str,
        value: &Value<'_>,
    ) -> Option<Option<u32>> {
        if namespace != APPEARANCE_NAMESPACE || key != ACCENT_COLOR_KEY {
            return None;
        }
        let value = unwrap_value(value);
        let Value::Structure(structure) = value else {
            return None;
        };
        let [Value::F64(red), Value::F64(green), Value::F64(blue)] = structure.fields() else {
            return None;
        };
        Some(pack_rgb(*red, *green, *blue))
    }

    pub(super) fn parse_signal(message: &Message) -> Option<Option<u32>> {
        let (namespace, key, value) = message
            .body()
            .deserialize::<(String, String, OwnedValue)>()
            .ok()?;
        parse_setting_value(&namespace, &key, &value)
    }
}

#[cfg(test)]
mod tests;
