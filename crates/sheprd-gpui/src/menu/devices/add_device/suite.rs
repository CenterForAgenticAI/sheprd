//! Install only what the submitted SSH form approved, after saving succeeds.
// i18n: migrated
use crate::{
    SheprdWindow,
    host_setup::suite,
    i18n::Localize,
    i18n::fl,
    menu::devices::{
        add_device::{CancelFlag, Setup, Step},
        setup::SaveOutcome,
    },
};
use gpui::{prelude::*, *};
use sheprd_client::{ConnectTarget, HostKeys};

impl SheprdWindow {
    pub(super) fn render_suite_choice(
        &self,
        setup: &Setup,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let verified = setup.host_keys == HostKeys::Verify;
        let editable = verified && matches!(setup.step, Step::Form);
        div()
            .id("device-setup-suite")
            .debug_selector(|| "device-setup-suite".into())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(crate::toggles::checkbox(
                &self.theme,
                self.config.ui.size + 2.,
                setup.install_suite && verified,
            ))
            .child(div().min_w_0().flex_1().child(if verified {
                fl!("add-device-suite")
            } else {
                fl!("add-device-suite-unverified")
            }))
            .when(!editable, |row| row.opacity(0.6))
            .when(editable, |row| {
                row.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                    if let Some(form) = &mut this.menu.add.device_setup
                        && matches!(form.step, Step::Form)
                        && form.host_keys == HostKeys::Verify
                    {
                        form.install_suite = !form.install_suite;
                        cx.notify();
                    }
                }))
            })
    }

    pub(in crate::menu::devices) fn start_device_suite(
        &mut self,
        target: ConnectTarget,
        outcome: SaveOutcome,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = &mut self.menu.add.device_setup else {
            return;
        };
        form.clear_failure();
        let cancel = CancelFlag::new();
        let flag = cancel.flag();
        form.step = Step::Suite {
            status: suite::Status::Checking,
            _cancel: cancel,
        };
        let (tx, rx) = async_channel::bounded(1);
        let destination = target.clone();
        let work = cx
            .background_executor()
            .spawn(async move { suite::on_add(&destination, &flag, &tx) });
        form.task = Some(cx.spawn(async move |this, cx| {
            while let Ok(next) = rx.recv().await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(Setup {
                        step: Step::Suite { status, .. },
                        ..
                    }) = &mut this.menu.add.device_setup
                    {
                        *status = next;
                        cx.notify();
                    }
                });
            }
            let result = work.await;
            // A partial install can still change the host's capabilities.
            cx.update(suite::refresh);
            let _ = this.update(cx, |this, cx| {
                let Some(form) = &mut this.menu.add.device_setup else {
                    return;
                };
                if !matches!(form.step, Step::Suite { .. }) {
                    return;
                }
                form.step = if let Err(error) = result {
                    form.record(Some(error.localize()), None);
                    Step::SuiteFailed { target, outcome }
                } else {
                    outcome.warning().map_or(Step::Saved, Step::SavedWarning)
                };
                cx.notify();
            });
        }));
    }
}
