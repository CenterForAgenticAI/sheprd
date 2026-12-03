//! Asks before breaking another pane's file lock via `sheprd lock unlock --force`.
//! Nothing is unlocked until the user confirms here.
// i18n: migrated

use super::Page;
use crate::{
    SheprdWindow,
    control::server::locks::{PendingUnlock, engine::LockTable},
    i18n::fl,
};
use gpui::{prelude::*, *};
use std::time::Instant;

impl SheprdWindow {
    /// Shows the force-unlock confirmation for `pending`, unless another dialog
    /// holds the window; returns whether it was shown.
    pub(crate) fn ask_to_unlock_locks(
        &mut self,
        pending: PendingUnlock,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if pending.locks.is_empty() || self.menu.page.is_some() || !self.open_menu(window, cx) {
            return false;
        }
        self.menu.lock_unlock = Some(pending);
        self.menu.page = Some(Page::LockUnlock);
        cx.notify();
        true
    }

    /// Breaks the locks the dialog is about, and closes the dialog.
    pub(in crate::menu) fn confirm_lock_unlock(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending = self.menu.lock_unlock.take();
        self.dismiss_menu(window, cx);
        let Some(pending) = pending else {
            return;
        };
        cx.default_global::<LockTable>().force_unlock(
            &pending.endpoint,
            &pending.paths,
            Instant::now(),
        );
        cx.notify();
    }

    pub(in crate::menu) fn render_lock_unlock(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let Some(pending) = &self.menu.lock_unlock else {
            return div();
        };
        let count = pending.locks.len();
        let rows = pending.locks.iter().enumerate().map(|(index, entry)| {
            div()
                .debug_selector(move || format!("lock-unlock-row-{index}"))
                .truncate()
                .child(fl!(
                    "locks-confirm-unlock-row",
                    path = entry.path.as_str(),
                    owner = entry.owner.display_name(),
                    provenance = entry.provenance.name()
                ))
        });
        div()
            .debug_selector(|| "lock-unlock".into())
            .flex()
            .flex_col()
            .min_h_0()
            .p(px(8.))
            .gap(px(12.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("locks-confirm-unlock-title", count = count)),
            )
            .child(
                div()
                    .id("lock-unlock-list")
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(
                div()
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("locks-confirm-unlock-note")),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("lock-unlock-cancel")
                            .debug_selector(|| "lock-unlock-cancel".into())
                            .p(px(6.))
                            .cursor_pointer()
                            .child(fl!("locks-confirm-unlock-cancel"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.dismiss_menu(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("lock-unlock-confirm")
                            .debug_selector(|| "lock-unlock-confirm".into())
                            .p(px(6.))
                            .rounded(px(crate::config::corners::CONTROL))
                            .bg(rgb(theme.active))
                            .text_color(super::danger(theme))
                            .cursor_pointer()
                            .child(fl!("locks-confirm-unlock-confirm"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.confirm_lock_unlock(window, cx);
                            })),
                    ),
            )
    }
}
