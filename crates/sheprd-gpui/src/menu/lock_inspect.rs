//! Interactive File Locks inspector popover opened by clicking a tab's lock
//! badge. Lists held locks, parked waiters, and blocking locks with one-click
//! force-unlock actions initiated directly by the user.
// i18n: migrated

use super::Page;
use crate::{
    SheprdWindow, control::server::locks::engine::LockTable, i18n::fl,
    window::main_window::MainWindow,
};
use gpui::{prelude::*, *};
use std::time::Instant;

/// Which tab's panes/terminals the lock inspector popover is showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LockInspectTarget {
    pub(crate) tab_label: String,
    pub(crate) daemon: Option<String>,
    pub(crate) panes: Vec<String>,
    pub(crate) terminals: Vec<String>,
}

/// Compact human-readable TTL/elapsed label (`45s`, `14m`, `1h 5m`).
pub(crate) fn format_duration_short(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        let mins = seconds / 60;
        let rem = seconds % 60;
        if rem == 0 {
            format!("{mins}m")
        } else {
            format!("{mins}m {rem}s")
        }
    } else {
        let hours = seconds / 3600;
        let mins = (seconds % 3600) / 60;
        if mins == 0 {
            format!("{hours}h")
        } else {
            format!("{hours}h {mins}m")
        }
    }
}

fn notify_all_windows(cx: &mut App) {
    for win in MainWindow::all(cx) {
        let _ = win.update(cx, |_, _, cx| cx.notify());
    }
}

impl SheprdWindow {
    /// Opens the File Locks popover for `target`.
    pub(crate) fn open_lock_inspect(
        &mut self,
        target: LockInspectTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu.page.is_some() {
            self.dismiss_menu(window, cx);
        }
        if !self.open_menu(window, cx) {
            return;
        }
        self.menu.lock_inspect = Some(target);
        self.menu.page = Some(Page::LockInspect);
        cx.notify();
    }

    fn force_unlock_from_ui(
        &mut self,
        endpoint: String,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        cx.default_global::<LockTable>()
            .force_unlock_entry(&endpoint, &path, now);
        self.dismiss_lock_inspect_if_empty(window, cx);
        notify_all_windows(cx);
    }

    fn force_unlock_all_from_ui(
        &mut self,
        targets: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        cx.default_global::<LockTable>()
            .force_unlock_entries(&targets, now);
        self.dismiss_lock_inspect_if_empty(window, cx);
        notify_all_windows(cx);
    }

