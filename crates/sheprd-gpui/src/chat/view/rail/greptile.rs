//! Variant D ("Dense Severity Feed"): unified Greptile Issues section in the
//! Classic ACP chat right pane. Severity-sorted across Greptile Security and
//! code review findings, with P0 danger wash, shield mark for security items,
//! monospace `file:line`, right-aligned rule/CWE, and a compact footer with
//! confidence score, PR number, and Refresh.
// i18n: migrated

use super::{
    Heading, Hues, LINE, ROWS, chat_rail_badge, chat_rail_divider, chat_section_rows, short_path,
};
use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, rail_folds::RailSection},
    config::corners,
    fonts::StyledFont,
    greptile::unified_findings,
    i18n::fl,
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_greptile::{Finding, Severity};

fn severity_color(severity: Severity, theme: &crate::config::Theme) -> u32 {
    let hues = Hues::of(theme);
    match severity {
        Severity::P0 => hues.red,
        Severity::P1 => hues.yellow,
        Severity::P2 => theme.ink(theme.palette[4]),
        Severity::Info => theme.muted,
    }
}

impl SheprdWindow {
    pub(super) fn render_chat_rail_greptile(
        &self,
        chat: &ChatPane,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let (key, targets) = self.chat_greptile_scope(chat)?;
        let insights = self.greptile.get(&key);
        let has_content = insights.is_some_and(sheprd_greptile::ChatInsights::has_content);
        // The pull request Review queues, never another one's cached review.
        let primary_pr = targets.first().map(|t| t.pr_number);
        if !has_content && !(self.greptile.is_signed_in() && primary_pr.is_some()) {
            return None;
        }
        let triggering = self.greptile.is_triggering(&key);
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let small = self.chat_small_text();
        let meta_size = px((f32::from(small) - 1.).max(9.5));
        let pane_id = chat.target.pane_id.clone();
        let findings = insights.map(unified_findings).unwrap_or_default();

        let has_p0_or_sec = findings
            .iter()
            .any(|f| f.severity == Severity::P0 || f.is_security());
        let has_p1 = findings.iter().any(|f| f.severity == Severity::P1);
        // Failed reads must not pass for a clean review.
        let incomplete = insights.is_some_and(|i| i.incomplete);
        let badge_color = if has_p0_or_sec {
            rgb(hues.red)
        } else if has_p1 {
            rgb(hues.yellow)
        } else if findings.is_empty() && has_content && !incomplete {
            rgb(hues.green)
        } else {
            rgb(theme.muted)
        };
        let summary = if findings.is_empty() && self.greptile.needs_sign_in() {
            fl!("greptile-rail-sign-in-again")
        } else if findings.is_empty() && incomplete {
            fl!("greptile-rail-incomplete")
        } else if findings.is_empty() {
            insights
                .and_then(|i| i.best_confidence())
                .map(|score| fl!("greptile-rail-confidence", score = score))
                .unwrap_or_else(|| fl!("greptile-rail-open-count", count = 0usize))
        } else {
            fl!("greptile-rail-open-count", count = findings.len())
        };

        let rows = findings
            .iter()
            .take(ROWS)
            .enumerate()
            .map(|(index, finding)| {
                self.render_dense_greptile_row(index, &pane_id, finding, small, meta_size, cx)
            })
            .collect::<Vec<_>>();

        let footer_parts = [
            insights
                .and_then(|i| i.best_confidence())
                .map(|score| fl!("greptile-rail-confidence", score = score)),
            primary_pr.map(|number| fl!("greptile-rail-pr", number = number)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        let footer_text = footer_parts.join(" · ");
        let refresh_pane = pane_id.clone();
        let trigger_pane = pane_id.clone();
        let trigger_label = if triggering {
            fl!("greptile-rail-triggering")
        } else {
            fl!("greptile-rail-trigger")
        };

        let footer = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pt(px(4.))
            .child(chat_rail_divider(theme.active))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(div().flex_1().min_w_0().truncate().child(footer_text))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(8.))
                            .when(primary_pr.is_some(), |actions| {
                                actions.child(
                                    div()
                                        .id("chat-rail-greptile-trigger")
                                        .debug_selector(|| "chat-rail-greptile-trigger".into())
                                        .flex_none()
                                        .when(!triggering, |el| {
                                            el.cursor_pointer()
                                                .text_color(rgb(theme.primary()))
                                                .hover(|el| el.underline())
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation()
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _: &ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        this.trigger_chat_greptile_review(
                                                            &trigger_pane,
                                                            cx,
                                                        );
                                                    },
                                                ))
                                        })
                                        .when(triggering, |el| el.text_color(rgb(theme.muted)))
                                        .child(trigger_label),
                                )
                            })
                            .child(
                                div()
                                    .id("chat-rail-greptile-refresh")
                                    .debug_selector(|| "chat-rail-greptile-refresh".into())
                                    .flex_none()
                                    .cursor_pointer()
                                    .text_color(rgb(theme.primary()))
                                    .hover(|el| el.underline())
                                    .child(fl!("greptile-rail-refresh"))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.refresh_chat_greptile(&refresh_pane, cx);
                                    })),
                            ),
                    ),
            );

        let body = div()
            .debug_selector(|| "chat-greptile-issues".into())
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(rows)
            .children((findings.len() > ROWS).then(|| {
                div()
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(fl!("greptile-rail-more", count = findings.len() - ROWS))
            }))
            .child(footer);

        Some(self.render_chat_rail_section(
            chat,
            RailSection::Greptile,
            busy,
            Heading {
                badge_color,
                below_header: None,
                full: chat_section_rows(findings.len().max(1)) * (LINE + 14.) + 32.,
                step: None,
                summary,
                title: fl!("greptile-rail-issues"),
            },
            body,
            cx,
        ))
    }

    fn render_dense_greptile_row(
        &self,
        index: usize,
        pane_id: &str,
        finding: &Finding,
        small: Pixels,
        meta_size: Pixels,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let sev_color = severity_color(finding.severity, theme);
        let p0_wash = finding.severity == Severity::P0;
        let location = finding.location().map(|loc| {
            let short = short_path(&loc);
            safe_text(short, 120)
        });
        let rule = finding.rule.as_deref().map(|r| safe_text(r, 48));
        let fix_pane = pane_id.to_owned();
        let fix_finding = finding.clone();

        div()
            .id(("chat-rail-greptile-issue", index))
            .debug_selector(move || format!("chat-rail-greptile-issue-{index}"))
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(6.))
            .py(px(5.))
            .rounded(px(corners::SMALL))
            .cursor_pointer()
            .when(p0_wash, |row| row.bg(rgb(hues.red).opacity(0.10)))
            .hover(|row| row.bg(rgb(theme.active)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(small)
                    .child(chat_rail_badge(
                        finding.severity.badge(),
                        rgb(sev_color),
                        meta_size,
                    ))
                    .when(finding.is_security(), |row| {
                        row.child(
                            svg()
                                .flex_none()
                                .path("icons/shield.svg")
                                .size(px(10.))
                                .text_color(rgb(hues.red)),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(theme.foreground))
                            .child(safe_text(&finding.title, 200)),
                    ),
            )
            .when(location.is_some() || rule.is_some(), |row| {
                row.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .text_size(meta_size)
                        .text_color(rgb(theme.muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_font(&self.config.terminal)
                                .children(location),
                        )
                        .children(rule.map(|r| div().flex_none().child(r))),
                )
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.draft_greptile_fix(&fix_pane, &fix_finding, cx);
                cx.notify();
            }))
    }
}
