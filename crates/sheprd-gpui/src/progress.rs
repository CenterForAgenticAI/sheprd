//! The thin progress bar shared by long-running panels.

use gpui::{prelude::*, *};
use std::time::Duration;

/// One turn of the shared loading spinner.
const SPIN: Duration = Duration::from_millis(900);

/// An animated spinning loader selectable as `name`.
pub(crate) fn spinner(name: &'static str, size: f32, color: Rgba) -> AnyElement {
    svg()
        .path("icons/refresh.svg")
        .debug_selector(move || name.into())
        .size(px(size))
        .flex_none()
        .text_color(color)
        .with_animation(
            ElementId::Name(format!("{name}-spin").into()),
            Animation::new(crate::motion::duration(SPIN)).repeat(),
            |icon, delta| icon.with_transformation(Transformation::rotate(percentage(delta))),
        )
        .into_any_element()
}

/// How far along a bar is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Progress {
    /// No reliable fraction: a segment slides back and forth.
    Busy,
    /// A settled fraction.
    Fraction(f32),
    /// A fraction whose current part is still running, so the fill pulses
    /// and the bar never looks stalled during one long part.
    Working(f32),
}

/// A bar selectable as `name`, with its fill as `{name}-fill`.
pub(crate) fn bar(name: &'static str, progress: Progress, accent: Hsla, track: Hsla) -> Div {
    let fill = div()
        .debug_selector(move || format!("{name}-fill"))
        .h_full()
        .rounded_full()
        .bg(accent);
    let fill = match progress {
        Progress::Fraction(fraction) => fill.w(relative(fraction.clamp(0., 1.))).into_any_element(),
        Progress::Working(fraction) => fill
            .w(relative(fraction.clamp(0., 1.)))
            .with_animation(
                ElementId::Name(format!("{name}-pulse").into()),
                Animation::new(crate::motion::duration(Duration::from_millis(1600))).repeat(),
                |fill, delta| fill.opacity(0.7 + 0.3 * (delta * std::f32::consts::TAU).cos()),
            )
            .into_any_element(),
        Progress::Busy => fill
            .absolute()
            .w(relative(0.3))
            .with_animation(
                ElementId::Name(format!("{name}-busy").into()),
                Animation::new(crate::motion::duration(Duration::from_secs(2))).repeat(),
                |fill, delta| {
                    fill.left(relative(
                        0.35 * (1. - (delta * std::f32::consts::TAU).cos()),
                    ))
                },
            )
            .into_any_element(),
    };
    div()
        .debug_selector(move || name.into())
        .relative()
        .flex_none()
        .w_full()
        .h(px(6.))
        .rounded_full()
        .overflow_hidden()
        .bg(track)
        .child(fill)
}
