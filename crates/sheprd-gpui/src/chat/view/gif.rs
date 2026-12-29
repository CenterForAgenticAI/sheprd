//! An animated GIF, looping at its own pace. GPUI's image element stands
//! still whenever [`gpui::App::reduce_motion`] is on, on battery too. A GIF is
//! what someone sent, not decoration, so it plays on there; where the person
//! asked for less motion it waits for its play button.
//!
//! A timer for each of its frames draws the next, so a GIF costs as many
//! redraws as it has frames, and none while it is off screen or its window is
//! in the background.

use crate::{config::Theme, i18n::fl, motion};
use gpui::{prelude::*, *};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Across the play button, on a picture with room for it.
const BUTTON: f32 = 44.;
/// The most of a smaller picture's short side that it covers.
const COVERS: f32 = 0.6;
/// Names the picture its pause button shows over.
const GROUP: &str = "chat-gif";

/// The frames of `texture`, filling its parent.
#[derive(IntoElement)]
pub(super) struct Gif {
    texture: Arc<RenderImage>,
    /// Across the play button.
    button: f32,
    corners: Pixels,
    foreground: Hsla,
    surface: Hsla,
    #[cfg(test)]
    name: Option<&'static str>,
}

impl Gif {
    /// For a `texture` that moves, drawn `width` by `height`.
    pub(super) fn new(
        texture: &Arc<RenderImage>,
        (width, height): (f32, f32),
        corners: Pixels,
        theme: &Theme,
    ) -> Option<Self> {
        (texture.frame_count() > 1).then(|| Self {
            texture: texture.clone(),
            button: (width.min(height) * COVERS).min(BUTTON),
            corners,
            foreground: rgb(theme.foreground).into(),
            surface: rgba((theme.surface << 8) | 0xeb).into(),
            #[cfg(test)]
            name: None,
        })
    }

    /// Names this GIF in debug selectors when a test renders more than one.
    #[cfg(test)]
    pub(super) fn named(mut self, name: &'static str) -> Self {
        self.name = Some(name);
        self
    }
}

/// How far a GIF is, for as long as it is on screen.
#[derive(Default)]
struct Playback {
    frame: usize,
    /// The person pressed play where GIFs wait for it.
    started: bool,
    /// When the next frame is due.
    due: Option<Instant>,
    /// Draws the next frame; dropped, it does not come.
    next: Option<Task<()>>,
}

impl Playback {
    /// Has the next frame of `texture` come in its time, or none.
    fn follow(&mut self, texture: &RenderImage, plays: bool, cx: &mut Context<Self>) {
        let count = texture.frame_count();
        self.frame = self.frame.min(count.saturating_sub(1));
        if !plays {
            self.next = None;
            self.due = None;
            return;
        }
        if self.next.is_some() {
            return;
        }
        let now = cx.background_executor().now();
        let delay = Duration::from(texture.delay(self.frame));
        // From when this frame was due, not drawn, so that lateness does not
        // add up. One that is a whole frame late starts over from now.
        let due = self
            .due
            .map(|due| due + delay)
            .filter(|due| *due > now)
            .unwrap_or(now + delay);
        self.due = Some(due);
        let timer = cx
            .background_executor()
            .timer(due.saturating_duration_since(now));
        self.next = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |this, cx| {
                this.next = None;
                this.frame = (this.frame + 1) % count;
                cx.notify();
            });
        }));
    }
}

impl RenderOnce for Gif {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let playback = window.use_keyed_state("chat-gif", cx, |_, _| Playback::default());
        let waits = motion::pictures_wait(cx);
        let started = playback.read(cx).started;
        let plays = window.is_window_active() && (started || !waits);
        playback.update(cx, |playback, cx| {
            playback.follow(&self.texture, plays, cx);
        });
        let frame = playback.read(cx).frame;
        #[cfg(test)]
        let name = self.name;
        let (texture, corners) = (self.texture, self.corners);
        let picture = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let fitted = ObjectFit::Contain.get_bounds(bounds, texture.size(frame));
                let corners = Corners::all(corners);
                if let Err(error) =
                    window.paint_image(bounds, fitted, corners, texture, frame, false)
                {
                    tracing::warn!(%error, "could not draw a GIF's frame");
                }
            },
        )
        .size_full();
        let button = waits.then(|| {
            let (icon, label) = if started {
                ("icons/pause.svg", fl!("chat-gif-pause"))
            } else {
                ("icons/play.svg", fl!("chat-gif-play"))
            };
            div()
                .id("chat-gif-button")
                .debug_selector(move || {
                    #[cfg(test)]
                    if let Some(name) = name {
                        return format!("chat-gif-button-{name}");
                    }
                    "chat-gif-button".into()
                })
                .role(Role::Button)
                .aria_label(label)
                .size(px(self.button))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .bg(self.surface)
                .shadow_md()
                .when(started, |button| {
                    button
                        .opacity(0.)
                        .group_hover(GROUP, |button| button.opacity(1.))
                })
                // A click on the picture itself opens or closes it.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    playback.update(cx, |playback, cx| {
                        playback.started = !playback.started;
                        cx.notify();
                    });
                })
                .child(
                    svg()
                        .path(icon)
                        .size(px(self.button * 0.45))
                        .text_color(self.foreground),
                )
        });
        div()
            .debug_selector(move || {
                #[cfg(test)]
                if let Some(name) = name {
                    return format!("chat-gif-frame-{name}-{frame}");
                }
                format!("chat-gif-frame-{frame}")
            })
            .group(GROUP)
            .relative()
            .size_full()
            .child(picture)
            .children(button.map(|button| {
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(button)
            }))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
