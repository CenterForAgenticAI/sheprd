//! The title bar folded into the tab row, as Chrome and Conductor draw it.
//! With one row and top tabs the window keeps no header of its own: the
//! sidebar's column starts with the traffic-light clearance, the sidebar
//! toggle, and Back and Forward. The leftmost group's strip takes the controls
//! that no longer fit in the sidebar, and the rightmost one ends with git, account,
//! and window controls, with the header's usage text before them. Every
//! strip keeps empty room that moves the window, however many tabs it holds;
//! more tabs than fit still scroll.

use super::{
    HEIGHT, LEADING, SIDEBAR_TOGGLE_INSET, SIDEBAR_TOGGLE_SIZE, movable, navigation::Style,
};
use crate::{SheprdWindow, browser::GroupId, herdr_settings::TabBarPosition, sidebar::SidebarMode};
use gpui::{prelude::*, *};

/// Empty room a strip keeps after its tabs so the window can always be
/// moved from it, even when its tabs overflow.
pub(crate) const DRAG_ROOM: f32 = 40.;

/// How readily the strip's leading controls give up width: far less than the
/// tabs, which shrink first, so they only narrow once the tabs have none.
/// Flex shrinking weighs this by the base width, so it stays negligible next
/// to any tab row.
const NAVIGATION_SHRINK: f32 = 0.001;

/// Room kept after Back and Forward at the sidebar header's end.
const SIDEBAR_END: f32 = 8.;

/// Which window corners a group's strip reaches, so the bar's leading and
/// trailing parts land in the strips at the window's edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ends {
    pub leading: bool,
    pub trailing: bool,
}

impl Ends {
    pub(crate) fn of(index: usize, count: usize) -> Self {
        Self {
            leading: index == 0,
            trailing: index + 1 == count,
        }
    }
}

impl SheprdWindow {
    /// Whether the tab row stands in for the header: Herdr puts the tab bar
    /// at the top and the leftmost group shows its strip. Otherwise the
    /// window keeps the full-width header.
    ///
    /// Right to left, the window keeps the header: its controls mirror, but
    /// tabs stay left to right with the panes under them, and one row cannot
    /// read both ways.
    pub(crate) fn tabs_in_titlebar(&self, first: GroupId, cx: &App) -> bool {
        self.config.header_layout == crate::config::HeaderLayout::OneRow
            && self.tab_bar_position() == TabBarPosition::Top
            && !self.strip_hidden(first, cx)
            && !crate::direction::is_rtl()
    }

    /// Keep the toggle anchored in the sidebar whenever it fits. The rail has
    /// room on Linux/Windows, but not beside macOS's traffic-light clearance.
    /// The activity bar's column holds the toggle in its own title instead.
    fn sidebar_header_has_toggle(&self, window: &Window) -> bool {
        self.toggle_fits_sidebar(f32::from(window.viewport_size().width))
    }

    fn toggle_fits_sidebar(&self, window_width: f32) -> bool {
        !self.activity_bar_leads()
            && self
                .sidebar_column_width(window_width)
                .is_some_and(|width| width >= LEADING + SIDEBAR_TOGGLE_SIZE)
    }

    /// What the expanded header puts between the clearance and Back: the
    /// toggle, or with the toggle in the activity bar's column, the inset it
    /// would have left, so Back keeps the same visible room either way.
    fn header_lead(&self) -> f32 {
        if self.activity_bar_leads() {
            SIDEBAR_TOGGLE_INSET
        } else {
            SIDEBAR_TOGGLE_SIZE
        }
    }

    /// Whether Back and Forward fit in the expanded sidebar's header after
    /// the traffic lights and the toggle. A sidebar dragged narrower than
    /// that hands them to the leftmost strip instead.
    fn navigation_in_sidebar(&self, window: &Window) -> bool {
        self.navigation_fits_sidebar(f32::from(window.viewport_size().width))
    }

    /// [`Self::navigation_in_sidebar`] for a window `window_width` wide: a
    /// host's header shows Back and Forward by it, as the leftmost strip
    /// shows them otherwise.
    pub(crate) fn navigation_fits_sidebar(&self, window_width: f32) -> bool {
        let mode = self.sidebar_mode();
        let column = self.sidebar_column_width(window_width).unwrap_or(0.);
        mode == SidebarMode::Expanded
            && column >= LEADING + self.header_lead() + Style::NATIVE.width() + SIDEBAR_END
    }

