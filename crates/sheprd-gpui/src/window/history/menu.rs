//! Dropdown menu opened by right-clicking or holding Back or Forward in the
//! title bar, listing reachable history stops so the user can jump multiple
//! steps at once.

use super::describe::StopSummary;
use crate::{SheprdWindow, direction::Logical, endpoint::Step, menu::Page};
use gpui::{prelude::*, *};

/// Maximum history entries shown in the Back / Forward dropdown.
const MENU_LIMIT: usize = 20;
const ICON_SIZE: f32 = 14.;

pub(crate) struct HistoryMenu {
    pub(crate) step: Step,
    pub(crate) selected: Option<usize>,
    pub(crate) scroll: ScrollHandle,
}

impl SheprdWindow {
    /// Opens the Back or Forward history dropdown at `position` if at least
    /// one stop is reachable in `step`'s direction.
    pub(crate) fn open_navigation_history_menu(
        &mut self,
        step: Step,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.observe_nav_history(Some(window), cx);
        if self.navigation_history_items(step, cx).is_empty() {
            return;
        }
        self.menu.anchor = position;
        self.menu.history = Some(HistoryMenu {
            step,
            selected: None,
            scroll: ScrollHandle::new(),
        });
        self.menu.page = Some(Page::NavigationHistory);
        self.menu.opening_right_click = true;
        window.focus(&self.menu.focus, cx);
        cx.notify();
    }

    pub(crate) fn navigation_history_items(
        &self,
        step: Step,
        cx: &App,
    ) -> Vec<(usize, StopSummary)> {
        let current = self.current_stop(None, cx);
        self.nav_history
            .list(
                step,
                current.as_ref(),
                |stop| self.stop_reachable(stop, cx),
                MENU_LIMIT,
            )
            .into_iter()
            .map(|(index, stop)| (index, self.describe_stop(stop, cx)))
            .collect()
    }

    pub(crate) fn navigation_history_menu_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(step) = self.menu.history.as_ref().map(|menu| menu.step) else {
            return;
        };
        let items = self.navigation_history_items(step, cx);
        if items.is_empty() {
            self.dismiss_menu(window, cx);
            return;
        }
        let Some(menu) = &mut self.menu.history else {
            return;
        };
        let key = event.keystroke.key.as_str();
        cx.stop_propagation();
        window.prevent_default();
        let count = items.len();
        match key {
            "escape" => self.dismiss_menu(window, cx),
            "up" | "down" => {
                let selected = match (menu.selected, key) {
                    (None, "up") => count - 1,
                    (None, _) => 0,
                    (Some(i), "up") => (i + count - 1) % count,
                    (Some(i), _) => (i + 1) % count,
                };
                menu.selected = Some(selected);
                menu.scroll.scroll_to_item(selected);
                cx.notify();
            }
            "enter" => {
                if let Some((index, _)) = menu.selected.and_then(|selected| items.get(selected)) {
                    let index = *index;
                    self.dismiss_menu(window, cx);
                    self.travel_to(index, window, cx);
                }
            }
            _ => {}
        }
    }

    /// Fills the history popup `panel` with its rows.
    pub(crate) fn render_navigation_history_menu(
        &self,
        panel: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(menu) = &self.menu.history else {
            return panel;
        };
        let items = self.navigation_history_items(menu.step, cx);
        let theme = &self.theme;
        let mut panel = panel
            .debug_selector(|| "nav-history-menu".into())
            .track_scroll(&menu.scroll)
            .flex()
            .flex_col();
        for (row_index, (trail_index, summary)) in items.into_iter().enumerate() {
            let selected = menu.selected == Some(row_index);
            panel = panel.child(
                div()
                    .id(("nav-history-item", row_index))
                    .flex_none()
                    .debug_selector(move || format!("nav-history-item-{row_index}"))
                    .min_h(px(self.config.ui.line_height() + 12.))
                    .px(px(8.))
                    .row()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(rgb(theme.active)))
                    .hover(|row| row.bg(rgb(theme.active)))
                    .child(
                        svg()
                            .path(summary.icon)
                            .size(px(ICON_SIZE))
                            .flex_none()
                            .text_color(rgb(theme.muted)),
                    )
                    .child(
                        div()
                            .flex_grow(1.)
                            .min_w_0()
                            .truncate()
                            .child(summary.title),
                    )
                    .when_some(summary.detail, |row, detail| {
                        row.child(
                            div()
                                .flex_none()
                                .max_w(px(140.))
                                .truncate()
                                .text_xs()
                                .text_color(rgb(theme.muted))
                                .child(detail),
                        )
                    })
                    .on_hover(cx.listener(move |this, hovered, _, cx| {
                        if *hovered && let Some(menu) = &mut this.menu.history {
                            menu.selected = Some(row_index);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.dismiss_menu(window, cx);
                        this.travel_to(trail_index, window, cx);
                    })),
            );
        }
        panel
    }
}
