//! The app's side of `keep_running`: it holds a lock while it runs and marks
//! a quit the user asked for, which is how `sheprd-notify` knows whether to
//! start it again (`sheprd_notify::keep`), and has the service set up or
//! removed when the setting changes.

use gpui::{App, Global};
use std::sync::atomic::{AtomicBool, Ordering};

/// Set when a signal or a failed start ends the app, not the user.
static NOT_THE_USERS: AtomicBool = AtomicBool::new(false);

/// The quit about to happen is not one the user asked for, so the app may be
/// started again after it.
pub(crate) fn not_the_users_quit() {
    NOT_THE_USERS.store(true, Ordering::Relaxed);
}

struct Following {
    wanted: bool,
    _settings: gpui::Task<()>,
}

impl Global for Following {}

/// Only the user's own primary app calls this.
pub(crate) fn install(cx: &mut App) {
    let Some(dir) = crate::preferences::state_dir() else {
        return;
    };
    let held = dir.clone();
    // Waits for an app that is still exiting, then holds the lock for the
    // life of the process.
    let spawned = std::thread::Builder::new()
        .name("app-running".into())
        .spawn(move || match sheprd_notify::keep::Running::hold(&held) {
            Ok(running) => std::mem::forget(running),
            Err(error) => {
                tracing::warn!(%error, "Cannot say that Sheprd runs; it may be started twice")
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "Cannot say that Sheprd runs; it may be started twice");
    }
    cx.on_app_quit(move |_| {
        if !NOT_THE_USERS.load(Ordering::Relaxed)
            && let Err(error) = sheprd_notify::keep::note_quit(&dir)
        {
            tracing::warn!(%error, "Cannot note the quit; Sheprd may be started again");
        }
        async {}
    })
    .detach();
    // The service is set up at launch with the notifications'; this follows
    // later changes.
    let wanted = cx
        .global::<crate::app::InitialAppearance>()
        .config
        .keep_running;
    let settings = crate::config::watch::follow(
        cx,
        "keep_running",
        |config| config.keep_running,
        |cx, wanted| {
            let following = cx.global_mut::<Following>();
            if std::mem::replace(&mut following.wanted, wanted) != wanted {
                crate::window::system_notifications::sync_service(cx);
            }
        },
    );
    cx.set_global(Following {
        wanted,
        _settings: settings,
    });
}
