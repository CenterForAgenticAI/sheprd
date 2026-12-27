//! Progress an agent reported on a space with `sheprd progress`, in the
//! pieces each layout draws it with: the amount as text, a bar or meter, a
//! wash behind the row, and a ring around a mark. Every piece takes the
//! room it is given and none changes a row's height. Work with no known end
//! keeps moving, so it never looks stalled; under Reduce Motion it rests
//! where its segment starts.

use super::{glyph_width, label_text};
use crate::config::{FontConfig, Theme};
use crate::control::protocol::work::{Progress, ProgressState};
use crate::direction::Logical;
use gpui::{prelude::*, *};
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

/// How long busy work's segment takes to sweep the track and come back, or
/// its arc to turn once round a ring.
const SWEEP: Duration = Duration::from_millis(1600);

/// What `workspace` on host `host` (its endpoint ID) shows now.
pub(super) fn of<'a>(cx: &'a App, host: &str, workspace: &str) -> Option<&'a Progress> {
    crate::space_progress::SpaceProgress::of(cx)?.get(host, workspace, Instant::now())
}

/// Where the filled part starts and how much of the track it covers, as
/// shares of it. Work with no known end shows a short segment off the start.
fn span(state: ProgressState) -> (f32, f32) {
    match state {
        ProgressState::Busy => (0.35, 0.3),
        ProgressState::Done => (0., 1.),
        other => (0., f32::from(other.percent().unwrap_or(0).min(100)) / 100.),
    }
}

/// Where busy work's segment starts at `turn` of its sweep: from the start
/// of the track to its end and back, at rest where [`span`] places it.
fn sweep(turn: f32) -> f32 {
    let (rest, share) = span(ProgressState::Busy);
    let reach = (1. - share) / 2.;
    rest + reach * (turn * std::f32::consts::TAU).sin()
}

/// A busy segment as `fill`, moved along its track.
fn swept(key: &str, piece: &str, fill: Div) -> AnyElement {
    fill.with_animation(
        ElementId::Name(format!("progress-{piece}-busy-{key}").into()),
        Animation::new(crate::motion::duration(SWEEP))
            .repeat()
            .with_max_fps(crate::mark_layer::MAX_FPS),
        |fill, turn| fill.inset_s(relative(sweep(turn))),
    )
    .into_any_element()
}

/// How far round a ring busy work's arc has turned, from one clock every
/// ring shares, so rings drawn together turn together.
fn turned() -> f32 {
    static START: OnceLock<Instant> = OnceLock::new();
    let elapsed = START.get_or_init(Instant::now).elapsed();
    (elapsed.as_secs_f32() / SWEEP.as_secs_f32()).fract()
}

/// The hue of the filled part and the amount: the accent while running,
/// green once done, red once failed.
pub(super) fn color(state: ProgressState, theme: &Theme) -> u32 {
    match state {
        ProgressState::Running { .. } => theme.primary(),
        ProgressState::Busy => theme.subtext(),
        ProgressState::Done => theme.ink(theme.palette[2]),
        ProgressState::Failed { .. } => theme.ink(theme.palette[1]),
    }
}

/// `15%`, or a mark for work with no percent to show.
pub(super) fn amount(state: ProgressState) -> SharedString {
    match state {
        ProgressState::Running { percent } => format!("{percent}%").into(),
        ProgressState::Busy => "…".into(),
        ProgressState::Done => "✓".into(),
        ProgressState::Failed { .. } => "✕".into(),
    }
}

/// A row's status word with the amount after it, for a tooltip.
pub(super) fn worded(word: Option<String>, state: Option<ProgressState>) -> Option<String> {
    match (word, state) {
        (Some(word), Some(state)) => Some(format!("{word} · {}", amount(state))),
        (None, Some(state)) => Some(amount(state).to_string()),
        (word, None) => word,
    }
}

/// The room [`amount`] takes at text `size`, with a pixel to spare for marks
/// a little wider than the font's average glyph.
pub(super) fn amount_width(state: ProgressState, font: &FontConfig, size: f32) -> f32 {
    let glyph = glyph_width(font) * size / font.size;
    (amount(state).chars().count() as f32 * glyph).ceil() + 1.
}

/// The amount, in the progress hue, drawn at text `size` in the room
/// [`amount_width`] gives it at that size, so what is measured is what is
/// drawn and nothing is clipped.
pub(super) fn amount_text(
    key: &str,
    state: ProgressState,
    (font, size): (&FontConfig, f32),
    theme: &Theme,
) -> Div {
    div()
        .debug_selector(|| format!("progress-amount-{key}"))
        .flex_none()
        .w(px(amount_width(state, font, size)))
        .text_size(px(size))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_color(rgb(color(state, theme)))
        .child(label_text(&amount(state)))
}

