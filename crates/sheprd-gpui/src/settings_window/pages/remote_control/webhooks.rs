//! Webhooks (`[remote] webhooks`, `docs/webhooks-plan.md`): their switch, and
//! whether GitHub can reach this computer, as the daemon reports it. Which
//! repositories use them is in the activity bar's Webhooks section.
// i18n: migrated

mod how;

use super::{Edit, SettingsWindow, ui};
use crate::{i18n::fl, remote::Health, sidebar::ActivityPanel, window::main_window::MainWindow};
use gpui::{prelude::*, *};
use sheprd_remote_control::control::WebShareState;

/// The line under the switch: whether GitHub can reach this computer, with
/// how many `repositories` are connected, when a window knows.
pub(in crate::settings_window) fn webhooks_line(
    on: bool,
    health: &Health,
    repositories: Option<usize>,
) -> String {
    if !on {
        return fl!("settings-webhooks-off");
    }
    let Health::Running(status) = health else {
        return fl!("settings-webhooks-not-running");
    };
    match status.hooks.as_deref() {
        None | Some(WebShareState::Waiting) => fl!("settings-webhooks-waiting"),
        Some(WebShareState::NoZone { relay }) => fl!(
            "settings-webhooks-no-zone",
            relay = crate::notifications::safe_text(relay, 200)
        ),
        Some(WebShareState::Issuing { .. }) => fl!("settings-webhooks-issuing"),
        Some(WebShareState::Ready {
            warning: Some(warning),
            ..
        }) => fl!(
            "settings-webhooks-ready-warning",
            warning = crate::notifications::safe_text(warning, 400)
        ),
        Some(WebShareState::Ready { .. } | WebShareState::Relayed { .. }) => match repositories {
            Some(count) => fl!("settings-webhooks-ready", count = count),
            None => fl!("settings-webhooks-ready-only"),
        },
        Some(WebShareState::Failed { error, .. }) => fl!(
            "settings-webhooks-failed",
            error = crate::notifications::safe_text(error, 400)
        ),
    }
}

/// Repositories on this computer with a webhook on GitHub, as the first main
/// window that read it knows.
fn connected(cx: &App) -> Option<usize> {
    MainWindow::all(cx)
        .iter()
        .find_map(|window| window.read(cx).ok()?.connected_repositories())
}

impl SettingsWindow {
    pub(super) fn remote_webhooks(&self, health: &Health, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let on = self.config.remote.webhooks;
        let row = ui::row(theme, "remote-webhooks", fl!("settings-webhooks-title"))
            .description(fl!("settings-webhooks-note"))
            .control(self.webhooks_how_button(cx))
            .switch(
                ui::toggle(theme, "remote-webhooks-toggle", on, !self.busy()).when(
                    !self.busy(),
                    |toggle| {
                        toggle.on_click(cx.listener(move |this, _, _, cx| {
                            this.save_remote(Edit::Webhooks(!on), cx);
                        }))
                    },
                ),
            );
        let line = webhooks_line(on, health, connected(cx));
        // A description, which wraps, unlike a title beside a button.
        let mut state = ui::row(
            theme,
            "remote-webhooks-state",
            fl!("settings-webhooks-status"),
        )
        .description(line)
        .last();
        // With automations hidden there is no section to show.
        if on && self.config.sidebar_style.automations && !MainWindow::all(cx).is_empty() {
            state = state.control(
                ui::button(
                    theme,
                    "remote-webhooks-show",
                    fl!("settings-webhooks-show"),
                    true,
                )
                .on_click(|_, _, cx| show_repositories(cx)),
            );
        }
        ui::card(theme).mt(px(10.)).child(row).child(state)
    }
}

/// Brings the front main window forward on the Webhooks section.
fn show_repositories(cx: &mut App) {
    let Some(main) = MainWindow::all(cx).into_iter().next() else {
        return;
    };
    // Outside this window's own update, which draws the click.
    cx.defer(move |cx| {
        let _ = main.update(cx, |view, window, cx| {
            view.show_activity_panel(ActivityPanel::Webhooks, window, cx);
            window.activate_window();
        });
    });
}
