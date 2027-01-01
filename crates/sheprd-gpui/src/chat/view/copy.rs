//! Copy buttons: by an agent message, and in a rich block. Both copy only
//! text and confirm in a flash.

use super::layout::layout_for;
use crate::chat::resume::Resume;
use crate::{SheprdWindow, config::corners, i18n::fl, window::Flash};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::EntryId;

/// Where a message's copy button may sit, by what the message shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CopyPlacement {
    /// Plain prose: the layout may float the button over the message.
    Floating,
    /// Code, a table, a picture, or a control, which a floating button
    /// would cover: the layout keeps the button below the message.
    Footer,
}

/// A rich block's copy button: its name for tests, and the messages of its
/// label and of what its flash says.
#[derive(Clone, Copy)]
pub(super) struct RichCopy {
    name: &'static str,
    label: &'static str,
    copied: &'static str,
}

// keep-sorted start
pub(super) const ANSWERS: RichCopy = RichCopy {
    name: "chat-copy-answers",
    label: "chat-copy-answers-label",
    copied: "chat-copy-answers-done",
};
pub(super) const CODE: RichCopy = RichCopy {
    name: "chat-copy-code",
    label: "chat-copy-code-label",
    copied: "chat-copy-code-done",
};
pub(super) const DIFF: RichCopy = RichCopy {
    name: "chat-copy-diff",
    label: "chat-copy-diff-label",
    copied: "chat-copy-diff-done",
};
pub(super) const LATEX: RichCopy = RichCopy {
    name: "chat-copy-latex",
    label: "chat-copy-latex-label",
    copied: "chat-copy-latex-done",
};
pub(super) const ORIGINAL: RichCopy = RichCopy {
    name: "chat-copy-original",
    label: "chat-copy-original-label",
    copied: "chat-copy-original-done",
};
// keep-sorted end

