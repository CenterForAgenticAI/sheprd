//! The palette's last resort: pull request numbers on its Go To rows, and
//! the button that hands a search to an agent ([`crate::finder`]).

use super::{Action, Entry, Filter, Palette, deck::PrPill, deck_render::on_fill};
use crate::{NavigationTarget, SheprdWindow, config::corners, i18n::fl, sidebar::SpacePulls};
use gpui::{prelude::*, *};
use std::collections::HashMap;

impl Palette {
    /// Whether the query could name a space or agent an agent would find.
    fn asks(&self) -> bool {
        !self.busy()
            && !self.query.trim().is_empty()
            && matches!(
                self.filter,
                Filter::All | Filter::Navigation | Filter::Notes
            )
    }
}

impl SheprdWindow {
    /// Gives each Go To row of a space the pull requests it holds, as the
    /// sidebar's search finds them, whichever backend keeps it.
    pub(super) fn enrich_palette_pulls(&self, entries: &mut [Entry], cx: &App) {
        let mut hosts: HashMap<String, (usize, SpacePulls)> = HashMap::new();
        for entry in entries {
            let Action::Go {
                endpoint,
                target: NavigationTarget::Workspace(id),
                ..
            } = &entry.action
            else {
                continue;
            };
            if !hosts.contains_key(endpoint) {
                let Some(index) = self.endpoints.iter().position(|host| host.id == *endpoint)
                else {
                    continue;
                };
                let sessions = self.sessions(index);
                let pulls = self.space_pulls(index, &sessions.merged(), cx);
                hosts.insert(endpoint.clone(), (index, pulls));
            }
            let Some((index, held)) = hosts
                .get(endpoint)
                .and_then(|(index, pulls)| Some((*index, pulls.get(id)?)))
            else {
                continue;
            };
            entry.deck.pulls = held.iter().map(|pull| pull.number).collect();
            let words: Vec<String> = held
                .iter()
                .map(|pull| format!("PR {}", pull.text()))
                .collect();
            entry.fields.append_context(&words.join(" "));
            if entry.deck.pr.is_none() {
                entry.deck.pr = self.kept_space_pill(index, id);
            }
        }
    }

    /// The pill of a space the app keeps; Herdr 1's get theirs from their
    /// own snapshot.
    fn kept_space_pill(&self, index: usize, id: &str) -> Option<PrPill> {
        let core = self.sessions(index).core?;
        let view = self.endpoint_pr_view(index)?;
        let pr = self.cached_workspace_pr(&view, core.workspace(id)?)?;
        Some(PrPill::of(&pr))
    }

    /// Hands the query to an agent and closes the palette.
    pub(super) fn ask_agent_from_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(query) = self
            .menu
            .palette
            .as_ref()
            .filter(|palette| palette.asks())
            .map(|palette| palette.query.clone())
        else {
            return;
        };
        if !self.can_ask_agent() {
            return;
        }
        self.dismiss_menu(window, cx);
        self.ask_agent_to_find(&query, window, cx);
    }

    /// What an empty list shows: that nothing matched, and the button that
    /// asks an agent, which Enter presses.
    pub(super) fn palette_no_results(&self, palette: &Palette, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let fill = theme.palette[4];
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(12.))
            .p(px(16.))
            .text_color(rgb(theme.muted))
            .child(fl!("palette-no-results"))
            .when(palette.asks() && self.can_ask_agent(), |body| {
                body.child(
                    div()
                        .id("palette-ask-agent")
                        .debug_selector(|| "palette-ask-agent".into())
                        .role(Role::Button)
                        .aria_label(fl!("finder-ask"))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .py(px(6.))
                        .rounded(px(corners::CONTROL))
                        .bg(rgb(fill))
                        .text_color(rgb(on_fill(fill)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.ask_agent_from_palette(window, cx);
                        }))
                        .child(
                            svg()
                                .path("icons/sparkles.svg")
                                .size(px(self.config.ui.size))
                                .text_color(rgb(on_fill(fill))),
                        )
                        .child(fl!("finder-ask"))
                        .child("↵"),
                )
                .child(fl!("finder-ask-hint"))
            })
    }

    /// A quiet line under results that may not hold what the person wants,
    /// as loose matches keep the list from ever being empty.
    pub(super) fn palette_ask_line(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if palette.filtered.is_empty() || !palette.asks() || !self.can_ask_agent() {
            return None;
        }
        let theme = &self.theme;
        Some(
            div()
                .id("palette-ask-more")
                .debug_selector(|| "palette-ask-more".into())
                .role(Role::Button)
                .aria_label(fl!("finder-ask-more"))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(16.))
                .py(px(8.))
                .border_t_1()
                .border_color(rgb(theme.active))
                .text_color(rgb(theme.subtext()))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(theme.active)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.ask_agent_from_palette(window, cx);
                }))
                .child(
                    svg()
                        .path("icons/sparkles.svg")
                        .flex_none()
                        .size(px(self.config.ui.size))
                        .text_color(rgb(theme.subtext())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(fl!("finder-ask-more")),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(theme.muted))
                        .child(fl!("finder-ask-key")),
                ),
        )
    }
}
