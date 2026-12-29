//! Bare titles on one card around everything beside the sidebar. The chosen
//! one reads by its color alone and keeps its close button: a filled or
//! outlined tab would crowd the card's stepped corner beside it. Each leads
//! with what runs in it and ends with its status.

use super::{
    Card, DOT_GAP, FLOATING_NEW_TAB_WIDTH, FLOATING_PADDING, TabContext, TabFace, TabLayout,
    TabShape, TabState, close_button, floating_new_tab, kind_icon, lock_mark, mute_mark,
    status_mark, status_width, zoom_mark,
};
use crate::{
    config::{FontConfig, Theme, corners, mix},
    sidebar::Indicators,
};
use gpui::{prelude::*, *};

/// Space around each title's wash, inside the tab, so washes never touch.
const MARGIN_X: f32 = 2.;
/// Above and below it, which keeps the title level with the window's
/// controls and its wash clear of the chrome the card's inset draws on top.
const MARGIN_Y: f32 = 6.;

const PAD_LEFT: f32 = 10.;
const PAD_RIGHT: f32 = 5.;

/// The gap between a tab's parts.
const GAP: f32 = 7.;

const ICON: f32 = 12.;
const CLOSE: f32 = 16.;

/// The card around the strips and what they show.
const CARD: Card = Card {
    inset: 6.,
    radius: 10.5,
};

pub(super) struct Stepped;

impl TabLayout for Stepped {
    fn card(&self) -> Option<Card> {
        Some(CARD)
    }

    fn panes(&self) -> &'static dyn super::panes::PaneChrome {
        &super::panes::Classic
    }

    fn width(&self, title: f32, shape: TabShape, font: &FontConfig, indicators: Indicators) -> f32 {
        let status = status_width(shape.lead, font, indicators).map_or(0., |dot| dot + GAP);
        let zoom = shape.marks_width();
        (2. * MARGIN_X + PAD_LEFT + ICON + GAP + title + zoom + GAP + status + CLOSE + PAD_RIGHT)
            .max(crate::TAB_WIDTH)
    }

    fn colors(&self, state: TabState, theme: &Theme) -> (u32, u32) {
        let text = match (state.selected, state.active) {
            (true, true) => theme.foreground,
            (true, false) => theme.subtext(),
            (false, _) => theme.muted,
        };
        // The card's own ground, which the tabs lie on without a fill.
        (theme.background, text)
    }

    fn tab(
        &self,
        base: Stateful<Div>,
        face: TabFace,
        state: TabState,
        cx: &TabContext<'_>,
    ) -> Stateful<Div> {
        let TabFace {
            label,
            mark,
            zoomed,
            muted,
            lock,
            probe,
            close,
        } = face;
        let (_, text) = self.colors(state, cx.theme);
        let theme = cx.theme;
        let hover = probe.hover_group();
        let wash = mix(theme.background, theme.active, 45);
        let pill = div()
            .flex()
            .items_center()
            .gap(px(GAP))
            .min_w(px(crate::TAB_WIDTH - 2. * MARGIN_X))
            .h_full()
            .pl(px(PAD_LEFT))
            .pr(px(PAD_RIGHT))
            .rounded(px(corners::CONTROL))
            .text_color(rgb(text))
            .when(!state.selected, |pill| pill.hover(move |s| s.bg(rgb(wash))))
            .child(kind_icon(&mark, &probe, ICON, text, cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(DOT_GAP))
                    .child(label)
                    .children(zoom_mark(zoomed, &probe, text, cx))
                    .children(mute_mark(muted, &probe, text, cx))
                    .children(lock_mark(lock, &probe, text, cx)),
            )
            .children(status_mark(&mark, &probe, cx))
            .child(
                div()
                    .flex_none()
                    .when(!state.selected && !cx.keyboard(), |slot| {
                        slot.opacity(0.)
                            .group_hover(hover.clone(), |s| s.opacity(1.))
                    })
                    .child(close_button(close, &probe, CLOSE, text, cx)),
            );
        base.group(hover)
            .px(px(MARGIN_X))
            .py(px(MARGIN_Y))
            .flex_none()
            .flex()
            .cursor_pointer()
            .child(pill)
    }

    fn padding(&self) -> f32 {
        FLOATING_PADDING
    }

    fn new_tab(&self, base: Stateful<Div>, icon: AnyElement, theme: &Theme) -> Stateful<Div> {
        floating_new_tab(base, icon, theme)
    }

    fn new_tab_width(&self) -> f32 {
        FLOATING_NEW_TAB_WIDTH
    }
}
