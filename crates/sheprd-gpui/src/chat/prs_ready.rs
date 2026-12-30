//! Get PRs ready from the desktop rail: starts and stops an agent fixing the
//! CI, review, and conflicts of the branch's pull request until it is ready
//! to merge. The chat program keeps how far it is, in the panel it draws
//! ([`sheprd_chat_protocol::prs_ready`]); the card over it is
//! `view::rail::prs_ready`.

use super::chats::ChatPane;
use crate::{SheprdWindow, i18n::Localize};
use gpui::Context;
use sheprd_chat_protocol::{
    Command, CommandId, PullRequest, Queued, RailAction, RailComponent,
    prs_ready::{PANEL_ID, State},
};
use sheprd_remote_control::control::shortcuts::prs_ready;
use std::time::{Duration, Instant};

/// How long what the person asked shows before the chat program confirms it.
const CONFIRM: Duration = Duration::from_secs(10);

/// What the person asked, and what the panel showed then.
#[derive(Clone, Debug)]
pub(super) struct Asked {
    at: Instant,
    id: CommandId,
    state: State,
    /// The pull requests asked for.
    urls: Vec<String>,
    was: Option<State>,
}

impl Asked {
    /// How far it is, given the panel `shows` this and whether the program
    /// `refused`: what was asked until the panel moves on or it is clear it
    /// will not.
    fn or(&self, shows: Option<State>, refused: bool, now: Instant) -> Option<State> {
        if self.waits(shows, refused, now) {
            Some(self.state)
        } else {
            shows
        }
    }

    fn waits(&self, shows: Option<State>, refused: bool, now: Instant) -> bool {
        shows == self.was && !refused && now.duration_since(self.at) < CONFIRM
    }
}

/// Whether `part` of the panel is about the pull request at `url`.
pub(super) fn lists(part: &RailComponent, url: &str) -> bool {
    let RailComponent::List { items, .. } = part else {
        return false;
    };
    items.first().is_some_and(|item| {
        matches!(&item.action, Some(RailAction::OpenUrl { url: of }) if of.eq_ignore_ascii_case(url))
    })
}

/// The prompts of `queued` that would start it, still to be withdrawn.
fn unsent(queued: &[Queued]) -> Vec<CommandId> {
    queued
        .iter()
        .filter(|queued| {
            !queued.steered && queued.attachments.is_empty() && prs_ready::starts(&queued.text)
        })
        .map(|queued| queued.id)
        .collect()
}

impl ChatPane {
    /// How far getting its pull requests ready is.
    pub(super) fn prs_ready(&self, now: Instant) -> Option<State> {
        let shows = State::of(&self.session.transcript().rail_panels);
        match &self.rail_state.prs_ready {
            Some(asked) => asked.or(shows, self.session.refused(asked.id), now),
            None => shows,
        }
    }

    /// Whether that work is about the pull request at `url`: its panel lists
    /// it, or the person just asked for it.
    pub(super) fn prs_ready_covers(&self, url: &str, now: Instant) -> bool {
        let panels = &self.session.transcript().rail_panels;
        let panel = panels.iter().find(|panel| panel.id == PANEL_ID);
        panel.is_some_and(|panel| panel.body.iter().any(|part| lists(part, url)))
            || self.rail_state.prs_ready.as_ref().is_some_and(|asked| {
                asked
                    .urls
                    .iter()
                    .any(|asked| asked.eq_ignore_ascii_case(url))
                    && asked.waits(State::of(panels), self.session.refused(asked.id), now)
            })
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
        let sent = crate::day_journal::send_chat(
            pane,
            Command::SetPrsReady {
                state,
                urls: urls.clone(),
            },
        );
        pane.rail_state.prs_ready = sent.as_ref().ok().map(|id| Asked {
            at: Instant::now(),
            id: *id,
            state,
            urls,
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
        // Only the session knows whether this turn can still take a steer.
        // The stop notice must wait if doing so would interrupt other work.
        let steers = !cancels
            && transcript.turn.is_some()
            && transcript
                .session
                .as_ref()
                .is_some_and(|session| session.can_steer);
        // One that never reached the agent leaves it nothing to forget.
        let heard = unsent.is_empty() || prs_ready::heard(transcript);
        for id in unsent {
            self.chat_send(pane_id, Command::Unqueue { id }, cx);
        }
        if cancels {
            self.chat_send(pane_id, Command::Cancel, cx);
        }
        if heard
            && let Some(id) = self.send_rail_prompt(pane_id, prs_ready::STOPPED, cx)
            && steers
        {
            self.chat_send(pane_id, Command::SteerIfReady { id }, cx);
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
            urls: Vec::new(),
            was: None,
        };
        assert_eq!(asked.or(None, false, at), Some(State::On));
        assert_eq!(asked.or(None, true, at), None, "refused");
        assert_eq!(asked.or(None, false, at + CONFIRM), None, "never confirmed");
        let done = Some(State::Done);
        assert_eq!(asked.or(done, false, at), done, "the panel knows better");
    }
}