fn track(theme: &Theme) -> Rgba {
    translucent(theme.foreground, 0x24)
}

fn translucent(color: u32, alpha: u8) -> Rgba {
    rgba((color << 8) | u32::from(alpha))
}

/// A rounded track as wide as its parent, `height` tall, filled as far as
/// the work has come.
pub(crate) fn bar(key: &str, state: ProgressState, height: f32, theme: &Theme) -> Div {
    let (start, share) = span(state);
    let fill = div()
        .absolute()
        .top_0()
        .bottom_0()
        .inset_s(relative(start))
        .w(relative(share.max(0.02)))
        .rounded_full()
        .bg(rgb(color(state, theme)));
    div()
        .debug_selector(|| format!("progress-bar-{key}"))
        .relative()
        .w_full()
        .h(px(height))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .bg(track(theme))
        .child(match state {
            ProgressState::Busy => swept(key, "bar", fill),
            _ => fill.into_any_element(),
        })
}

/// A translucent fill behind a row's content, from its start as far as the
/// work has come. The caller places it first, so text draws over it.
pub(super) fn wash(key: &str, state: ProgressState, radius: f32, theme: &Theme) -> Div {
    let (start, share) = span(state);
    let fill = div()
        .absolute()
        .top_0()
        .bottom_0()
        .inset_s(relative(start))
        .w(relative(share))
        .rounded(px(radius))
        .bg(translucent(color(state, theme), 0x30));
    let wash = div()
        .debug_selector(|| format!("progress-wash-{key}"))
        .absolute()
        .inset_0();
    match state {
        ProgressState::Busy => wash.child(swept(key, "wash", fill)),
        _ => wash.child(fill),
    }
}

/// [`wash`] within a row's highlight: inset from the row's edges as the
/// highlight is, so the two meet.
pub(super) fn row_wash(
    key: &str,
    state: ProgressState,
    look: &super::layout::SidebarLook,
    theme: &Theme,
) -> Div {
    let edge = px(look.spacing() / 2.);
    div()
        .absolute()
        .inset_s(px(look.inset()))
        .inset_e(px(look.inset()))
        .top(edge)
        .bottom(edge)
        .child(wash(key, state, look.inset().min(4.), theme))
}

/// A ring `diameter` across: the track all round, and the filled arc from
/// the top, clockwise. The caller centres it over the mark it surrounds.
pub(super) fn ring(
    key: &str,
    state: ProgressState,
    diameter: f32,
    stroke: f32,
    theme: &Theme,
) -> Div {
    let fill = Hsla::from(rgb(color(state, theme)));
    let back = Hsla::from(track(theme));
    let (start, share) = span(state);
    let busy = state == ProgressState::Busy;
    div()
        .debug_selector(|| format!("progress-ring-{key}"))
        .flex_none()
        .size(px(diameter))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    // A busy arc turns on its own clock, asking for the next
                    // frame only while motion is allowed.
                    let start = if busy && !cx.reduce_motion() {
                        window.request_animation_frame();
                        turned()
                    } else {
                        start
                    };
                    let center = bounds.center();
                    let radius = (diameter - stroke) / 2.;
                    let arc = |from: f32, turn: f32| {
                        let steps = ((64. * turn).ceil() as usize).max(2);
                        let mut path = PathBuilder::stroke(px(stroke));
                        for step in 0..=steps {
                            let turned = from + turn * step as f32 / steps as f32;
                            let angle =
                                std::f32::consts::TAU * turned - std::f32::consts::FRAC_PI_2;
                            let at = point(
                                center.x + px(radius * angle.cos()),
                                center.y + px(radius * angle.sin()),
                            );
                            if step == 0 {
                                path.move_to(at);
                            } else {
                                path.line_to(at);
                            }
                        }
                        path.build()
                    };
                    if let Ok(path) = arc(0., 1.) {
                        window.paint_path(path, back);
                    }
                    if share > 0.
                        && let Ok(path) = arc(start, share)
                    {
                        window.paint_path(path, fill);
                    }
                },
            )
            .size_full(),
        )
}

/// `mark` with a ring around it, `diameter` across, in a box of that size.
pub(super) fn ringed(
    key: &str,
    state: ProgressState,
    diameter: f32,
    mark: impl IntoElement,
    theme: &Theme,
) -> Div {
    let stroke = (diameter / 9.).clamp(1.5, 2.5);
    div()
        .relative()
        .flex_none()
        .size(px(diameter))
        .child(ring(key, state, diameter, stroke, theme))
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(mark),
        )
}

#[cfg(test)]
mod tests;
