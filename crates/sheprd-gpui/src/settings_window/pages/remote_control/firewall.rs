//! The row for a firewall that keeps devices from the remote control port:
//! what is in the way, and the change Sheprd can make or the person has to.

use super::{SettingsWindow, ui};
use crate::{
    config::Theme,
    i18n::fl,
    remote::{
        Supervisor,
        supervisor::{Notice, filtered_note},
    },
};
use gpui::{Context, prelude::*};
use sheprd_remote_control::app::firewalld::Error;

pub(super) fn row(
    theme: &Theme,
    notice: &Notice,
    port: u16,
    busy: bool,
    cx: &mut Context<SettingsWindow>,
) -> ui::Row {
    let blocked = |port: u16| fl!("settings-remote-lan-blocked", port = port.to_string());
    let changed = || ui::row(theme, "remote-firewalld", fl!("settings-remote-firewalld"));
    let error =
        |error: &dyn std::error::Error| crate::notifications::safe_text(&error.to_string(), 300);
    let mut action = fl!("settings-remote-retry");
    let mut lan = None;
    // A failed change says what the firewall answered; a declined one says
    // what is missing and how to ask again.
    let row = match notice {
        // Sheprd cannot change this one, only stop warning of it.
        Notice::Filtered(found) => {
            return ui::row(theme, "remote-lan-filtered", blocked(found.port))
                .description(filtered_note(found))
                .control(
                    ui::button(
                        theme,
                        "remote-lan-dismiss",
                        fl!("settings-remote-lan-dismiss"),
                        true,
                    )
                    .on_click(cx.listener(|_, _, _, cx| {
                        Supervisor::dismiss_lan(cx);
                    })),
                );
        }
        Notice::Blocked(rule, failure) => {
            action = fl!("settings-remote-lan-allow");
            lan = Some(*rule);
            let mut detail = fl!(
                "settings-remote-lan-note",
                subnet = rule.subnet().to_string()
            );
            if let Some(failure) = failure {
                detail.push(' ');
                detail.push_str(&error(failure));
            }
            ui::row(theme, "remote-lan-blocked", blocked(rule.port())).description(detail)
        }
        Notice::Failed(failure) => changed().description(match failure.as_ref() {
            Error::Nixos { .. } => fl!("settings-remote-nixos-failed", error = error(failure)),
            _ => fl!(
                "settings-remote-firewalld-note",
                error = error(failure),
                port = port.to_string(),
            ),
        }),
        Notice::Declined => changed().description(fl!("settings-remote-firewalld-declined")),
    };
    row.control(
        ui::button(theme, "remote-firewalld-retry", action, !busy).when(!busy, |button| {
            button.on_click(cx.listener(move |_, _, _, cx| match lan {
                Some(rule) => Supervisor::allow_lan(rule, cx),
                None => Supervisor::retry(cx),
            }))
        }),
    )
}
