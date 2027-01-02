//! Prompts waiting for the agent, a row each above the composer. A row opens
//! in place to all of its message, which for an update Sheprd sent is what
//! is new first, then the whole text the agent gets.

mod edit;

use crate::chat::chats::ChatPane;
use crate::chat::view::{Hues, automatic, disclosure::chevron, layout::Sender, once};
use crate::i18n::fl;
use crate::{SheprdWindow, config::corners, notifications::safe_text};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Automatic, Command, CommandId, News, Queued};

/// Queued prompts in view at once; the list scrolls past them.
const QUEUE_ROWS: f32 = 3.5;
/// Characters of a queued prompt shown on its row.
const QUEUED: usize = 160;
/// The most an opened message takes before it scrolls.
const OPEN_HEIGHT: f32 = 240.;
/// The least of it a short pane shows; the whole area scrolls from there.
const OPEN_LEAST: f32 = 60.;
/// The most of the pane the queue takes.
const SHARE: f32 = 0.5;
/// What the opened message's box adds to its text and its foot: padding,
/// border, margin, the gap between them, and the foot's own padding.
const OPEN_FRAME: f32 = 40.;
/// Lines, and characters of each, shown of an opened message.
const OPEN_LINES: usize = 500;
const OPEN_LINE: usize = 2000;

/// The queued prompt the person opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct QueueOpen {
    id: CommandId,
    /// An update shows its whole text, not only what is new.
    full: bool,
}

#[derive(Default)]
pub(crate) struct QueueView {
    open: Option<QueueOpen>,
    edit: Option<edit::Edit>,
}