    fn dismiss_lock_inspect_if_empty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = &self.menu.lock_inspect else {
            return;
        };
        let pane_refs: Vec<&str> = target.panes.iter().map(String::as_str).collect();
        let term_refs: Vec<&str> = target.terminals.iter().map(String::as_str).collect();
        let empty = cx.try_global::<LockTable>().is_none_or(|table| {
            table
                .tab_summary(
                    target.daemon.as_deref(),
                    &pane_refs,
                    &term_refs,
                    Instant::now(),
                )
                .is_empty()
        });
        if empty {
            self.dismiss_menu(window, cx);
        } else {
            cx.notify();
        }
    }

    pub(in crate::menu) fn render_lock_inspect(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let Some(target) = &self.menu.lock_inspect else {
            return div();
        };
        let now = Instant::now();
        let pane_refs: Vec<&str> = target.panes.iter().map(String::as_str).collect();
        let term_refs: Vec<&str> = target.terminals.iter().map(String::as_str).collect();
        let (summary, blockers) = cx
            .try_global::<LockTable>()
            .map(|table| {
                (
                    table.tab_summary(target.daemon.as_deref(), &pane_refs, &term_refs, now),
                    table.locks_blocking_tab(target.daemon.as_deref(), &pane_refs, &term_refs, now),
                )
            })
            .unwrap_or_default();

        let all_held_targets: Vec<(String, String)> = summary
            .held
            .iter()
            .map(|entry| (entry.endpoint.clone(), entry.path.clone()))
            .collect();
        let show_unlock_all = all_held_targets.len() > 1;
        let subtext = rgb(theme.subtext());
        let warning = super::colors::tint(theme, 3);
        let danger = super::danger(theme);
        let active_bg = rgb(theme.active);

        let mut body = div()
            .id("lock-inspect-body")
            .flex()
            .flex_col()
            .gap(px(10.))
            .max_h(px(300.))
            .overflow_y_scroll();

        if summary.is_empty() {
            body = body.child(div().text_color(subtext).child(fl!("locks-inspect-empty")));
        }

        if !summary.held.is_empty() {
            let mut section = div().flex().flex_col().gap(px(6.)).child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(subtext)
                    .child(fl!("locks-inspect-held-heading")),
            );
            for (index, entry) in summary.held.iter().enumerate() {
                let endpoint = entry.endpoint.clone();
                let path = entry.path.clone();
                let ttl = format_duration_short(entry.remaining_seconds);
                let meta = match &entry.reason {
                    Some(reason) => fl!(
                        "locks-inspect-meta-reason",
                        provenance = entry.provenance.name(),
                        ttl = ttl,
                        reason = reason.as_str()
                    ),
                    None => fl!(
                        "locks-inspect-meta",
                        provenance = entry.provenance.name(),
                        ttl = ttl
                    ),
                };
                section = section.child(
                    div()
                        .debug_selector(move || format!("lock-inspect-held-{index}"))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().truncate().child(entry.path.clone()))
                                .child(div().text_xs().text_color(subtext).truncate().child(meta)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("lock-inspect-unlock-{index}")))
                                .debug_selector(move || format!("lock-inspect-unlock-{index}"))
                                .flex_none()
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(crate::config::corners::CONTROL))
                                .bg(active_bg)
                                .text_xs()
                                .text_color(danger)
                                .cursor_pointer()
                                .child(fl!("locks-inspect-force-unlock"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.force_unlock_from_ui(
                                        endpoint.clone(),
                                        path.clone(),
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            body = body.child(section);
        }

        if !summary.waiting.is_empty() {
            let mut section = div().flex().flex_col().gap(px(6.)).child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(warning)
                    .child(fl!("locks-inspect-waiting-heading")),
            );
            for (index, waiter) in summary.waiting.iter().enumerate() {
                let elapsed = format_duration_short(waiter.waiting_seconds);
                let paths = waiter.paths.join(", ");
                let any_blocked = waiter.blocked_by.iter().any(|b| b.blocked);
                section = section.child(
                    div()
                        .debug_selector(move || format!("lock-inspect-wait-{index}"))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().truncate().child(fl!(
                            "locks-inspect-wait-row",
                            elapsed = elapsed,
                            paths = paths
                        )))
                        .when(any_blocked, |col| {
                            col.child(
                                div()
                                    .text_xs()
                                    .text_color(warning)
                                    .child(fl!("locks-inspect-holder-blocked")),
                            )
                        }),
                );
            }
            body = body.child(section);
        }

        if !blockers.is_empty() {
            let mut section = div().flex().flex_col().gap(px(6.)).child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(subtext)
                    .child(fl!("locks-inspect-blockers-heading")),
            );
            for (index, entry) in blockers.iter().enumerate() {
                let endpoint = entry.endpoint.clone();
                let path = entry.path.clone();
                let owner = entry.owner.display_name();
                let blocked = entry.owner.blocked;
                section = section.child(
                    div()
                        .debug_selector(move || format!("lock-inspect-blocker-{index}"))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().truncate().child(entry.path.clone()))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(subtext)
                                        .truncate()
                                        .child(fl!("locks-inspect-blocked-by", owner = owner)),
                                )
                                .when(blocked, |col| {
                                    col.child(
                                        div()
                                            .text_xs()
                                            .text_color(warning)
                                            .child(fl!("locks-inspect-holder-blocked")),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!(
                                    "lock-inspect-unlock-blocker-{index}"
                                )))
                                .debug_selector(move || {
                                    format!("lock-inspect-unlock-blocker-{index}")
                                })
                                .flex_none()
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(crate::config::corners::CONTROL))
                                .bg(active_bg)
                                .text_xs()
                                .text_color(danger)
                                .cursor_pointer()
                                .child(fl!("locks-inspect-force-unlock"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.force_unlock_from_ui(
                                        endpoint.clone(),
                                        path.clone(),
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            body = body.child(section);
        }

        div()
            .debug_selector(|| "lock-inspect".into())
            .flex()
            .flex_col()
            .min_h_0()
            .p(px(8.))
            .gap(px(12.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(fl!("locks-inspect-title", tab = target.tab_label.as_str())),
            )
            .child(body)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .when(show_unlock_all, |row| {
                        row.child(
                            div()
                                .id("lock-inspect-unlock-all")
                                .debug_selector(|| "lock-inspect-unlock-all".into())
                                .p(px(6.))
                                .rounded(px(crate::config::corners::CONTROL))
                                .bg(active_bg)
                                .text_color(danger)
                                .cursor_pointer()
                                .child(fl!("locks-inspect-unlock-all"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.force_unlock_all_from_ui(
                                        all_held_targets.clone(),
                                        window,
                                        cx,
                                    );
                                })),
                        )
                    })
                    .child(
                        div()
                            .id("lock-inspect-close")
                            .debug_selector(|| "lock-inspect-close".into())
                            .p(px(6.))
                            .cursor_pointer()
                            .child(fl!("locks-inspect-close"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.dismiss_menu(window, cx);
                            })),
                    ),
            )
    }
}
