//! The completed Add Device state: the device is saved before this is shown.
//! Recovery advice wraps and stays available until the user closes the dialog.
use super::{Page, add_device::Step, setup::SaveOutcome};
use crate::SheprdWindow;
use crate::i18n::fl;
use gpui::{prelude::*, *};

impl SheprdWindow {
    pub(super) fn device_save_succeeded(&mut self, outcome: SaveOutcome, cx: &mut Context<Self>) {
        let Some(form) = &mut self.menu.add.device_setup else {
            return;
        };
        let request = match &form.step {
            Step::Saving(request, _) | Step::Installing { request, .. } => Some(request),
            #[cfg(unix)]
            Step::Running(request, _) => Some(request),
            _ => None,
        };
        let suite = request.and_then(|request| request.suite_target());
        if form.add_to_fleet
            && form.host_keys == sheprd_client::HostKeys::Verify
            && let Some(request) = request
        {
            crate::fleet::Fleet::approve_merge(cx, request.target().to_owned());
        }
        form.clear_failure();
        form.step = outcome.warning().map_or(Step::Saved, Step::SavedWarning);
        if let Some(target) = suite {
            self.start_device_suite(target, outcome, cx);
        }
        cx.notify();
    }

    /// Handle completed saves before polling interactive setup.
    pub(super) fn poll_saved_device(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.menu.add.device_setup.as_ref().map(|form| &form.step) {
            Some(Step::Saved) => {
                // While another source of Add Device shows, only the finished
                // SSH form goes; the next visit to SSH starts a fresh one.
                if !self.add_device_shows(Page::AddDevice) {
                    self.menu.add.device_setup = None;
                    cx.notify();
                } else {
                    self.close_add_device(cx);
                }
                true
            }
            Some(Step::SavedWarning(_) | Step::SuiteFailed { .. }) => {
                // The summary replaced the input fields. Focus its menu so
                // Enter/Escape work, without taking focus from another source.
                if self.add_device_shows(Page::AddDevice) {
                    let focus = self.menu.add.focus.clone();
                    self.focus_add_device(&focus, window, cx);
                }
                true
            }
            _ => false,
        }
    }

    pub(super) fn render_device_saved_warning(
        &self,
        warning: Option<&'static str>,
        retry: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let button = |id: &'static str, label: String| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .p(px(8.))
                .rounded(px(crate::config::corners::CONTROL))
                .bg(rgb(self.theme.active))
                .cursor_pointer()
                .hover(|s| {
                    s.bg(rgb(self.theme.active).blend(rgba((self.theme.foreground << 8) | 0x20)))
                })
                .child(label)
        };
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("device-saved-warning-scroll")
                    .debug_selector(|| "device-saved-warning-scroll".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(16.))
                    .child(
                        div()
                            .debug_selector(|| "device-saved-warning".into())
                            .w_full()
                            .whitespace_normal()
                            .text_color(rgb(self.theme.ink(self.theme.palette[3])))
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .children(warning.map(|key| {
                                div()
                                    .debug_selector(|| "device-existing-server-advice".into())
                                    .child(crate::i18n::message(key, &[]))
                            }))
                            .when(retry, |body| {
                                body.child(div().child(fl!("add-device-suite-failed")))
                            })
                            .children(
                                self.menu
                                    .add
                                    .device_setup
                                    .as_ref()
                                    .and_then(|form| form.error())
                                    .map(|error| div().child(error.to_owned())),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .p(px(16.))
                    .border_t_1()
                    .border_color(rgb(self.theme.active))
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .when(retry, |footer| {
                        footer.child(
                            button("device-suite-retry", fl!("add-device-suite-retry")).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let Some(Step::SuiteFailed { target, outcome }) =
                                        this.menu.add.device_setup.as_ref().map(|form| &form.step)
                                    else {
                                        return;
                                    };
                                    this.start_device_suite(target.clone(), *outcome, cx);
                                    cx.notify();
                                }),
                            ),
                        )
                    })
                    .child(
                        button("device-saved-done", fl!("devices-setup-done"))
                            .on_click(cx.listener(|this, _, _, cx| this.close_add_device(cx))),
                    ),
            )
    }
}
