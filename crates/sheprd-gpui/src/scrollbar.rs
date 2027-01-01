//! The look every vertical scrollbar in the app shares: a thumb along the
//! end edge, slim at rest, that widens as the pointer nears the edge or holds
//! it, so it is easy to see and to hit without crowding the content. The
//! scrollbars keep their own thumb math and drags; this draws them alike.
//! A terminal pane paints its thumb itself, at the same widths.
use crate::{
    browser::Thumb,
    config::{ScrollbarGrabWidth, ScrollbarWidth},
    direction::Logical,
    motion,
    panel_resize::GripHold,
};
use gpui::{prelude::*, *};

/// The app publishes its validated appearance at startup and on config reload.
fn widths(cx: &App) -> (ScrollbarWidth, ScrollbarGrabWidth) {
    cx.try_global::<crate::app::InitialAppearance>()
        .map(|appearance| {
            (
                appearance.config.scrollbar_width,
                appearance.config.scrollbar_grab_width,
            )
        })
        .unwrap_or_default()
}

/// Terminal panes have their own fixed, one-column hit area.
pub(crate) fn width(cx: &App) -> ScrollbarWidth {
    widths(cx).0
}

/// The thumb's margin from the edge.
pub(crate) const INSET: f32 = 2.;
/// How opaque the thumb draws over the muted color: at rest, near, held.
pub(crate) const ALPHA: u32 = 0x80;
pub(crate) const HOVER_ALPHA: u32 = 0xc0;
const HELD_ALPHA: u32 = 0xe0;

/// The scrollbar over the end edge of a `relative()` parent: a band
/// along the whole track that widens the thumb while the pointer is in
/// it, holding `grip`, the thumb's grabbable box at `thumb`. The caller
/// gives `grip` its id, selector, and handlers; `name` keys the hover state
/// and must be unique in the window. `top` and `height` place the track in
/// the parent, its whole height when `height` is `None`.
pub(crate) fn vertical(
    name: &str,
    top: f32,
    height: Option<f32>,
    end: f32,
    thumb: Thumb,
    muted: u32,
    grip: Stateful<Div>,
) -> impl IntoElement {
    let band = SharedString::from(name.to_owned());
    let grip = grip
        .absolute()
        .inset_e(px(0.))
        .top(px(thumb.left))
        .w_full()
        .h(px(thumb.width))
        // The wheel still scrolls the content over the thumb.
        .block_mouse_except_scroll();
    let track = div()
        .absolute()
        .top(px(top))
        .map(|track| match height {
            Some(height) => track.h(px(height)),
            None => track.bottom_0(),
        })
        .inset_e(px(end));
    Vertical {
        band,
        muted,
        track,
        grip,
    }
}

/// The grip blocks the track's hitbox under the thumb. Listen for hover
/// on both and track the press across GPUI clearing active styles on drag.
#[derive(IntoElement)]
struct Vertical {
    track: Div,
    band: SharedString,
    muted: u32,
    grip: Stateful<Div>,
}

impl RenderOnce for Vertical {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            band,
            muted,
            track,
            grip,
        } = self;
        let hold = GripHold::keyed(SharedString::from(format!("{band}-hold")), window, cx);
        // Only the grip takes presses. The rest of the track lets clicks
        // and wheel events through to the content.
        let track = hold.listen_hover(1, track.id(band.clone()));
        let pressed = hold.pressed(cx);
        let wide = pressed || hold.hovered(cx);
        let now = motion::now();
        let expansion = window.use_keyed_state(band.clone(), cx, |_, _| motion::Toggle::default());
        let expansion = expansion.update(cx, |toggle, cx| {
            toggle.set(wide, now, cx.reduce_motion());
            *toggle
        });
        if expansion.moving(now) {
            window.request_animation_frame();
        }
        let (width, grab) = widths(cx);
        // Keep the full thumb clickable, even when the requested band is
        // narrower. Use the same width at rest so hover cannot move the target.
        let edge = grip_width(width, grab);
        let (thickness, opacity) = look(width, expansion.shown(now), pressed);
        let grip = hold
            .listen(0, grip)
            .pe(px(INSET))
            .ps(px(edge - INSET - thickness))
            .opacity(opacity);
        let pill_band = band.clone();
        let grip = grip.child(
            div()
                .debug_selector(move || format!("{pill_band}-pill"))
                .size_full()
                .rounded_full()
                .bg(rgb(muted)),
        );
        track
            .w(px(edge))
            .debug_selector(move || format!("{band}-track"))
            .child(grip)
    }
}

/// Only the painted thumb changes size. A press gives immediate feedback
/// even if the pointer caught the thumb while it was widening.
fn look(width: ScrollbarWidth, expansion: f32, pressed: bool) -> (f32, f32) {
    let thickness = width.rest() + (width.hover() - width.rest()) * expansion;
    let alpha = if pressed {
        HELD_ALPHA as f32
    } else {
        ALPHA as f32 + (HOVER_ALPHA - ALPHA) as f32 * expansion
    };
    (thickness, alpha / 255.)
}

fn grip_width(width: ScrollbarWidth, grab: ScrollbarGrabWidth) -> f32 {
    grab.pixels().max(width.hover() + INSET)
}

pub(crate) fn grab_width(config: &crate::config::Config) -> Pixels {
    px(grip_width(
        config.scrollbar_width,
        config.scrollbar_grab_width,
    ))
}

