//! The app's own confirmation before another machine's Sheprd (or a whole
//! fleet / every connected machine) updates: which machines, from which
//! versions to which, and what happens there. Nothing is asked of any machine
//! until the user confirms here; `sheprd host update` and `sheprd fleet
//! update` only open this.
// i18n: migrated

use super::{Batch, BatchItem, Dialog, Pill, Scope};
use crate::{
    SheprdWindow,
    i18n::{Localize, fl},
};
use gpui::{prelude::*, *};

impl SheprdWindow {
    pub(crate) fn render_remote_update(&self, cx: &mut Context<Self>) -> Div {
        match self.remote_updates.dialog.clone() {
            Some(Dialog::One(machine)) => self.render_remote_update_one(machine, cx),
            Some(Dialog::All(batch)) => self.render_remote_update_all(batch, cx),
            Some(Dialog::Password(machine)) => self.render_remote_password(machine, cx),
            None => div(),
        }
    }

    fn render_remote_update_one(
        &self,
        machine: crate::automations::Machine,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let Some(host) = self.remote_updates.host(&machine) else {
            return div();
        };
        let label = host.label.clone();
        let pill = host.pill();
        let startable = host.startable() && pill.is_some();
        let (title, body) = match &pill {
            Some(Pill::Offered { latest, current }) => (
                fl!("remote-update-title", host = label.as_str()),
                match (current, latest) {
                    (Some(current), Some(latest)) => fl!(
                        "remote-update-versions",
                        host = label.as_str(),
                        current = current.as_str(),
                        latest = latest.as_str()
                    ),
                    (None, Some(latest)) => fl!(
                        "remote-update-latest",
                        host = label.as_str(),
                        latest = latest.as_str()
                    ),
                    (_, None) => fl!("remote-update-newer", host = label.as_str()),
                },
            ),
            Some(Pill::Updating | Pill::Password { .. }) => (
                fl!("remote-update-updating-title", host = label.as_str()),
                fl!("remote-update-updating-body"),
            ),
            Some(Pill::Failed(error)) => (
                fl!("remote-update-failed-title", host = label.as_str()),
                error.localize(),
            ),
            None => (
                fl!("remote-update-current-title", host = label.as_str()),
                fl!("remote-update-current-body"),
            ),
        };
        let all_count = if startable {
            let count = self
                .plan_batch_remote_update(Scope::Everywhere, None, cx)
                .items
                .len();
            (count > 1).then_some(count)
        } else {
            None
        };
        let confirm_label = if matches!(pill, Some(Pill::Failed(_))) {
            fl!("remote-update-retry")
        } else {
            fl!("remote-update-confirm")
        };
        let failed = matches!(pill, Some(Pill::Failed(_)));
        div()
            .debug_selector(|| "remote-update".into())
            .child(
                div()
                    .p(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .debug_selector(|| "remote-update-body".into())
                    .p(px(8.))
                    .child(body),
            )
            .when(startable, |dialog| {
                dialog.child(
                    div()
                        .p(px(8.))
                        .text_color(rgb(theme.muted))
                        .child(fl!("remote-update-note")),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .p(px(8.))
                    .when(startable, |row| {
                        row.child(
                            dialog_button(theme, "remote-update-yes", confirm_label, true)
                                .when(self.menu.opened_without_user_gesture, |button| {
                                    self.explicit_confirmation(button)
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.confirm_remote_update(window, cx);
                                })),
                        )
                    })
                    .when_some(all_count, |row, count| {
                        row.child(
                            dialog_button(
                                theme,
                                "remote-update-all",
                                fl!("remote-update-switch-all", count = count),
                                false,
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.ask_remote_update_all(Scope::Everywhere, window, cx);
                                },
                            )),
                        )
                    })
                    .child(
                        dialog_button(
                            theme,
                            "remote-update-no",
                            if startable {
                                fl!("remote-update-cancel")
                            } else {
                                fl!("remote-update-close")
                            },
                            false,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                if failed {
                                    this.dismiss_remote_update_failure(&machine);
                                }
                                this.remote_updates.dialog = None;
                                this.dismiss_menu(window, cx);
                            },
                        )),
                    ),
            )
    }

    fn render_remote_update_all(&self, batch: Batch, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let startable = !batch.is_empty();
        let has_remote = batch.items.iter().any(|item| !item.machine.is_local());
        let title = match (batch.scope, startable) {
            (Scope::Fleet, true) => fl!("remote-update-fleet-title"),
            (Scope::Everywhere, true) => fl!("remote-update-all-title"),
            (Scope::Fleet, false) => fl!("remote-update-fleet-none-title"),
            (Scope::Everywhere, false) => fl!("remote-update-all-none-title"),
        };
        let mut dialog = div()
            .debug_selector(|| "remote-update".into())
            .flex()
            .flex_col()
            .child(
                div()
                    .p(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            );
        if startable {
            let mut list = div()
                .debug_selector(|| "remote-update-body".into())
                .flex()
                .flex_col()
                .gap(px(4.))
                .px(px(8.))
                .py(px(4.));
            for (index, item) in batch.items.iter().enumerate() {
                let mut detail = batch_item_detail(item);
                if item.machine.is_local() {
                    let tag = if has_remote {
                        fl!("remote-update-item-this-computer")
                    } else {
                        fl!("remote-update-item-this-computer-only")
                    };
                    detail = format!("{detail} \u{b7} {tag}");
                }
                list = list.child(
                    div()
                        .debug_selector(move || format!("remote-update-item-{index}"))
                        .flex()
                        .flex_wrap()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(item.label.clone()),
                        )
                        .child(div().text_color(rgb(theme.muted)).child(detail)),
                );
            }
            dialog = dialog.child(list);
        } else {
            dialog = dialog.child(
                div()
                    .debug_selector(|| "remote-update-body".into())
                    .p(px(8.))
                    .child(fl!("remote-update-none-body")),
            );
        }
        if !batch.skipped.is_empty() {
            let mut skipped = div()
                .debug_selector(|| "remote-update-skipped".into())
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(8.))
                .py(px(4.))
                .text_color(rgb(theme.muted))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child(fl!("remote-update-skipped-heading")),
                );
            for item in &batch.skipped {
                skipped = skipped.child(format!("{}: {}", item.label, item.reason));
            }
            dialog = dialog.child(skipped);
        }
        if startable {
            dialog = dialog.child(
                div()
                    .p(px(8.))
                    .text_color(rgb(theme.muted))
                    .child(fl!("remote-update-all-note")),
            );
        }
        dialog.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .p(px(8.))
                .when(startable, |row| {
                    row.child(
                        dialog_button(
                            theme,
                            "remote-update-yes",
                            fl!("remote-update-all-confirm", count = batch.items.len()),
                            true,
                        )
                        .map(|button| self.explicit_confirmation(button))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.confirm_remote_update(window, cx);
                        })),
                    )
                })
                .child(
                    dialog_button(
                        theme,
                        "remote-update-no",
                        if startable {
                            fl!("remote-update-cancel")
                        } else {
                            fl!("remote-update-close")
                        },
                        false,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.remote_updates.dialog = None;
                        this.dismiss_menu(window, cx);
                    })),
                ),
        )
    }

    /// Activate the available update or close the informational dialog.
    pub(crate) fn remote_update_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.remote_updates.dialog {
            Some(Dialog::One(machine)) => {
                let startable = self
                    .remote_updates
                    .host(machine)
                    .is_some_and(|host| host.startable() && host.pill().is_some());
                if !startable {
                    self.remote_updates.dialog = None;
                    self.dismiss_menu(window, cx);
                } else if !self.menu.opened_without_user_gesture {
                    self.confirm_remote_update(window, cx);
                }
            }
            Some(Dialog::All(batch)) if !batch.is_empty() => {}
            Some(Dialog::Password(_)) => self.send_remote_password(window, cx),
            Some(Dialog::All(_)) | None => {
                self.remote_updates.dialog = None;
                self.dismiss_menu(window, cx);
            }
        }
    }
}

pub(super) fn dialog_button(
    theme: &crate::config::Theme,
    id: &'static str,
    label: String,
    primary: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .p(px(8.))
        .rounded(px(crate::config::corners::CONTROL))
        .when(primary, |button| button.bg(rgb(theme.active)))
        .when(!primary, |button| button.hover(|s| s.bg(rgb(theme.active))))
        .cursor_pointer()
        .child(label)
}

pub(crate) fn batch_item_detail(item: &BatchItem) -> String {
    match (item.offered, &item.current, &item.latest) {
        (true, Some(current), Some(latest)) => fl!(
            "remote-update-item-versions",
            current = current.as_str(),
            latest = latest.as_str()
        ),
        (true, None, Some(latest)) => fl!("remote-update-item-latest", latest = latest.as_str()),
        (true, _, None) => fl!("remote-update-item-offered"),
        (false, Some(current), _) => fl!(
            "remote-update-item-check-version",
            current = current.as_str()
        ),
        (false, None, _) => fl!("remote-update-item-check"),
    }
}
