//! The Add Device form's opt-in to merge the new SSH host into this
//! computer's fleet once saved: shown unchecked by default whenever this
//! computer is a live fleet member, and disabled when host key verification
//! is skipped.

use super::add_device::{Setup, Step};
use crate::SheprdWindow;
use crate::i18n::fl;
use gpui::{prelude::*, *};
use sheprd_client::HostKeys;

impl SheprdWindow {
    pub(super) fn render_fleet_choice(
        &self,
        setup: &Setup,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        crate::fleet::Fleet::member_of(cx)?;
        let theme = &self.theme;
        let skip = setup.host_keys == HostKeys::Skip;
        let checked = setup.add_to_fleet && !skip;
        // A submitted request keeps the choice it was submitted with.
        let editable = matches!(setup.step, Step::Form) && !skip;
        Some(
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
                        .when(!editable, |row| row.opacity(0.6))
                        .child(crate::toggles::checkbox(
                            theme,
                            self.config.ui.size + 2.,
                            checked,
                        ))
                        .child(fl!("add-device-add-to-fleet"))
                        .when(editable, |row| {
                            row.on_click(cx.listener(|this, _, _, cx| this.toggle_fleet_choice(cx)))
                        }),
                )
                .when(skip || checked, |choice| {
                    choice.child(div().text_color(rgb(theme.subtext())).child(if skip {
                        fl!("add-device-add-to-fleet-unchecked")
                    } else {
                        fl!("add-device-add-to-fleet-description")
                    }))
                }),
        )
    }

    pub(super) fn toggle_fleet_choice(&mut self, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.menu.add.device_setup else {
            return;
        };
        if !matches!(setup.step, Step::Form) || setup.host_keys == HostKeys::Skip {
            return;
        }
        setup.add_to_fleet = !setup.add_to_fleet;
        cx.notify();
    }
}
