//! Results an agent's page or component in a message hands back, such as
//! the variant the person picked. Each goes in the chat's message box, below
//! anything already typed there, for the person to send: the page or
//! component is the agent's, and its script may act without anyone
//! clicking, so nothing it hands back reaches the agent by itself.

use super::ChatInput;
use crate::{SheprdWindow, i18n::fl, window::Flash};
use gpui::{Context, Window};

impl SheprdWindow {
    /// Adds `result` to the message box of the chat in `pane_id` and puts
    /// the keyboard there.
    pub(crate) fn add_chat_result(
        &mut self,
        pane_id: &str,
        result: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let composer = self
            .chats
            .pane(pane_id)
            .filter(|pane| pane.input() == ChatInput::Composer)
            .and_then(|pane| pane.composer.clone());
        let Some(composer) = composer else {
            self.show_flash(Flash::warning(fl!("chat-result-no-composer")), cx);
            return;
        };
        let existing = composer.read(cx).text().to_owned();
        let text = if existing.trim().is_empty() {
            result
        } else {
            format!("{existing}\n\n{result}")
        };
        composer.update(cx, |input, cx| input.set_text_at(&text, text.len(), cx));
        let focus = composer.read(cx).focus.clone();
        window.focus(&focus, cx);
        self.show_flash(Flash::success(fl!("chat-result-added")), cx);
        cx.notify();
    }
}
