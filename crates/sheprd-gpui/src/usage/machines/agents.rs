//! Agents working and waiting as two stepped lines: the fleet's chart at the
//! top of the Machines page, and each device's in its row.

use super::draw::axis;
use crate::SheprdWindow;
use crate::devices_overview::{
    Look,
    fleet::{Agents, Totals},
};
use crate::i18n::fl;
use chrono::{Local, TimeZone as _, Utc};
use gpui::{prelude::*, *};
use sheprd_client::{link::ops::MetricsRange, protocol::AgentStatus};

const HEIGHT: f32 = 120.;
const SCALE_WIDTH: f32 = 28.;

/// `own` as lines on a scale from 0 to `peak`. A step nothing recorded is a
/// gap.
pub(super) fn steps(look: &Look, own: &Agents, peak: u32, height: f32) -> AnyElement {
    let grid = look.theme.active;
    // Waiting goes over working, being the one to act on.
    let lines = [
        (own.working.clone(), look.status(AgentStatus::Working)),
        (own.waiting.clone(), look.status(AgentStatus::Blocked)),
    ];
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            for part in [0., 0.5, 1.] {
                // A row's chart is too low for a grid.
                if part > 0. && h < 60. {
                    continue;
                }
                let y = bounds.bottom() - px((h - 1.) * part + 1.);
                window.paint_quad(fill(
                    Bounds::new(point(bounds.origin.x, y), size(bounds.size.width, px(1.))),
                    rgb(grid),
                ));
            }
            // Kept clear of the edges, so the line is whole at 0 and peak.
            let y = |value: u32| {
                bounds.bottom() - px(1. + (h - 2.) * value as f32 / peak.max(1) as f32)
            };
            for (values, color) in &lines {
                let step = w / values.len().max(1) as f32;
                let mut builder = PathBuilder::stroke(px(1.5));
                let (mut pen, mut drawn) = (false, false);
                for (index, value) in values.iter().enumerate() {
                    let Some(value) = value else {
                        pen = false;
                        continue;
                    };
                    let left = bounds.origin.x + px(index as f32 * step);
                    let at = point(left, y(*value));
                    if pen {
                        builder.line_to(at);
                    } else {
                        builder.move_to(at);
                    }
                    builder.line_to(point(left + px(step), y(*value)));
                    (pen, drawn) = (true, true);
                }
                if drawn && let Ok(path) = builder.build() {
                    window.paint_path(path, rgb(*color));
                }
            }
        },
    )
    .w_full()
    .h(px(height))
    .into_any_element()
}

/// `12.5 h`, or minutes under an hour.
fn spent(seconds: u64) -> String {
    let minutes = seconds / 60;
    if minutes < 60 {
        return fl!("usage-machines-spent-minutes", count = minutes);
    }
    fl!(
        "usage-machines-spent-hours",
        hours = format!("{:.1}", seconds as f64 / 3600.)
    )
}

/// When step `at` began, on this computer's clock.
fn when(range: MetricsRange, at: u32) -> String {
    let seconds = i64::from(at) * i64::from(range.step()) * 60;
    let Some(time) = Utc.timestamp_opt(seconds, 0).single() else {
        return String::new();
    };
    // Steps of days start at midnight UTC: here, that may be the day before.
    if matches!(range, MetricsRange::Month | MetricsRange::Quarter) {
        return time.format("%b %-d").to_string();
    }
    let time = time.with_timezone(&Local);
    let format = match range {
        MetricsRange::Hour | MetricsRange::SixHours | MetricsRange::Day => "%H:%M",
        _ => "%b %-d, %H:%M",
    };
    time.format(format).to_string()
}

fn said(totals: &Totals, range: MetricsRange, last: u32, hovered: Option<usize>) -> String {
    let step = hovered.and_then(|index| {
        let back = totals.agents.working.len().checked_sub(index + 1)?;
        let at = last.checked_sub(u32::try_from(back).ok()?)?;
        let when = when(range, at);
        let (working, waiting) = (
            totals.agents.working.get(index).copied()?,
            totals.agents.waiting.get(index).copied()?,
        );
        Some(match working.zip(waiting) {
            Some((working, waiting)) => fl!(
                "usage-machines-fleet-step",
                when = when,
                working = working,
                waiting = waiting
            ),
            None => fl!("usage-machines-fleet-step-none", when = when),
        })
    });
    step.unwrap_or_else(|| {
        fl!(
            "usage-machines-fleet-summary",
            working = spent(totals.agents.working_seconds),
            waiting = spent(totals.agents.waiting_seconds),
            machines = totals.machines
        )
    })
}

impl SheprdWindow {
    /// Every machine's agents over the range picked; None until one answered.
    pub(super) fn fleet_activity(&self, look: &Look, cx: &mut Context<Self>) -> Option<Div> {
        let (totals, range) = (&self.machines.totals, self.machines.view.shown());
        if !totals.agents.recorded() {
            return None;
        }
        let theme = look.theme;
        let peak = totals.agents.peak().max(1);
        let hovered = self.devices_overview.fleet.hovered;
        let key = |status: AgentStatus, label: String| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .w(px(10.))
                        .h(px(3.))
                        .rounded_full()
                        .bg(rgb(look.status(status))),
                )
                .child(label)
        };
        let heading = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("usage-machines-fleet")),
            )
            .child(
                div()
                    .debug_selector(|| "usage-fleet-said".into())
                    .flex_1()
                    .text_size(look.small())
                    .text_color(rgb(theme.subtext()))
                    .child(said(totals, range, self.machines.last, hovered)),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .text_size(look.small())
                    .text_color(rgb(theme.subtext()))
                    .child(key(
                        AgentStatus::Working,
                        fl!("devices-overview-legend-working"),
                    ))
                    .child(key(AgentStatus::Blocked, fl!("usage-machines-waiting"))),
            );
        // One strip per step, so the pointer needs no aim at the line.
        let strips = (0..totals.agents.working.len()).map(|index| {
            div()
                .id(("usage-fleet-step", index))
                .flex_1()
                .h_full()
                .when(hovered == Some(index), |strip| {
                    strip.bg(rgba((theme.foreground << 8) | 0x18))
                })
                .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                    let fleet = &mut this.devices_overview.fleet;
                    if *inside {
                        fleet.hovered = Some(index);
                    } else if fleet.hovered == Some(index) {
                        fleet.hovered = None;
                    }
                    cx.notify();
                }))
        });
        let scale = div()
            .w(px(SCALE_WIDTH))
            .h(px(HEIGHT))
            .flex_none()
            .flex()
            .flex_col()
            .justify_between()
            .child(look.mono(peak.to_string()))
            .child(look.mono("0"));
        let chart = div()
            .flex_1()
            .min_w_0()
            .relative()
            .child(steps(look, &totals.agents, peak, HEIGHT))
            .child(div().absolute().inset_0().flex().children(strips));
        Some(
            look.panel()
                .debug_selector(|| "usage-fleet".into())
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(heading)
                .child(div().flex().child(scale).child(chart))
                .child(div().pl(px(SCALE_WIDTH)).child(axis(look, range))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{MetricsRange, when};

    #[test]
    fn a_step_of_days_is_named_for_the_day_it_covers() {
        // 1 March 2026 in UTC, wherever this runs.
        assert_eq!(when(MetricsRange::Month, 20_513), "Mar 1");
        assert_eq!(when(MetricsRange::Quarter, 20_514 / 2), "Mar 2");
    }
}
