//! The cards of the Cost and Tokens pages, each drawn from the summary
//! alone: the headline, the chart, the agents, the totals, the cost by
//! type and speed, and the shares by model, machine, and project.

use super::format;
use crate::{config::Theme, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_traces::usage::summary::{Bucket, Point, Share, Summary, Totals};

/// What a page measures: estimated cost, or processed tokens.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::usage) enum Metric {
    Cost,
    Tokens,
}

impl Metric {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Cost => "cost",
            Self::Tokens => "tokens",
        }
    }

    pub(super) fn of(self, tokens: i64, cost: f64) -> f64 {
        match self {
            Self::Cost => cost,
            Self::Tokens => tokens as f64,
        }
    }

    pub(super) fn text(self, tokens: i64, cost: f64) -> String {
        match self {
            Self::Cost => format::cost(cost),
            Self::Tokens => format::tokens(tokens),
        }
    }
}

/// The colors and sizes every card shares.
pub(in crate::usage) struct Paint<'a> {
    pub theme: &'a Theme,
    pub size: f32,
    pub metric: Metric,
}

impl Paint<'_> {
    pub(in crate::usage) fn small(&self) -> Pixels {
        px(self.size - 1.)
    }

    pub(in crate::usage) fn card(&self) -> Div {
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .rounded(px(crate::config::corners::PANEL))
            .bg(rgb(self.theme.surface))
    }

    pub(in crate::usage) fn label(&self, text: impl Into<SharedString>) -> Div {
        div()
            .text_size(self.small())
            .text_color(rgb(self.theme.subtext()))
            .child(text.into())
    }

    pub(in crate::usage) fn heading(&self, text: impl Into<SharedString>) -> Div {
        div()
            .mt_2()
            .text_size(self.small())
            .text_color(rgb(self.theme.subtext()))
            .child(text.into())
    }

    pub(in crate::usage) fn bar(&self, fill: f64, color: u32) -> Div {
        div()
            .h(px(4.))
            .w_full()
            .rounded_full()
            .bg(rgb(self.theme.active))
            .child(
                div()
                    .h_full()
                    .w(relative(fill.clamp(0., 1.) as f32))
                    .rounded_full()
                    .bg(rgb(color)),
            )
    }
}

/// The span's total, its sessions and machines, and the change from the
/// span before.
pub(super) fn headline(paint: &Paint, summary: &Summary) -> Div {
    let (total, previous) = (&summary.totals, &summary.previous);
    let value = paint.metric.of(total.processed, total.cost.total());
    let before = paint.metric.of(previous.processed, previous.cost.total());
    let range = summary.range.as_str();
    let change = if before > 0. {
        let change = (value - before) / before * 100.;
        let direction = if change >= 0. { "up" } else { "down" };
        let percent = format!("{:.0}", change.abs());
        let color = if change > 0. {
            paint.theme.ink(paint.theme.palette[3])
        } else {
            paint.theme.ink(paint.theme.palette[2])
        };
        div()
            .text_size(paint.small())
            .text_color(rgb(color))
            .child(fl!(
                "usage-activity-change",
                direction = direction,
                percent = percent,
                range = range
            ))
    } else {
        paint.label(fl!("usage-activity-no-previous", range = range))
    };
    let title = match paint.metric {
        Metric::Cost => fl!("usage-activity-cost"),
        Metric::Tokens => fl!("usage-activity-processed"),
    };
    paint
        .card()
        .debug_selector(|| "usage-activity-headline".into())
        .child(paint.label(title))
        .child(
            div()
                .text_size(px(paint.size * 2.2))
                .font_weight(FontWeight::SEMIBOLD)
                .child(paint.metric.text(total.processed, total.cost.total())),
        )
        .child(paint.label(fl!(
            "usage-activity-across",
            sessions = total.sessions,
            machines = summary.hosts.len()
        )))
        .child(change)
}

