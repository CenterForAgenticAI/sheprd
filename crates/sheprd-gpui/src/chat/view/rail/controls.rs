//! Interactive native GPUI controls for agent-authored right-sidebar panels:
//! checklists, collapsible groups, segmented choices, toggles, and safe action
//! buttons.

use super::{super::Hues, components::render_rail_badge, live_buttons::merge_url};
use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, rail_merge::MergeButton},
    config::corners,
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{RailAction, RailBadge, RailButton, RailCheckItem, RailTone};

impl SheprdWindow {
    pub(super) fn render_rail_checklist(
        &self,
        chat: &ChatPane,
        panel_id: &str,
        comp_idx: usize,
        items: &[RailCheckItem],
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let small = self.chat_small_text();
        let active_bg = theme.active;
        div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .children(items.iter().enumerate().map(|(i, item)| {
                let checked = if item.interactive {
                    chat.rail_state.is_checked(panel_id, &item.id, item.checked)
                } else {
                    item.checked
                };
                let box_el = div()
                    .flex_none()
                    .mt(px(2.))
                    .size(px(14.))
                    .rounded(px(3.5))
                    .border_1()
                    .border_color(rgb(if checked { hues.green } else { theme.muted }))
                    .when(checked, |b| b.bg(rgb(hues.green)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(9.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(theme.text_on(hues.green)))
                    .when(checked, |b| b.child("✓"));

                let mut text_col = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(small)
                                    .when(checked, |t| {
                                        t.text_color(rgb(theme.muted)).line_through()
                                    })
                                    .child(safe_text(&item.label, 160)),
                            )
                            .children(
                                item.badge
                                    .as_ref()
                                    .map(|badge| render_rail_badge(badge, theme, small * 0.92)),
                            ),
                    );
                if let Some(detail) = &item.detail {
                    text_col = text_col.child(
                        div()
                            .text_size(small * 0.9)
                            .text_color(rgb(theme.muted))
                            .child(safe_text(detail, 240)),
                    );
                }

                let row_id = format!("rail-chk-{panel_id}-{comp_idx}-{i}-{}", item.id);
                let mut row = div()
                    .id(SharedString::from(row_id.clone()))
                    .debug_selector(move || row_id.clone())
                    .flex()
                    .items_start()
                    .gap(px(7.))
                    .mx(px(-4.))
                    .px(px(4.))
                    .py(px(3.))
                    .rounded(px(corners::SMALL))
                    .child(box_el)
                    .child(text_col);
                if item.interactive {
                    let pane = chat.target.pane_id.clone();
                    let panel = panel_id.to_owned();
                    let item_id = item.id.clone();
                    let default_val = item.checked;
                    row = row
                        .cursor_pointer()
                        .hover(move |r| r.bg(rgb(active_bg)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            if let Some(chat) = this.chats.pane_mut(&pane) {
                                chat.rail_state.toggle_check(&panel, &item_id, default_val);
                            }
                            cx.notify();
                        }));
                }
                row
            }))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_rail_group(
        &self,
        chat: &ChatPane,
        panel_id: &str,
        group_key: &str,
        comp_idx: usize,
        title: &str,
        badge: Option<&RailBadge>,
        default_open: bool,
        items: &[RailCheckItem],
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let open = chat
            .rail_state
            .is_group_open(panel_id, group_key, default_open);
        let pane = chat.target.pane_id.clone();
        let panel = panel_id.to_owned();
        let gkey = group_key.to_owned();
        let header = div()
            .id(SharedString::from(format!(
                "rail-grp-{panel_id}-{comp_idx}"
            )))
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(8.))
            .py(px(5.))
            .bg(rgb(theme.surface))
            .cursor_pointer()
            .text_size(small)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(theme.subtext()))
            .child(super::super::disclosure::chevron(open, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(safe_text(title, 120)),
            )
            .children(badge.map(|b| render_rail_badge(b, theme, small * 0.9)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if let Some(chat) = this.chats.pane_mut(&pane) {
                    chat.rail_state.toggle_group(&panel, &gkey, default_open);
                }
                cx.notify();
            }));
        div()
            .flex()
            .flex_col()
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .overflow_hidden()
            .child(header)
            .when(open, |g| {
                g.child(
                    div()
                        .px(px(8.))
                        .py(px(5.))
                        .child(self.render_rail_checklist(chat, panel_id, comp_idx, items, cx)),
                )
            })
    }

    pub(super) fn render_rail_choice(
        &self,
        chat: &ChatPane,
        panel_id: &str,
        choice_id: &str,
        options: &[String],
        default_val: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let fallback = default_val
            .or_else(|| options.first().map(String::as_str))
            .unwrap_or("");
        let selected = chat.rail_state.choice(panel_id, choice_id, fallback);
        div()
            .flex()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .children(options.iter().enumerate().map(|(i, opt)| {
                let is_selected = opt == selected;
                let pane = chat.target.pane_id.clone();
                let panel = panel_id.to_owned();
                let cid = choice_id.to_owned();
                let val = opt.clone();
                div()
                    .id(SharedString::from(format!(
                        "rail-choice-{panel_id}-{choice_id}-{i}"
                    )))
                    .flex_1()
                    .min_w_0()
                    .px(px(6.))
                    .py(px(3.))
                    .rounded(px(corners::SMALL))
                    .cursor_pointer()
                    .flex()
                    .justify_center()
                    .text_size(small * 0.94)
                    .when(is_selected, |b| {
                        b.bg(rgb(theme.active))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme.foreground))
                    })
                    .when(!is_selected, |b| b.text_color(rgb(theme.muted)))
                    .child(div().truncate().child(safe_text(opt, 48)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if let Some(chat) = this.chats.pane_mut(&pane) {
                            chat.rail_state.set_choice(&panel, &cid, val.clone());
                        }
                        cx.notify();
                    }))
            }))
    }

    pub(super) fn render_rail_toggle(
        &self,
        chat: &ChatPane,
        panel_id: &str,
        toggle_id: &str,
        label: &str,
        default_val: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let on = chat.rail_state.is_toggled(panel_id, toggle_id, default_val);
        let pane = chat.target.pane_id.clone();
        let panel = panel_id.to_owned();
        let tid = toggle_id.to_owned();
        div()
            .id(SharedString::from(format!(
                "rail-tog-{panel_id}-{toggle_id}"
            )))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .py(px(2.))
            .cursor_pointer()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(small)
                    .child(safe_text(label, 120)),
            )
            .child(crate::toggles::switch(theme, 16., on))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if let Some(chat) = this.chats.pane_mut(&pane) {
                    chat.rail_state.toggle_switch(&panel, &tid, default_val);
                }
                cx.notify();
            }))
    }

    pub(super) fn render_rail_actions(
        &self,
        chat: &ChatPane,
        panel_id: &str,
        comp_idx: usize,
        buttons: &[RailButton],
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let hues = Hues::of(theme);
        let pane_id = chat.target.pane_id.clone();
        // A send button's prompt shows in full under its row before it goes.
        let confirm = self.rail_merge.send_armed(&pane_id).and_then(|armed| {
            buttons.iter().enumerate().find_map(|(i, button)| {
                let id = format!("rail-btn-{panel_id}-{comp_idx}-{i}");
                match &button.action {
                    RailAction::Send { prompt }
                        if id == armed && self.rail_button_shown(chat, button) =>
                    {
                        Some(self.render_rail_send_confirm(&pane_id, &id, prompt, cx))
                    }
                    _ => None,
                }
            })
        });
        let armed_send = self.rail_merge.send_armed(&pane_id).map(str::to_owned);
        let row = div().flex().flex_wrap().gap(px(6.)).children(
            buttons
                .iter()
                .enumerate()
                .filter(|(_, button)| self.rail_button_shown(chat, button))
                .map(|(i, button)| {
                    let btn_id = format!("rail-btn-{panel_id}-{comp_idx}-{i}");
                    // A merge button says when it waits for its confirmation or
                    // runs, and dims while the pull request is not ready.
                    let merge = merge_url(button).map(|url| {
                        (
                            url.to_owned(),
                            self.rail_merge_button(
                                &chat.target.pane_id,
                                &btn_id,
                                url,
                                &button.label,
                            ),
                        )
                    });
                    let (state, label) = match &merge {
                        Some((_, (state, label))) => (Some(*state), label.clone()),
                        None => (None, safe_text(&button.label, 64)),
                    };
                    let tone = match state {
                        Some(MergeButton::Confirm) => RailTone::Warning,
                        _ if armed_send.as_deref() == Some(btn_id.as_str()) => RailTone::Warning,
                        _ => button.tone,
                    };
                    let dimmed = matches!(state, Some(MergeButton::Blocked | MergeButton::Merging));
                    let (bg, border, text) = match tone {
                        RailTone::Accent => {
                            let fill = theme.primary();
                            (rgb(fill), rgb(fill), rgb(theme.text_on(fill)))
                        }
                        RailTone::Danger => (
                            rgb(hues.red).opacity(0.12),
                            rgb(hues.red).opacity(0.35),
                            rgb(hues.red),
                        ),
                        RailTone::Success => (
                            rgb(hues.green).opacity(0.14),
                            rgb(hues.green).opacity(0.35),
                            rgb(hues.green),
                        ),
                        RailTone::Warning => (
                            rgb(hues.yellow).opacity(0.16),
                            rgb(hues.yellow).opacity(0.45),
                            rgb(hues.yellow),
                        ),
                        _ => (rgb(theme.surface), rgb(theme.active), rgb(theme.foreground)),
                    };
                    let pane = chat.target.pane_id.clone();
                    let action = button.action.clone();
                    let click_id = btn_id.clone();
                    div()
                        .id(SharedString::from(btn_id.clone()))
                        .debug_selector(move || btn_id.clone())
                        .flex_1()
                        .min_w(px(72.))
                        .h(px(26.))
                        .px(px(8.))
                        .rounded(px(corners::CONTROL))
                        .border_1()
                        .border_color(border)
                        .bg(bg)
                        .text_color(text)
                        .text_size(small)
                        .font_weight(FontWeight::SEMIBOLD)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .when(dimmed, |button| button.opacity(0.55))
                        .child(div().truncate().child(label))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            match &action {
                                RailAction::MergePullRequest { url } => {
                                    this.click_rail_merge(&pane, &click_id, url, window, cx);
                                }
                                RailAction::Send { .. } => {
                                    this.rail_merge.toggle_send(&pane, &click_id);
                                    cx.notify();
                                }
                                action => this.run_rail_action(&pane, action, window, cx),
                            }
                        }))
                }),
        );
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(row)
            .children(confirm)
    }
}