#[derive(Default)]
struct OverlayState {
    grab: Option<Pixels>,
    expansion: motion::Toggle,
}

impl OverlayState {
    fn release(&mut self, cx: &mut Context<Self>) {
        if self.grab.take().is_some() {
            cx.notify();
        }
    }
}

const MIN_THUMB: f32 = 16.;

/// The thumb of a scroll handle: where `max` pixels of overflow, scrolled
/// by `offset` (GPUI's negative scroll offset), sit within `viewport`. `None`
/// when everything fits or the track has no room for thumb travel.
pub(crate) fn scroll_thumb(
    viewport: Bounds<Pixels>,
    offset: Pixels,
    max: Pixels,
    width: f32,
) -> Option<Bounds<Pixels>> {
    let (height, max) = (f32::from(viewport.size.height), f32::from(max));
    if max < 1. || height <= MIN_THUMB {
        return None;
    }
    let thumb = (height * height / (height + max)).max(MIN_THUMB);
    let scrolled = (-f32::from(offset)).clamp(0., max);
    let top = (height - thumb) * scrolled / max;
    Some(Bounds::new(
        point(
            if crate::direction::is_rtl() {
                viewport.left() + px(INSET)
            } else {
                viewport.right() - px(width + INSET)
            },
            viewport.top() + px(top),
        ),
        size(px(width), px(thumb)),
    ))
}

/// Lay out the hit area after the list, so the first frame and every wheel
/// event use the very same thumb for painting and dragging.
pub(crate) fn overlay(
    id: &'static str,
    scroll: &ScrollHandle,
    theme: &crate::config::Theme,
    config: &crate::config::Config,
    end: Pixels,
) -> impl IntoElement + use<> {
    let muted = theme.muted;
    let width = config.scrollbar_width;
    let grab_width = grab_width(config);
    let handle = scroll.clone();
    canvas(
        move |_, window, cx| {
            let mut view = handle.bounds();
            // Leave the resize grip outside both the paint and hit area.
            view.size.width -= end;
            if crate::direction::is_rtl() {
                view.origin.x += end;
            }
            let thumb = scroll_thumb(view, handle.offset().y, handle.max_offset().y, width.rest())?;
            let left = if crate::direction::is_rtl() {
                view.left()
            } else {
                view.right() - grab_width
            };
            let grip = Bounds::new(
                point(left, thumb.top()),
                size(grab_width, thumb.size.height),
            );
            let hitbox = window.insert_hitbox(grip, HitboxBehavior::BlockMouseExceptScroll);
            // Insert last so the band also sees hover over the blocking grip.
            let track = window.insert_hitbox(
                Bounds::new(point(left, view.top()), size(grab_width, view.size.height)),
                HitboxBehavior::Normal,
            );
            let state = window.use_keyed_state(id, cx, |_, _| OverlayState::default());
            Some((thumb, hitbox, track, state, handle))
        },
        move |_, bar, window, cx| {
            let Some((mut thumb, hitbox, track, state, handle)) = bar else {
                return;
            };
            let hovered = track.is_hovered(window);
            let now = motion::now();
            let (expansion, pressed) = state.update(cx, |state, cx| {
                let pressed = state.grab.is_some();
                state
                    .expansion
                    .set(pressed || hovered, now, cx.reduce_motion());
                (state.expansion, pressed)
            });
            if expansion.moving(now) {
                window.request_animation_frame();
            }
            let (thickness, opacity) = look(width, expansion.shown(now), pressed);
            if !crate::direction::is_rtl() {
                thumb.origin.x -= px(thickness) - thumb.size.width;
            }
            thumb.size.width = px(thickness);
            window.paint_quad(
                fill(thumb, rgb(muted).opacity(opacity)).corner_radii(px(thickness / 2.)),
            );

            let down = state.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if event.button != MouseButton::Left {
                    return;
                }
                match phase {
                    // A new press ends a previous drag even if its release
                    // happened outside the window with no intervening move.
                    DispatchPhase::Capture => down.update(cx, OverlayState::release),
                    DispatchPhase::Bubble if hitbox.is_hovered(window) => {
                        down.update(cx, |state, cx| {
                            state.grab = Some(event.position.y - thumb.top());
                            cx.notify();
                        });
                        cx.stop_propagation();
                    }
                    DispatchPhase::Bubble => {}
                }
            });
            // Keep following the pointer outside the narrow grip, even over
            // the other column. A missed release must not start a later drag.
            let moving = state.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let Some(offset) = moving.read(cx).grab else {
                    if track.is_hovered(window) != hovered {
                        window.refresh();
                    }
                    return;
                };
                if event.pressed_button != Some(MouseButton::Left) {
                    moving.update(cx, OverlayState::release);
                    return;
                }
                let view = handle.bounds();
                let travel = view.size.height - thumb.size.height;
                if travel > px(0.) {
                    let top = event.position.y - offset - view.top();
                    let fraction = (top / travel).clamp(0., 1.);
                    handle.set_offset(point(handle.offset().x, -handle.max_offset().y * fraction));
                    window.refresh();
                }
                cx.stop_propagation();
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture
                    && event.button == MouseButton::Left
                    && state.read(cx).grab.is_some()
                {
                    state.update(cx, OverlayState::release);
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests;
