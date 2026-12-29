//! Get PRs ready from the desktop rail: starts and stops an agent fixing the
//! CI, review, and conflicts of the branch's pull request until it is ready
//! to merge. The chat program keeps how far it is, in the panel it draws
//! ([`sheprd_chat_protocol::prs_ready`]); the card over it is
//! `view::rail::prs_ready`.

use super::chats::ChatPane;
use crate::{SheprdWindow, i18n::Localize};
use gpui::Context;
use sheprd_chat_protocol::{Command, CommandId, PullRequest, Queued, prs_ready::State};
use sheprd_remote_control::control::shortcuts::prs_ready;
use std::time::{Duration, Instant};

/// How long what the person asked shows before the chat program confirms it.
const CONFIRM: Duration = Duration::from_secs(10);

/// What the person asked, and what the panel showed then.
#[derive(Clone, Copy, Debug)]
pub(super) struct Asked {
    at: Instant,
    id: CommandId,
    state: State,
    was: Option<State>,
}

impl Asked {
    /// How far it is, given the panel `shows` this and whether the program
    /// `refused`: what was asked until the panel moves on or it is clear it
    /// will not.
    fn or(self, shows: Option<State>, refused: bool, now: Instant) -> Option<State> {
        let waits = shows == self.was && !refused && now.duration_since(self.at) < CONFIRM;
        if waits { Some(self.state) } else { shows }
    }
}

/// The prompts of `queued` that would start it, still to be withdrawn.
fn unsent(queued: &[Queued]) -> Vec<CommandId> {
    queued
        .iter()
        .filter(|queued| !queued.steered && prs_ready::starts(&queued.text))
        .map(|queued| queued.id)
        .collect()
}

impl ChatPane {
    /// How far getting its pull requests ready is.
    pub(super) fn prs_ready(&self, now: Instant) -> Option<State> {
        let shows = State::of(&self.session.transcript().rail_panels);
        match self.rail_state.prs_ready {
            Some(asked) => asked.or(shows, self.session.refused(asked.id), now),
            None => shows,
        }
    }
}

impl SheprdWindow {
    /// Asks the chat program for `state`; whether it could be sent.
    fn ask_prs_ready(
        &mut self,
        pane_id: &str,
        state: State,
        urls: Vec<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return false;
        };
        let was = State::of(&pane.session.transcript().rail_panels);
        let sent = pane.send(Command::SetPrsReady { state, urls });
        pane.rail_state.prs_ready = sent.as_ref().ok().map(|id| Asked {
            at: Instant::now(),
            id: *id,
            state,
            was,
        });
        pane.error = sent.err().map(|error| error.localize());
        cx.notify();
        pane.error.is_none()
    }

    /// The person clicked Get ready: watches `pull`, shows how it goes, and
    /// asks the agent to fix what holds it back. Auto would do so too, so it
    /// goes off.
    pub(super) fn start_prs_ready(
        &mut self,
        pane_id: &str,
        pull: &PullRequest,
        cx: &mut Context<Self>,
    ) {
        if self.ask_prs_ready(pane_id, State::On, vec![pull.url.clone()], cx) {
            self.set_chat_autopilot(pane_id, false, cx);
            self.send_rail_prompt(pane_id, &prs_ready::prompt(pull), cx);
        }
    }

    /// The person clicked Stop: ends the watch, and the running turn when it
    /// does nothing else, then takes back the leave to push.
    pub(super) fn stop_prs_ready(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if !self.ask_prs_ready(pane_id, State::Stopped, Vec::new(), cx) {
            return;
        }
        let Some(pane) = self.chats.pane(pane_id) else {
            return;
        };
        let transcript = pane.session.transcript();
        let unsent = unsent(&transcript.queued);
        let cancels = prs_ready::holds_turn(transcript);
        // One that never reached the agent leaves it nothing to forget.
        let heard = unsent.is_empty() || cancels;
        for id in unsent {
            self.chat_send(pane_id, Command::Unqueue { id }, cx);
        }
        if cancels {
            self.chat_send(pane_id, Command::Cancel, cx);
        }
        if heard {
            self.send_rail_prompt(pane_id, prs_ready::STOPPED, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_asked_shows_until_the_panel_moves_on() {
        let at = Instant::now();
        let asked = Asked {
            at,
            id: CommandId::random(),
            state: State::On,
            was: None,
        };
        assert_eq!(asked.or(None, false, at), Some(State::On));
        assert_eq!(asked.or(None, true, at), None, "refused");
        assert_eq!(asked.or(None, false, at + CONFIRM), None, "never confirmed");
        let done = Some(State::Done);
        assert_eq!(asked.or(done, false, at), done, "the panel knows better");
    }
}
