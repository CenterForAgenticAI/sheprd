//! The web share (`[remote] web_share`, `docs/web-share-plan.md`): its
//! switch, and where it stands as the daemon reports it, with its address
//! to copy once it serves. Saving restarts the daemon with or without
//! `--web-share`, as any `[remote]` change does.
// i18n: migrated

use super::{Edit, SettingsWindow, ui};
use crate::{i18n::fl, remote::Health};
use gpui::{prelude::*, *};
use sheprd_remote_control::control::WebShareState;

/// The line under the switch: where the web share stands.
pub(in crate::settings_window) fn web_share_line(on: bool, health: &Health) -> String {
    if !on {
        return fl!("settings-web-share-off");
    }
    let Health::Running(status) = health else {
        return fl!("settings-web-share-not-running");
    };
    match status.web.as_deref() {
        None | Some(WebShareState::Waiting) => fl!("settings-web-share-waiting"),
        Some(WebShareState::NoZone { relay }) => fl!(
            "settings-web-share-no-zone",
            relay = crate::notifications::safe_text(relay, 200)
        ),
        Some(WebShareState::Issuing { url }) => fl!(
            "settings-web-share-issuing",
            url = crate::notifications::safe_text(url, 300)
        ),
        Some(WebShareState::Ready {
            url,
            warning: Some(warning),
            ..
        }) => fl!(
            "settings-web-share-ready-warning",
            url = crate::notifications::safe_text(url, 300),
            warning = crate::notifications::safe_text(warning, 400)
        ),
        Some(WebShareState::Ready { url, .. }) => fl!(
            "settings-web-share-ready",
            url = crate::notifications::safe_text(url, 300)
        ),
        // Webhooks alone: a web share never says it.
        Some(WebShareState::Relayed { .. }) => fl!("settings-web-share-waiting"),
        Some(WebShareState::Failed { error, .. }) => fl!(
            "settings-web-share-failed",
            error = crate::notifications::safe_text(error, 400)
        ),
    }
}

/// The share's address once it serves, to copy.
fn ready_url(health: &Health) -> Option<String> {
    let Health::Running(status) = health else {
        return None;
    };
    match status.web.as_deref() {
        Some(WebShareState::Ready { url, .. }) => Some(url.clone()),
        _ => None,
    }
}

impl SettingsWindow {
    pub(super) fn remote_web_share(&self, health: &Health, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let on = self.config.remote.web_share;
        let row = ui::row(theme, "remote-web-share", fl!("settings-web-share-title"))
            .description(fl!("settings-web-share-note"))
            .switch(
                ui::toggle(theme, "remote-web-share-toggle", on, !self.busy()).when(
                    !self.busy(),
                    |toggle| {
                        toggle.on_click(cx.listener(move |this, _, _, cx| {
                            this.save_remote(Edit::WebShare(!on), cx);
                        }))
                    },
                ),
            );
        let mut state = ui::row(theme, "remote-web-share-state", web_share_line(on, health)).last();
        if let Some(url) = ready_url(health).filter(|_| on) {
            state = state.control(
                ui::button(
                    theme,
                    "remote-web-share-copy",
                    fl!("settings-web-share-copy"),
                    true,
                )
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))
                }),
            );
        }
        ui::card(theme).mt(px(10.)).child(row).child(state)
    }
}
