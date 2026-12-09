//! The Cost and Tokens pages laid out: the span and machine pickers for the
//! header, then the plan limits closest to running out, the headline and
//! agents beside the chart, the totals, the cost, and the shares.

use super::{
    format,
    parts::{self, Metric, Paint},
};
use crate::{
    SheprdWindow,
    capacity::Page,
    devices_overview::Look,
    i18n::fl,
    sidebar::ActivityPanel,
    usage::{machines, ui::Ui},
};
use gpui::{prelude::*, *};
use sheprd_traces::usage::summary::{Range, Share, Summary};

/// The narrowest a plan limit card in the strip gets.
const LIMIT_WIDTH: f32 = 220.;

impl SheprdWindow {
    /// The span and machine pickers, for the section's header.
    pub(crate) fn usage_activity_controls(&self, look: &Look, cx: &mut Context<Self>) -> Div {
        let span = self.machines.view.span;
        let ranges = Range::ALL.map(|range| {
            let label = match range {
                Range::Day => fl!("usage-machines-range-day"),
                Range::Week => fl!("usage-machines-range-week"),
                Range::Month => fl!("usage-machines-range-month"),
                Range::Quarter => fl!("usage-machines-range-quarter"),
            };
            let selector = format!("usage-activity-range-{}", range.as_str());
            machines::segment(look, selector, label, range == span).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.set_usage_span(range, cx)),
            )
        });
        let activity = &self.usage_activity;
        let machines_list = activity
            .summary
            .as_ref()
            .map(|summary| summary.machines.clone())
            .unwrap_or_default();
        let chosen = activity.host.clone();
        let hosts = (machines_list.len() > 1 || chosen.is_some()).then(|| {
            let all = machines::segment(
                look,
                "usage-activity-host-all".into(),
                fl!("usage-activity-all-machines"),
                chosen.is_none(),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_usage_host(None, cx)));
            let each = machines_list
                .into_iter()
                .enumerate()
                .map(|(index, machine)| {
                    let id = machine.id.clone();
                    machines::segment(
                        look,
                        format!("usage-activity-host-{index}"),
                        machine.label,
                        chosen.as_deref() == Some(machine.id.as_str()),
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.set_usage_host(Some(id.clone()), cx);
                        },
                    ))
                });
            machines::switch(look).child(all).children(each)
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .when(activity.updating(), |row| {
                row.child(
                    div()
                        .debug_selector(|| "usage-activity-updating".into())
                        .text_size(look.small())
                        .text_color(rgb(look.theme.subtext()))
                        .child(fl!("usage-activity-updating")),
                )
            })
            .children(hosts)
            .child(machines::switch(look).children(ranges))
    }

    /// The page's body below the header.
    pub(crate) fn usage_activity_body(&self, ui: &Ui, cx: &mut Context<Self>) -> Div {
        let metric = match self.machines.view.page {
            Page::Tokens => Metric::Tokens,
            _ => Metric::Cost,
        };
        let paint = Paint {
            theme: &self.theme,
            size: self.config.ui.size,
            metric,
        };
        let activity = &self.usage_activity;
        let mut body = div()
            .debug_selector(|| "usage-activity".into())
            .flex()
            .flex_col()
            .gap_3()
            .child(self.usage_limit_strip(ui));
        if let Some(error) = &activity.error {
            body = body.child(
                div()
                    .text_color(rgb(self.theme.ink(self.theme.palette[1])))
                    .child(fl!("usage-activity-error", error = error.clone())),
            );
        }
        let Some(summary) = activity.summary.clone() else {
            return body.child(paint.label(fl!("usage-activity-loading")));
        };
        if summary.totals.processed == 0 {
            body = body.child(
                paint
                    .card()
                    .debug_selector(|| "usage-activity-empty".into())
                    .child(paint.label(fl!("usage-activity-empty"))),
            );
        }
        let hover = cx.entity().downgrade();
        let on_hover = move |point: Option<usize>, _: &mut Window, cx: &mut App| {
            let _ = hover.update(cx, |this, cx| this.hover_usage_point(point, cx));
        };
        let filtered = activity.host.is_some();
        body.child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .child(
                    div()
                        .w(px(300.))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(parts::headline(&paint, &summary))
                        .child(parts::agents(&paint, &summary)),
                )
                .child(parts::chart(&paint, &summary, activity.hovered, on_hover)),
        )
        .child(paint.heading(fl!("usage-activity-totals")))
        .child(parts::totals(&paint, &summary))
        .child(paint.heading(fl!("usage-activity-cost-section")))
        .child(parts::cost(&paint, &summary))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .child(column(
                    paint.heading(fl!("usage-activity-models")),
                    parts::shares(
                        &paint,
                        "usage-activity-models",
                        &summary.models,
                        8,
                        |share| share.label.clone(),
                        |share| {
                            format::agent_color(&self.theme, share.agent.as_deref().unwrap_or(""))
                        },
                    ),
                ))
                .child(column(
                    paint.heading(if filtered {
                        fl!("usage-activity-projects")
                    } else {
                        fl!("usage-activity-machines")
                    }),
                    if filtered {
                        self.usage_projects(&paint, &summary)
                    } else {
                        parts::shares(
                            &paint,
                            "usage-activity-machines",
                            &summary.hosts,
                            8,
                            |share| share.label.clone(),
                            |_| self.theme.subtext(),
                        )
                    },
                )),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .when(!filtered, |row| {
                    row.child(column(
                        paint.heading(fl!("usage-activity-projects")),
                        self.usage_projects(&paint, &summary),
                    ))
                })
                .child(column(
                    paint.heading(fl!("usage-activity-sessions")),
                    self.usage_sessions(&paint, &summary, cx),
                )),
        )
        .child(paint.label(fl!("usage-activity-note")))
    }

    fn usage_projects(&self, paint: &Paint, summary: &Summary) -> Div {
        let name = |share: &Share| {
            if share.key.is_empty() {
                fl!("usage-activity-no-project")
            } else {
                share.label.clone()
            }
        };
        parts::shares(
            paint,
            "usage-activity-projects",
            &summary.projects,
            8,
            name,
            |_| self.theme.subtext(),
        )
    }

    /// The heaviest sessions; each opens its trace.
    fn usage_sessions(&self, paint: &Paint, summary: &Summary, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        paint
            .card()
            .debug_selector(|| "usage-activity-sessions".into())
            .children(summary.sessions.iter().enumerate().map(|(index, session)| {
                let id = session.id.clone();
                let place = [session.project.clone(), Some(format::agent(&session.agent))]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                div()
                    .id(("usage-activity-session", index))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_1()
                    .rounded(px(crate::config::corners::CONTROL))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(theme.active)))
                    .child(
                        div()
                            .mt(px(1.))
                            .size(px(8.))
                            .flex_none()
                            .rounded_full()
                            .bg(rgb(format::agent_color(theme, &session.agent))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div().truncate().child(
                                    session
                                        .title
                                        .clone()
                                        .unwrap_or_else(|| fl!("usage-activity-untitled")),
                                ),
                            )
                            .child(paint.label(place).truncate()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(theme.subtext()))
                            .child(format::tokens(session.tokens)),
                    )
                    .child(
                        div()
                            .w(px(96.))
                            .flex_none()
                            .text_right()
                            .child(format::cost(session.cost)),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.show_activity_panel(ActivityPanel::Traces, window, cx);
                        this.select_trace(id.clone(), cx);
                    }))
            }))
    }

    /// Each signed-in agent's plan limit closest to running out, on the
    /// selected computer; the Limits page has the rest.
    fn usage_limit_strip(&self, ui: &Ui) -> Div {
        let readings = self
            .usage
            .current()
            .map(|entry| entry.tabs(&self.config.usage))
            .unwrap_or_default();
        let cards = readings.into_iter().filter_map(|reading| {
            let report = reading.report.as_ref()?;
            let limit = report.tightest()?;
            Some(
                div()
                    .flex_1()
                    .min_w(px(LIMIT_WIDTH))
                    .rounded(px(crate::config::corners::PANEL))
                    .bg(rgb(self.theme.surface))
                    .child(
                        div()
                            .px(px(8.))
                            .pt(px(6.))
                            .text_size(ui.small())
                            .text_color(rgb(self.theme.subtext()))
                            .child(reading.provider.name()),
                    )
                    .child(ui.limit(limit)),
            )
        });
        div()
            .debug_selector(|| "usage-activity-limits".into())
            .flex()
            .flex_wrap()
            .gap_3()
            .children(cards)
    }
}

/// A heading over a card, half the row wide where there is room.
fn column(heading: Div, card: Div) -> Div {
    div()
        .flex_1()
        .min_w(px(360.))
        .flex()
        .flex_col()
        .gap_2()
        .child(heading)
        .child(card)
}
