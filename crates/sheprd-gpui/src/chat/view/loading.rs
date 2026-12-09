//! Loading overlays shown while a chat's first transcript is on its way.
//! For observed CLI agents, only the conversation area is covered so the
//! agent's original terminal editor stays interactive below. For native
//! `herdr-acp` panes, the overlay fills the pane with a "Use terminal" escape
//! hatch back to the raw TUI.

use super::*;
use crate::chat::terminal::InputState;
use sheprd_client::protocol::{AgentStatus, PaneSurfacePane};
use std::time::Duration;

impl SheprdWindow {
    pub(super) fn render_chat_loading(
        &self,
        pane: &PaneSurfacePane,
        surface: &PaneSurfaceFrame,
        cx: &mut Context<Self>,
    ) -> Option<crate::terminal::GridOverlay> {
        if self.chats.raw(&pane.pane_id) {
            return None;
        }
        let chat = self.chats.pane(&pane.pane_id);
        if let Some(chat) = chat.filter(|chat| chat.target.existing.is_none()) {
            if !chat.loading() {
                return None;
            }
            let bounds = pane_bounds(
                pane.inner_rect,
                self.cell_width,
                self.config.terminal.line_height(),
            );
            return Some(crate::terminal::GridOverlay::fill(
                bounds,
                pane.inner_rect.y == 0,
                self.render_acp_chat_loading(chat, Place::At(bounds), cx),
            ));
        }
        // A clipped editor reports AwaitingFit instead of Blocked in the
        // geometry. Its live approval/question still must remain uncovered.
        if self.live.agent_status(&pane.pane_id) == Some(AgentStatus::Blocked) {
            return None;
        }
        let discovering = chat.is_none() && self.chats.existing.loading(&pane.pane_id);
        if !discovering && !chat.is_some_and(ChatPane::loading) {
            return None;
        }
        let layout = self.existing_terminal_layout(
            pane,
            surface,
            chat.map(|chat| chat.terminal_size).unwrap_or_default(),
        );
        // Never cover a question/approval or an editor whose actual caret
        // already uses the conversation area. Input routing stays untouched.
        if layout.conversation.height == 0 {
            return None;
        }
        let bounds = pane_bounds(
            layout.conversation,
            self.cell_width,
            self.config.terminal.line_height(),
        );
        let pane_id = pane.pane_id.clone();
        let focus_pane = pane_id.clone();
        let theme = &self.theme;
        Some(crate::terminal::GridOverlay::fill(
            bounds,
            layout.conversation.y == 0,
            div()
                .id(SharedString::from(format!("chat-loading-{}", pane.pane_id)))
                .debug_selector(|| "chat-loading".into())
                .relative()
                .size_full()
                .occlude()
                .overflow_hidden()
                .bg(rgb(theme.background))
                .text_font(&self.config.ui)
                .text_size(px(self.chat_text_size()))
                .text_color(rgb(theme.foreground))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .p(px(16.))
                .text_center()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.focus_existing_chat_input(&focus_pane, window, cx);
                    }),
                )
                .child(if discovering {
                    fl!("chat-loading-finding")
                } else {
                    fl!("chat-loading-history")
                })
                .child(
                    div()
                        .text_color(rgb(theme.subtext()))
                        .text_size(px(self.chat_text_size().min(13.)))
                        .child(if layout.state == InputState::AwaitingFit {
                            fl!("chat-loading-activate-input")
                        } else {
                            fl!("chat-loading-input-available")
                        }),
                )
                .child(
                    div()
                        .id("chat-loading-terminal")
                        .debug_selector(|| "chat-loading-terminal".into())
                        .cursor_pointer()
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(corners::CONTROL))
                        .bg(rgb(theme.surface))
                        .hover(|button| button.bg(rgb(theme.active)))
                        .child(fl!("chat-loading-use-terminal"))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.focus_existing_chat_input(&pane_id, window, cx);
                            if this.chats.pane(&pane_id).is_some() {
                                this.set_chat_raw(&pane_id, true, window, cx);
                            } else {
                                this.chats.existing.dismiss(&pane_id);
                                this.redraw_terminal(cx);
                            }
                        })),
                ),
        ))
    }

    /// Full-pane loading overlay for a cold `herdr-acp` chat awaiting its
    /// first snapshot, shared by Herdr 1 and Herdr 2 (herdr-core) panes.
    pub(in crate::chat) fn render_acp_chat_loading(
        &self,
        chat: &ChatPane,
        place: Place,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pane_id = chat.target.pane_id.clone();
        let focus_pane = pane_id.clone();
        let theme = &self.theme;
        let title = match chat.target.route.remote_name() {
            Some(host) => fl!("chat-loading-connecting-remote", host = host),
            None => fl!("chat-loading-connecting"),
        };
        let spin_id = ElementId::Name(format!("chat-loading-spin-{pane_id}").into());
        let root = match place {
            Place::At(_) => div().relative().size_full(),
            Place::Fill(_) => div().absolute().inset_0(),
        };
        root.id(SharedString::from(format!("chat-loading-{pane_id}")))
            .debug_selector(|| "chat-loading".into())
            .occlude()
            .overflow_hidden()
            .bg(rgb(theme.background))
            .text_font(&self.config.ui)
            .text_size(px(self.chat_text_size()))
            .text_color(rgb(theme.foreground))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .p(px(16.))
            .text_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.focus_chat_surface(&focus_pane, cx);
                }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        svg()
                            .path("icons/refresh.svg")
                            .size(px(15.))
                            .flex_none()
                            .text_color(rgb(theme.subtext()))
                            .with_animation(
                                spin_id,
                                Animation::new(crate::motion::duration(Duration::from_millis(900)))
                                    .repeat(),
                                |icon, delta| {
                                    icon.with_transformation(Transformation::rotate(percentage(
                                        delta,
                                    )))
                                },
                            ),
                    )
                    .child(title),
            )
            .child(
                div()
                    .text_color(rgb(theme.subtext()))
                    .text_size(px(self.chat_text_size().min(13.)))
                    .child(fl!("chat-loading-acp-hint")),
            )
            .child(
                div()
                    .id(SharedString::from(format!(
                        "chat-loading-terminal-{pane_id}"
                    )))
                    .debug_selector(|| "chat-loading-terminal".into())
                    .cursor_pointer()
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(corners::CONTROL))
                    .bg(rgb(theme.surface))
                    .hover(|button| button.bg(rgb(theme.active)))
                    .child(fl!("chat-loading-use-terminal"))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.focus_chat_surface(&pane_id, cx);
                        if this.core_chat_tab(&pane_id).is_none() {
                            window.focus(&this.focus, cx);
                        }
                        this.set_chat_raw(&pane_id, true, window, cx);
                    })),
            )
            .into_any_element()
    }
}
