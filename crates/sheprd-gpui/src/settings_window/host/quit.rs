//! Quitting while a host's change is on its way. GPUI gives quit handlers
//! 200 ms, enough for a local file but not for a host, so the quit waits.
// i18n: migrated
use super::super::{SettingsWindow, open::SettingsWindowHandle};
use crate::i18n::fl;
use gpui::*;
use std::time::Duration;

const POLL: Duration = Duration::from_millis(50);

/// What a quit does about a host's unsent change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::settings_window) enum Quit {
    #[default]
    Idle,
    /// Held until the change was sent.
    Waiting,
    /// Asked for again meanwhile, so it goes without waiting.
    Leaving,
}

/// Holds a quit back while Settings still has something to send to a host,
/// then quits. A change that cannot be saved cancels the quit, so the person
/// sees why; quitting again while it waits leaves at once.
pub(crate) fn hold_quit(cx: &mut App) -> bool {
    let state = cx.default_global::<SettingsWindowHandle>();
    if state.quit != Quit::Idle {
        state.quit = Quit::Leaving;
        return false;
    }
    let Some(handle) = state.window else {
        return false;
    };
    let held = handle
        .update(cx, |view, window, cx| view.finish_for_quit(window, cx))
        .unwrap_or(false);
    if !held {
        return false;
    }
    cx.default_global::<SettingsWindowHandle>().quit = Quit::Waiting;
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(POLL).await;
            // An error means the window closed: everything was sent.
            let waiting = handle.read_with(cx, |view, _| view.closing.is_some());
            if matches!(waiting, Ok(true)) {
                continue;
            }
            cx.update(|cx| {
                let quit = &mut cx.default_global::<SettingsWindowHandle>().quit;
                let asked = std::mem::take(quit) == Quit::Waiting;
                if asked && waiting.is_err() {
                    crate::machine::request_quit(cx);
                }
            });
            return;
        }
    })
    .detach();
    true
}

impl SettingsWindow {
    /// Closes a host's window once it has sent everything. `false` when
    /// nothing is left to send.
    fn finish_for_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(host) = &self.host else {
            return false;
        };
        let status = fl!("settings-host-quitting", host = host.label());
        if self.should_close(window, cx) || self.closing.is_none() {
            return false;
        }
        self.status = Some(status);
        window.activate_window();
        cx.notify();
        true
    }
}
