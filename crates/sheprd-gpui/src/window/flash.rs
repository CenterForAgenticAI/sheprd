//! The brief message over the terminal: "copied to clipboard", why a
//! shortcut did nothing, or how to do what a gesture did not. It answers the
//! user's own gesture, so it needs no dismissing and retires on its own. Any
//! window code can raise one with [`SheprdWindow::show_flash`]; nothing here
//! names individual messages. It fades in where it shows and fades back out
//! when its time is up. A sticky one, for a refusal the user has to act on,
//! stays until they close it or a newer flash takes its place.
// i18n: migrated

use super::SheprdWindow;
use crate::i18n::fl;
use crate::{
    config::{ClipboardToastPosition, Theme},
    motion::{self, ENTER, LEAVE},
};
use gpui::{AnyElement, Context, SharedString, div, prelude::*, px, rgb, svg};
use std::time::{Duration, Instant};

/// How long a flash stays up, matching herdr's own clipboard feedback.
const FLASH_DURATION: Duration = Duration::from_secs(2);

/// How long a hint stays up. It teaches rather than confirms, so it needs a
/// read, not a glance.
const HINT_DURATION: Duration = Duration::from_secs(4);

/// How far the flash over the terminal slides in from the edge it sits by.
const SLIDE: f32 = 6.;

/// Whether the flash reports something done or something declined, or
/// suggests another way to do what was tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Hint,
    Success,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Flash {
    pub(crate) tone: Tone,
    pub(crate) text: SharedString,
    /// Stays up until closed or replaced, rather than retiring on a timer.
    pub(crate) sticky: bool,
}

impl Flash {
    pub(crate) fn success(text: impl Into<SharedString>) -> Self {
        Self {
            tone: Tone::Success,
            text: text.into(),
            sticky: false,
        }
    }

    pub(crate) fn warning(text: impl Into<SharedString>) -> Self {
        Self {
            tone: Tone::Warning,
            text: text.into(),
            sticky: false,
        }
    }

    pub(crate) fn hint(text: impl Into<SharedString>) -> Self {
        Self {
            tone: Tone::Hint,
            text: text.into(),
            sticky: false,
        }
    }

    /// Keeps the flash up until the user closes it or a newer one replaces
    /// it: for a refusal that asks them to do something first.
    pub(crate) fn sticky(self) -> Self {
        Self {
            sticky: true,
            ..self
        }
    }

    /// Green for something done, yellow for something declined, blue for a
    /// suggestion, as the window's other notices use it.
    pub(crate) fn accent(&self, theme: &Theme) -> u32 {
        theme.ink(match self.tone {
            Tone::Hint => theme.palette[4],
            Tone::Success => theme.palette[2],
            Tone::Warning => theme.palette[3],
        })
    }

    fn duration(&self) -> Duration {
        match self.tone {
            Tone::Hint => HINT_DURATION,
            Tone::Success | Tone::Warning => FLASH_DURATION,
        }
    }
}

/// How the flash comes and goes, timed by [`motion::now`] rather than the
/// real time its expiry keeps.
#[derive(Debug, Default)]
pub(crate) struct Motion {
    /// When the flash up now began to fade in.
    since: Option<Instant>,
    /// The flash that retired, fading out from when it did.
    leaving: Option<(Flash, Instant)>,
}

impl Motion {
    fn moving(&self, now: Instant) -> bool {
        self.since
            .is_some_and(|since| motion::progress(since, now, ENTER).is_some())
            || self
                .leaving
                .as_ref()
                .is_some_and(|(_, since)| motion::progress(*since, now, LEAVE).is_some())
    }
}

impl SheprdWindow {
    /// Replaces whatever flash is up, so the newest gesture is the one answered.
    /// A flash already up takes the new text where it is, without fading again.
    pub(crate) fn show_flash(&mut self, flash: Flash, cx: &mut Context<Self>) {
        let expires = Instant::now() + flash.duration();
        if self.flash.is_none() {
            self.flash_motion.since = Some(motion::now());
        }
        self.flash_motion.leaving = None;
        self.flash = Some((flash, expires));
        cx.notify();
    }

    /// The flash to draw and how much of it shows, from 0 to 1: the one up
    /// now as it fades in, or the one that just retired as it fades out.
    pub(crate) fn flash_shown(&self) -> Option<(&Flash, f32)> {
        let now = motion::now();
        if let Some((flash, _)) = &self.flash {
            let shown = self
                .flash_motion
                .since
                .and_then(|since| motion::progress(since, now, ENTER))
                .unwrap_or(1.);
            return Some((flash, shown));
        }
        let (flash, since) = self.flash_motion.leaving.as_ref()?;
        motion::progress(*since, now, LEAVE).map(|k| (flash, 1. - k))
    }

