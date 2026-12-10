//! The rail's Pull requests section: each pull request the agent worked on
//! in this chat, newest first, colored as its badge is when a lookup of the
//! app's knows it, with its branch, merge state, and CI (see `checks`) when
//! cached.

use super::{Heading, LINE, ROWS, chat_rail_badge, chat_section_rows};
use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, rail_folds::RailSection},
    config::corners,
    fonts::StyledFont,
    i18n::fl,
    notifications::safe_text,
    pull_request::{Tone, tone_color},
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::PullRequest;
use sheprd_github::pull_request::MergeState;

/// What a row shows of a pull request beyond its number.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Known {
    pub(crate) title: Option<String>,
    pub(crate) tone: Option<Tone>,
}

/// The tone a listed item's own state word gives, when it settles one:
/// what the section knows of a pull request no checkout looked up.
pub(super) fn state_tone(state: &str) -> Option<Tone> {
    match state.to_ascii_lowercase().as_str() {
        "merged" => Some(Tone::Merged),
        "closed" => Some(Tone::Attention),
        _ => None,
    }
}

impl SheprdWindow {
    /// What the app's pull request lookups, or else the Pull requests
    /// section, know of `pull`.
    pub(crate) fn chat_pull_request_known(&self, pull: &PullRequest, cx: &App) -> Known {
        if let Some(pr) = self.rail_pull_request(&pull.url) {
            return Known {
                title: Some(pr.title.clone()),
                tone: Some(pr.tone()),
            };
        }
        let Some(view) = self.section_view() else {
            return Known::default();
        };
        view.read(cx)
            .pull_request_at(&pull.url)
            .map(|item| Known {
                title: Some(item.title.clone()),
                tone: state_tone(&item.state),
            })
            .unwrap_or_default()
    }

    pub(super) fn render_chat_rail_pull_requests(
        &self,
        chat: &ChatPane,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let pulls = &chat.session.transcript().pull_requests;
        if pulls.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let hues = super::super::Hues::of(theme);
        let small = self.chat_small_text();
        let rows = pulls
            .iter()
            .rev()
            .take(ROWS)
            .enumerate()
            .map(|(index, pull)| {
                let cached = self.rail_pull_request(&pull.url);
                let known = self.chat_pull_request_known(pull, cx);
                let color = known
                    .tone
                    .map_or(theme.subtext(), |tone| tone_color(tone, theme));
                let url = pull.url.clone();
                let label = known.title.unwrap_or_else(|| pull.repo.clone());
                let title_row = div()
                    .id(("chat-rail-pull-request", index))
                    .debug_selector(move || format!("chat-rail-pull-request-{index}"))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .mx(px(-4.))
                    .px(px(4.))
                    .py(px(2.))
                    .rounded(px(corners::SMALL))
                    .cursor_pointer()
                    .hover(|row| row.bg(rgb(theme.active)))
                    .text_size(small)
                    .child(
                        svg()
                            .flex_none()
                            .path("icons/pull-request.svg")
                            .size(px(11.))
                            .text_color(rgb(color)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(safe_text(&label, 200)),
                    )
                    .child(chat_rail_badge(
                        format!("#{}", pull.number),
                        rgb(color),
                        small,
                    ))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        cx.open_url(&url);
                    });

                let details = cached.as_deref().map(|pr| {
                    let merge_chip = match pr.merge_state_status {
                        MergeState::Clean => Some((fl!("chat-rail-merge-clean"), hues.green)),
                        MergeState::Dirty => Some((fl!("chat-rail-merge-conflicts"), hues.red)),
                        MergeState::Blocked => Some((fl!("chat-rail-merge-blocked"), hues.yellow)),
                        MergeState::Behind => Some((fl!("chat-rail-merge-behind"), theme.muted)),
                        _ => None,
                    };
                    let mut col = div().flex().flex_col().gap(px(5.)).pl(px(17.));
                    if !pr.head_ref_name.is_empty() && !pr.base_ref_name.is_empty() {
                        col = col.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(small * 0.9)
                                .text_color(rgb(theme.muted))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_font(&self.config.terminal)
                                        .child(safe_text(&pr.head_ref_name, 64)),
                                )
                                .child(format!("→ {}", safe_text(&pr.base_ref_name, 32)))
                                .children(merge_chip.map(|(text, hue)| {
                                    div().ml_auto().flex_none().text_color(rgb(hue)).child(text)
                                })),
                        );
                    }
                    // CI shows for the pull requests whose steps are read.
                    col.children(
                        (index < crate::chat::rail_pulls::CI_PULL_REQUESTS)
                            .then(|| self.render_chat_rail_checks(chat, pr, index, cx))
                            .flatten(),
                    )
                });

                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(title_row)
                    .children(details)
            });
        let body = div()
            .debug_selector(|| "chat-pull-requests".into())
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(rows.collect::<Vec<_>>())
            .children(self.chat_rail_more(pulls.len()));
        Some(self.render_chat_rail_section(
            chat,
            RailSection::PullRequests,
            busy,
            Heading {
                badge_color: rgb(theme.muted),
                below_header: None,
                full: chat_section_rows(pulls.len()) * LINE * 2.5,
                step: None,
                summary: pulls.len().to_string(),
                title: fl!("chat-rail-pull-requests"),
            },
            body,
            cx,
        ))
    }
}