    /// The width [`Self::sidebar_header`]'s controls take from its start, for
    /// a window `window_width` wide: a host draws beside them.
    pub(crate) fn sidebar_header_lead(&self, window_width: f32) -> f32 {
        let toggle = if self.toggle_fits_sidebar(window_width) {
            SIDEBAR_TOGGLE_SIZE
        } else {
            0.
        };
        if !self.navigation_fits_sidebar(window_width) {
            return LEADING + toggle;
        }
        LEADING + self.header_lead() + Style::NATIVE.width()
    }

    /// The sidebar column's first row, level with the strips beside it. It
    /// keeps the toggle whenever it fits, and Back and Forward when expanded
    /// and wide enough. Remaining controls move to the leftmost strip.
    pub(crate) fn sidebar_header(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let header = div()
            .debug_selector(|| "sidebar-titlebar".into())
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(px(self.tab_strip_height()))
            .overflow_hidden()
            // A card sliding over the sidebar leaves the controls their room.
            .when_some(self.sidebar_slide.cover, |header, cover| {
                header.w(px(cover.upper))
            })
            .map(|header| {
                let chrome = self.fill().panel(self.theme.sidebar_background());
                // The translucent card fills the step behind the controls.
                match self.sidebar_slide.cover {
                    Some(cover) if self.fill().translucent() => header.relative().child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .w(px(cover.edge))
                            .bg(chrome),
                    ),
                    _ => header.bg(chrome),
                }
            })
            .child(div().flex_none().w(px(LEADING)).h_full())
            .when(self.sidebar_header_has_toggle(window), |header| {
                header.child(self.sidebar_toggle(cx))
            })
            .when(self.navigation_in_sidebar(window), |header| {
                header
                    .when(self.activity_bar_leads(), |header| {
                        header.child(div().flex_none().w(px(self.header_lead())))
                    })
                    .children(
                        self.sidebar_slide
                            .cover
                            .map(|cover| div().flex_none().w(px(cover.navigation))),
                    )
                    .child(self.navigation(cx))
            });
        movable(header, window)
    }

    /// The sidebar under its header row, at the width the sidebar takes.
    pub(crate) fn sidebar_column(
        &self,
        sidebar: impl IntoElement,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let width = self
            .sidebar_column_width(f32::from(window.viewport_size().width))
            .unwrap_or(0.);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width))
            .min_h_0()
            .child(self.sidebar_header(window, cx))
            .child(self.covered(div().flex().flex_1().min_h_0().child(sidebar)))
    }

    /// The strips at the window's foot: the demo's, then the development
    /// build's worktree banner.
    pub(crate) fn render_worktree_banner(&self) -> Option<Div> {
        let worktree = crate::worktree_banner::render(
            env!("HERDR_BUILD_WORKTREE") == "1",
            env!("HERDR_BUILD_BRANCH"),
            env!("HERDR_BUILD_PR"),
        );
        let demo = crate::demo::ui::banner();
        (worktree.is_some() || demo.is_some()).then(|| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w_full()
                .children(demo)
                .children(worktree)
        })
    }

    /// Where the controls end once the sidebar has collapsed to a column
    /// `column` wide, and where Back and Forward start among them: what
    /// [`Self::strip_leading`] will draw, for a slide on its way there.
    pub(crate) fn collapsed_controls(&self, column: f32) -> (f32, f32) {
        let toggle_stays = !self.activity_bar_leads() && column >= LEADING + SIDEBAR_TOGGLE_SIZE;
        let start = if toggle_stays {
            column + SIDEBAR_TOGGLE_INSET
        } else {
            column.max(LEADING) + self.header_lead()
        };
        (start, start + Style::NATIVE.width())
    }

    /// Where the expanded sidebar's header starts Back and Forward.
    pub(crate) fn header_navigation_start(&self) -> f32 {
        LEADING + self.header_lead()
    }

    /// What leads the leftmost strip: whatever clearance the sidebar column
    /// leaves the traffic lights, then the toggle and Back and Forward when
    /// the sidebar header does not show them. Nothing when it shows both.
    pub(crate) fn strip_leading(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if self.navigation_in_sidebar(window) {
            return None;
        }
        // Unlike the header, the strip shares its row with tabs and the
        // trailing controls, at a width set by the sidebar, panels and group
        // shares. The leading part may shrink, after the tabs and before
        // anything else, so the window controls are never pushed out.
        let leading = div()
            .debug_selector(|| "strip-titlebar-leading".into())
            // These controls belong to the window. Exclude the group's
            // capture handler before it can switch connections and history;
            // stopping propagation in a button's bubble handler is too late.
            .block_mouse_except_scroll()
            .flex()
            .flex_shrink(NAVIGATION_SHRINK)
            .min_w_0()
            .overflow_hidden()
            .items_center();
        // Keep the toggle in the rail or expanded sidebar when it fits;
        // Back and Forward alone lead the content beside it.
        if self.sidebar_header_has_toggle(window) {
            // No toggle precedes them here, so its inset is not there to
            // complete the room before them.
            return Some(
                leading
                    .pl(px(SIDEBAR_TOGGLE_INSET))
                    .child(self.strip_navigation(cx)),
            );
        }
        let column = self
            .sidebar_column_width(f32::from(window.viewport_size().width))
            .unwrap_or_else(|| self.card_lead());
        Some(
            leading
                .child(movable(
                    div()
                        .flex_none()
                        .self_stretch()
                        .w(px((LEADING - column).max(0.))),
                    window,
                ))
                .map(|leading| {
                    if self.activity_bar_leads() {
                        leading.pl(px(SIDEBAR_TOGGLE_INSET))
                    } else {
                        leading.child(self.sidebar_toggle(cx))
                    }
                })
                .child(self.strip_navigation(cx)),
        )
    }

    /// Back and Forward in a slot that keeps their width but is the one part
    /// of the leading controls that can shrink. They draw only when the slot
    /// last got its full width, so a squeezed strip drops them whole rather
    /// than clipping a button. The slot's size never depends on whether they
    /// draw, so the choice cannot flip from one frame to the next.
    fn strip_navigation(&self, cx: &mut Context<Self>) -> Div {
        let width = Style::NATIVE.width();
        let view = cx.entity().downgrade();
        div()
            .relative()
            .flex()
            .items_center()
            .self_stretch()
            .w(px(width))
            .min_w_0()
            // The only part of the leading controls that shrinks, so all of
            // their lost width comes out of it.
            .flex_shrink(1.)
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let fits = bounds.size.width >= px(width - 0.5);
                        let _ = view.update(cx, |this, cx| {
                            if this.strip_navigation_fits != fits {
                                this.strip_navigation_fits = fits;
                                Self::hosted_layout_changed(cx);
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .when(self.strip_navigation_fits, |slot| {
                slot.child(self.navigation(cx))
            })
    }

    /// What ends the rightmost strip: the same controls the header ends with.
    pub(crate) fn strip_trailing(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        self.titlebar_end(window, cx)
            .debug_selector(|| "strip-titlebar-trailing".into())
            .pl(px(4.))
    }

    /// The room after a strip's tabs: it moves the window when the strip
    /// stands in for the header, and simply fills the row otherwise. The
    /// rightmost one also shows the usage the header's center would, which
    /// truncates before the room gets too small to grab.
    pub(crate) fn strip_room(&self, ends: Option<Ends>, window: &Window) -> Div {
        let room = div().flex_1().min_w_0();
        let Some(ends) = ends else {
            return room;
        };
        let room = room
            .debug_selector(|| "strip-titlebar-room".into())
            .flex()
            .pl(px(DRAG_ROOM))
            .when(ends.trailing && self.config.usage.topbar, |room| {
                room.child(super::status::render(
                    &self.live,
                    &self.config.ui,
                    &self.theme,
                ))
            });
        movable(room, window)
    }
}

/// The strip height that lines up with the traffic lights when the strip
/// stands in for the header.
pub(crate) fn strip_height(base: f32, merged: bool) -> f32 {
    if merged { base.max(HEIGHT) } else { base }
}

#[cfg(test)]
mod tests;
