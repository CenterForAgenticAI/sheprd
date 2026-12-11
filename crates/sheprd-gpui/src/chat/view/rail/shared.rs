//! The `Shared here` section of the chat right sidebar: the latest
//! pictures, files, pages, and links sent in this chat (`crate::library`).

use super::{Heading, LINE};
use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, rail_folds::RailSection},
    config::corners,
    i18n::fl,
    library::{self, Act},
};
use gpui::{prelude::*, *};

/// Pictures in a row, and how tall each is.
const ACROSS: usize = 3;
const PICTURE: f32 = 64.;

impl SheprdWindow {
    pub(super) fn render_chat_rail_shared(
        &self,
        chat: &ChatPane,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let loaded = self.chat_library(chat)?;
        let look = self.library_look();
        let theme = &self.theme;
        let (pictures, lines) = library::split(&loaded.listing.items);
        let fetching = |item: &sheprd_library::Item| {
            self.library.fetching.is_some_and(|(id, _)| id == item.id)
        };
        let rows = pictures.chunks(ACROSS);
        let full = rows.len() as f32 * (PICTURE + 4.) + (lines.len() as f32 * 2. + 2.) * LINE;
        let active = theme.active;
        let body = div()
            .debug_selector(|| "chat-rail-shared".into())
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(rows.map(|row| {
                let empty = ACROSS - row.len();
                div()
                    .flex()
                    .gap(px(4.))
                    .children(row.iter().map(|item| {
                        let target = (*item).clone();
                        let pane_id = chat.target.pane_id.clone();
                        div()
                            .id(SharedString::from(format!("chat-rail-shared-{}", item.id)))
                            .role(Role::Button)
                            .debug_selector(|| format!("chat-rail-shared-{}", item.id))
                            .aria_label(library::label(item))
                            .flex_1()
                            .min_w_0()
                            .h(px(PICTURE))
                            .overflow_hidden()
                            .rounded(px(corners::SMALL))
                            .border_1()
                            .border_color(rgb(active))
                            .cursor_pointer()
                            .when(fetching(item), |picture| picture.opacity(0.5))
                            .children(loaded.thumbs.get(&item.id).map(|image| {
                                img(image.clone()).size_full().object_fit(ObjectFit::Cover)
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.open_chat_shared(&pane_id, &target, window, cx);
                            }))
                    }))
                    .children((0..empty).map(|_| div().flex_1()))
            }))
            .children(lines.iter().map(|item| {
                let target = (*item).clone();
                div()
                    .id(SharedString::from(format!("chat-rail-shared-{}", item.id)))
                    .role(Role::Button)
                    .aria_label(library::label(item))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .p(px(3.))
                    .rounded(px(corners::SMALL))
                    .cursor_pointer()
                    .when(fetching(item), |line| line.opacity(0.5))
                    .hover(move |line| line.bg(rgb(active)))
                    .child(library::tile(&look, item, 26.))
                    .child(library::line(&look, item))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.act_on_library_item(&target, Act::Open, window, cx);
                    }))
            }))
            .children(library::thread(chat).map(|thread| {
                look.compact_button("chat-rail-shared-all", fl!("library-open-library"))
                    .debug_selector(|| "chat-rail-shared-all".into())
                    .self_start()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_chat_library(thread.clone(), window, cx);
                    }))
            }));
        Some(self.render_chat_rail_section(
            chat,
            RailSection::Shared,
            busy,
            Heading {
                badge_color: rgb(theme.muted),
                below_header: None,
                full,
                step: None,
                summary: loaded.listing.counts.total().to_string(),
                title: fl!("chat-rail-shared"),
            },
            body,
            cx,
        ))
    }
}
