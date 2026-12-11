//! Dispatching into a chat rather than an agent's terminal: the dialog's
//! Terminal / Chat choice, offered where the orchestrator can start one
//! (this machine's Herdr 1, the repository's own host), and the command it
//! types, which the window hands the view as [`Chats`].

use super::{Dialog, OrchestratorView, Problem};
use crate::{
    chat::{AgentChoice, shell_words},
    config::corners,
    i18n::fl,
    orchestrator::{Terminals, actions::Chat},
    teleport::AgentKind,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Agent, SETTINGS_ENV, Settings};
use std::{borrow::Cow, collections::BTreeMap, path::PathBuf};

/// How this window starts a chat on this machine, as a new worktree's chat
/// starts: its `herdr-acp`, whether that takes `--choose`, the `[chat.env]`
/// variables with the ones Sheprd sets itself, and the chat agents
/// `[chat] agents` allows here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chats {
    pub(crate) program: PathBuf,
    pub(crate) choice: AgentChoice,
    pub(crate) env: BTreeMap<String, String>,
    pub(crate) agents: Vec<Agent>,
}

impl Chats {
    /// The chat `kind` runs as, when it has one allowed here.
    fn agent(&self, kind: AgentKind) -> Option<Agent> {
        crate::worktree_landing::chat_agent(kind).filter(|agent| self.agents.contains(agent))
    }

    /// The chat that starts `kind` with `settings`; `None` without one.
    /// Settings too long for the variable are left out, and the chat
    /// starts with its agent's own.
    fn chat(&self, kind: AgentKind, settings: Option<&Settings>) -> Option<Chat> {
        let agent = self.agent(kind)?;
        let env = match settings.map(Settings::encode).transpose() {
            Ok(Some(text)) => {
                let mut env = self.env.clone();
                env.insert(SETTINGS_ENV.to_owned(), text);
                Cow::Owned(env)
            }
            Ok(None) => Cow::Borrowed(&self.env),
            Err(error) => {
                tracing::warn!(%error, "A dispatched chat starts without its settings");
                Cow::Borrowed(&self.env)
            }
        };
        let argv = shell_words(agent, &self.program, self.choice, &env)?;
        Some(Chat { argv })
    }
}

impl OrchestratorView {
    /// How chats start on this machine; `None` where they cannot.
    pub(crate) fn set_chats(&mut self, chats: Option<Chats>, cx: &mut Context<Self>) {
        if self.chats != chats {
            self.chats = chats;
            self.fit_chat_agent();
            cx.notify();
        }
    }

    /// Which Herdr starts a dispatch on the active repository's host.
    pub(super) fn repo_terminals(&self) -> Terminals {
        self.repos
            .get(self.active)
            .and_then(|repo| {
                self.terminals
                    .iter()
                    .find(|(target, _)| target == &repo.request.target)
            })
            .map_or(Terminals::Herdr1, |(_, terminals)| *terminals)
    }

    /// Whether the open dialog may start its agent in a chat: on this
    /// machine's Herdr 1, where the chat's brief file is, and not on
    /// another host.
    fn chat_offered(&self, dialog: &Dialog) -> bool {
        self.chats.is_some()
            && dialog.host.is_none()
            && self.dispatches_here()
            && self.repo_terminals() == Terminals::Herdr1
    }

    /// Whether the open dialog starts its agent in a chat.
    pub(super) fn dispatches_chat(&self, dialog: &Dialog) -> bool {
        dialog.chat && self.chat_offered(dialog)
    }

    /// Whether `kind` can be picked in the dialog: any installed agent for
    /// a terminal, one with an allowed chat for a chat.
    pub(super) fn offers_agent(&self, dialog: &Dialog, kind: AgentKind) -> bool {
        !self.dispatches_chat(dialog)
            || self
                .chats
                .as_ref()
                .is_some_and(|chats| chats.agent(kind).is_some())
    }

    /// The chat the dialog starts, in the mode it names, or `None` for the
    /// agent's terminal; why not when its agent has no chat.
    pub(super) fn dialog_chat(&self, dialog: &Dialog, cx: &App) -> Result<Option<Chat>, Problem> {
        if !self.dispatches_chat(dialog) {
            return Ok(None);
        }
        let settings = self.dialog_chat_settings(dialog, cx);
        dialog
            .kind
            .zip(self.chats.as_ref())
            .and_then(|(kind, chats)| chats.chat(kind, settings.as_ref()))
            .map(Some)
            .ok_or(Problem::Agent)
    }

    /// For a chat, picks the first installed agent with one when the
    /// dialog's own has none. A terminal's agent is
    /// [`Self::reconcile_agents`]'s to pick, from its host's inventory.
    pub(super) fn fit_chat_agent(&mut self) {
        let Some(dialog) = &self.dialog else {
            return;
        };
        if !self.dispatches_chat(dialog)
            || dialog.host != self.snapshot().installed_endpoint
            || dialog
                .kind
                .is_some_and(|kind| self.offers_agent(dialog, kind))
        {
            return;
        }
        let installed = self.snapshot().installed.clone();
        let kind = installed
            .iter()
            .flat_map(|installed| installed.iter().copied())
            .find(|&kind| self.offers_agent(dialog, kind));
        if let Some(dialog) = &mut self.dialog {
            dialog.kind = kind;
        }
    }

    /// The dialog's Terminal / Chat choice, where a chat is offered.
    pub(super) fn render_run_in(&self, dialog: &Dialog, cx: &mut Context<Self>) -> Option<Div> {
        if !self.chat_offered(dialog) {
            return None;
        }
        let theme = &self.look.theme;
        let choices = [
            (
                false,
                "orchestrator-run-terminal",
                fl!("orchestrator-run-terminal"),
            ),
            (true, "orchestrator-run-chat", fl!("orchestrator-run-chat")),
        ];
        Some(
            div()
                .flex()
                .self_start()
                .p(px(2.))
                .gap(px(2.))
                .rounded(px(corners::CONTROL))
                .bg(rgb(theme.surface))
                .children(choices.into_iter().map(|(chat, id, label)| {
                    let on = dialog.chat == chat;
                    div()
                        .id(id)
                        .debug_selector(move || id.into())
                        .px_3()
                        .py(px(3.))
                        .rounded(px(corners::SMALL))
                        .cursor_pointer()
                        .when(on, |el| el.bg(rgb(theme.background)))
                        .text_size(self.look.small())
                        .text_color(rgb(if on { theme.foreground } else { theme.muted }))
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.chat_dispatch = chat;
                            if let Some(dialog) = &mut this.dialog {
                                dialog.chat = chat;
                                dialog.problem = None;
                            }
                            this.fit_chat_agent();
                            cx.notify();
                        }))
                })),
        )
    }
}

#[cfg(test)]
mod tests;