/// Each agent's part of the span, largest first.
pub(super) fn agents(paint: &Paint, summary: &Summary) -> Div {
    let whole = paint
        .metric
        .of(summary.totals.processed, summary.totals.cost.total());
    let mut agents: Vec<&Share> = summary.agents.iter().collect();
    if paint.metric == Metric::Tokens {
        agents.sort_by_key(|share| std::cmp::Reverse(share.tokens));
    }
    let rows = agents.into_iter().map(|share| {
        let part = paint.metric.of(share.tokens, share.cost);
        let other = match paint.metric {
            Metric::Cost => fl!(
                "usage-activity-share-tokens",
                tokens = format::tokens(share.tokens)
            ),
            Metric::Tokens if share.priced => format::cost(share.cost),
            Metric::Tokens => fl!("usage-activity-unpriced-value"),
        };
        let main = if paint.metric == Metric::Cost && !share.priced {
            fl!("usage-activity-unpriced-value")
        } else {
            paint.metric.text(share.tokens, share.cost)
        };
        div()
            .py_1()
            .flex()
            .items_start()
            .gap_2()
            .child(
                div()
                    .mt(px(5.))
                    .size(px(8.))
                    .flex_none()
                    .rounded_full()
                    .bg(rgb(format::agent_color(paint.theme, &share.key))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(format::agent(&share.key))
                    .child(paint.label(fl!(
                        "usage-activity-share",
                        percent = format::percent(part, whole),
                        metric = paint.metric.name(),
                        other = other
                    ))),
            )
            .child(div().font_weight(FontWeight::SEMIBOLD).child(main))
    });
    paint
        .card()
        .flex_1()
        .debug_selector(|| "usage-activity-agents".into())
        .child(paint.label(fl!("usage-activity-providers")))
        .children(rows)
}

fn point_value(metric: Metric, point: &Point) -> f64 {
    point
        .agents
        .iter()
        .map(|agent| metric.of(agent.tokens, agent.cost))
        .sum()
}

/// `Dec 3` for a day, `14:00` for an hour, in the viewer's time.
pub(super) fn point_label(bucket: Bucket, start: i64) -> String {
    let Some(at) = chrono::DateTime::from_timestamp_millis(start) else {
        return String::new();
    };
    let at = at.with_timezone(&chrono::Local);
    match bucket {
        Bucket::Hour => at.format("%H:%M").to_string(),
        Bucket::Day => at.format("%b %-d").to_string(),
    }
}

/// The bars of the series, stacked by agent, and what the hovered one holds.
pub(super) fn chart(
    paint: &Paint,
    summary: &Summary,
    hovered: Option<usize>,
    on_hover: impl Fn(Option<usize>, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    let theme = paint.theme;
    let metric = paint.metric;
    let peak = summary
        .series
        .iter()
        .map(|point| point_value(metric, point))
        .fold(0., f64::max);
    let title = fl!(
        "usage-activity-chart",
        bucket = match summary.bucket {
            Bucket::Hour => "hour",
            Bucket::Day => "day",
        },
        metric = metric.name()
    );
    let detail = hovered
        .and_then(|index| summary.series.get(index))
        .map(|point| {
            let parts: Vec<String> = point
                .agents
                .iter()
                .filter(|agent| metric.of(agent.tokens, agent.cost) > 0.)
                .map(|agent| {
                    format!(
                        "{} {}",
                        format::agent(&agent.agent),
                        metric.text(agent.tokens, agent.cost)
                    )
                })
                .collect();
            let total = metric.text(
                point.agents.iter().map(|a| a.tokens).sum(),
                point.agents.iter().map(|a| a.cost).sum(),
            );
            format!(
                "{} · {} · {}",
                point_label(summary.bucket, point.start),
                total,
                parts.join(" · ")
            )
        });
    let bars = summary.series.iter().enumerate().map(|(index, point)| {
        let on_hover = on_hover.clone();
        let mut column = div()
            .id(("usage-activity-bar", index))
            .flex_1()
            .min_w(px(1.))
            .h_full()
            .flex()
            .flex_col()
            .justify_end()
            .when(hovered == Some(index), |column| {
                column.bg(rgb(theme.active))
            })
            .on_hover(move |inside: &bool, window, cx| {
                on_hover(inside.then_some(index), window, cx);
            });
        // Oldest agent at the bottom, as the legend reads.
        for agent in point.agents.iter().rev() {
            let value = metric.of(agent.tokens, agent.cost);
            if value <= 0. || peak <= 0. {
                continue;
            }
            column = column.child(
                div()
                    .w_full()
                    .h(relative((value / peak) as f32))
                    .bg(rgb(format::agent_color(theme, &agent.agent))),
            );
        }
        column
    });
    let first = summary
        .series
        .first()
        .map(|p| point_label(summary.bucket, p.start));
    let last = summary
        .series
        .last()
        .map(|p| point_label(summary.bucket, p.start));
    let legend = summary.agents.iter().map(|share| {
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .size(px(7.))
                    .rounded_full()
                    .bg(rgb(format::agent_color(theme, &share.key))),
            )
            .child(format::agent(&share.key))
    });
    paint
        .card()
        .flex_1()
        .min_w(px(320.))
        .debug_selector(|| "usage-activity-chart".into())
        .child(
            div()
                .flex()
                .justify_between()
                .gap_3()
                .child(paint.label(title))
                .children(detail.map(|detail| paint.label(detail).truncate())),
        )
        .child(
            div()
                .flex_1()
                .min_h(px(200.))
                .flex()
                .items_end()
                .gap(px(1.))
                .children(bars),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(paint.small())
                .text_color(rgb(theme.muted))
                .children(first)
                .children(last),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .text_size(paint.small())
                .text_color(rgb(theme.subtext()))
                .children(legend),
        )
}

pub(in crate::usage) fn tile(paint: &Paint, title: String, value: String, note: String) -> Div {
    div()
        .w(relative(1. / 3.))
        .min_w(px(160.))
        .py_1()
        .pr_3()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(paint.label(title))
        .child(
            div()
                .text_size(px(paint.size * 1.35))
                .font_weight(FontWeight::SEMIBOLD)
                .child(value),
        )
        .child(paint.label(note))
}

/// Processed tokens, cache savings, cached and uncached input, output, and
/// what has no price.
pub(super) fn totals(paint: &Paint, summary: &Summary) -> Div {
    let Totals {
        tokens,
        processed,
        cost,
        cache_savings,
        unpriced,
        active,
        ..
    } = &summary.totals;
    let input = tokens.input + tokens.cache_write() + tokens.cache_read;
    let bucket = match summary.bucket {
        Bucket::Hour => "hour",
        Bucket::Day => "day",
    };
    let times = if cost.total() > 0. {
        format!("{:.1}", cache_savings / cost.total())
    } else {
        "0".into()
    };
    let tiles = [
        (
            fl!("usage-activity-processed"),
            format::tokens(*processed),
            fl!(
                "usage-activity-per-active",
                tokens = format::tokens(processed / (*active).max(1)),
                bucket = bucket
            ),
        ),
        (
            fl!("usage-activity-savings"),
            format::cost(*cache_savings),
            fl!("usage-activity-savings-times", times = times),
        ),
        (
            fl!("usage-activity-cached"),
            format::tokens(tokens.cache_read),
            fl!(
                "usage-activity-cached-share",
                percent = format::percent(tokens.cache_read as f64, input as f64)
            ),
        ),
        (
            fl!("usage-activity-uncached"),
            format::tokens(tokens.input),
            fl!(
                "usage-activity-written",
                tokens = format::tokens(tokens.cache_write())
            ),
        ),
        (
            fl!("usage-activity-output"),
            format::tokens(tokens.output),
            fl!(
                "usage-activity-reasoning",
                tokens = format::tokens(tokens.reasoning)
            ),
        ),
        (
            fl!("usage-activity-unpriced"),
            format::percent(*unpriced as f64, *processed as f64),
            fl!("usage-activity-unpriced-note"),
        ),
    ];
    paint
        .card()
        .debug_selector(|| "usage-activity-totals".into())
        .child(
            div().flex().flex_wrap().children(
                tiles
                    .into_iter()
                    .map(|(title, value, note)| tile(paint, title, value, note)),
            ),
        )
}

/// A stacked bar of parts, then each part's name and value.
fn split(paint: &Paint, parts: &[(String, f64, u32)]) -> Div {
    let whole: f64 = parts.iter().map(|part| part.1).sum();
    div()
        .flex_1()
        .min_w(px(260.))
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .h(px(7.))
                .w_full()
                .flex()
                .gap(px(2.))
                .rounded_full()
                .overflow_hidden()
                .bg(rgb(paint.theme.active))
                .children(parts.iter().filter(|part| part.1 > 0.).map(|part| {
                    div()
                        .h_full()
                        .w(relative((part.1 / whole.max(f64::EPSILON)) as f32))
                        .bg(rgb(part.2))
                })),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_x_3()
                .gap_y_1()
                .text_size(paint.small())
                .children(parts.iter().map(|(name, value, color)| {
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().size(px(7.)).rounded_full().bg(rgb(*color)))
                        .child(
                            div()
                                .text_color(rgb(paint.theme.subtext()))
                                .child(name.clone()),
                        )
                        .child(format::cost(*value))
                })),
        )
}

