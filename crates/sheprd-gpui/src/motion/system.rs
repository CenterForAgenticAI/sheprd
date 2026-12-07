//! The system's Reduce Motion setting, passed on to GPUI's own switch
//! ([`gpui::App::set_reduce_motion`]). While it is on, every GPUI animation
//! draws at rest: a repeating one on its first frame, a one-shot one at its
//! end, and neither asks for further frames. Views that draw their own motion
//! read [`gpui::App::reduce_motion`] to rest as well.

use gpui::App;

/// Follows the system setting from now on: reads it once, then again each
/// time the system says it changed. Reads macOS and Linux; other platforms
/// leave the setting untouched.
pub(crate) fn follow(cx: &mut App) {
    #[cfg(target_os = "macos")]
    {
        macos::follow(cx);
        super::power::follow(cx);
    }
    #[cfg(target_os = "linux")]
    {
        linux::follow(cx);
        super::power::follow(cx);
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = cx;
}

/// System Settings > Accessibility > Display > Reduce motion.
#[cfg(target_os = "macos")]
mod macos {
    // Observing a workspace notification needs a block AppKit calls back.
    #![allow(unsafe_code)]

    use block2::RcBlock;
    use gpui::App;
    use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
    use objc2_foundation::{NSNotification, NSOperationQueue};
    use std::ptr::NonNull;

    fn reduced() -> bool {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }

    pub(super) fn follow(cx: &mut App) {
        super::super::power::set_system(reduced(), cx);
        let app = cx.to_async();
        let changed = RcBlock::new(move |_: NonNull<NSNotification>| {
            // AppKit calls this from the run loop. Handing the change to
            // GPUI's executor applies it in GPUI's own turn, never while the
            // app is already borrowed.
            let update = app.clone();
            app.foreground_executor()
                .spawn(async move {
                    update.update(|cx| super::super::power::set_system(reduced(), cx))
                })
                .detach();
        });
        // AppKit posts this when any display accessibility option changes,
        // Reduce Motion among them.
        // SAFETY: a nil object matches the workspace's own posts. The main
        // queue runs the block on the main thread, where GPUI's executor and
        // AsyncApp belong; the center keeps a copy of the block.
        let observer = unsafe {
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .addObserverForName_object_queue_usingBlock(
                    Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                    None,
                    Some(&NSOperationQueue::mainQueue()),
                    &changed,
                )
        };
        // The app follows the setting for as long as it runs.
        std::mem::forget(observer);
    }
}

/// Portal namespaces, keys, and state combining GNOME and KDE Reduce Motion
/// preferences. Kept independent of D-Bus so state transitions and text
/// parsing test on every platform.
#[cfg(any(target_os = "linux", test))]
mod portal {
    pub(super) const GNOME_NAMESPACE: &str = "org.gnome.desktop.interface";
    pub(super) const GNOME_KEY: &str = "enable-animations";
    pub(super) const KDE_NAMESPACE: &str = "org.kde.kdeglobals.KDE"; // i18n: data
    pub(super) const KDE_KEY: &str = "AnimationDurationFactor"; // i18n: data

    /// A parsed Reduce Motion update from one desktop setting key.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum SettingUpdate {
        Gnome(bool),
        Kde(bool),
    }

    /// Last known Reduce Motion state from GNOME and KDE portal keys.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(super) struct PortalMotion {
        gnome_reduced: Option<bool>,
        kde_reduced: Option<bool>,
    }

    impl PortalMotion {
        pub(super) fn reduced(self) -> bool {
            self.gnome_reduced.unwrap_or(false) || self.kde_reduced.unwrap_or(false)
        }

        /// Applies `update` and returns the new effective state when it
        /// changed.
        pub(super) fn apply(&mut self, update: SettingUpdate) -> Option<bool> {
            let before = self.reduced();
            match update {
                SettingUpdate::Gnome(reduced) => self.gnome_reduced = Some(reduced),
                SettingUpdate::Kde(reduced) => self.kde_reduced = Some(reduced),
            }
            let after = self.reduced();
            (before != after).then_some(after)
        }
    }

    /// Parses KDE's `AnimationDurationFactor` string value (`"0"` / `"0.0"` =>
    /// reduced motion).
    pub(super) fn kde_factor_str(raw: &str) -> Option<bool> {
        let factor = raw.trim().parse::<f64>().ok()?;
        factor.is_finite().then_some(factor == 0.0)
    }
}

/// Freedesktop Settings portal (`org.freedesktop.portal.Settings`) on the
/// session bus: GNOME's `enable-animations` and KDE's `AnimationDurationFactor`.
#[cfg(target_os = "linux")]
mod linux {
    use super::portal::{
        GNOME_KEY, GNOME_NAMESPACE, KDE_KEY, KDE_NAMESPACE, PortalMotion, SettingUpdate,
        kde_factor_str,
    };
    use futures_lite::{StreamExt, future::or};
    use gpui::{App, BackgroundExecutor};
    use oo7::zbus::{
        self, MatchRule, Message, MessageStream,
        message::Type,
        zvariant::{OwnedValue, Value},
    };
    use std::{future::Future, time::Duration};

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
        state: PortalMotion,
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

            let mut state = PortalMotion::default();
            for (namespace, key) in [(GNOME_NAMESPACE, GNOME_KEY), (KDE_NAMESPACE, KDE_KEY)] {
                if let Some(value) = read_setting(&connection, executor, namespace, key).await?
                    && let Some(update) = parse_setting_value(namespace, key, &value)
                {
                    let _ = state.apply(update);
                }
            }
            let initial = state.reduced();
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
                    && let Some(reduced) = self.state.apply(update)
                {
                    return Some(reduced);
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
                    if initial {
                        cx.update(|cx| super::super::power::set_system(true, cx));
                    }
                    watcher
                }
                Err(error) => {
                    tracing::debug!(error = ?error, "Reduce Motion portal unavailable");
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
                    Some(reduced) => cx.update(|cx| super::super::power::set_system(reduced, cx)),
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
                tracing::debug!(namespace, key, error = ?error, "Portal setting not read");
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

    pub(super) fn parse_setting_value(
        namespace: &str,
        key: &str,
        value: &Value<'_>,
    ) -> Option<SettingUpdate> {
        let value = unwrap_value(value);
        match (namespace, key) {
            (GNOME_NAMESPACE, GNOME_KEY) => match value {
                Value::Bool(enabled) => Some(SettingUpdate::Gnome(!enabled)),
                _ => None,
            },
            (KDE_NAMESPACE, KDE_KEY) => match value {
                Value::Str(raw) => kde_factor_str(raw.as_str()).map(SettingUpdate::Kde),
                Value::F64(factor) => factor
                    .is_finite()
                    .then_some(SettingUpdate::Kde(*factor == 0.0)),
                Value::U8(n) => Some(SettingUpdate::Kde(*n == 0)),
                Value::I16(n) => Some(SettingUpdate::Kde(*n == 0)),
                Value::U16(n) => Some(SettingUpdate::Kde(*n == 0)),
                Value::I32(n) => Some(SettingUpdate::Kde(*n == 0)),
                Value::U32(n) => Some(SettingUpdate::Kde(*n == 0)),
                Value::I64(n) => Some(SettingUpdate::Kde(*n == 0)),
                Value::U64(n) => Some(SettingUpdate::Kde(*n == 0)),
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
}

#[cfg(test)]
mod tests;
