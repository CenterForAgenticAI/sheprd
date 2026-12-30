//! The offer over the composer to take the agent's title for a space the
//! person named themselves (`crate::naming`, `docs/rich-chat.md`, Space
//! titles). Keeping the name ends the offers for that space.

use crate::{
    SheprdWindow,
    chat::chats::ChatPane,
    config::{corners, mix},
    i18n::fl,
    notifications::safe_text,
};
use gpui::{prelude::*, *};

/// The most characters shown of the space's name, which may be any length.
const MAX_NAME: usize = 60;

impl SheprdWindow {
    pub(super) fn render_chat_space_offer(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let pane = &chat.target.pane_id;
        let offer = self.space_title_offer(pane)?;
        let question = fl!(
            "space-offer-question",
            name = safe_text(offer.name(), MAX_NAME).to_string(),
            title = safe_text(offer.title(), MAX_NAME).to_string()
        );
        let theme = &self.theme;
        let small = self.chat_small_text();
        let accent = theme.primary();
        let button = |id: &'static str, label: String| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .role(Role::Button)
                .aria_label(label.clone())
                .flex_none()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(corners::CONTROL))
                .cursor_pointer()
                .active(|button| button.opacity(0.7))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(label)
        };
        let (rename_in, keep_in) = (pane.clone(), pane.clone());
        let (taken, refused) = (offer.clone(), offer.clone());
        Some(
            div()
                .id("chat-space-offer")
                .debug_selector(|| "chat-space-offer".into())
                .flex()
                .items_center()
                .gap(px(8.))
                .mx(px(4.))
                .px(px(10.))
                .py(px(5.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(mix(theme.surface, accent, 30)))
                .bg(rgb(mix(theme.surface, accent, 8)))
                .text_size(small)
                .text_color(rgb(theme.foreground))
                .child(div().flex_1().min_w_0().child(question))
                .child(
                    button("chat-space-offer-keep", fl!("space-offer-keep"))
                        .hover(|button| button.bg(rgb(theme.active)))
                        .tooltip(self.chat_hint(fl!("space-offer-keep-hint")))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.refuse_space_title(&keep_in, &refused, cx);
                        })),
                )
                .child(
                    button("chat-space-offer-rename", fl!("space-offer-rename"))
                        .bg(rgb(accent))
                        .text_color(rgb(theme.text_on(accent)))
                        .hover(|button| button.bg(rgb(mix(accent, theme.foreground, 12))))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.take_space_title(&rename_in, &taken, cx);
                        })),
                ),
        )
    }
}
