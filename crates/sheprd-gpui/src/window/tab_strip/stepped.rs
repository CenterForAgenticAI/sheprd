//! The stepped layout in the window: the card around everything beside the
//! sidebar, the room its corner keeps for the window's controls, and the
//! card sliding over the sidebar as it opens and closes.
//!
//! The window lays out as it does for any slide: at the open sidebar's width
//! until it has closed, so terminals resize once. Meanwhile the first group's
//! strip and content reach over the sidebar, whose panel holds still and
//! fades, and the content keeps its width as it moves with the card's edge.

use crate::{
    SheprdWindow,
    browser::Slot,
    config::mix,
    motion::Pace,
    sidebar::{SidebarMode, slide::Cover},
    stepped_card::{Colors, Step, SteppedCard},
    tab_layout::Card,
    titlebar::Ends,
};
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc};

/// Room between the last control and the card's step.
const CONTROLS_END: f32 = 4.;

/// How much of the text's color the card's edge takes.
const LINE_SHARE: u32 = 14;

impl SheprdWindow {
    /// The card the layout draws, except in zen mode, which has no chrome
    /// to set it off from.
    pub(crate) fn card_shape(&self) -> Option<Card> {
        self.tab_layout().card().filter(|_| !self.zen_layout())
    }

    /// The chrome before the card where no sidebar precedes it.
    pub(crate) fn card_lead(&self) -> f32 {
        self.card_shape().map_or(0., |card| card.inset)
    }

    /// How the sidebar opens and closes: a covering card glides.
    pub(crate) fn sidebar_pace(&self) -> Pace {
        match self.card_shape() {
            Some(_) if !self.hosted => Pace::Glide,
            _ => Pace::Brisk,
        }
    }

    /// The card paints its shaped background once under every group when
    /// translucent. Rectangular strip and body fills would stack over it.
    pub(super) fn group_fill(&self, color: u32) -> Hsla {
        if self.card_shape().is_some() && self.fill().translucent() {
            transparent_black()
        } else {
            self.fill().panel(color)
        }
    }

    /// The color tabs and the strip around them lie on.
    pub(super) fn strip_ground(&self) -> u32 {
        match self.card_shape() {
            Some(_) => self.theme.background,
            None => self.theme.surface,
        }
    }

    /// Places the covering card for the frame being drawn, once it is known
    /// whether the strips stand in for the header.
    pub(in crate::window) fn tick_cover(&mut self, merged: bool, window: &Window) {
        self.browser.card_controls.set(None);
        self.sidebar_slide.cover = self
            .sidebar_slide_shown()
            .and_then(|shown| self.cover(shown, merged, window));
    }

    /// The card with `shown` of the sidebar left. `None` where the sidebar
    /// slides itself instead: with no card, in a host that draws its own
    /// sidebar, right to left, or where the sidebar is too narrow to hold
    /// the controls the card would step around.
    pub(super) fn cover(&self, shown: f32, merged: bool, window: &Window) -> Option<Cover> {
        self.card_shape()?;
        let width = f32::from(window.viewport_size().width);
        if self.hosted
            || self.chrome_sliding()
            || crate::direction::is_rtl()
            || (merged && !self.navigation_fits_sidebar(width))
        {
            return None;
        }
        let column = self.sidebar_column_width(width)?;
        let bar = if self.activity_bar_leads() {
            crate::sidebar::BAR_WIDTH
        } else {
            0.
        };
        let rail = Some(self.collapsed_sidebar_mode())
            .filter(|mode| *mode == SidebarMode::Rail)
            .and_then(|mode| mode.width(self.sidebar_width, width));
        let left = bar + rail.unwrap_or(0.);
        let rest = if left > 0. { left } else { self.card_lead() };
        if column - rest < 1. {
            return None;
        }
        let toward = |closed: f32, open: f32| closed + (open - closed) * shown;
        // On whole device pixels, so what moves with the edge keeps its
        // exact width and a terminal never sees a column come or go.
        let scale = window.scale_factor();
        let snap = |length: f32| (length * scale).round() / scale;
        let edge = column - snap(column - toward(rest, column));
        let (navigation, controls) = if merged {
            let (start, end) = self.collapsed_controls(rest);
            let open = self.header_navigation_start();
            (
                toward((start - open).max(0.), 0.),
                (end + CONTROLS_END).min(column),
            )
        } else {
            (0., rest)
        };
        let upper = edge.max(controls);
        Some(Cover {
            column,
            edge,
            upper,
            tabs: toward(controls, column).max(upper),
            controls,
            rest,
            navigation,
            shown,
            rail: rail.is_some(),
        })
    }

