//! Where to get the phone apps, under the Pair card: a phone needs one
//! before it can pair.
// i18n: migrated

use super::{SettingsWindow, ui};
use crate::{direction::Logical, i18n::fl, remote::MobileApp};
use gpui::{prelude::*, *};

impl SettingsWindow {
    pub(super) fn remote_mobile_apps(&self) -> Div {
        let theme = &self.theme;
        // Side by side, sharing the width; one under the other when narrow.
        let badges = div()
            .w_full()
            .row()
            .flex_wrap()
            .gap(px(8.))
            .child(
                MobileApp::Iphone
                    .badge(
                        "remote-mobile-apps-ios",
                        fl!("settings-remote-mobile-apps-ios"),
                        fl!("settings-remote-mobile-apps-ios-note"),
                    )
                    .flex_1()
                    .min_w(px(190.)),
            )
            .child(
                MobileApp::Android
                    .badge(
                        "remote-mobile-apps-android",
                        fl!("settings-remote-mobile-apps-android"),
                        fl!("settings-remote-mobile-apps-android-note"),
                    )
                    .flex_1()
                    .min_w(px(190.)),
            );
        ui::card(theme).child(
            ui::row(
                theme,
                "remote-mobile-apps",
                fl!("settings-remote-mobile-apps"),
            )
            .description(fl!("settings-remote-mobile-apps-description"))
            .last()
            .stacked()
            .control(badges),
        )
    }
}
