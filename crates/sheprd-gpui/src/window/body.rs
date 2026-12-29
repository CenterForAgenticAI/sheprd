//! The window's body: the sidebar, and beside it the box the tabs fill, with
//! the notices and the status bar under it.
//!
//! A Tailscale check dims that box and centres its prompt in it, rather than
//! dimming the window: the sidebar, the tab strip, and the status bar carry the
//! same check and stay legible beside it while the user opens the address.

use super::SheprdWindow;
use crate::direction::Logical as _;
use gpui::{AnyElement, Context, Window, div, prelude::*};

impl SheprdWindow {
    /// The row under the title bar. `sidebar` is the column a layout places,
    /// with its width; `merged` says the tab strips sit in the title bar, so
    /// the sidebar is drawn by [`Self::sidebar_column`] instead.
    pub(super) fn render_body(
        &mut self,
        sidebar: Option<(AnyElement, f32)>,
        content: AnyElement,
        merged: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let top_inset = if merged { self.tab_strip_height() } else { 0. };
        let rail_width = sidebar.as_ref().map_or(0., |(_, width)| *width);
        let rail_drop = (self.sidebar_mode() == crate::sidebar::SidebarMode::Rail
            && self.showing_host_drop_zones(cx))
        .then(|| self.render_rail_drop_drawer(rail_width, top_inset, cx));
        self.forget_ended_droplet_drag(cx);
        let droplet_drawer = self.render_droplet_drawer(cx);
        let sidebar = sidebar.map(|(sidebar, width)| {
            let column = match merged {
                true => self.sidebar_column(sidebar, window, cx).into_any_element(),
                false => self.covered_column(sidebar, width),
            };
            self.sliding_sidebar(column, width)
        });
        let drag_view = cx.entity().downgrade();
        let prompt = self.render_tailscale_prompt(cx);
        let (background, frame) = self.card_layers(merged);
        div()
            .debug_selector(|| "window-body".into())
            // The sidebar leads, on the right in a right-to-left language; the
            // terminal area beside it never mirrors.
            .row()
            .flex_1()
            .min_h_0()
            .relative()
            .child(crate::tour::probe(&self.tour.anchors.body))
            .on_drag_move(super::file_drop::drag_wakes_pointer)
            .drag_over::<gpui::ExternalPaths>(move |style, _, window, cx| {
                let view = drag_view.clone();
                window.defer(cx, move |window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        let over = this.sidebar_drop_contains_x(window);
                        this.note_sidebar_file_drag(over, cx);
                    });
                });
                style
            })
            .children(background)
            .children(sidebar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .relative()
                    .child(crate::tour::probe(&self.tour.anchors.column))
                    // Whatever the body holds, a check dims this box and hangs
                    // its prompt in the middle of it.
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .map(|area| self.card_room(area))
                            .child(content)
                            .children(frame)
                            .children(prompt),
                    )
                    .children(
                        self.render_notices(cx)
                            .map(|notices| self.under_card(notices)),
                    )
                    .when(!self.hosted, |column| {
                        column.children(
                            self.zen_status_bar(window, cx)
                                .map(|bar| self.under_card(bar)),
                        )
                    }),
            )
            // Paint the collapsed-rail pop-out drop drawer above the terminal
            // area so it is never occluded by the content background.
            .children(rail_drop)
            .children(droplet_drawer)
            .into_any_element()
    }
}