    /// The sidebar to draw: its mode's, but the collapsed one already while
    /// a covering card is about to leave only that.
    pub(crate) fn drawn_sidebar_mode(&self) -> SidebarMode {
        match self.sidebar_slide.cover {
            Some(cover) if cover.shows_rail() => SidebarMode::Rail,
            _ => self.sidebar_mode(),
        }
    }

    /// The sidebar's box, cut off where the card covers it, so nothing of it
    /// shows through a translucent card and no spinner is painted over one.
    pub(crate) fn covered(&self, sidebar: Div) -> Div {
        let Some(cover) = self.sidebar_slide.cover else {
            return sidebar;
        };
        sidebar
            .w(px(cover.edge))
            .overflow_hidden()
            // Keep an opaque backing as the panel fades. With a backdrop
            // the sidebar and rail already supply their own translucent fill.
            .when(!self.fill().translucent(), |sidebar| {
                sidebar.bg(self.fill().panel(self.theme.sidebar_background()))
            })
            // With the activity bar, only the panel beside it fades.
            .when(!self.activity_bar_leads(), |sidebar| {
                sidebar.opacity(cover.opacity())
            })
    }

    /// The sidebar's column `width` wide where the strips are not in the
    /// title bar, covered if it is.
    pub(in crate::window) fn covered_column(&self, sidebar: AnyElement, width: f32) -> AnyElement {
        if self.sidebar_slide.cover.is_none() {
            return sidebar;
        }
        div()
            .flex()
            .flex_none()
            .w(px(width))
            .h_full()
            .child(self.covered(div().flex().flex_none().h_full().child(sidebar)))
            .into_any_element()
    }

    /// Whether `slot`'s group reaches over the sidebar.
    pub(super) fn covers_from(&self, slot: Slot) -> bool {
        slot.index == 0 && self.sidebar_slide.cover.is_some()
    }

    fn cover_from(&self, slot: Slot) -> Option<Cover> {
        self.sidebar_slide.cover.filter(|_| slot.index == 0)
    }

    /// `strip`, reaching over the sidebar's header up to its controls.
    pub(super) fn cover_strip(&self, slot: Slot, strip: Div) -> Div {
        strip.when_some(self.cover_from(slot), |strip, cover| {
            strip.ml(px(cover.upper - cover.column))
        })
    }

    /// A group's content, moved over the sidebar at the width it has.
    pub(super) fn cover_content(&self, slot: Slot, content: Div) -> Div {
        content.when_some(self.cover_from(slot), |content, cover| {
            content.ml(px(-cover.reach())).pr(px(cover.reach()))
        })
    }

    /// What keeps the leftmost strip's tabs drifting to their place beside
    /// the controls while the strip itself waits there.
    pub(super) fn cover_drift(&self, ends: Option<Ends>) -> Option<Div> {
        ends.filter(|ends| ends.leading)?;
        let cover = self.sidebar_slide.cover?;
        Some(div().flex_none().w(px(cover.tabs - cover.upper)))
    }

