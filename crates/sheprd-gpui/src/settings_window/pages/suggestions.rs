//! The Notifications page's Suggestions section: whether the app suggests
//! what to do next, and which kinds.
// i18n: migrated
use super::{SettingsWindow, ui};
use crate::{config::preferences::Preference, i18n::fl, suggestions::Switch};
use gpui::{prelude::*, *};

impl SettingsWindow {
    pub(super) fn suggestions_settings(&self, cx: &mut Context<Self>) -> [AnyElement; 2] {
        let theme = &self.theme;
        let config = &self.config.suggestions;
        let enabled = config.enabled;
        let row = |id: &'static str,
                   toggle: &'static str,
                   title: String,
                   description: String,
                   switch: Switch,
                   cx: &mut Context<Self>| {
            let on = switch.get(config);
            ui::row(theme, id, title)
                .tag(ui::Source::Sheprd)
                .description(description)
                .switch(self.preference_toggle(
                    toggle,
                    on,
                    Preference::Suggestions(switch, !on),
                    cx,
                ))
        };
        let mut card = ui::card(theme).child(row(
            "notif-suggestions-enabled",
            "notif-suggestions-enabled-toggle",
            fl!("settings-suggestions-enabled"),
            fl!("settings-suggestions-enabled-description"),
            Switch::Enabled,
            cx,
        ));
        if enabled {
            card = card
                .child(row(
                    "notif-suggestions-away",
                    "notif-suggestions-away-toggle",
                    fl!("settings-suggestions-away"),
                    fl!("settings-suggestions-away-description"),
                    Switch::Away,
                    cx,
                ))
                .child(row(
                    "notif-suggestions-usage",
                    "notif-suggestions-usage-toggle",
                    fl!("settings-suggestions-usage"),
                    fl!("settings-suggestions-usage-description"),
                    Switch::UsageSpike,
                    cx,
                ))
                .child(row(
                    "notif-suggestions-commands",
                    "notif-suggestions-commands-toggle",
                    fl!("settings-suggestions-commands"),
                    fl!("settings-suggestions-commands-description"),
                    Switch::Commands,
                    cx,
                ));
        }
        [
            ui::section(
                theme,
                &fl!("settings-suggestions-section"),
                Some(ui::Source::Sheprd),
            )
            .into_any_element(),
            card.into_any_element(),
        ]
    }
}
