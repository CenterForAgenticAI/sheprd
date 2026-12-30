//! Settings > Virtual machines: opens the app that shares this Mac itself.
// i18n: migrated
use crate::{
    i18n::fl,
    machine::broker::host_sharing,
    settings_window::{SettingsWindow, ui},
};
use gpui::{Context, prelude::*};

impl SettingsWindow {
    /// Whether this copy lacks the app, once that was looked for.
    pub(super) fn host_sharing_missing(&self) -> bool {
        let external = &self.machines.external;
        external.probed && external.status.host_sharing.is_none()
    }

    pub(super) fn render_host_sharing(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let external = &self.machines.external;
        let opening = external.opening_host_sharing;
        let enabled = external.status.host_sharing.is_some() && !opening;
        let open = ui::button(
            &self.theme,
            "machine-host-sharing-open",
            if opening {
                fl!("settings-machines-host-sharing-opening")
            } else {
                fl!("settings-machines-host-sharing-open")
            },
            enabled,
        )
        .when(enabled, |button| {
            button.on_click(cx.listener(|this, _, _, cx| this.open_host_sharing(cx)))
        });
        ui::row(
            &self.theme,
            "machine-host-sharing",
            fl!("settings-machines-host-sharing"),
        )
        .description(if self.host_sharing_missing() {
            fl!("settings-machines-host-sharing-missing")
        } else {
            fl!("settings-machines-host-sharing-description")
        })
        .control(open)
    }

    pub(super) fn open_host_sharing(&mut self, cx: &mut Context<Self>) {
        if self.machines.external.opening_host_sharing {
            return;
        }
        let Some(app) = self.machines.external.status.host_sharing.clone() else {
            return;
        };
        // The notice may be another control's progress, so it stays.
        self.machines.external.opening_host_sharing = true;
        self.machines.external.status_error = None;
        cx.notify();
        let work = cx
            .background_executor()
            .spawn(async move { host_sharing::open(&app) });
        cx.spawn(async move |this, cx| {
            let outcome = work.await;
            let _ = this.update(cx, |this, cx| {
                this.machines.external.opening_host_sharing = false;
                if let Err(error) = outcome {
                    this.machines.external.status_error = Some(error.to_string());
                }
                cx.notify();
            });
        })
        .detach();
    }
}
