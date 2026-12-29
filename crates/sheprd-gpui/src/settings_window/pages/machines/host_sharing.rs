//! Settings > Virtual machines: opens the app that shares this Mac itself.
// i18n: migrated
use crate::{
    i18n::fl,
    machine::broker::host_sharing,
    settings_window::{SettingsWindow, ui},
};
use gpui::{Context, prelude::*};

impl SettingsWindow {
    pub(super) fn render_host_sharing(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let bundled = self.machines.external.status.host_sharing.is_some();
        let open = ui::button(
            &self.theme,
            "machine-host-sharing-open",
            fl!("settings-machines-host-sharing-open"),
            bundled,
        )
        .when(bundled, |button| {
            button.on_click(cx.listener(|this, _, _, cx| this.open_host_sharing(cx)))
        });
        ui::row(
            &self.theme,
            "machine-host-sharing",
            fl!("settings-machines-host-sharing"),
        )
        .description(if bundled {
            fl!("settings-machines-host-sharing-description")
        } else {
            fl!("settings-machines-host-sharing-missing")
        })
        .control(open)
    }

    fn open_host_sharing(&mut self, cx: &mut Context<Self>) {
        let Some(app) = self.machines.external.status.host_sharing.clone() else {
            return;
        };
        self.machines.external.status_notice = None;
        self.machines.external.status_error = None;
        cx.notify();
        let work = cx
            .background_executor()
            .spawn(async move { host_sharing::open(&app) });
        cx.spawn(async move |this, cx| {
            let Err(error) = work.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.machines.external.status_error = Some(error.to_string());
                cx.notify();
            });
        })
        .detach();
    }
}
