//! A message Sheprd itself sent to wake the agent: news of a watched pull
//! request, a report from a chat this one started, or the CPU being less
//! busy. It shows as a line between turns, on the timeline or dividing them
//! as the layout reads, and opens to its news and the whole text the agent
//! got.

use super::{
    disclosure::{HeaderText, chevron},
    layout::layout_for,
    *,
};
use crate::{
    chat::updates::{Reply, UpdateLine},
    config::mix,
    notifications::safe_text,
};
use sheprd_chat_protocol::{Automatic, EntryId, Mark, News};

/// Characters shown of an update's one line, or of a row in its list.
const MAX_SHOWN: usize = 320;
/// Replies an opened run lists, the newest kept.
const MAX_REPLIES: usize = 100;
/// The height of a line set beside its mark on the timeline.
const MARK: f32 = 22.;

/// `text`'s news on one line, or what kind of update it is when it tells
/// none this version can read.
pub(super) fn headline(kind: Automatic, text: &str) -> String {
    match Automatic::headline(text) {
        Some(line) => safe_text(&line, MAX_SHOWN),
        None => name(kind),
    }
}

/// How a layout that names who speaks names the update.
pub(super) fn name(kind: Automatic) -> String {
    match kind {
        Automatic::PullRequests => fl!("chat-automatic-pull-requests"),
        Automatic::Workers => fl!("chat-automatic-workers"),
        Automatic::Cpu => fl!("chat-automatic-cpu"),
        Automatic::Memory => fl!("chat-automatic-memory"),
        Automatic::Disk => fl!("chat-automatic-disk"),
        Automatic::Move => fl!("chat-automatic-move"),
    }
}

/// The color of an update's icon.
pub(super) fn update_color(line: &UpdateLine, theme: &Theme) -> u32 {
    let hues = Hues::of(theme);
    match line.digest.mark {
        Mark::Passed => hues.green,
        Mark::Failed => hues.red,
        Mark::Note => hues.blue,
    }
}

impl SheprdWindow {
    /// The update in entry `id` as its `line`, opened to its news when
    /// `open`, with `message`, the whole text, once asked for.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_chat_automatic(
        &self,
        pane_id: &str,
        id: EntryId,
        line: &UpdateLine,
        text: &str,
        open: bool,
        message: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let placed = layout_for(self.config.chat.layout).places_updates();
        let ink = match line.digest.mark {
            Mark::Failed => update_color(line, theme),
            _ => theme.foreground,
        };
        let news = div()
            .min_w_0()
            .truncate()
            .text_color(rgb(ink))
            .child(safe_text(&line.digest.text, MAX_SHOWN));
        let time = line.time().map(|time| {
            div()
                .flex_none()
                .text_size(self.chat_small_text())
                .text_color(rgb(theme.subtext()))
                .child(time)
        });
        let header = div()
            .id(("chat-automatic", id.0))
            .debug_selector(move || format!("chat-automatic-{}", id.0))
            .flex()
            .items_center()
            .min_w_0();
        let header = if placed {
            header
                .h(px(MARK))
                .gap(px(6.))
                .child(news.font_weight(FontWeight::MEDIUM))
                .child(chevron(open, theme))
                .child(div().flex_1())
                .children(time)
        } else {
            let rule = || {
                div().flex_1().min_w(px(16.)).h(px(1.)).bg(rgb(mix(
                    theme.background,
                    theme.foreground,
                    22,
                )))
            };
            header
                .gap(px(8.))
                .text_size(self.chat_small_text())
                .child(rule())
                .child(
                    svg()
                        .flex_none()
                        .path(line.icon())
                        .size(px(12.))
                        .text_color(rgb(update_color(line, theme))),
                )
                .child(news)
                .children(time)
                .child(rule())
        };
        div()
            .min_w_0()
            .child(self.chat_disclosure(header, pane_id, id, open, HeaderText::Label, cx))
            .when(open, |row| {
                row.child(self.render_chat_automatic_details(pane_id, id, line, text, message, cx))
            })
    }

    /// What an open update tells: each reply of a run, or its news.
    fn render_chat_automatic_details(
        &self,
        pane_id: &str,
        id: EntryId,
        line: &UpdateLine,
        text: &str,
        message: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let news = Automatic::news(text);
        let url = news.iter().find_map(|news| news.url.clone());
        let full = message.is_some();
        let toggle_pane = pane_id.to_owned();
        let toggle = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            if let Some(pane) = this.chats.pane_mut(&toggle_pane) {
                pane.toggle_update_full(id);
            }
            cx.notify();
        };
        let whole = div()
            .id(("chat-automatic-full", id.0))
            .debug_selector(move || format!("chat-automatic-full-{}", id.0))
            .flex_none()
            .cursor_pointer()
            .hover(|button| button.text_color(rgb(theme.foreground)))
            .child(if full {
                fl!("chat-automatic-hide")
            } else {
                fl!("chat-automatic-show")
            });
        let whole =
            crate::accessibility::expandable(whole, full, cx.entity().downgrade(), toggle.clone())
                .role(Role::Button)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    toggle(this, window, cx);
                }));
        let foot = div()
            .pt(px(4.))
            .flex()
            .items_center()
            .gap(px(12.))
            .text_size(self.chat_small_text())
            .text_color(rgb(theme.subtext()))
            .children(
                url.map(|url| self.chat_automatic_open(("chat-automatic-open", id.0), url, cx)),
            )
            .child(whole)
            .child(div().flex_1())
            .child(div().min_w_0().truncate().child(fl!("chat-automatic-by")));
        div()
            .debug_selector(move || format!("chat-automatic-details-{}", id.0))
            .mt(px(4.))
            .mb(px(6.))
            .px(px(10.))
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .min_w_0()
            .rounded(px(corners::CONTROL))
            .bg(rgb(mix(theme.background, theme.foreground, 6)))
            .map(|card| {
                if line.replies.is_empty() {
                    card.children(news.into_iter().map(list))
                } else {
                    let replies = line.replies.iter().rev().take(MAX_REPLIES).rev();
                    card.children(replies.map(|reply| said(reply, theme)))
                }
            })
            .children(message)
            .child(foot)
    }

    /// The button that opens the pull request an update is about.
    pub(super) fn chat_automatic_open(
        &self,
        (name, id): (&'static str, u64),
        url: String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let label = fl!("chat-automatic-open");
        div()
            .id((name, id))
            .debug_selector(move || format!("{name}-{id}"))
            .role(Role::Button)
            .aria_label(label.clone())
            .flex_none()
            .px(px(8.))
            .py(px(2.))
            .rounded(px(corners::CONTROL))
            .bg(rgb(theme.active))
            .text_color(rgb(theme.text_on(theme.active)))
            .cursor_pointer()
            .hover(|button| button.opacity(0.8))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                cx.open_url(&url);
            }))
            .child(label)
    }
}

/// One pull request or worker: its name, then a line for each thing new.
fn list(news: News) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .child(safe_text(&news.subject, MAX_SHOWN))
        .children(
            news.items
                .iter()
                .map(|item| div().child(safe_text(item, MAX_SHOWN))),
        )
}

/// One turn of a run: when it ended, and what the agent said.
fn said(reply: &Reply, theme: &Theme) -> Div {
    div()
        .flex()
        .gap(px(10.))
        .min_w_0()
        .children(
            reply
                .ended_ms
                .and_then(crate::chat::text::clock)
                .map(|time| {
                    div()
                        .flex_none()
                        .text_color(rgb(theme.subtext()))
                        .child(time)
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(safe_text(&reply.text, MAX_SHOWN)),
        )
}
