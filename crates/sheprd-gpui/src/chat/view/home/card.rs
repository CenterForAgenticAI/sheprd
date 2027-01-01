//! What the sidebar is for, said in it once: when a second task first
//! brings it up.

use crate::{
    SheprdWindow,
    config::{corners, mix},
    controls::Command,
    direction::Logical,
    fonts::StyledFont,
    i18n::fl,
};
use gpui::{prelude::*, *};

const MARGIN: f32 = 10.;

impl SheprdWindow {
    pub(crate) fn sidebar_card(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if !self.chats.home.card || !self.sidebar_visible || self.zen_layout() {
            return None;
        }
        let sizes = self.region_sizes(window);
        let theme = &self.theme;
        let button = |id: &'static str, label: String| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .px(px(10.))
                .py(px(5.))
                .rounded(px(corners::CONTROL))
                .cursor_pointer()
                .child(label)
        };
        Some(
            div()
                .debug_selector(|| "sidebar-card".into())
                .occlude()
                .absolute()
                .inset_s(px(sizes.activity_bar + MARGIN))
                .bottom(px(sizes.devices + sizes.build + MARGIN))
                .w(px((sizes.left - sizes.activity_bar - 2. * MARGIN).max(0.)))
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .rounded(px(corners::PANEL))
                .bg(rgb(mix(theme.surface, theme.primary(), 8)))
                .border_1()
                .border_color(rgb(theme.primary()))
                .shadow_lg()
                .text_font(&self.config.ui)
                .text_size(px(self.config.ui.size))
                .text_color(rgb(theme.foreground))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(fl!("chat-first-card-title")),
                )
                .child(
                    div()
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("chat-first-card-body")),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .child(
                            button("sidebar-card-start", fl!("chat-first-card-start"))
                                .bg(rgb(theme.primary()))
                                .text_color(rgb(theme.text_on(theme.primary())))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.chats.home.card = false;
                                    this.command(Command::NewWorktree, window, cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            button("sidebar-card-done", fl!("chat-first-card-done"))
                                .hover(|button| button.bg(rgb(theme.active)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.chats.home.card = false;
                                    cx.notify();
                                })),
                        ),
                ),
        )
    }
}
