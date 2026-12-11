//! The notice offering to sign in to a T3 Code server found on this
//! computer. Sheprd runs `t3 auth pairing create` only once the user
//! presses Connect here.

use super::T3;
use crate::{
    SheprdWindow,
    i18n::fl,
    remote::{DialogTone as Tone, dialog_button as button},
    window::NoticeCard,
};
use gpui::{prelude::*, *};

impl SheprdWindow {
    pub(crate) fn t3_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.notice_shown(NoticeCard::T3Connect) {
            return None;
        }
        let pairing = cx.global::<T3>().pairing.is_some();
        let theme = &self.theme;
        let connect = button(
            theme,
            "t3-connect",
            if pairing {
                fl!("core-terminals-t3-connecting")
            } else {
                fl!("core-terminals-t3-connect")
            },
            Tone::Primary,
            !pairing,
        )
        .map(|control| self.chrome_stop(crate::window::chrome_focus::Region::Notices, control))
        .when(!pairing, |control| {
            control.on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.connect_t3(cx);
            }))
        });
        let later = button(
            theme,
            "t3-not-now",
            fl!("core-terminals-t3-not-now"),
            Tone::Plain,
            true,
        )
        .map(|control| self.chrome_stop(crate::window::chrome_focus::Region::Notices, control))
        .on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.dismiss_t3(cx);
        }));
        let accent = theme.ink(theme.palette[4]);
        let card = div()
            .id("t3-notice")
            .debug_selector(|| "t3-notice".into())
            .min_w_0()
            .w_full()
            .max_w(px(360.))
            .occlude()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(10.))
            .rounded(px(crate::config::corners::PANEL))
            .border_1()
            .border_color(rgb(accent))
            .bg(rgb(theme.surface))
            .text_color(rgb(theme.foreground))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("core-terminals-t3-found")),
            )
            .child(
                div()
                    .text_color(rgb(theme.muted))
                    .child(fl!("core-terminals-t3-found-detail")),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(later)
                    .child(connect),
            )
            .children(self.overlay_probe(crate::browser::Overlay::Notice(NoticeCard::T3Connect)));
        Some(card.into_any_element())
    }
}