/// Cost by token type and by speed.
pub(super) fn cost(paint: &Paint, summary: &Summary) -> Div {
    let theme = paint.theme;
    let totals = &summary.totals;
    let shades = [
        theme.dimmed(theme.muted),
        theme.muted,
        theme.subtext(),
        theme.foreground,
    ];
    let types = [
        (
            fl!("usage-activity-type-input"),
            totals.cost.input,
            shades[0],
        ),
        (
            fl!("usage-activity-type-cache-read"),
            totals.cost.cache_read,
            shades[1],
        ),
        (
            fl!("usage-activity-type-cache-write"),
            totals.cost.cache_write,
            shades[2],
        ),
        (
            fl!("usage-activity-type-output"),
            totals.cost.output,
            shades[3],
        ),
    ];
    let standard = (totals.cost.total() - totals.fast_cost).max(0.);
    let speeds = [
        (fl!("usage-activity-speed-standard"), standard, shades[1]),
        (
            fl!("usage-activity-speed-fast"),
            totals.fast_cost,
            shades[3],
        ),
    ];
    paint
        .card()
        .debug_selector(|| "usage-activity-cost".into())
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_6()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(260.))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(paint.label(fl!("usage-activity-by-type")))
                        .child(split(paint, &types)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(260.))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .child(paint.label(fl!("usage-activity-by-speed")))
                                .when(totals.fast_premium > 0., |row| {
                                    row.child(paint.label(fl!(
                                        "usage-activity-fast-premium",
                                        cost = format::cost(totals.fast_premium)
                                    )))
                                }),
                        )
                        .child(split(paint, &speeds)),
                ),
        )
}

/// Shares as rows: a name over a bar, then tokens and cost.
pub(super) fn shares(
    paint: &Paint,
    selector: &'static str,
    shares: &[Share],
    limit: usize,
    name: impl Fn(&Share) -> String,
    color: impl Fn(&Share) -> u32,
) -> Div {
    let peak = shares
        .iter()
        .take(limit)
        .map(|share| paint.metric.of(share.tokens, share.cost))
        .fold(0., f64::max);
    paint
        .card()
        .debug_selector(move || selector.into())
        .children(shares.iter().take(limit).map(|share| {
            let value = paint.metric.of(share.tokens, share.cost);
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
                        .child(div().truncate().child(name(share)))
                        .child(paint.bar(value / peak.max(f64::EPSILON), color(share))),
                )
                .child(
                    div()
                        .w(px(70.))
                        .flex_none()
                        .text_right()
                        .text_color(rgb(paint.theme.subtext()))
                        .child(format::tokens(share.tokens)),
                )
                .child(
                    div()
                        .w(px(96.))
                        .flex_none()
                        .text_right()
                        .child(if share.priced {
                            format::cost(share.cost)
                        } else {
                            fl!("usage-activity-unpriced-value")
                        }),
                )
        }))
}
