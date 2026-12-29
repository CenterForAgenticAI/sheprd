//! The sidebar sliding out to the left when it is hidden and back in when it
//! is shown, within its own room: the terminal beside it is resized once,
//! when the sidebar is shown or once it has slid off, never as it moves. A
//! sidebar that collapses to the rail slides off before the rail takes its
//! place. With the activity bar, the bar stays and the panel beside it slides.

use crate::{
    SheprdWindow,
    motion::{self, Pace, Toggle},
};
use gpui::{Context, Window};

/// A card sliding over a sidebar that stays where it is and fades, for one
/// frame. Lengths run from the window's leading edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cover {
    /// The room the open sidebar takes, which the window keeps laid out.
    pub(crate) column: f32,
    /// The card's sliding edge.
    pub(crate) edge: f32,
    /// Where the card's upper part begins: with the edge, until the
    /// window's controls stop it.
    pub(crate) upper: f32,
    /// Where the tabs begin. They drift on after the upper part stops.
    pub(crate) tabs: f32,
    /// Where the controls end and the edge comes to rest, once closed.
    pub(crate) controls: f32,
    pub(crate) rest: f32,
    /// How far Back and Forward have moved toward where the closed
    /// sidebar's strip shows them.
    pub(crate) navigation: f32,
    /// How much of the sidebar shows, from 0 closed to 1 open.
    pub(crate) shown: f32,
    /// Closing leaves the icon rail, rather than nothing of the panel.
    pub(crate) rail: bool,
}

/// The share of the slide, from open, over which the panel fades out.
const PANEL_FADE: f32 = 0.74;

impl Cover {
    /// How far the card reaches over the sidebar's room.
    pub(crate) fn reach(self) -> f32 {
        self.column - self.edge
    }

    /// Whether the rail shows in place of the panel, which has faded by then.
    pub(crate) fn shows_rail(self) -> bool {
        self.rail && 1. - self.shown >= PANEL_FADE
    }

    /// The opacity of whichever of the two shows.
    pub(crate) fn opacity(self) -> f32 {
        let gone = 1. - self.shown;
        if self.shows_rail() {
            (gone - PANEL_FADE) / (1. - PANEL_FADE)
        } else {
            (1. - gone / PANEL_FADE).max(0.)
        }
    }
}

struct Advance {
    redraw: bool,
    moving: bool,
}

#[derive(Debug)]
pub(crate) struct SidebarSlide {
    toggle: Toggle,
    /// Set for the frame being drawn: the sidebar is hidden but still
    /// sliding off, so the window keeps its expanded layout.
    closing: bool,
    /// Whether the last frame drew it moving, so the frame after it ends
    /// lays the sidebar out settled.
    moving: bool,
    /// For the frame being drawn, the card covering the sidebar in place of
    /// the sidebar sliding; see [`Cover`].
    pub(crate) cover: Option<Cover>,
    /// Unit tests lay the sidebar out where a toggle leaves it unless one
    /// asks to see it move.
    #[cfg(test)]
    pub(crate) live: bool,
    /// A slide held with this much of the sidebar left, for tests to look at.
    #[cfg(test)]
    pub(crate) held: Option<f32>,
}

impl Default for SidebarSlide {
    fn default() -> Self {
        let mut toggle = Toggle::default();
        toggle.set(true, motion::now(), true);
        Self {
            toggle,
            closing: false,
            moving: false,
            cover: None,
            #[cfg(test)]
            live: false,
            #[cfg(test)]
            held: None,
        }
    }
}

impl SidebarSlide {
    /// Starts the sidebar sliding toward `visible` at `now`, at `pace`.
    pub(crate) fn set(&mut self, visible: bool, now: std::time::Instant, pace: Pace) {
        #[cfg(test)]
        let still = !self.live;
        #[cfg(not(test))]
        let still = false;
        self.toggle.set_at(visible, now, still, pace);
    }

    /// Moves the slide on to `now`, toward `visible`, and says whether the
    /// sidebar has to redraw for it and whether it still moves.
    fn advance(&mut self, visible: bool, now: std::time::Instant) -> Advance {
        if self.toggle.is_open() != visible {
            self.toggle.set(visible, now, true);
        }
        let moving = self.toggle.moving(now);
        self.closing = moving && !self.toggle.is_open();
        // Also on the frame that settles it.
        let redraw = moving || self.moving;
        self.moving = moving;
        Advance { redraw, moving }
    }

    /// Whether the window keeps the expanded sidebar's layout for the frame
    /// being drawn although the sidebar is hidden.
    pub(crate) fn closing(&self) -> bool {
        self.closing
    }
}

impl SheprdWindow {
    /// Moves the slide on for the frame being drawn. A sidebar shown or
    /// hidden some other way than a toggle, such as startup's collapsed
    /// setting, is simply there.
    pub(crate) fn tick_sidebar_slide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let advance = self
            .sidebar_slide
            .advance(self.sidebar_visible, motion::now());
        // The sidebar is a cached view: it redraws only when told.
        if advance.moving && self.card_shape().is_some() && cx.reduce_motion() {
            // The edge of so large a surface moves only when motion may.
            let visible = self.sidebar_visible;
            self.sidebar_slide.toggle.set(visible, motion::now(), true);
            self.sidebar_slide.closing = false;
        }
        if advance.redraw {
            self.sidebar_view.update(cx, |_, cx| cx.notify());
        }
        if advance.moving {
            window.request_animation_frame();
        }
    }

    /// How much of the sliding sidebar shows, `None` while it is still.
    pub(crate) fn sidebar_slide_shown(&self) -> Option<f32> {
        #[cfg(test)]
        if self.sidebar_slide.held.is_some() {
            return self.sidebar_slide.held;
        }
        self.sidebar_slide_shown_at(motion::now())
    }

    /// [`Self::sidebar_slide_shown`] at `now`.
    fn sidebar_slide_shown_at(&self, now: std::time::Instant) -> Option<f32> {
        let toggle = &self.sidebar_slide.toggle;
        toggle.moving(now).then(|| toggle.shown(now))
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests;
