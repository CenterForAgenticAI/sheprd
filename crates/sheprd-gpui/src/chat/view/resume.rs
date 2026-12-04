//! The `/resume` picker over the composer: a search field, then the
//! project's earlier sessions, newest first, as two lines each: the title,
//! marked when a chat already runs it, then the agent, branch, message
//! count, and when it last changed.

use std::time::{SystemTime, UNIX_EPOCH};

use super::super::{
    chats::{ChatPane, Menu},
    resume::{Listed, Resumable, matching},
};
use crate::i18n::fl;
use crate::{SheprdWindow, config::corners, notifications::safe_text};
use gpui::{prelude::*, *};

/// The popover's width; narrower panes clip it as they clip the menus.
const WIDTH: f32 = 420.;

/// What a row's second line says of `row`, `now` in Unix seconds.
pub(in crate::chat) fn details(row: &Resumable, now: i64) -> String {
    let mut parts = vec![row.agent.display_name().to_owned()];
    parts.extend(row.branch.as_deref().map(|branch| safe_text(branch, 60)));
    parts.push(fl!("chat-resume-messages", count = row.messages));
    parts.extend(
        row.updated_at
            .map(|updated| crate::ago::text(crate::ago::since(updated / 1000, now))),
    );
    parts.join(" · ")
}

impl SheprdWindow {
    /// The picker while [`Menu::Resume`] is open over `chat`.
    pub(super) fn render_chat_resume(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if chat.menu != Some(Menu::Resume) {
            return None;
        }
        let theme = &self.theme;
        let pane_id = chat.target.pane_id.clone();
        let search = chat.menu_search.as_ref().map(|(search, _)| search.clone());
        let query = search
            .as_ref()
            .map(|search| search.read(cx).text().to_owned())
            .unwrap_or_default();
        let small = self.chat_small_text();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
            });
        let mut rows: Vec<AnyElement> = vec![
            div()
                .debug_selector(|| "chat-resume-search".into())
                .mx(px(4.))
                .mb(px(4.))
                .px(px(6.))
                .h(px(30.))
                .flex()
                .items_center()
                .rounded(px(corners::SMALL))
                .border_1()
                .border_color(rgb(theme.active))
                .bg(rgb(theme.background))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(search)
                .into_any_element(),
        ];
        let note = match self.chat_resumable(chat) {
            Listed::Loading => Some(fl!("chat-resume-loading")),
            Listed::Failed(why) => Some(fl!("chat-resume-failed", error = why)),
            Listed::Rows(found) => {
                let mut any = false;
                for (index, row) in matching(&found, &query).enumerate() {
                    any = true;
                    let open = self.chat_running(&row.session).is_some();
                    let title = row.title.as_deref().map_or_else(
                        || fl!("chat-resume-untitled"),
                        |title| safe_text(title, 120),
                    );
                    let pane = pane_id.clone();
                    let picked = row.clone();
                    rows.push(
                        div()
                            .id(("chat-resume-row", index))
                            .debug_selector(move || format!("chat-resume-row-{index}"))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(corners::SMALL))
                            .cursor_pointer()
                            .hover(|row| row.bg(rgb(theme.active)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(title),
                                    )
                                    .when(open, |line| {
                                        line.child(
                                            div()
                                                .flex_none()
                                                .text_size(small)
                                                .text_color(rgb(theme.primary()))
                                                .child(fl!("chat-resume-open")),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(small)
                                    .text_color(rgb(theme.subtext()))
                                    .child(details(row, now)),
                            )
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.pick_chat_resume(&pane, picked.clone(), window, cx);
                            }))
                            .into_any_element(),
                    );
                }
                match (any, found.is_empty()) {
                    (true, _) => None,
                    (false, true) => Some(fl!("chat-resume-empty")),
                    (false, false) => Some(fl!("chat-resume-no-match")),
                }
            }
        };
        rows.extend(note.map(|note| {
            div()
                .debug_selector(|| "chat-resume-none".into())
                .px(px(8.))
                .py(px(4.))
                .text_color(rgb(theme.muted))
                .child(note)
                .into_any_element()
        }));
        Some(
            div()
                .absolute()
                .bottom(relative(1.))
                .left(px(12.))
                .w(px(WIDTH))
                .child(
                    div()
                        .id("chat-resume-popover")
                        .debug_selector(|| "chat-resume-popover".into())
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .p(px(4.))
                        .rounded(px(corners::CONTROL))
                        .border_1()
                        .border_color(rgb(theme.active))
                        .bg(rgb(theme.surface))
                        .shadow_md()
                        .child(
                            div()
                                .id("chat-resume-rows")
                                .flex()
                                .flex_col()
                                .max_h(px(340.))
                                .overflow_y_scroll()
                                .children(rows),
                        ),
                )
                .into_any_element(),
        )
    }
}
