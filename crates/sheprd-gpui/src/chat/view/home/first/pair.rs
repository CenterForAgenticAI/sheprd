//! The first screen's other devices: a phone, and a computer nearby or
//! over SSH. Each opens the pairing Sheprd already has, and none of it runs
//! before it is asked for: no radio, no service, no relay.

use super::*;
use crate::remote::MobileApp;

impl SheprdWindow {
    /// Away from the computers and unlike their cards: a phone follows the
    /// agents, it is not somewhere to run them.
    pub(super) fn first_phone(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        div()
            .id("first-phone")
            .debug_selector(|| "first-phone".into())
            .group("first-phone")
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .text_color(rgb(theme.subtext()))
            .children([MobileApp::Iphone, MobileApp::Android].map(|app| {
                svg()
                    .path(app.icon())
                    .flex_none()
                    .size(px(16.))
                    .text_color(rgb(theme.subtext()))
            }))
            .child(fl!("chat-first-phone"))
            .child(
                div()
                    .text_color(rgb(theme.primary()))
                    .group_hover("first-phone", |link| link.underline())
                    .child(fl!("chat-first-phone-pair")),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                if let Some(screen) = &mut this.chats.home.screen {
                    screen.menu = None;
                }
                cx.notify();
                this.open_remote_pairing(cx);
            }))
    }

    /// The two ways to reach a computer that is not listed.
    pub(super) fn first_add_rows(&self, cx: &mut Context<Self>) -> [Stateful<Div>; 2] {
        let theme = &self.theme;
        let mark = |path| icon(path, theme.subtext()).into_any_element();
        [
            self.first_row(
                "first-add-nearby",
                mark("icons/computer.svg"),
                fl!("chat-first-nearby"),
                fl!("chat-first-nearby-detail"),
            )
            .debug_selector(|| "first-add-nearby".into())
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.add_first_nearby(window, cx);
            })),
            self.first_row(
                "first-add-ssh",
                mark("icons/terminal.svg"),
                fl!("chat-first-ssh"),
                fl!("chat-first-ssh-detail"),
            )
            .debug_selector(|| "first-add-ssh".into())
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.add_first_computer(None, window, cx);
            })),
        ]
    }
}