impl SheprdWindow {
    /// A copy button by a message, positioned by the selected layout.
    pub(super) fn render_chat_copy(
        &self,
        id: u64,
        text: &str,
        placement: CopyPlacement,
        fork: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let compact = placement == CopyPlacement::Floating;
        let button = self
            .chat_copy_button(
                ("chat-copy", id),
                format!("chat-copy-{id}"),
                std::sync::Arc::<str>::from(text),
                fl!("chat-copy-message-done"),
                cx,
            )
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(4.))
            .rounded(px(corners::SMALL))
            .text_color(rgb(theme.muted))
            .child(
                svg()
                    .path("icons/copy.svg")
                    .size(px(11.))
                    .text_color(rgb(theme.muted)),
            )
            .role(Role::Button)
            .aria_label(fl!("chat-copy"))
            .when(!compact, |b| b.child(fl!("chat-copy")));
        let edit = fork.and_then(|pane| self.edit_prompt_button(pane, EntryId(id), compact, cx));
        let actions = div()
            .id(("chat-message-actions", id))
            .flex()
            .items_center()
            .opacity(0.)
            .group_hover("chat-agent-message", |row| row.opacity(1.))
            .children(edit)
            .child(button)
            .when_some(fork, |row, pane| {
                let pane = pane.to_owned();
                let label = fl!("chat-fork-prompt");
                row.child(
                    div()
                        .id(("chat-fork", id))
                        .debug_selector(move || format!("chat-fork-{id}"))
                        .role(Role::Button)
                        .aria_label(label.clone())
                        .tooltip(self.chat_hint(label))
                        .cursor_pointer()
                        .px(px(4.))
                        .rounded(px(corners::SMALL))
                        .hover(|button| button.bg(rgb(theme.active)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            view.fork_prompt_or_flash(pane.clone(), EntryId(id), cx);
                        }))
                        .child(
                            svg()
                                .path("icons/git-branch.svg")
                                .size(px(12.))
                                .text_color(rgb(theme.muted)),
                        ),
                )
            });
        layout_for(self.config.chat.layout)
            .copy(actions, placement, &self.chat_look())
            .when(placement == CopyPlacement::Footer, |copy| {
                copy.debug_selector(move || format!("chat-copy-footer-{id}"))
            })
    }

    fn edit_prompt_button(
        &self,
        pane: &str,
        id: EntryId,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let chat = self.chats.pane(pane)?;
        let transcript = chat.session.transcript();
        let entry = transcript.entry(id)?;
        entry.kind.editable_prompt()?;
        if transcript.brief(id).is_some()
            || transcript.read_only
            || !chat.target.is_local()
            || !chat.session.live()
            || !self.can_resume_chat()
        {
            return None;
        }
        let thread = transcript.thread.as_ref()?.id;
        let pane = pane.to_owned();
        let theme = &self.theme;
        Some(
            div()
                .id(("chat-edit-prompt", id.0))
                .debug_selector(move || format!("chat-edit-prompt-{}", id.0))
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(4.))
                .rounded(px(corners::SMALL))
                .text_size(px((self.chat_text_size() - 2.).max(10.)))
                .text_color(rgb(theme.muted))
                .cursor_pointer()
                .hover(|button| button.bg(rgb(theme.active)))
                .role(Role::Button)
                .aria_label(fl!("chat-edit-prompt"))
                .child(
                    svg()
                        .path("icons/pencil.svg")
                        .size(px(11.))
                        .text_color(rgb(theme.muted)),
                )
                .when(!compact, |b| b.child(fl!("chat-edit-prompt")))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    let target = this.chats.pane(&pane).and_then(|chat| {
                        let t = chat.session.transcript();
                        let source = t.thread.as_ref()?;
                        if source.id != thread
                            || !chat.target.is_local()
                            || !chat.session.live()
                            || t.read_only
                            || !this.can_resume_chat()
                        {
                            return None;
                        }
                        let saved = t.session.as_ref()?.saved_entry(id);
                        Some((
                            source.agent_at(saved)?,
                            Resume::prompt(thread, saved, this.pane_folder(&pane)?),
                        ))
                    });
                    let Some((agent, edit)) = target else {
                        this.show_flash(Flash::warning(fl!("chat-edit-unavailable")), cx);
                        return;
                    };
                    match this.start_resumed_chat(agent, Some(&pane), edit, true, cx) {
                        Ok(()) => this.show_flash(Flash::success(fl!("chat-edit-opening")), cx),
                        Err(error) => this.flash_chat_error(&error, cx),
                    }
                })),
        )
    }

    /// A rich block's copy button, which stays visible.
    pub(super) fn rich_copy(
        &self,
        copy: RichCopy,
        source: impl AsRef<str> + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let copied = crate::i18n::message(copy.copied, &[]);
        self.rich_button(copy.name, crate::i18n::message(copy.label, &[]))
            .on_click(copy_on_click(source, copied, cx))
    }

    /// A button in a rich block's header, such as a code block's Copy or
    /// Wrap; the caller says what a click does.
    pub(super) fn rich_button(&self, name: &'static str, label: String) -> Stateful<Div> {
        let look = self.chat_look();
        let backdrop = layout_for(self.config.chat.layout).backdrop(&look);
        crate::chat::code_block::button(
            &self.theme,
            (self.chat_text_size() - 2.).max(10.),
            backdrop,
            name,
            label,
        )
    }

    /// What every copy button shares: it copies `text`, says `copied` in a
    /// flash, and keeps its press from starting a text selection.
    pub(super) fn chat_copy_button(
        &self,
        id: impl Into<ElementId>,
        selector: String,
        text: impl AsRef<str> + 'static,
        copied: String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        div()
            .id(id)
            .debug_selector(move || selector)
            .cursor_pointer()
            .text_size(px((self.chat_text_size() - 2.).max(10.)))
            .hover(|button| button.bg(rgb(theme.active)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(copy_on_click(text, copied, cx))
    }
}

/// Copies `text` and says `copied` in a flash.
fn copy_on_click(
    text: impl AsRef<str> + 'static,
    copied: String,
    cx: &mut Context<SheprdWindow>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |this, _: &ClickEvent, _, cx| {
        cx.stop_propagation();
        crate::window::clipboard::write::write_item(
            ClipboardItem::new_string(text.as_ref().to_owned()),
            cx,
        );
        this.show_flash(Flash::success(copied.clone()), cx);
    })
}

#[cfg(test)]
mod tests;
