//! Renders agent-authored [`RailPanel`] sections in the chat right sidebar and
//! executes their safe user-triggered actions (`draft`, `send`, `open_url`,
//! `copy`; a button's `merge_pull_request` is `chat::rail_merge`'s).

use super::{
    super::Hues,
    chat_rail_badge,
    components::{render_rail_badge, render_rail_progress},
    order::{DragPreview, RailSectionDrag, agent_panel_key},
};
use crate::{
    SheprdWindow, chat::chats::ChatPane, config::corners, i18n::fl, notifications::safe_text,
    window::Flash,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{RailAction, RailPanel};

impl SheprdWindow {
    /// Renders one agent-authored [`RailPanel`] as a collapsible, draggable
    /// section in the right sidebar.
    pub(super) fn render_agent_rail_panel(
        &self,
        chat: &ChatPane,
        panel: &RailPanel,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let small = self.chat_small_text();
        let active = theme.active;
        let open = chat.rail_state.is_panel_open(&panel.id);
        let pane_id = chat.target.pane_id.clone();
        let panel_id = panel.id.clone();
        let key = agent_panel_key(&panel.id);
        let title = safe_text(&panel.title, 160);
        let drag = RailSectionDrag::new(&pane_id, key, title.clone(), theme);

        let toggle_pane = pane_id.clone();
        let toggle_id = panel_id.clone();
        let selector_id = format!("chat-rail-panel-{}", panel.id);
        let header = div()
            .id(SharedString::from(selector_id.clone()))
            .debug_selector(move || selector_id.clone())
            .role(Role::Button)
            .mx(px(-4.))
            .px(px(4.))
            .py(px(3.))
            .rounded(px(corners::SMALL))
            .cursor_grab()
            .hover(move |row| row.bg(rgb(active)))
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(small)
            .child(super::super::disclosure::chevron(open, theme))
            .child(div().flex_none().text_color(rgb(hues.purple)).child("✦"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme.foreground))
                    .child(title),
            )
            .child(chat_rail_badge("agent", rgb(hues.purple), small * 0.85))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(4.))
                    .children(
                        panel
                            .badge
                            .as_ref()
                            .map(|b| render_rail_badge(b, theme, small)),
                    ),
            )
            .on_drag(drag, |drag, _, _, cx| {
                cx.new(|_| DragPreview::from_drag(drag))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if let Some(chat) = this.chats.pane_mut(&toggle_pane) {
                    chat.rail_state.toggle_panel(&toggle_id);
                }
                cx.notify();
            }));

        let below = panel
            .below_header
            .as_ref()
            .map(|progress| render_rail_progress(progress, true, theme, small));

        let body = open.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(7.))
                .children(panel.body.iter().enumerate().map(|(index, component)| {
                    self.render_rail_component(chat, &panel.id, index, component, cx)
                }))
        });

        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(header)
            .children(below)
            .children(body)
    }

    /// Executes a user-triggered [`RailAction`] from a rail button or list row.
    /// A row's `send` only drafts: a row shows no prompt before its click, so
    /// only a button, whose hover shows it, sends (`send_rail_prompt`).
    pub(super) fn run_rail_action(
        &mut self,
        pane_id: &str,
        action: &RailAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            // The prompt goes in the composer for the user to read and send.
            RailAction::Draft { prompt } | RailAction::Send { prompt } => {
                self.add_chat_result(pane_id, prompt.clone(), window, cx);
            }
            // Only a button merges, through its confirmation.
            RailAction::MergePullRequest { .. } => {}
            RailAction::OpenUrl { url } => {
                if url.starts_with("https://") {
                    cx.open_url(url);
                }
            }
            RailAction::Copy { text } => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                self.show_flash(
                    Flash::success(fl!("chat-rail-copied-text", text = safe_text(text, 80))),
                    cx,
                );
            }
        }
    }

    /// A `send` button's click: its prompt, which the button's hover showed,
    /// goes to the agent as the user's next turn, queued while it works.
    pub(super) fn send_rail_prompt(&mut self, pane_id: &str, prompt: &str, cx: &mut Context<Self>) {
        let Some(origin) = self.chats.pane(pane_id).map(|chat| chat.target.origin()) else {
            return;
        };
        self.chat_send(
            pane_id,
            sheprd_chat_protocol::Command::Prompt {
                attachments: Vec::new(),
                origin: Some(origin),
                text: prompt.to_owned(),
            },
            cx,
        );
        self.show_flash(Flash::success(fl!("chat-rail-sent")), cx);
    }
}
