//! The card that leads the branch's own pull request in the rail: where it
//! stands beside **Get ready**, which has the agent fix what holds it back,
//! then how that goes beside **Stop**. While it shows, the panel the chat
//! program pins for the same work stays out of the rail.

use super::{Hues, marks, verdict::Verdict};
use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, prs_ready::lists, rail_folds::RailSection},
    config::corners,
    i18n::fl,
    pull_request::{PullRequest, State},
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{
    RailComponent, RailPanel,
    prs_ready::{PANEL_ID, State as Ready},
};
use std::time::Instant;

/// A review bot's best score: under it, something is left to fix.
const TOP_SCORE: u8 = 5;

/// The panel's pull requests besides the one at `own`, whose facts the rail
/// already shows, with where each is in its body.
pub(super) fn others<'a>(panel: &'a RailPanel, own: &str) -> Vec<(usize, &'a RailComponent)> {
    let body = panel.body.iter().enumerate();
    body.filter(|(_, part)| matches!(part, RailComponent::List { .. }) && !lists(part, own))
        .collect()
}

/// Whether the agent has something to fix or wait for in `pr`.
fn unfinished(pr: &PullRequest, verdict: Verdict, score: Option<u8>) -> bool {
    pr.state == State::Open
        && !pr.is_in_merge_queue
        && (matches!(verdict, Verdict::Fix(_) | Verdict::Running)
            || pr.review_threads_unresolved > 0
            || score.is_some())
}

impl SheprdWindow {
    /// Whether the card for `pr`, the chat's branch's own pull request,
    /// shows the agent getting it ready.
    pub(super) fn prs_ready_runs(&self, chat: &ChatPane, pr: &PullRequest) -> bool {
        let now = Instant::now();
        !chat.session.transcript().read_only
            && pr.state == State::Open
            && chat.prs_ready(now) == Some(Ready::On)
            && chat.prs_ready_covers(&pr.url, now)
    }

    /// Whether the card stands in for the agent panel `id`: while the work is
    /// on and about the card's pull request. Ended, the panel tells how each
    /// one stood and offers to merge, which the card does not.
    pub(in crate::chat) fn prs_ready_card_shows(&self, chat: &ChatPane, id: &str) -> bool {
        let now = Instant::now();
        // One just stopped stays out until its panel says so too.
        let on = chat.prs_ready(now) == Some(Ready::On)
            || Ready::of(&chat.session.transcript().rail_panels) == Some(Ready::On);
        id == PANEL_ID
            && !chat.session.transcript().read_only
            && on
            && !super::is_hidden(
                &self.chat_rail_hidden,
                super::section_key(RailSection::PullRequests),
            )
            && self
                .chat_own_pull_request(chat)
                .and_then(|pull| self.rail_pull_request(&pull.url))
                .is_some_and(|pr| pr.state == State::Open && chat.prs_ready_covers(&pr.url, now))
    }

