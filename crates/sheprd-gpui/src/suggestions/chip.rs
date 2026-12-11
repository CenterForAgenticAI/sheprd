//! The status bar's suggestions chip: how many suggestions wait, shown
//! only while some do, and on a click their list.

use super::row::Place;
use crate::{SheprdWindow, config::corners, direction::Logical, i18n::fl};
use gpui::{prelude::*, *};

/// The tallest the list grows before it scrolls.
const LIST_HEIGHT: f32 = 360.;
const LIST_WIDTH: f32 = 420.;

impl SheprdWindow {
    /// The chip, while suggestions wait.
    pub(crate) fn render_suggestions_chip(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let count = self.suggestion_count(cx);
        if count == 0 || !self.config.status_bar.suggestions {
            return None;
        }
        let theme = &self.theme;
        let label = fl!("suggestions-chip", count = count);
        let open = self.suggestions.popover;
        Some(
            div()
                .id("suggestions-chip")
                .debug_selector(|| "suggestions-chip".into())
                .role(Role::Button)
                .aria_label(label.clone())
                .map(|control| {
                    self.chrome_stop(crate::window::chrome_focus::Region::StatusBar, control)
                })
                .relative()
                .flex_none()
                .row()
                .items_center()
                .gap(px(4.))
                .px(px(8.))
                .h_full()
                .cursor_pointer()
                .text_color(rgb(theme.ink(theme.primary())))
                .hover(|style| style.bg(rgb(theme.active)))
                .when(!open, |chip| chip.tooltip(self.suggestion_hint(label)))
                .child(
                    svg()
                        .path("icons/lightbulb.svg")
                        .size(px(14.))
                        .flex_none()
                        .text_color(rgb(theme.ink(theme.primary()))),
                )
                .child(count.to_string())
                // On press, with the state this frame drew, as the hosts
                // item does: a press on the chip while open also closes the
                // list as a press outside it, and must not open it again.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.suggestions.popover = !open;
                        cx.notify();
                    }),
                )
                .when(open, |chip| {
                    chip.child(
                        deferred(
                            anchored()
                                .anchor(Anchor::BottomRight)
                                .snap_to_window_with_margin(px(8.))
                                .child(crate::motion::pop_in(
                                    self.suggestions_list(cx),
                                    "suggestions-list",
                                )),
                        )
                        .with_priority(1),
                    )
                }),
        )
    }

    fn suggestions_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        let rows: Vec<_> = self
            .shown_suggestions(cx)
            .iter()
            .map(|suggestion| self.suggestion_row(suggestion, Place::List, cx))
            .collect();
        div()
            .id("suggestions-list")
            .debug_selector(|| "suggestions-list".into())
            .occlude()
            .mb_1()
            .w(px(LIST_WIDTH))
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .rounded(px(corners::PANEL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .text_color(rgb(theme.foreground))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.suggestions.popover = false;
                cx.notify();
            }))
            .child(
                div()
                    .px_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("suggestions-list-title")),
            )
            .child(
                div()
                    .id("suggestions-list-rows")
                    .flex()
                    .flex_col()
                    .max_h(px(LIST_HEIGHT))
                    .overflow_y_scroll()
                    .children(rows),
            )
    }
}