    /// The leftmost strip's controls, on the chrome the card steps around,
    /// recorded for the card to find where they end.
    pub(super) fn stepped_leading(&self, leading: Div) -> Div {
        if self.card_shape().is_none() {
            return leading;
        }
        let drawn = self.browser.card_controls.clone();
        leading
            .relative()
            .pr(px(CONTROLS_END))
            .bg(self.group_fill(self.theme.sidebar_background()))
            .child(
                canvas(move |bounds, _, _| drawn.set(Some(bounds)), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
    }

    /// `area`, which everything beside the sidebar fills, with the chrome
    /// kept around its card. The strips reach the window's top: the card
    /// begins inside them, so tabs stay level with the controls.
    pub(in crate::window) fn card_room(&self, area: Div) -> Div {
        let Some(card) = self.card_shape() else {
            return area;
        };
        let lead = self.area_lead();
        let (left, right) = if crate::direction::is_rtl() {
            (card.inset, lead)
        } else {
            (lead, card.inset)
        };
        area.pl(px(left)).pr(px(right)).pb(px(card.inset))
    }

    /// The chrome kept between the sidebar and the card: none, unless no
    /// sidebar is there.
    fn area_lead(&self) -> f32 {
        match self.sidebar_column_width(self.viewport_width) {
            Some(_) => 0.,
            None => self.card_lead(),
        }
    }

    /// What lies under the card's content, reaching as far over the
    /// sidebar's room as the card does.
    pub(in crate::window) fn under_card(&self, element: impl IntoElement) -> AnyElement {
        match self.sidebar_slide.cover {
            Some(cover) => div()
                .flex()
                .flex_col()
                .flex_none()
                .ml(px(-cover.reach()))
                .child(element)
                .into_any_element(),
            None => element.into_any_element(),
        }
    }

    /// The frame measures the card after the controls during prepaint.
    /// A translucent background uses that same shape before either the
    /// sidebar or the groups paint, since the step can cross the sidebar.
    pub(in crate::window) fn card_layers(
        &self,
        merged: bool,
    ) -> (Option<AnyElement>, Option<AnyElement>) {
        let Some(shape) = self.card_shape() else {
            return (None, None);
        };
        let theme = &self.theme;
        let chrome = theme.sidebar_background();
        let colors = Colors {
            chrome: self.fill().panel(chrome),
            ground: self.fill().ground(),
            line: rgb(mix(chrome, theme.foreground, LINE_SHARE)).into(),
        };
        let controls = self.browser.card_controls.clone();
        let cover = self.sidebar_slide.cover;
        let row = self.tab_strip_height();
        let (lead, rtl) = (self.area_lead(), crate::direction::is_rtl());
        let measured = self
            .fill()
            .translucent()
            .then(|| Rc::new(Cell::new(None::<(Bounds<Pixels>, SteppedCard)>)));
        let background = measured.clone().map(|measured| {
            let pages_under = self.pages_under();
            div()
                .debug_selector(|| "stepped-background".into())
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window, _| {
                            if let Some((bounds, card)) = measured.get() {
                                card.paint_background(bounds, colors, &pages_under, window);
                            }
                        },
                    )
                    .size_full(),
                )
                .into_any_element()
        });
        let frame = div()
            .debug_selector(|| "stepped-card".into())
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                canvas(
                    move |bounds, _, _| {
                        let left = f32::from(bounds.left());
                        let top = f32::from(bounds.top());
                        let (before, after) = if rtl {
                            (shape.inset, lead)
                        } else {
                            (lead, shape.inset)
                        };
                        let edge = left + cover.map_or(before, |cover| -cover.reach());
                        let step = match cover {
                            Some(cover) => merged.then_some(Step {
                                right: left - cover.column + cover.controls,
                                bottom: top + row,
                                reach: cover.controls - cover.rest,
                            }),
                            None => controls.get().map(|controls| Step {
                                right: f32::from(controls.right()),
                                bottom: f32::from(controls.bottom()),
                                reach: f32::from(controls.right()) - edge,
                            }),
                        };
                        let card = SteppedCard {
                            left: edge,
                            // Below a header, the header is the chrome.
                            top: top + if merged { shape.inset } else { 0. },
                            right: f32::from(bounds.right()) - after,
                            bottom: f32::from(bounds.bottom()) - shape.inset,
                            radius: shape.radius,
                            step,
                        };
                        if let Some(measured) = measured {
                            measured.set(Some((bounds, card)));
                        }
                        card
                    },
                    move |bounds, card, window, _| card.paint(bounds, colors, window),
                )
                .size_full(),
            )
            .into_any_element();
        (background, Some(frame))
    }
}
