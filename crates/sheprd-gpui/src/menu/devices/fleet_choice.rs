//! The Add Device form's opt-in to let the person's other computers reach the
//! new SSH host through a relay, by merging it into this computer's fleet
//! once saved. Always unchecked at first: this computer's own SSH works
//! without it. What it does, what it adds on the host, and who can read or
//! reach what is explained in place. Disabled when host key verification is
//! skipped; with no fleet there is nobody to share with, and it says so.

use super::add_device::{Setup, Step};
use crate::SheprdWindow;
use crate::config::corners;
use crate::i18n::fl;
use gpui::{prelude::*, *};
use sheprd_client::HostKeys;

impl SheprdWindow {
    pub(super) fn render_fleet_choice(
        &self,
        setup: &Setup,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let member = crate::fleet::Fleet::member_of(cx).is_some();
        let skip = setup.host_keys == HostKeys::Skip;
        let checked = member && setup.add_to_fleet && !skip;
        // A submitted request keeps the choice it was submitted with.
        let editable = member && matches!(setup.step, Step::Form) && !skip;
        let explained = setup.fleet_explained;
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .id("device-setup-add-to-fleet")
                    .debug_selector(|| "device-setup-add-to-fleet".into())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(editable, |row| row.cursor_pointer())
                    .when(member && !editable, |row| row.opacity(0.6))
                    .when(member, |row| {
                        row.child(crate::toggles::checkbox(
                            theme,
                            self.config.ui.size + 2.,
                            checked,
                        ))
                    })
                    .child(fl!("add-device-share"))
                    .when(editable, |row| {
                        row.on_click(cx.listener(|this, _, _, cx| this.toggle_fleet_choice(cx)))
                    }),
            )
            .child(
                div()
                    .text_color(rgb(theme.subtext()))
                    .child(if member && skip {
                        fl!("add-device-add-to-fleet-unchecked")
                    } else {
                        fl!("add-device-share-detail")
                    }),
            )
            .child(
                div()
                    .id("device-setup-fleet-explain")
                    .debug_selector(|| "device-setup-fleet-explain".into())
                    .cursor_pointer()
                    .text_color(rgb(theme.primary()))
                    .hover(|link| link.underline())
                    .child(if explained {
                        fl!("add-device-share-less")
                    } else {
                        fl!("add-device-share-more")
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(setup) = &mut this.menu.add.device_setup {
                            setup.fleet_explained = !setup.fleet_explained;
                            cx.notify();
                        }
                    })),
            )
            .when(explained, |choice| {
                choice.child(self.render_fleet_explanation(member, cx))
            })
    }

    fn render_fleet_explanation(&self, member: bool, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let part = |title: String, text: String| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_color(rgb(theme.subtext())).child(text))
        };
        div()
            .debug_selector(|| "device-setup-fleet-explained".into())
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .child(part(
                fl!("add-device-share-what"),
                fl!("add-device-share-what-detail"),
            ))
            .child(part(
                fl!("add-device-share-adds"),
                fl!("add-device-share-adds-detail"),
            ))
            .child(part(
                fl!("add-device-share-private"),
                fl!("add-device-share-private-detail"),
            ))
            .child(part(
                fl!("add-device-share-access"),
                fl!("add-device-share-access-detail"),
            ))
            .when(!member, |panel| {
                panel.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(fl!("add-device-share-no-fleet"))
                        .child(
                            div()
                                .id("device-setup-fleet-settings")
                                .debug_selector(|| "device-setup-fleet-settings".into())
                                .cursor_pointer()
                                .text_color(rgb(theme.primary()))
                                .hover(|link| link.underline())
                                .child(fl!("add-device-share-settings"))
                                .on_click(cx.listener(|_, _, _, cx| {
                                    crate::settings_window::open_fleet(
                                        cx.weak_entity(),
                                        crate::settings_window::FleetPending::Nothing,
                                        cx,
                                    );
                                })),
                        ),
                )
            })
    }

    /// Ticking it shows what it means, too.
    pub(super) fn toggle_fleet_choice(&mut self, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.menu.add.device_setup else {
            return;
        };
        if !matches!(setup.step, Step::Form) || setup.host_keys == HostKeys::Skip {
            return;
        }
        setup.add_to_fleet = !setup.add_to_fleet;
        setup.fleet_explained |= setup.add_to_fleet;
        cx.notify();
    }
}