    fn render_prs_ready_button(
        &self,
        id: &'static str,
        icon: &'static str,
        label: String,
        color: u32,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .debug_selector(move || id.into())
            .role(Role::Button)
            .aria_label(label.clone())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(3.))
            .px(px(5.))
            .rounded(px(corners::SMALL))
            .border_1()
            .border_color(rgb(color).opacity(0.5))
            .bg(rgb(color).opacity(0.12))
            .hover(move |button| button.bg(rgb(color).opacity(0.24)))
            .text_size(self.chat_small_text() * 0.92)
            .text_color(rgb(color))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .child(marks::icon(icon, 10., color))
            .child(label)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    /// Stop, in the card or, folded, in the section's header.
    pub(super) fn render_prs_ready_stop(
        &self,
        chat: &ChatPane,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let pane = chat.target.pane_id.clone();
        let red = Hues::of(&self.theme).red;
        self.render_prs_ready_button(id, "icons/stop.svg", fl!("chat-rail-ready-stop"), red)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.stop_prs_ready(&pane, cx);
            }))
    }

    /// Where `pr` stands, `headline` with its `details` and `bar`, in the card
    /// when there is something to get ready, else as they are.
    pub(super) fn render_prs_ready(
        &self,
        chat: &ChatPane,
        pr: &PullRequest,
        verdict: Verdict,
        (headline, details): (Div, Vec<Div>),
        bar: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let theme = &self.theme;
        let plain = |headline: Div, bar: Option<Div>| [headline].into_iter().chain(bar).collect();
        let transcript = chat.session.transcript();
        if transcript.read_only {
            return plain(self.chat_rail_status_words(headline, details), bar);
        }
        let card = |color: u32| {
            div()
                .p(px(9.))
                .flex()
                .flex_col()
                .gap(px(7.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(color).opacity(0.35))
                .bg(rgb(color).opacity(0.07))
        };
        // A button that does not fit beside the words goes under them.
        let top = |words: Div, button: Stateful<Div>| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(6.))
                .gap_y(px(4.))
                .child(words.flex_grow(1.))
                .child(button.py(px(4.)))
        };
        let accent = theme.primary();
        if self.prs_ready_runs(chat, pr) {
            let panel = transcript
                .rail_panels
                .iter()
                .find(|panel| panel.id == PANEL_ID);
            let others = panel.map_or_else(Vec::new, |panel| others(panel, &pr.url));
            // One alone is all in the headline.
            let count = panel
                .and_then(|panel| panel.below_header.as_ref())
                .filter(|_| !others.is_empty())
                .map(|bar| {
                    let done = bar.value.unwrap_or_default();
                    self.chat_rail_status_word(fl!(
                        "chat-rail-ready-count",
                        done = done,
                        total = bar.max
                    ))
                    .debug_selector(|| "chat-rail-ready-count".into())
                });
            let words = div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(fl!("chat-rail-ready-running"));
            let stop = self.render_prs_ready_stop(chat, "chat-rail-ready-stop", cx);
            let rows: Vec<_> = others
                .into_iter()
                .map(|(index, list)| self.render_rail_component(chat, PANEL_ID, index, list, cx))
                .collect();
            return vec![
                card(accent)
                    .debug_selector(|| "chat-rail-ready-card".into())
                    .child(top(words, stop))
                    .child(self.chat_rail_status_words(headline, details))
                    .children(bar)
                    .children(count)
                    .children(rows),
            ];
        }
        let score = self
            .greptile_score(chat, &pr.url)
            .filter(|score| *score < TOP_SCORE);
        let pull = sheprd_chat_protocol::PullRequest::parse(&pr.url)
            .filter(|_| unfinished(pr, verdict, score));
        let Some(pull) = pull else {
            return plain(self.chat_rail_status_words(headline, details), bar);
        };
        let pane = chat.target.pane_id.clone();
        let tip: SharedString = fl!("chat-rail-ready-hint").into();
        let (foreground, surface) = (theme.foreground, theme.surface);
        let start = self
            .render_prs_ready_button(
                "chat-rail-ready-start",
                "icons/play.svg",
                fl!("chat-rail-ready-start"),
                accent,
            )
            .tooltip(move |_, cx| {
                cx.new(|_| crate::menu::SettingsHint {
                    text: tip.clone(),
                    foreground,
                    surface,
                })
                .into()
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.start_prs_ready(&pane, &pull, cx);
            }));
        let score = score.map(|score| {
            self.chat_rail_status_word(fl!("chat-rail-ready-score", score = score, top = TOP_SCORE))
        });
        // Under the button, so long ones have the card's whole width.
        let mut more = details.into_iter().chain(score);
        let more = more
            .next()
            .map(|first| self.chat_rail_status_words(first, more.collect()));
        let color = match verdict {
            Verdict::Fix(_) => theme.ink(theme.palette[3]),
            _ => accent,
        };
        let card = card(color)
            .debug_selector(|| "chat-rail-ready-card".into())
            .child(top(
                headline.text_size(self.chat_small_text() * 0.92),
                start,
            ))
            .children(more);
        plain(card, bar)
    }
}
