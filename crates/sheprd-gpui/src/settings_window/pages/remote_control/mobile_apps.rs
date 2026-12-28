//! Where to get the phone apps, under the Pair card: a phone needs one
//! before it can pair. Both open pages on `sheprd.org`, which carry the
//! current TestFlight invite and the steps to join the Google Play beta.
// i18n: migrated

use super::{SettingsWindow, ui};
use crate::{
    i18n::fl,
    remote::dialog::{ANDROID_APP, IPHONE_APP},
};
use gpui::{prelude::*, *};

impl SettingsWindow {
    pub(super) fn remote_mobile_apps(&self) -> Div {
        let theme = &self.theme;
        let link = |id: &'static str, label: String, url: &'static str| {
            ui::button(theme, id, label, true).on_click(move |_, _, cx| cx.open_url(url))
        };
        ui::card(theme).child(
            ui::row(
                theme,
                "remote-mobile-apps",
                fl!("settings-remote-mobile-apps"),
            )
            .description(fl!("settings-remote-mobile-apps-description"))
            .last()
            .stacked()
            .control(link(
                "remote-mobile-apps-ios",
                fl!("settings-remote-mobile-apps-ios"),
                IPHONE_APP,
            ))
            .control(link(
                "remote-mobile-apps-android",
                fl!("settings-remote-mobile-apps-android"),
                ANDROID_APP,
            )),
        )
    }
}
