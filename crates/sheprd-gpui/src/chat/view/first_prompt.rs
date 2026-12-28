//! The conversation's first prompt, on one line over the pinned one: after
//! many turns it says what the chat was for. Clicking it goes there, paging
//! back when needed; hovering shows the whole of it.

use super::{
    automatic,
    layout::{Sender, sender_of},
    *,
};
use crate::{
    chat::session::first_prompt::FirstPrompt, config::corners, notifications::safe_text,
    window::Flash,
};
use sheprd_chat_protocol::{EntryId, EntryKind, assist::typed};
use std::{borrow::Cow, time::Duration};

/// Bytes of the prompt read for its line, built each frame, and for its
/// card, built when it opens. A prompt can hold a whole paste.
const MAX_LINE: usize = 400;
const MAX_WHOLE: usize = 16 * 1024;
/// Characters after which the outline cuts a prompt.
const OUTLINE_LABEL: usize = 80;
const CARD_WIDTH: f32 = 480.;
const CARD_HEIGHT: f32 = 320.;
/// How long the pointer rests on the line before the card covers the chat.
const CARD_DELAY: Duration = Duration::from_millis(150);

/// What was asked: the typed text, the names of files sent without any, or
/// the news of an automatic update.
fn asked<'a>(first: &FirstPrompt<'a>) -> Cow<'a, str> {
    match *first {
        FirstPrompt::Named(turn) if turn.label.chars().count() >= OUTLINE_LABEL => {
            Cow::Owned(format!("{}…", turn.label))
        }
        FirstPrompt::Named(turn) => Cow::Borrowed(&turn.label),
        FirstPrompt::Entry(entry) => {
            let EntryKind::User { text, files, .. } = &entry.kind else {
                return Cow::Borrowed("");
            };
            if let Some(Sender::Sheprd(kind)) = sender_of(&entry.kind) {
                return Cow::Owned(automatic::headline(kind, text));
            }
            let words = typed(text, *files).trim();
            Cow::Borrowed(if words.is_empty() { text.trim() } else { words })
        }
    }
}

/// The start of `text` on one running line.
fn line(text: &str) -> String {
    let start = &text[..text.floor_char_boundary(MAX_LINE)];
    safe_text(
        &start.split_whitespace().collect::<Vec<_>>().join(" "),
        MAX_LINE,
    )
}

/// `text` as the card shows it: on its own lines, up to a bound.
fn whole(text: &str) -> String {
    let start = &text[..text.floor_char_boundary(MAX_WHOLE)];
    let mut shown = start
        .lines()
        .map(|line| safe_text(line, MAX_WHOLE))
        .collect::<Vec<_>>()
        .join("\n");
    if start.len() < text.len() {
        shown.push('…');
    }
    shown
}

/// The first prompt of `pane`, while it is still the entry `id`.
fn first_of<'a>(owner: &'a SheprdWindow, pane: &str, id: EntryId) -> Option<FirstPrompt<'a>> {
    let first = owner.chats.pane(pane)?.session.first_prompt()?;
    (first.id() == id).then_some(first)
}

