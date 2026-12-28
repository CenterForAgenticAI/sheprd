//! Picking a text shortcut that runs something ([`Action`]) instead of
//! prompting the chat's agent.

use super::{Menu, SheprdWindow, Store};
use crate::{
    chat::{StartError, brief::Brief},
    finder::{copied, discard},
    i18n::{Localize, fl},
    text_shortcuts::action::{Action, NewChat},
    window::Flash,
};
use gpui::{AppContext as _, Context, Window};
use sheprd_chat_protocol::{Agent, Command, Settings, Transcript};

/// A chat a shortcut starts, read when it was picked.
struct Start {
    agent: Agent,
    carry: Option<Settings>,
    /// The host in front, which a Herdr 1 pane is on.
    epoch: u64,
    /// The pane it was picked in, whose workspace and folder it starts in.
    pane: String,
}

/// Whether picking a shortcut with `text` in the chat `transcript` shows runs
/// something. A chat that runs no commands, such as one on Windows, sends the
/// text to its agent, as it does for a `::next` suggestion.
pub(in crate::chat) fn runs(text: &str, transcript: &Transcript) -> bool {
    match Action::of(text) {
        Action::Send => false,
        Action::Chat(_) => true,
        Action::Run(_) => transcript.runs_commands,
    }
}

impl SheprdWindow {
    /// Runs what the shortcut with `text` does, leaving the draft alone.
    /// False when its text is for the agent.
    pub(in crate::chat) fn run_shortcut(
        &mut self,
        pane_id: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pane) = self.chats.pane(pane_id) else {
            return false;
        };
        if !runs(text, pane.session.transcript()) {
            return false;
        }
        match Action::of(text) {
            Action::Send => return false,
            Action::Chat(chat) => self.start_shortcut_chat(pane_id, chat, cx),
            Action::Run(line) => self.chat_send(pane_id, Command::RunCommand { line }, cx),
        }
        true
    }

    /// Picks a shortcut that runs something: closes the menu it was picked
    /// in and takes out the slash query that found it.
    pub(super) fn pick_running_shortcut(
        &mut self,
        pane_id: &str,
        id: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.run_shortcut(pane_id, text, cx) {
            return;
        }
        let Some(pane) = self.chats.pane(pane_id) else {
            return;
        };
        let input = pane.composer.clone();
        let replace = input
            .as_ref()
            .is_some_and(|input| pane.replaces_query(input.read(cx).text()));
        if pane.menu == Some(Menu::Shortcuts) {
            self.toggle_chat_shortcuts(pane_id, window, cx);
        }
        if let Some(input) = input {
            if replace {
                input.update(cx, |field, cx| field.clear(cx));
            }
            if let Some(pane) = self.chats.pane_mut(pane_id) {
                pane.palette.slash_draft = None;
                pane.palette.inline_category = None;
                pane.send = pane.send_button(input.read(cx).text());
            }
            window.focus(&input.read(cx).focus.clone(), cx);
        }
        Store::record_use(cx, id);
        self.redraw_terminal(cx);
        cx.notify();
    }

    /// Starts `chat` in a background tab beside `pane_id`, like the chat
    /// there except for what it names.
    fn start_shortcut_chat(&mut self, pane_id: &str, chat: NewChat, cx: &mut Context<Self>) {
        let like = self.like_chat(pane_id);
        let Some(agent) = chat.agent.or(like.as_ref().map(|(agent, _)| *agent)) else {
            self.show_flash(Flash::warning(fl!("chat-shortcuts-run-no-agent")), cx);
            return;
        };
        let start = Start {
            agent,
            carry: Settings::starting(agent, like.as_ref(), chat.model.as_deref()),
            epoch: self.selection_epoch,
            pane: pane_id.to_owned(),
        };
        self.show_flash(
            Flash::hint(fl!("chat-home-starting", agent = agent.display_name())),
            cx,
        );
        let Some(prompt) = chat.prompt else {
            if let Err(error) = self.begin_shortcut_chat(&start, None, cx) {
                self.flash_chat_error(&error, cx);
            }
            return;
        };
        let muted = chat.muted;
        let written = cx.background_spawn(async move {
            Brief::write(&prompt, None).map(|mut brief| {
                brief.no_push = muted;
                brief
            })
        });
        cx.spawn(async move |this, cx| {
            let failed = |error: String, cx: &mut gpui::AsyncApp| {
                let _ = this.update(cx, |this, cx| {
                    this.show_flash(Flash::warning(fl!("chat-start-failed", error = error)), cx);
                });
            };
            let mut brief = match written.await {
                Ok(brief) => brief,
                Err(error) => return failed(error.to_string(), cx),
            };
            let mut begun = this.update(cx, |this, cx| {
                this.begin_shortcut_chat(&start, Some(&brief), cx)
            });
            // A chat on another host first gets a copy of the prompt there.
            if let Ok(Err(StartError::BriefHost(target))) = &begun
                && target.is_remote()
            {
                brief = match cx.background_spawn(copied(brief, target.clone())).await {
                    Ok(brief) => brief,
                    Err(error) => return failed(error.to_string(), cx),
                };
                begun = this.update(cx, |this, cx| {
                    this.begin_shortcut_chat(&start, Some(&brief), cx)
                });
            }
            match begun {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    discard(brief, cx);
                    failed(error.localize(), cx);
                }
                Err(_) => discard(brief, cx),
            }
        })
        .detach();
    }

    fn begin_shortcut_chat(
        &mut self,
        start: &Start,
        brief: Option<&Brief>,
        cx: &mut Context<Self>,
    ) -> Result<(), StartError> {
        let core = start.pane.starts_with("core:") || start.pane.starts_with("core@");
        if !core && self.selection_epoch != start.epoch {
            return Err(StartError::NotConnected);
        }
        let carry = start.carry.as_ref();
        // The shortcut names this chat's agent, not the one the person wants
        // next: a new chat still starts with the one they last picked.
        let preferred = self.chats.last_started;
        self.chats.brief = brief.cloned();
        let started = if core {
            self.start_core_chat_beside(start.agent, &start.pane, carry, cx)
        } else {
            self.start_chat_with_focus(start.agent, Some(&start.pane), carry, false)
        };
        self.chats.brief = None;
        self.chats.last_started = preferred;
        cx.notify();
        started
    }
}