    /// The flash over the terminal cells, as it fades and slides in or out.
    /// Direct feedback for the user's own gesture, not a daemon notice: it
    /// sits over the cells it copied and needs no dismissing.
    pub(super) fn render_flash(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        use ClipboardToastPosition::*;
        let (flash, shown) = self.flash_shown()?;
        let position = self.config.clipboard_toast.position;
        // It comes in from the edge it sits by and goes back to it.
        let edge = px(12. - (1. - shown) * SLIDE);
        Some(
            div()
                .absolute()
                .opacity(shown)
                .map(|row| match position {
                    TopLeft | TopCenter | TopRight => row.top(edge),
                    BottomLeft | BottomCenter | BottomRight => row.bottom(edge),
                })
                .map(|row| match position {
                    TopLeft | BottomLeft => row.justify_start(),
                    TopCenter | BottomCenter => row.justify_center(),
                    TopRight | BottomRight => row.justify_end(),
                })
                // The flash spans the cells, so centering centers on
                // them and a corner is the corner of the grid.
                .left_0()
                .right_0()
                .px(px(12.))
                .flex()
                .overflow_hidden()
                .child(self.flash_pill(flash, cx)),
        )
    }

    /// The flash's bordered pill. A sticky one asks for a read: it wraps
    /// rather than cutting the text short, and carries a close button.
    fn flash_pill(&self, flash: &Flash, cx: &mut Context<Self>) -> gpui::Div {
        let sticky = flash.sticky;
        div()
            .debug_selector(|| "flash".into())
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(6.))
            .rounded(px(crate::config::corners::CONTROL))
            .border_1()
            .border_color(rgb(flash.accent(&self.theme)))
            .bg(rgb(self.theme.surface))
            .text_color(rgb(self.theme.foreground))
            .child(
                div()
                    .size(px(6.))
                    .flex_none()
                    .rounded_full()
                    .bg(rgb(flash.accent(&self.theme))),
            )
            .child(if sticky {
                div().min_w_0().child(flash.text.clone())
            } else {
                div().truncate().child(flash.text.clone())
            })
            .when(sticky, |row| row.child(self.render_flash_close(cx)))
    }

    /// A sticky flash in `slot` as a full-width bar, for a page's toolbar or
    /// a stand-in, whose own one-line flash would cut it short and offer no
    /// close button. None when the flash up is not sticky or not this slot's.
    pub(crate) fn render_sticky_flash(
        &self,
        slot: crate::browser::Slot,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (flash, shown) = self
            .flash_shown()
            .filter(|(flash, _)| flash.sticky && self.flash_in_slot(slot))?;
        Some(
            div()
                .flex_none()
                .w_full()
                .px(px(12.))
                .py(px(6.))
                .flex()
                .justify_center()
                .opacity(shown)
                .child(self.flash_pill(flash, cx))
                .into_any_element(),
        )
    }

    /// The flash a one-line display shows in `slot`: a non-sticky one, as a
    /// sticky one shows in [`Self::render_sticky_flash`] instead.
    pub(crate) fn inline_flash_shown(&self, slot: crate::browser::Slot) -> Option<(&Flash, f32)> {
        self.flash_shown()
            .filter(|(flash, _)| !flash.sticky && self.flash_in_slot(slot))
    }

    /// The sticky flash's close button.
    fn render_flash_close(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("flash-dismiss")
            .debug_selector(|| "flash-dismiss".into())
            .role(gpui::Role::Button)
            .aria_label(fl!("window-dismiss"))
            .flex_none()
            .size(px(20.))
            .rounded(px(crate::config::corners::CONTROL))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|style| style.bg(rgb(self.theme.active)))
            .child(
                svg()
                    .path("icons/close.svg")
                    .size(px(10.))
                    .text_color(rgb(self.theme.foreground)),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.dismiss_flash(cx);
            }))
    }

    /// Retires the flash up now, fading it out.
    pub(crate) fn dismiss_flash(&mut self, cx: &mut Context<Self>) {
        if let Some((flash, _)) = self.flash.take() {
            self.flash_motion.leaving = Some((flash, motion::now()));
            cx.notify();
        }
    }

    /// Whether `slot` is the group that carries the window's flash: the active
    /// group in a split, or the sole group when no split layout exists yet.
    pub(crate) fn flash_in_slot(&self, slot: crate::browser::Slot) -> bool {
        self.active_group()
            .map_or(slot.index == 0, |active| active == slot.id)
    }

    /// Overlays the active flash on a group's body when that group is in use
    /// and does not render the flash inside its own chrome.
    pub(super) fn with_flash(
        &self,
        body: AnyElement,
        slot: crate::browser::Slot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(flash) = self
            .flash_in_slot(slot)
            .then(|| self.render_flash(cx))
            .flatten()
        else {
            return body;
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(body)
            .child(flash)
            .into_any_element()
    }

    /// Whether the flash is still fading in or out.
    pub(crate) fn flash_moving(&self) -> bool {
        self.flash_motion.moving(motion::now())
    }

    /// Retires the flash once its time is up. `true` when the window has to
    /// repaint without it.
    pub(crate) fn tick_flash(&mut self, now: Instant) -> bool {
        if self
            .flash
            .as_ref()
            .is_none_or(|(flash, expires)| flash.sticky || now < *expires)
        {
            return false;
        }
        if let Some((flash, _)) = self.flash.take() {
            self.flash_motion.leaving = Some((flash, motion::now()));
        }
        true
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests;