impl SheprdWindow {
    pub(super) fn render_chat_queue(
        &self,
        chat: &ChatPane,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let theme = &self.theme;
        let transcript = chat.session.transcript();
        let queued = &transcript.queued;
        if queued.is_empty() && chat.queue.edit.is_none() {
            return None;
        }
        let steer = transcript.turn.is_some()
            && transcript
                .session
                .as_ref()
                .is_some_and(|session| session.can_steer);
        let rows: Vec<Stateful<Div>> = queued
            .iter()
            .enumerate()
            .map(|(index, queued)| self.chat_queue_row(chat, index, queued, steer, cx))
            .collect();
        let row = self.chat_text_size() * 1.5 + 10.;
        // The opened message gives way, so its foot shows without scrolling.
        let list = row * (queued.len() as f32).min(QUEUE_ROWS);
        let room = f32::from(height) * SHARE - list - row - OPEN_FRAME;
        let body = px(room.clamp(OPEN_LEAST, OPEN_HEIGHT));
        let opened = chat.queue.open.and_then(|open| {
            let index = queued.iter().position(|queued| queued.id == open.id)?;
            Some(self.chat_queue_open(chat, index, queued.get(index)?, open, body, cx))
        });
        let content = div()
            .flex()
            .flex_col()
            .text_color(rgb(theme.foreground))
            .child(
                div()
                    .id("chat-queue")
                    .debug_selector(|| "chat-queue".into())
                    .flex()
                    .flex_col()
                    .max_h(px(row * QUEUE_ROWS))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .children(opened)
            .children(self.queue_editor(chat, cx));
        // The rows scroll independently. Let the entire column, including
        // the editor's actions, scroll in the space left by the composer.
        Some(
            div()
                .id("chat-queue-viewport")
                .debug_selector(|| "chat-queue-viewport".into())
                .flex()
                .flex_col()
                .min_h_0()
                .max_h(relative(SHARE))
                .overflow_y_scroll()
                .when_some(chat.queue.edit.as_ref(), |area, edit| {
                    area.track_scroll(&edit.viewport)
                })
                .child(self.chat_column(content).flex_none()),
        )
    }

    fn chat_queue_row(
        &self,
        chat: &ChatPane,
        index: usize,
        queued: &Queued,
        steer: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let pane_id = chat.target.pane_id.clone();
        let id = queued.id;
        let editing = chat.queue.edit.as_ref().is_some_and(|edit| edit.id == id);
        let expanded = chat.queue.open.is_some_and(|open| open.id == id);
        // A steered prompt is already with the agent, waiting for its next
        // step, so it cannot be withdrawn or sent again. One held by a stop
        // waits until sent now.
        let label = if editing {
            fl!("chat-queue-editing")
        } else if queued.steered {
            fl!("chat-steering")
        } else if queued.held {
            fl!("chat-held")
        } else {
            fl!("chat-queued")
        };
        let kind = update_of(queued);
        let line = match kind {
            Some(kind) => automatic::headline(kind, &queued.text),
            None => safe_text(&queued.text, QUEUED),
        };
        let send_pane = pane_id.clone();
        let send_now = (!queued.steered && !editing).then(|| {
            let action = if steer { "chat-steer" } else { "chat-send-now" };
            div()
                .id((action, index))
                .debug_selector(move || format!("{action}-{index}"))
                .role(Role::Button)
                .flex_none()
                .rounded(px(corners::SMALL))
                .cursor_pointer()
                .text_color(rgb(theme.primary()))
                .hover(|button| button.bg(rgb(theme.active)))
                .when(steer, |button| {
                    let (foreground, surface) = (theme.foreground, theme.surface);
                    let hint = SharedString::from(fl!("chat-steer-hint"));
                    button
                        .aria_label(hint.clone())
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            svg()
                                .path("icons/steer.svg")
                                .size(px(15.))
                                .text_color(rgb(theme.primary())),
                        )
                        .tooltip(move |_, cx| {
                            cx.new(|_| crate::menu::SettingsHint {
                                text: hint.clone(),
                                foreground,
                                surface,
                            })
                            .into()
                        })
                })
                .when(!steer, |button| {
                    button.px(px(6.)).child(fl!("chat-send-now"))
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.chat_send(&send_pane, Command::SendNow { id }, cx);
                }))
        });
        let withdraw_pane = pane_id.clone();
        let withdraw = (!queued.steered && !editing).then(|| {
            div()
                .id(("chat-unqueue", index))
                .debug_selector(move || format!("chat-unqueue-{index}"))
                .flex_none()
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(corners::SMALL))
                .cursor_pointer()
                .hover(|button| button.bg(rgb(theme.active)))
                .child(
                    svg()
                        .path("icons/close.svg")
                        .size(px(10.))
                        .text_color(rgb(theme.foreground)),
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.chat_send(&withdraw_pane, Command::Unqueue { id }, cx);
                }))
        });
        let edit = self.queue_edit_button(chat, index, queued, cx);
        let toggle = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            if let Some(pane) = this.chats.pane_mut(&pane_id) {
                let open = pane.queue.open.is_some_and(|open| open.id == id);
                pane.queue.open = (!open).then_some(QueueOpen { id, full: false });
            }
            cx.notify();
        };
        let row = div()
            .id(("chat-queued", index))
            .debug_selector(move || format!("chat-queued-{index}"))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .mx(px(12.))
            .mb(px(4.))
            .px(px(8.))
            .py(px(2.))
            .rounded(px(corners::SMALL))
            .bg(rgb(theme.surface))
            .role(Role::Button)
            .cursor_pointer()
            .hover(|row| row.bg(rgb(theme.active)))
            .child(div().flex_none().text_color(rgb(theme.muted)).child(label))
            .children(queued.guest.as_ref().map(|guest| {
                div()
                    .flex_none()
                    .text_color(rgb(hues.purple))
                    .child(safe_text(&guest.label(), 100))
            }))
            .children(queued.once.as_ref().and_then(once::waits_for).map(|who| {
                div()
                    .debug_selector(move || format!("chat-queued-once-{index}"))
                    .flex_none()
                    .text_color(rgb(theme.subtext()))
                    .child(who)
            }))
            .children(kind.map(|kind| {
                let sender = Sender::Sheprd(kind);
                svg()
                    .flex_none()
                    .path(sender.icon())
                    .size(px(12.))
                    .text_color(rgb(sender.color(theme)))
            }))
            .child(div().flex_1().min_w_0().truncate().child(line))
            .when(chat.queue.edit.is_none(), |row| {
                row.child(chevron(expanded, theme))
            })
            .children(edit)
            .children(send_now)
            .children(withdraw);
        if chat.queue.edit.is_some() {
            return row.cursor_default();
        }
        let view = cx.entity().downgrade();
        crate::accessibility::expandable(row, expanded, view, toggle.clone()).on_click(cx.listener(
            move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                toggle(this, window, cx);
            },
        ))
    }

    /// The opened message under the list: it scrolls, and its foot stays.
    fn chat_queue_open(
        &self,
        chat: &ChatPane,
        index: usize,
        queued: &Queued,
        open: QueueOpen,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let kind = update_of(queued);
        // An update this version reads no news from shows its whole text.
        let news = match kind {
            Some(_) if !open.full => Automatic::news(&queued.text),
            _ => Vec::new(),
        };
        // Only a bounded part is drawn; the rest is copied.
        let cut = news.is_empty() && is_cut(&queued.text);
        let copy = cut.then(|| {
            self.chat_copy_button(
                ("chat-queue-copy", index),
                format!("chat-queue-copy-{index}"),
                queued.text.clone(),
                fl!("chat-copy-message-done"),
                cx,
            )
            .role(Role::Button)
            .flex_none()
            .px(px(8.))
            .py(px(2.))
            .rounded(px(corners::CONTROL))
            .bg(rgb(theme.active))
            .text_color(rgb(theme.text_on(theme.active)))
            .child(fl!("chat-copy"))
        });
        let body = if news.is_empty() {
            whole(&queued.text).into_any_element()
        } else {
            let dot = kind.map_or(theme.muted, |kind| Sender::Sheprd(kind).color(theme));
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(news.into_iter().map(|news| listed(news, dot)))
                .into_any_element()
        };
        let url = kind.and_then(|_| {
            Automatic::news(&queued.text)
                .into_iter()
                .find_map(|news| news.url)
        });
        let pane_id = chat.target.pane_id.clone();
        let toggle = kind.map(|_| {
            let label = if open.full {
                fl!("chat-automatic-hide")
            } else {
                fl!("chat-automatic-show")
            };
            div()
                .id(("chat-queue-full", index))
                .debug_selector(move || format!("chat-queue-full-{index}"))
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
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(pane) = this.chats.pane_mut(&pane_id) {
                        pane.queue.open = Some(QueueOpen {
                            full: !open.full,
                            ..open
                        });
                    }
                    cx.notify();
                }))
        });
        let note = if queued.steered {
            fl!("chat-queue-steering-note")
        } else if queued.held {
            fl!("chat-queue-held-note")
        } else {
            fl!("chat-queue-waiting-note")
        };
        let note = match kind {
            Some(_) => format!("{} \u{b7} {note}", fl!("chat-automatic-by")),
            None => note,
        };
        div()
            .debug_selector(|| "chat-queue-open".into())
            .flex()
            .flex_col()
            .gap(px(8.))
            .mx(px(12.))
            .mb(px(6.))
            .p(px(10.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .child(
                div()
                    .id("chat-queue-body")
                    .max_h(height)
                    .overflow_y_scroll()
                    .child(body),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .text_size(self.chat_small_text())
                    .children(url.map(|url| {
                        self.chat_automatic_open(("chat-queue-pull", index as u64), url, cx)
                    }))
                    .children(toggle)
                    .children(copy)
                    .child(div().flex_1())
                    .child(div().text_color(rgb(theme.subtext())).child(note)),
            )
    }
}

/// What a queued prompt Sheprd wrote is about; a guest's is never one.
fn update_of(queued: &Queued) -> Option<Automatic> {
    queued
        .guest
        .is_none()
        .then(|| Automatic::of(&queued.text))
        .flatten()
}

/// Whether [`whole`] leaves any of `text` out.
fn is_cut(text: &str) -> bool {
    text.lines().count() > OPEN_LINES || text.lines().any(|line| line.chars().count() > OPEN_LINE)
}

/// The whole text, a line each.
fn whole(text: &str) -> Div {
    div().flex().flex_col().min_w_0().children(
        text.lines()
            .take(OPEN_LINES)
            .map(|line| div().min_h(px(8.)).child(safe_text(line, OPEN_LINE))),
    )
}

/// One pull request or worker: its name, then a marked line for each thing
/// new.
fn listed(news: News, dot: u32) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .min_w_0()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(safe_text(&news.subject, OPEN_LINE)),
        )
        .children(news.items.into_iter().map(|item| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_none().size(px(6.)).rounded_full().bg(rgb(dot)))
                .child(div().flex_1().min_w_0().child(safe_text(&item, OPEN_LINE)))
        }))
}
