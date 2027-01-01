//! Picking a text shortcut that runs something ([`Action`]) instead of
//! prompting the chat's agent.

use super::{Menu, SheprdWindow, Store};
use crate::{
    chat::{StartError, brief::Brief, view::one_line},
    finder::{copied, discard},
    i18n::{Localize, fl},
    text_shortcuts::action::{Action, NewChat, OncePrompt},
    window::Flash,
};
use gpui::{AppContext as _, Context, Window};
use sheprd_chat_protocol::{Agent, Command, EntryId, Settings, Transcript};

/// A chat a shortcut starts, read when it was picked.
struct Start {
    agent: Agent,
    carry: Option<Settings>,
    /// The host in front, which a Herdr 1 pane is on.
    epoch: u64,
    /// The pane it was picked in, whose workspace and folder it starts in.
    pane: String,
    /// The shortcut, whose use counts once the chat started.
    shortcut: String,
    /// The reply whose suggestion it was picked from, offered again when the
    /// chat could not start.
    offered: Option<EntryId>,
}

/// What came of picking a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat) enum Ran {
    /// Its text is for the agent, and nothing ran.
    Sends,
    /// It ran, or its chat is starting.
    Started,
    /// It could not run, which the person was told.
    Failed,
}

/// The longest start of a `sheprd chat` line shown whole: its prompt may
/// be pages long.
const MAX_SHOWN: usize = 120;

/// The command picking a shortcut with `text` runs in that chat, as the
/// person reads it before picking; none when its text goes to the agent.
pub(in crate::chat) fn command(text: &str, transcript: &Transcript) -> Option<String> {
    match Action::of(text) {
        Action::Run(line) if transcript.runs_commands => Some(line),
        Action::Send | Action::Run(_) | Action::Refused => None,
        action @ (Action::Chat(_) | Action::Once(_)) => {
            let line = one_line(action.text()?.trim_start_matches("$ "));
            Some(match line.char_indices().nth(MAX_SHOWN) {
                Some((end, _)) => format!("{}…", &line[..end]),
                None => line,
            })
        }
    }
}

/// Whether picking a shortcut with `text` in the chat `transcript` shows runs
/// something. A chat that runs no commands, such as one on Windows, sends the
/// text to its agent, as it does for a `::next` suggestion.
pub(in crate::chat) fn runs(text: &str, transcript: &Transcript) -> bool {
    match Action::of(text) {
        Action::Send => false,
        Action::Chat(_) | Action::Once(_) | Action::Refused => true,
        Action::Run(_) => transcript.runs_commands,
    }
}

impl SheprdWindow {
    /// Runs what the shortcut `id` with `text` does, leaving the draft
    /// alone, and counts its use once it ran. `offered` is the reply whose
    /// suggestion it was picked from, if any.
    pub(in crate::chat) fn run_shortcut(
        &mut self,
        pane_id: &str,
        id: &str,
        text: &str,
        offered: Option<EntryId>,
        cx: &mut Context<Self>,
    ) -> Ran {
        let Some(pane) = self.chats.pane(pane_id) else {
            return Ran::Sends;
        };
        if !runs(text, pane.session.transcript()) {
            return Ran::Sends;
        }
        match Action::of(text) {
            Action::Send => Ran::Sends,
            Action::Refused => {
                self.show_flash(Flash::warning(fl!("chat-shortcuts-run-hidden")), cx);
                Ran::Failed
            }
            Action::Chat(chat) => self.start_shortcut_chat(pane_id, id, chat, offered, cx),
            Action::Once(OncePrompt { once, prompt }) => {
                let command = Command::PromptOnce {
                    text: prompt,
                    attachments: Vec::new(),
                    origin: Some(pane.target.origin(cx)),
                    once,
                    relayed: false,
                };
                let ran = self.send_shortcut(pane_id, id, command, cx);
                // The person said something, as when they send a message.
                if ran == Ran::Started
                    && let Some(pane) = self.chats.pane_mut(pane_id)
                {
                    pane.autopilot.person_sent();
                    crate::chat::autopilot::forget(&pane.chat_target);
                }
                ran
            }
            Action::Run(line) => self.send_shortcut(pane_id, id, Command::RunCommand { line }, cx),
        }
    }

