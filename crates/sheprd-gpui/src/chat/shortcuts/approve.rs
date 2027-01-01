//! Asking before a text shortcut runs something this computer has not
//! approved ([`Approved`]), such as one another host changed.

use crate::SheprdWindow;
use crate::window::update_here::UpdateHere as _;
use crate::{
    i18n::fl, notifications::safe_text, text_shortcuts::approved::Approved, window::Flash,
};
use gpui::{Context, PromptButton, PromptLevel, Window};

/// The most characters and lines the question shows. It cannot scroll, and
/// must show all of what would run; Settings shows a longer one.
pub(in crate::chat) const MAX_ASKED: usize = 600;
const MAX_LINES: usize = 12;

pub(in crate::chat) fn fits_prompt(text: &str) -> bool {
    text.chars().count() <= MAX_ASKED && text.lines().count() <= MAX_LINES
}

impl SheprdWindow {
    /// Whether the shortcut `id`, named `label`, has to be allowed before it
    /// runs `text`. The question then shows the text whole, and `run` picks
    /// the shortcut again once the person allows it, if `pane_id` is still
    /// the chat they were asked in: another host may use the same id.
    pub(in crate::chat) fn asks_before_running(
        &mut self,
        pane_id: &str,
        (id, label, text): (&str, &str, &str),
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        if Approved::allows(cx, id, text) {
            return false;
        }
        if !fits_prompt(text) {
            self.show_flash(Flash::warning(fl!("chat-shortcuts-approve-long")), cx);
            return true;
        }
        let question = fl!("chat-shortcuts-approve", shortcut = safe_text(label, 60));
        let detail = fl!("chat-shortcuts-approve-detail", command = text);
        let asked_in = self.chats.pane(pane_id).map(|chat| chat.target.clone());
        let (pane_id, id, text) = (pane_id.to_owned(), id.to_owned(), text.to_owned());
        // Asked once this click is over: from the inbox, the chat is only then
        // in front, and would take the keyboard from the question.
        cx.spawn_in(window, async move |this, cx| {
            let answer = this.update_here(cx, |_, window, cx| {
                (!window.has_active_prompt()).then(|| {
                    window.prompt(
                        PromptLevel::Warning,
                        &question,
                        Some(&detail),
                        &[
                            PromptButton::cancel(fl!("chat-shortcuts-approve-cancel")),
                            PromptButton::new(fl!("chat-shortcuts-approve-run")),
                        ],
                        cx,
                    )
                })
            });
            let Ok(Some(answer)) = answer else {
                return;
            };
            if answer.await != Ok(1) {
                return;
            }
            let _ = this.update_here(cx, |this, window, cx| {
                Approved::approve(cx, &id, &text);
                let shown = this.chats.pane(&pane_id).map(|chat| &chat.target);
                if shown.is_none() || shown != asked_in.as_ref() {
                    this.show_flash(Flash::warning(fl!("chat-shortcuts-approve-moved")), cx);
                    return;
                }
                run(this, window, cx);
            });
        })
        .detach();
        true
    }
}
