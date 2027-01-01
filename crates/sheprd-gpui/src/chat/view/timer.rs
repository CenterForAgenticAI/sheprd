//! The chat's time limit over the composer: the times to choose from, then
//! the countdown to when Sheprd stops the chat, then that it did.

use crate::chat::{
    chats::ChatPane,
    timer::{CHOICES, MORE},
};
use crate::i18n::fl;
use crate::{
    SheprdWindow,
    config::{corners, mix},
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::time_limit::clock;

fn name(minutes: u32) -> String {
    if minutes.is_multiple_of(60) {
        fl!("chat-timer-hours", count = minutes / 60)
    } else {
        fl!("chat-timer-minutes", count = minutes)
    }
}

impl SheprdWindow {
    /// The clock beside the composer's other tools, which opens the times.
    pub(super) fn render_chat_timer_button(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let on = chat.time_limit().is_some_and(|limit| !limit.reached);
        let ink = if on { theme.primary() } else { theme.subtext() };
        let pane_id = chat.target.pane_id.clone();
        self.chat_composer_action("chat-timer", "icons/clock.svg", ink)
            .aria_label(fl!("chat-timer-button"))
            .when(chat.timer.picking, |button| button.bg(rgb(theme.active)))
            .tooltip(self.chat_hint(fl!("chat-timer-button")))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.toggle_chat_timer(&pane_id, cx);
            }))
    }

    /// The band, while a limit is set or being chosen.
    pub(super) fn render_chat_timer(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let limit = chat.time_limit();
        if limit.is_none() && !chat.timer.picking {
            return None;
        }
        let theme = &self.theme;
        let small = self.chat_small_text();
        let now = crate::chat::now_ms();
        let accent = match limit {
            Some(limit) if limit.ends_soon(limit.left(now)) => theme.ink(theme.palette[1]),
            _ => theme.primary(),
        };
        let button = |id: ElementId, selector: String, label: String| {
            div()
                .id(id)
                .debug_selector(move || selector)
                .role(Role::Button)
                .flex_none()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(corners::CONTROL))
                .text_color(rgb(theme.foreground))
                .cursor_pointer()
                .hover(|button| button.bg(rgb(theme.active)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(label)
        };
        let set = |button: Stateful<Div>, seconds: Option<u32>, cx: &mut Context<Self>| {
            let pane_id = chat.target.pane_id.clone();
            button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.set_chat_timer(&pane_id, seconds, cx);
            }))
        };
        let band = div()
            .id("chat-timer-band")
            .debug_selector(|| "chat-timer-band".into())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .mx(px(4.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(mix(theme.surface, accent, 30)))
            .bg(rgb(mix(theme.surface, accent, 8)))
            .text_size(small)
            .text_color(rgb(theme.foreground))
            .child(
                svg()
                    .flex_none()
                    .path("icons/clock.svg")
                    .size(small)
                    .text_color(rgb(accent)),
            );
        if chat.timer.picking {
            let choices = CHOICES.map(|minutes| {
                let choice = button(
                    ("chat-timer-choice", minutes as usize).into(),
                    format!("chat-timer-{minutes}"),
                    name(minutes),
                );
                set(choice, Some(minutes * 60), cx)
            });
            return Some(
                band.child(div().flex_none().child(fl!("chat-timer-pick")))
                    .children(choices),
            );
        }
        let limit = limit?;
        if limit.reached {
            return Some(band.child(div().flex_1().min_w_0().child(fl!("chat-timer-reached"))));
        }
        let left = limit.left(now);
        let pane_id = chat.target.pane_id.clone();
        let add = button(
            "chat-timer-more".into(),
            "chat-timer-more".into(),
            fl!("chat-timer-more", count = MORE / 60),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.extend_chat_timer(&pane_id, cx);
        }));
        let off = button(
            "chat-timer-off".into(),
            "chat-timer-off".into(),
            fl!("chat-timer-off"),
        );
        Some(
            band.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(limit.ends_soon(left), |left| left.text_color(rgb(accent)))
                    .child(fl!("chat-timer-left", time = clock(left))),
            )
            .child(add)
            .child(set(off, None, cx)),
        )
    }
}
