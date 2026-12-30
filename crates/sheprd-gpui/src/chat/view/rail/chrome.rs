//! The right sidebar's own chrome: the compact `Context` topbar with its
//! `Sections` toggle (the panel button above it closes the rail), the inline `Sections` visibility &
//! reset-order panel, and the calm empty state shown when opened on a fresh
//! chat.

use super::order::{is_hidden, toggle_hidden};
use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, rail_tabs::Front, team::Member},
    config::corners,
    i18n::fl,
};
use gpui::{prelude::*, *};

impl SheprdWindow {
    /// The button that shows and hides the rail, sized by the bar it sits in.
    pub(super) fn chat_rail_toggle(
        &self,
        chat: &ChatPane,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let pane_id = chat.target.pane_id.clone();
        let label = if shown {
            fl!("chat-rail-hide")
        } else {
            fl!("chat-rail-show")
        };
        div()
            .id("chat-rail-toggle")
            .debug_selector(|| "chat-rail-toggle".into())
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_expanded(shown)
            .tooltip(self.chat_hint(label))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|button| button.bg(rgb(theme.active)))
            .child(
                svg()
                    .path("icons/panel-right.svg")
                    .size(px(13.))
                    .text_color(rgb(if shown { theme.foreground } else { theme.muted })),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if let Some(pane) = this.chats.pane_mut(&pane_id) {
                    pane.rail = !shown;
                    pane.rail_state.pinned_open = !shown;
                    if shown {
                        pane.rail_state.customize_open = false;
                    }
                }
                cx.notify();
            }))
    }

    /// The rail's controls at the end of `group`'s tab strip, above the rail,
    /// so the button stays put as the rail opens and closes. Only for a chat
    /// that shares the window's controls.
    pub(crate) fn strip_rail_controls(
        &self,
        group: crate::browser::GroupId,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self
            .group_slots()
            .first()
            .is_none_or(|slot| slot.id != group)
        {
            return Vec::new();
        }
        self.header_chat(cx)
            .map(|(chat, bounds)| {
                self.render_chat_rail_controls(chat, super::fits(bounds), true, cx)
            })
            .unwrap_or_default()
    }

    pub(super) fn render_chat_rail_topbar(
        &self,
        chat: &ChatPane,
        visible_count: usize,
        team: &[Member<'_>],
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let active = theme.active;
        let pane_cust = chat.target.pane_id.clone();
        let customize_open = chat.rail_state.customize_open;
        let own_pull = self.chat_own_pull_request(chat).is_some();
        let has_tabs = own_pull
            || !team.is_empty()
            || chat.rail_state.tabs.blank
            || !chat.session.transcript().rail_tabs.open.is_empty();
        let on_context = match chat.rail_state.tabs.front {
            Front::Context => true,
            // The Context stands in for a pull request that is gone.
            Front::PullRequest => !own_pull,
            _ => false,
        };

        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .px(px(10.))
            .py(px(6.))
            .border_b_1()
            .border_color(rgb(theme.active))
            .child(self.render_chat_rail_tab_row(chat, visible_count, team, cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .children(self.render_chat_rail_closed_toggle(chat, cx))
                    .when(on_context, |row| {
                        row.child(
                            div()
                                .id("chat-rail-customize")
                                .debug_selector(|| "chat-rail-customize".into())
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(corners::SMALL))
                                .cursor_pointer()
                                .when(customize_open, |b| b.bg(rgb(active)))
                                .hover(move |b| b.bg(rgb(active)))
                                .text_size(small * 0.95)
                                .text_color(rgb(theme.subtext()))
                                .role(Role::Button)
                                .aria_label(fl!("chat-rail-sections"))
                                // Beside other tabs, a gear leaves them room.
                                .map(|button| {
                                    if has_tabs {
                                        button.child(
                                            svg()
                                                .path("icons/settings.svg")
                                                .size(px(12.))
                                                .text_color(rgb(theme.subtext())),
                                        )
                                    } else {
                                        button.child(fl!("chat-rail-sections"))
                                    }
                                })
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(pane) = this.chats.pane_mut(&pane_cust) {
                                        pane.rail_state.customize_open =
                                            !pane.rail_state.customize_open;
                                    }
                                    cx.notify();
                                })),
                        )
                    }),
            )
    }

    pub(super) fn render_chat_rail_customize(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let active = theme.active;
        let groups = [
            ("main_ci", fl!("chat-rail-main-ci-section")),
            ("pull_requests", fl!("chat-rail-pull-requests")),
            #[cfg(feature = "reviews")]
            ("greptile", fl!("reviews-rail-issues")),
            ("worktree", fl!("chat-rail-worktree-panels")),
            ("automations", fl!("chat-rail-automations")),
            ("agent", fl!("chat-rail-agent-panels")),
            ("plan", fl!("chat-rail-plan")),
            ("subagents", fl!("chat-rail-subagents")),
            ("shells", fl!("chat-rail-shells")),
            ("monitors", fl!("chat-rail-monitors")),
            ("tasks", fl!("chat-rail-tasks")),
            ("changed", fl!("chat-rail-changed")),
            ("shared", fl!("chat-rail-shared")),
        ];
        let pane_reset = chat.target.pane_id.clone();

        div()
            .debug_selector(|| "chat-rail-customize-panel".into())
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(10.))
            .py(px(8.))
            .bg(rgb(theme.surface))
            .border_b_1()
            .border_color(rgb(theme.active))
            .children(groups.into_iter().map(|(key, label)| {
                let shown = !is_hidden(&self.chat_rail_hidden, key);
                let key_owned = key.to_owned();
                div()
                    .id(SharedString::from(format!("chat-rail-vis-{key}")))
                    .debug_selector(move || format!("chat-rail-vis-{key}"))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(4.))
                    .py(px(2.))
                    .rounded(px(corners::SMALL))
                    .cursor_pointer()
                    .hover(move |r| r.bg(rgb(active)))
                    .text_size(small)
                    .child(label)
                    .child(crate::toggles::switch(theme, 15., shown))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        toggle_hidden(&mut this.chat_rail_hidden, &key_owned);
                        this.save_chrome();
                        cx.notify();
                    }))
            }))
            .child(
                div()
                    .mt(px(4.))
                    .pt(px(6.))
                    .border_t_1()
                    .border_color(rgb(theme.active))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .text_size(small * 0.9)
                    .text_color(rgb(theme.muted))
                    .child(div().min_w_0().truncate().child(fl!("chat-rail-drag-hint")))
                    .child(
                        div()
                            .id("chat-rail-reset-order")
                            .debug_selector(|| "chat-rail-reset-order".into())
                            .flex_none()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(corners::SMALL))
                            .cursor_pointer()
                            .hover(move |b| b.bg(rgb(active)))
                            .text_color(rgb(theme.primary()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(fl!("chat-rail-reset-order"))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.chat_rail_order.clear();
                                this.chat_rail_hidden.clear();
                                if let Some(pane) = this.chats.pane_mut(&pane_reset) {
                                    pane.rail_state.customize_open = false;
                                }
                                this.save_chrome();
                                cx.notify();
                            })),
                    ),
            )
    }

    /// A rail with nothing to show, and, while the chat can have agent tabs
    /// and has none, the button that adds one.
    pub(super) fn render_chat_rail_empty(&self, chat: &ChatPane, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        div()
            .debug_selector(|| "chat-rail-empty".into())
            .py(px(24.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .text_size(self.chat_small_text())
                    .text_color(rgb(theme.muted))
                    .child(fl!("chat-rail-empty-title")),
            )
            .children(self.render_chat_rail_empty_add(chat, cx))
    }

    fn render_chat_rail_empty_add(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let transcript = chat.session.transcript();
        // Only Sheprd's own chat program writes tabs.
        if transcript.service.is_some()
            || !transcript.rail_tabs.open.is_empty()
            || chat.rail_state.tabs.blank
        {
            return None;
        }
        let theme = &self.theme;
        let active = theme.active;
        let pane = chat.target.pane_id.clone();
        Some(
            div()
                .id("chat-rail-empty-add-tab")
                .debug_selector(|| "chat-rail-empty-add-tab".into())
                .role(Role::Button)
                .px(px(8.))
                .py(px(3.))
                .rounded(px(corners::SMALL))
                .border_1()
                .border_color(rgb(active))
                .cursor_pointer()
                .hover(move |b| b.bg(rgb(active)))
                .text_size(self.chat_small_text() * 0.95)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme.primary()))
                .child(fl!("chat-rail-tabs-new"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.add_rail_tab(&pane, cx);
                })),
        )
    }
}
