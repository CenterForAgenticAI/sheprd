//! Sending chat commands and submitting the composer draft.

use crate::chat::chats;
use crate::{
    SheprdWindow,
    i18n::{Localize, fl},
    multiline_input::MultilineInput,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Attachment, Command, MAX_PROMPT_SIZE};

impl SheprdWindow {
    /// Sends `command` to the chat over `pane_id`; a failure shows in the view.
    pub(crate) fn chat_send(&mut self, pane_id: &str, command: Command, cx: &mut Context<Self>) {
        self.remember_chat_mode(pane_id, &command, cx);
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        pane.error = pane.send(command).err().map(|error| error.localize());
        cx.notify();
    }

    /// Sends `command` to `pane_id` only if its attached chat still matches
    /// `target`, returning the command id so callers such as `chat switch`
    /// can wait for the matching `Ack`.
    pub(crate) fn chat_send_tracked(
        &mut self,
        pane_id: &str,
        target: &crate::chat::Target,
        command: Command,
        cx: &mut Context<Self>,
    ) -> crate::chat::Result<sheprd_chat_protocol::CommandId> {
        if self.chats.is_foreground_target(target) {
            self.remember_chat_mode(pane_id, &command, cx);
        }
        let Some(pane) = self
            .chats
            .at_mut(target)
            .filter(|pane| pane.target.pane_id == pane_id)
        else {
            return Err(crate::chat::Error::NotAttached);
        };
        let result = pane.send(command);
        pane.error = result.as_ref().err().map(|error| error.localize());
        cx.notify();
        result
    }

    /// Sends `command` to `pane_id` only if its attached chat still matches
    /// `target`, returning the submission result so callers such as the Command
    /// Deck do not mark failed sends as answered.
    pub(crate) fn chat_send_checked(
        &mut self,
        pane_id: &str,
        target: &crate::chat::Target,
        command: Command,
        cx: &mut Context<Self>,
    ) -> crate::chat::Result<()> {
        self.chat_send_tracked(pane_id, target, command, cx)
            .map(|_| ())
    }

    /// Typed commands belong to the window. Programmatic sends (e.g. forms)
    /// still go directly to the agent.
    pub(in crate::chat) fn submit_chat_draft(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.chats.pane(pane_id)
            && !crate::chat::view::sign_in::wants_code(pane)
            && let Some(input) = &pane.composer
            && input.read(cx).text().trim().strip_prefix('/')
                == Some(crate::chat::next_steps::COMMAND)
        {
            self.open_chat_suggestions(pane_id, window, cx);
            return;
        }
        self.send_chat_composer(pane_id, cx);
    }

    /// Sends what the composer holds.
    pub(in crate::chat) fn send_chat_composer(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(input) = self
            .chats
            .pane(pane_id)
            .and_then(|pane| pane.composer.clone())
        else {
            return;
        };
        self.submit_chat_prompt(pane_id, &input, cx);
        cx.notify();
    }

    pub(in crate::chat) fn submit_chat_prompt(
        &mut self,
        pane_id: &str,
        input: &Entity<MultilineInput>,
        cx: &mut Context<Self>,
    ) {
        // A code or key the sign-in asked for goes to the sign-in, never to
        // the agent or the prompt history.
        if self.submit_chat_sign_in_code(pane_id, input, cx) {
            return;
        }
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        let text = input.read(cx).text().to_owned();
        if text.trim().is_empty() && pane.attachments.is_empty() && pane.uploading == 0 {
            return;
        }
        // Files still copying to an SSH host belong to this prompt; sending
        // now would leave them for the next one.
        if pane.uploading > 0 {
            pane.error = Some(fl!("chat-files-copying"));
            return;
        }
        if text.len() > MAX_PROMPT_SIZE {
            pane.error = Some(fl!("chat-prompt-too-long"));
            return;
        }
        if self.route_home_prompt(pane_id, &text, cx) {
            return;
        }
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        if !text.trim().is_empty() {
            pane.history.push(&text, pane.session.transcript());
        }
        let attachments = pane
            .attachments
            .iter()
            .map(|path| Attachment {
                path: path.to_string_lossy().into_owned(),
            })
            .collect();
        let origin = Some(pane.target.origin(cx));
        let home = pane.shows_home();
        match pane.send(Command::Prompt {
            attachments,
            origin,
            text,
        }) {
            Ok(_) => {
                if home {
                    pane.home_sent = Some(crate::motion::now());
                    if matches!(
                        pane.menu,
                        Some(
                            chats::Menu::HomeModes
                                | chats::Menu::HomeHosts
                                | chats::Menu::HomeFolders
                        )
                    ) {
                        pane.menu = None;
                    }
                }
                pane.next.submitted(input.read(cx).text());
                pane.error = None;
                pane.autopilot.person_sent();
                crate::chat::autopilot::forget(&pane.chat_target);
                let files = std::mem::take(&mut pane.attachments);
                if matches!(
                    pane.menu,
                    Some(chats::Menu::Shortcuts | chats::Menu::Drafts)
                ) {
                    let now = crate::motion::now();
                    pane.menu = None;
                    pane.menu_search = None;
                    pane.shortcuts.set(false, now, false);
                    pane.drafts_menu.set(false, now, 0);
                }
                let used = std::mem::take(&mut pane.pending_shortcut_uses);
                let empty_field = input
                    .read(cx)
                    .single_line_height()
                    .max(self.chat_text_size() * 1.6);
                let Some(pane) = self.chats.pane_mut(pane_id) else {
                    return;
                };
                // A sent message folds the long-form editor back to the empty
                // one-line composer height.
                pane.long_form.adjust_collapsed_height(empty_field);
                pane.long_form.close();
                input.update(cx, |input, cx| {
                    input.clear_with_files(files, cx);
                    input.set_fill(false, cx);
                });
                if !used.is_empty() {
                    crate::text_shortcuts::Store::record_uses(cx, &used);
                }
            }
            Err(error) => pane.error = Some(error.localize()),
        }
    }
}