    /// Sends the chat `command` for the shortcut `id`.
    fn send_shortcut(
        &mut self,
        pane_id: &str,
        id: &str,
        command: Command,
        cx: &mut Context<Self>,
    ) -> Ran {
        self.chat_send(pane_id, command, cx);
        let sent = self
            .chats
            .pane(pane_id)
            .is_some_and(|pane| pane.error.is_none());
        if !sent {
            return Ran::Failed;
        }
        Store::record_use(cx, id);
        Ran::Started
    }

    /// Picks a shortcut that runs something: closes the menu it was picked
    /// in and takes out the slash query that found it.
    pub(in crate::chat) fn pick_running_shortcut(
        &mut self,
        pane_id: &str,
        id: &str,
        label: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if Action::of(text) != Action::Refused {
            let again = [pane_id, id, label, text].map(str::to_owned);
            let shortcut = (id, label, text);
            if self.asks_before_running(pane_id, shortcut, window, cx, move |this, window, cx| {
                let [pane_id, id, label, text] = again;
                this.pick_running_shortcut(&pane_id, &id, &label, &text, window, cx);
            }) {
                return;
            }
        }
        if self.run_shortcut(pane_id, id, text, None, cx) == Ran::Sends {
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
        self.redraw_terminal(cx);
        cx.notify();
    }

    /// Starts `chat` in a background tab beside `pane_id`, like the chat
    /// there except for what it names.
    fn start_shortcut_chat(
        &mut self,
        pane_id: &str,
        id: &str,
        chat: NewChat,
        offered: Option<EntryId>,
        cx: &mut Context<Self>,
    ) -> Ran {
        let like = self.like_chat(pane_id);
        let Some(agent) = chat.agent.or(like.as_ref().map(|(agent, _)| *agent)) else {
            self.show_flash(Flash::warning(fl!("chat-shortcuts-run-no-agent")), cx);
            return Ran::Failed;
        };
        let start = Start {
            agent,
            carry: Settings::starting(agent, like.as_ref(), chat.model.as_deref()),
            epoch: self.selection_epoch,
            pane: pane_id.to_owned(),
            shortcut: id.to_owned(),
            offered,
        };
        self.show_flash(
            Flash::hint(fl!("chat-home-starting", agent = agent.display_name())),
            cx,
        );
        let Some(prompt) = chat.prompt else {
            if let Err(error) = self.begin_shortcut_chat(&start, None, cx) {
                self.flash_chat_error(&error, cx);
                return Ran::Failed;
            }
            return Ran::Started;
        };
        let muted = chat.muted;
        let written = cx.background_spawn(async move {
            Brief::write(&prompt, None).map(|mut brief| {
                brief.no_push = muted;
                brief
            })
        });
        cx.spawn(async move |this, cx| {
            let failed = |start: &Start, error: String, cx: &mut gpui::AsyncApp| {
                let _ = this.update(cx, |this, cx| {
                    this.offer_again(start);
                    this.show_flash(Flash::warning(fl!("chat-start-failed", error = error)), cx);
                });
            };
            let mut brief = match written.await {
                Ok(brief) => brief,
                Err(error) => return failed(&start, error.to_string(), cx),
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
                    Err(error) => return failed(&start, error.to_string(), cx),
                };
                begun = this.update(cx, |this, cx| {
                    this.begin_shortcut_chat(&start, Some(&brief), cx)
                });
            }
            match begun {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    discard(brief, cx);
                    failed(&start, error.localize(), cx);
                }
                Err(_) => discard(brief, cx),
            }
        })
        .detach();
        Ran::Started
    }

    /// Shows the suggestions `start` was picked from again: its chat did not
    /// start after all. Those put away for a later reply stay so.
    fn offer_again(&mut self, start: &Start) {
        if let Some(entry) = start.offered
            && let Some(pane) = self.chats.pane_mut(&start.pane)
            && pane.next.dismissed == Some(entry)
        {
            pane.next.dismissed = None;
            pane.next.hidden_hints.clear();
        }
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
        // Its prompt took a while to write or copy: a start beside a pane
        // closed meanwhile would land in the workspace in front instead.
        if !core
            && let Some(snapshot) = self.live.snapshot.as_deref()
            && !snapshot.panes.iter().any(|own| own.pane_id == start.pane)
        {
            return Err(StartError::PaneClosed);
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
        if started.is_ok() {
            Store::record_use(cx, &start.shortcut);
        }
        cx.notify();
        started
    }
}
