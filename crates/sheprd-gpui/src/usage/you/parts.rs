//! The You page's cards, each drawn from the summary alone: the hours per
//! day, prompts by hour, the year of days, and labelled bars.

use crate::{i18n::fl, usage::activity::parts::Paint};
use chrono::{DateTime, Datelike, NaiveDateTime};
use gpui::{prelude::*, *};
use sheprd_traces::habits::Summary;

const HOUR: i64 = 3_600_000;

/// `3.4 h` under ten hours, `163 h` above, `42 min` under one.
pub(super) fn duration(ms: i64) -> String {
    let ms = ms.max(0);
    if ms < HOUR {
        return fl!("usage-you-minutes", minutes = (ms / 60_000).to_string());
    }
    let hours = ms as f64 / HOUR as f64;
    let hours = if hours < 10. {
        format!("{hours:.1}")
    } else {
        format!("{hours:.0}")
    };
    fl!("usage-you-hours", hours = hours)
}

/// `1,284`.
pub(super) fn count(value: impl Into<u64>) -> String {
    let digits = value.into().to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// The change from the span before, or nothing without one.
pub(super) fn change(now: i64, before: i64, range: &str) -> String {
    if before <= 0 {
        return String::new();
    }
    let change = (now - before) as f64 / before as f64 * 100.;
    fl!(
        "usage-you-change",
        direction = if change >= 0. { "up" } else { "down" },
        percent = format!("{:.0}", change.abs()),
        range = range.to_owned()
    )
}

/// The time `at` reads as at `offset` from UTC: the offset the summary's
/// days were cut at, so a daylight-saving change never moves a day.
fn local(at: i64, offset: i64) -> Option<NaiveDateTime> {
    DateTime::from_timestamp_millis(at + offset).map(|time| time.naive_utc())
}

/// `Dec 9`, on the summary's own calendar.
pub(super) fn day(at: i64, offset: i64) -> String {
    local(at, offset)
        .map(|time| time.format("%b %-d").to_string())
        .unwrap_or_default()
}

/// The colors the page draws you and your agents in.
pub(super) fn colors(paint: &Paint) -> (u32, u32) {
    let theme = paint.theme;
    (theme.ink(theme.palette[6]), theme.ink(theme.palette[5]))
}

/// Your hours under your agents' for each day; hovering a day names it.
pub(super) fn hours_chart(
    paint: &Paint,
    summary: &Summary,
    hovered: Option<usize>,
    on_hover: impl Fn(Option<usize>, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    let theme = paint.theme;
    let (you, agents) = colors(paint);
    let peak = summary
        .days
        .iter()
        .map(|day| day.active_ms + day.agent_ms)
        .max()
        .unwrap_or(0)
        .max(1) as f32;
    let detail = hovered
        .and_then(|index| summary.days.get(index))
        .map(|day| {
            fl!(
                "usage-you-chart-day",
                day = self::day(day.at, summary.offset),
                you = duration(day.active_ms),
                agents = duration(day.agent_ms),
                prompts = day.prompts
            )
        });
    let bars = summary.days.iter().enumerate().map(|(index, day)| {
        let on_hover = on_hover.clone();
        div()
            .id(("usage-you-day", index))
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .justify_end()
            .when(hovered == Some(index), |column| {
                column.bg(rgb(theme.active))
            })
            .on_hover(move |inside: &bool, window, cx| {
                on_hover(inside.then_some(index), window, cx);
            })
            .child(
                div()
                    .w_full()
                    .h(relative(day.agent_ms as f32 / peak))
                    .bg(rgb(agents)),
            )
            .child(
                div()
                    .w_full()
                    .h(relative(day.active_ms as f32 / peak))
                    .bg(rgb(you)),
            )
    });
    let legend = [
        (you, fl!("usage-you-chart-you")),
        (agents, fl!("usage-you-chart-agents")),
    ]
    .map(|(color, label)| {
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(div().size(px(7.)).rounded_full().bg(rgb(color)))
            .child(label)
    });
    paint
        .card()
        .flex_1()
        .min_w(px(320.))
        .debug_selector(|| "usage-you-chart".into())
        .child(
            div()
                .flex()
                .justify_between()
                .gap_3()
                .child(paint.label(fl!("usage-you-chart")))
                .children(detail.map(|detail| paint.label(detail).truncate())),
        )
        .child(
            div()
                .flex_1()
                .min_h(px(180.))
                .min_w_0()
                .overflow_hidden()
                .flex()
                .items_end()
                // A year of days has no room for gaps between them.
                .gap(px(if summary.days.len() > 120 { 0. } else { 1. }))
                .children(bars),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(paint.small())
                .text_color(rgb(theme.muted))
                .children(
                    summary
                        .days
                        .first()
                        .map(|first| day(first.at, summary.offset)),
                )
                .children(summary.days.last().map(|last| day(last.at, summary.offset))),
        )
        .child(
            div()
                .flex()
                .gap_3()
                .text_size(paint.small())
                .text_color(rgb(theme.subtext()))
                .children(legend),
        )
}

/// Whether a local hour is late: 10 pm to 5 am.
fn late(hour: usize) -> bool {
    !(5..22).contains(&hour)
}

/// Prompts by local hour, the late ones in your agents' color.
pub(super) fn hours_of_day(paint: &Paint, summary: &Summary) -> Div {
    let (you, agents) = colors(paint);
    let total: i64 = summary.hours.iter().sum();
    let night: i64 = summary
        .hours
        .iter()
        .enumerate()
        .filter(|(hour, _)| late(*hour))
        .map(|(_, count)| count)
        .sum();
    let peak = summary.hours.iter().copied().max().unwrap_or(0).max(1) as f32;
    let bars = summary.hours.iter().enumerate().map(|(hour, count)| {
        div()
            .flex_1()
            .h(relative(*count as f32 / peak))
            .rounded_t(px(2.))
            .bg(rgb(if late(hour) { agents } else { you }))
    });
    let percent = if total > 0 { night * 100 / total } else { 0 };
    paint
        .card()
        .w(px(300.))
        .flex_none()
        .debug_selector(|| "usage-you-hours-of-day".into())
        .child(paint.label(fl!("usage-you-hours-of-day")))
        .child(
            div()
                .h(px(120.))
                .flex()
                .items_end()
                .gap(px(2.))
                .children(bars),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(paint.small())
                .text_color(rgb(paint.theme.muted))
                .children(["0", "6", "12", "18", "23"]),
        )
        .child(paint.label(fl!("usage-you-night", percent = percent.to_string())))
}

/// One square per day, a column per week starting Monday, darker for more
/// prompts.
pub(super) fn every_day(paint: &Paint, summary: &Summary) -> Div {
    let theme = paint.theme;
    let (_, agents) = colors(paint);
    let peak = summary
        .days
        .iter()
        .map(|day| day.prompts)
        .max()
        .unwrap_or(0)
        .max(1);
    let lead = summary.days.first().map_or(0, |first| {
        local(first.at, summary.offset)
            .map_or(0, |time| time.weekday().num_days_from_monday() as usize)
    });
    let mut cells: Vec<Option<i64>> = vec![None; lead];
    cells.extend(summary.days.iter().map(|day| Some(day.prompts)));
    let columns = cells.chunks(7).map(|week| {
        div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .children(week.iter().map(|cell| {
                let square = div().size(px(11.)).rounded(px(2.));
                match cell {
                    None => square,
                    Some(0) => square.bg(rgb(theme.active)),
                    Some(prompts) => {
                        let level = (*prompts as f32 / peak as f32).clamp(0.2, 1.);
                        square.bg(Hsla::from(rgb(agents)).opacity(level))
                    }
                }
            }))
    });
    paint
        .card()
        .debug_selector(|| "usage-you-every-day".into())
        .child(paint.label(fl!("usage-you-every-day")))
        .child(div().flex().flex_wrap().gap(px(3.)).children(columns))
}

/// Labelled bars: a name over a bar, then its value.
pub(super) fn rows(
    paint: &Paint,
    selector: &'static str,
    rows: Vec<(String, f64, String, u32)>,
) -> Div {
    let peak = rows.iter().map(|row| row.1).fold(0., f64::max);
    paint
        .card()
        .debug_selector(move || selector.into())
        .children(rows.into_iter().map(|(name, value, text, color)| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().truncate().child(name))
                        .child(paint.bar(value / peak.max(f64::EPSILON), color)),
                )
                .child(
                    div()
                        .w(px(80.))
                        .flex_none()
                        .text_right()
                        .text_color(rgb(paint.theme.subtext()))
                        .child(text),
                )
        }))
}

/// A command's action name in words: `NewWorktree` reads `New Worktree`.
pub(super) fn command_name(name: &str) -> String {
    let mut words = String::with_capacity(name.len() + 4);
    for (index, letter) in name.char_indices() {
        if index > 0 && letter.is_uppercase() {
            words.push(' ');
        }
        words.push(letter);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::{command_name, count, late};
    use chrono::Datelike;

    #[test]
    fn days_read_on_the_summary_calendar_not_todays_zone() {
        // A New York summer query (UTC-4) still names a winter day by the
        // date it was cut on.
        let offset = -4 * 3_600_000;
        let winter = 1_768_449_600_000; // 2026-01-15T04:00:00Z
        assert_eq!(super::day(winter, offset), "Jan 15");
        let weekday = super::local(winter, offset).map(|time| time.weekday());
        assert_eq!(weekday, Some(chrono::Weekday::Thu));
    }

    #[test]
    fn names_counts_and_late_hours() {
        assert_eq!(command_name("NewWorktree"), "New Worktree");
        assert_eq!(count(1_284u64), "1,284");
        assert_eq!(count(12u64), "12");
        assert!(late(23) && late(0) && late(4));
        assert!(!late(5) && !late(21));
    }
}