impl SheprdWindow {
    /// The line over the pinned prompt `pinned`, unless that is the first.
    pub(super) fn render_chat_first_prompt(
        &self,
        chat: &ChatPane,
        pinned: EntryId,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let first = chat
            .session
            .first_prompt()
            .filter(|first| first.id() != pinned)?;
        let text = line(&asked(&first));
        if text.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let id = first.id();
        let pane = chat.target.pane_id.clone();
        let card_pane = pane.clone();
        let owner = cx.entity().downgrade();
        let icon = |path: &'static str, color: u32| {
            svg()
                .path(path)
                .flex_none()
                .size(px(13.))
                .text_color(rgb(color))
        };
        let content = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(5.))
            .text_size(self.chat_small_text())
            .text_font(&self.config.ui)
            .child(icon("icons/flag.svg", theme.primary()))
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("chat-first-prompt")),
            )
            .child(
                div()
                    .debug_selector(|| "chat-first-prompt-text".into())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(theme.foreground))
                    .child(text),
            )
            .child(icon("icons/arrow-up.svg", theme.subtext()));
        Some(
            div()
                .id(SharedString::from(format!("chat-first-prompt-{pane}")))
                .debug_selector(|| "chat-first-prompt".into())
                .role(Role::Button)
                .aria_label(fl!("chat-first-prompt-go"))
                .w_full()
                .bg(rgb(theme.surface))
                .border_b_1()
                .border_color(rgb(theme.active))
                .cursor_pointer()
                .hover(|strip| strip.bg(rgb(theme.active)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    // Not also a click on the pinned prompt it sits in.
                    cx.stop_propagation();
                    this.go_to_chat_turn(&pane, id.0, cx);
                }))
                .hoverable_tooltip(move |_, cx| {
                    cx.new(|_| Card {
                        id,
                        named: true,
                        owner: owner.clone(),
                        pane: card_pane.clone(),
                        text: SharedString::default(),
                    })
                    .into()
                })
                .tooltip_show_delay(CARD_DELAY)
                .child(self.chat_column(content))
                .into_any_element(),
        )
    }
}

/// The whole first prompt, which the pointer can move into.
struct Card {
    id: EntryId,
    owner: WeakEntity<SheprdWindow>,
    pane: String,
    /// Whether `text` is only the outline's first words, or not read yet.
    named: bool,
    /// The prompt as shown, up to [`MAX_WHOLE`]; Copy takes all of it.
    text: SharedString,
}

impl Render for Card {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(owner) = self.owner.upgrade() else {
            return div();
        };
        let owner = owner.read(cx);
        // Read once whole: the entry may come after the card opens.
        if self.named
            && let Some(first) = first_of(owner, &self.pane, self.id)
        {
            self.named = matches!(first, FirstPrompt::Named(_));
            self.text = whole(&asked(&first)).into();
        }
        let theme = owner.theme.clone();
        let size = owner.chat_text_size();
        let button = |id: &'static str, label: String| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .role(Role::Button)
                .aria_label(label.clone())
                .rounded(px(corners::CONTROL))
                .px(px(6.))
                .py(px(4.))
                .cursor_pointer()
                .hover(|button| button.bg(rgb(theme.active)))
                .child(label)
        };
        let viewport = window.viewport_size();
        div()
            .debug_selector(|| "chat-first-prompt-card".into())
            .w(px(CARD_WIDTH).min(viewport.width * 0.9))
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .bg(rgb(theme.surface))
            .text_color(rgb(theme.foreground))
            .text_font(&owner.config.ui)
            .text_size(px(size))
            .border_1()
            .border_color(rgb(theme.active))
            .rounded(px(corners::PANEL))
            .shadow_lg()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("chat-first-prompt-whole")
                    .max_h(px(CARD_HEIGHT).min(viewport.height * 0.6))
                    .overflow_y_scroll()
                    .child(self.text.clone()),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .pt(px(6.))
                    .border_t_1()
                    .border_color(rgb(theme.active))
                    .child(
                        button("chat-first-prompt-jump", fl!("chat-first-prompt-go"))
                            .text_color(rgb(theme.primary()))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                let _ = this.owner.update(cx, |owner, cx| {
                                    owner.go_to_chat_turn(&this.pane, this.id.0, cx);
                                });
                            })),
                    )
                    // Its first words alone are not the prompt to copy.
                    .children((!self.named).then(|| {
                        button("chat-first-prompt-copy", fl!("chat-copy")).on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                let text = this.owner.upgrade().and_then(|owner| {
                                    let first = first_of(owner.read(cx), &this.pane, this.id)?;
                                    Some(asked(&first).into_owned())
                                });
                                let Some(text) = text else { return };
                                crate::window::clipboard::write::write_item(
                                    ClipboardItem::new_string(text),
                                    cx,
                                );
                                let _ = this.owner.update(cx, |owner, cx| {
                                    owner.show_flash(
                                        Flash::success(fl!("chat-first-prompt-copied")),
                                        cx,
                                    );
                                });
                            },
                        ))
                    })),
            )
    }
}

#[cfg(test)]
mod tests;
