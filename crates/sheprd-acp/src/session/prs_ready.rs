//! `sheprd chat rail prs-ready`: the panel that shows an agent keeps the
//! chat's pull requests going. It is drawn from what the chat watches, by a
//! script Sheprd ships, so it follows GitHub without a turn of the agent's
//! and looks the same whichever agent runs it.

use sheprd_chat_protocol::{
    PullRequest, PullRequestAction, RailPanel, Rejection,
    prs_ready::{PANEL_ID, State},
    watch::{self, MAX_WATCHES},
};

use super::{Session, Update};
use crate::watch::{Ended, Standing};

/// The work of getting pull requests ready while it is on, and what its panel last showed.
#[derive(Debug, Default)]
pub(super) struct PrsReady {
    pulls: Vec<Standing>,
    /// The addresses it was started with, listed even when already over.
    asked: Vec<String>,
    panel: Option<RailPanel>,
}

/// What a look at the watches changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Followed {
    Same,
    Changed,
    /// Nothing is watched any more although some are still open, as after a
    /// day without a push: the panel would never change again.
    Lost,
}

impl PrsReady {
    /// Takes where the `watched` pull requests stand and which have `ended`
    /// since. One no longer watched goes, unless it was merged or closed.
    fn follow(&mut self, watched: Vec<Standing>, ended: Vec<Ended>) -> Followed {
        let before = self.pulls.clone();
        for Ended { standing, seen } in ended {
            // One the agent once worked on that was over before this started
            // is no part of it.
            if seen || self.asked.contains(&standing.url) {
                self.put(standing);
            } else {
                self.pulls.retain(|pull| pull.url != standing.url);
            }
        }
        if watched.is_empty() && self.pulls.iter().any(Standing::open) {
            return Followed::Lost;
        }
        self.pulls
            .retain(|pull| !pull.open() || watched.iter().any(|new| new.url == pull.url));
        for new in watched {
            self.put(new);
        }
        // The oldest that ended make room for those still open.
        while self.pulls.len() > MAX_WATCHES {
            let over = self.pulls.iter().position(|pull| !pull.open());
            self.pulls.remove(over.unwrap_or(0));
        }
        if self.pulls == before {
            Followed::Same
        } else {
            Followed::Changed
        }
    }

    fn put(&mut self, new: Standing) {
        match self.pulls.iter_mut().find(|pull| pull.url == new.url) {
            Some(pull) => *pull = new,
            None => self.pulls.push(new),
        }
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Starts getting ready the pull requests at `urls`, those the agent
    /// opened or pushed to, and any watched already; or ends it, which stops
    /// watching them.
    pub(super) fn set_prs_ready(&mut self, state: State, urls: &[String]) -> Result<(), Rejection> {
        if state != State::On {
            return self.end_prs_ready(state);
        }
        // All that can fail comes first, so a refusal changes nothing.
        let (asked, own) = self.prs_to_ready(urls)?;
        let empty = draw(State::On, &[])?;
        let mode = self.prs_ready.get_or_insert_default();
        mode.asked.retain(|url| self.watches.watching(url));
        mode.asked.extend(asked.iter().map(|pull| pull.url.clone()));
        mode.panel.get_or_insert(empty);
        for pull in asked.iter().chain(&own) {
            self.watch_pull_request(&pull.url, false)?;
        }
        self.show_prs_ready();
        Ok(())
    }

    /// The pull requests at `urls`, and the agent's own besides them that
    /// can be watched too, the newest if not all; refused without room for
    /// the former or in the rail.
    fn prs_to_ready(
        &self,
        urls: &[String],
    ) -> Result<(Vec<PullRequest>, Vec<PullRequest>), Rejection> {
        let mut asked: Vec<PullRequest> = Vec::new();
        for url in urls {
            let pull = PullRequest::parse(url.trim()).ok_or(Rejection::InvalidPullRequest)?;
            if !asked.iter().any(|known| known.url == pull.url) {
                asked.push(pull);
            }
        }
        let watching = |pull: &PullRequest| self.watches.watching(&pull.url);
        let new = asked.iter().filter(|pull| !watching(pull)).count();
        let mut free = self
            .watches
            .free()
            .checked_sub(new)
            .ok_or(Rejection::TooManyPullRequests)?;
        let worked_on = self.transcript.pull_requests.iter().rev().filter(|pull| {
            let did = |action| pull.actions.contains(&action);
            (did(PullRequestAction::Created) || did(PullRequestAction::Pushed))
                && !did(PullRequestAction::Merged)
                && !did(PullRequestAction::Closed)
                && !asked.iter().any(|known| known.url == pull.url)
        });
        let mut own = Vec::new();
        for pull in worked_on {
            if !watching(pull) {
                if free == 0 {
                    continue;
                }
                free -= 1;
            }
            own.push(pull.clone());
        }
        own.reverse();
        let watches = !asked.is_empty() || !own.is_empty();
        let panels = [PANEL_ID, watch::PANEL_ID];
        if !self.rail_panels_fit(&panels[..1 + usize::from(watches)]) {
            return Err(Rejection::TooManyRailPanels);
        }
        Ok((asked, own))
    }

    /// A completed tool call can arm another watch before the next tick
    /// redraws the panel. Include it when ending the work or removing the panel.
    fn take_prs_ready(&mut self) -> Option<Vec<Standing>> {
        let mut mode = self.prs_ready.take()?;
        mode.follow(self.watches.standings(), self.watches.take_ended());
        Some(mode.pulls)
    }

    fn end_prs_ready(&mut self, state: State) -> Result<(), Rejection> {
        // Without one, as after the chat restarted, it ends what is watched.
        let pulls = self
            .take_prs_ready()
            .unwrap_or_else(|| self.watches.standings());
        let shown = self.transcript.rail_panels.iter();
        if pulls.is_empty() && !shown.into_iter().any(|panel| panel.id == PANEL_ID) {
            return Ok(());
        }
        self.leave_prs(state, &pulls)?;
        self.upsert_rail_panel(draw(state, &pulls)?)
    }

    /// Stops the work without a word when its panel is removed, which else
    /// its next change would bring back.
    pub(super) fn drop_prs_ready(&mut self) -> Result<(), Rejection> {
        match self.take_prs_ready() {
            Some(pulls) => self.leave_prs(State::Stopped, &pulls),
            None => Ok(()),
        }
    }

    /// Stops watching `pulls`. Stopped by the person, their news still in
    /// the queue must not start the agent on them again.
    fn leave_prs(&mut self, state: State, pulls: &[Standing]) -> Result<(), Rejection> {
        for pull in pulls.iter().filter(|pull| pull.open()) {
            self.unwatch_pull_request(Some(&pull.url))?;
        }
        if state == State::Stopped {
            self.withdraw_updates();
        }
        Ok(())
    }

    /// Draws the panel again when a pull request changed, or something else
    /// replaced it.
    pub(super) fn show_prs_ready(&mut self) {
        let ended = self.watches.take_ended();
        let Some(mode) = &mut self.prs_ready else {
            return;
        };
        match mode.follow(self.watches.standings(), ended) {
            Followed::Same => {}
            Followed::Changed => {
                // A layout that fails keeps the panel as it was.
                if let Ok(panel) = draw(State::On, &mode.pulls) {
                    mode.panel = Some(panel);
                }
            }
            Followed::Lost => {
                let last = draw(State::Stopped, &mode.pulls);
                self.prs_ready = None;
                if let Ok(panel) = last {
                    // Without room there is nothing to correct either.
                    let _ = self.upsert_rail_panel(panel);
                }
                return;
            }
        }
        let shown = self.transcript.rail_panels.iter();
        let shown = shown.into_iter().find(|panel| panel.id == PANEL_ID);
        if shown != mode.panel.as_ref()
            && let Some(panel) = mode.panel.clone()
        {
            // Without room it shows once there is some.
            let _ = self.upsert_rail_panel(panel);
        }
    }
}

#[cfg(not(target_env = "musl"))]
fn draw(state: State, pulls: &[Standing]) -> Result<RailPanel, Rejection> {
    let facts = serde_json::json!({ "state": state, "pulls": pulls });
    sheprd_automation::prs_ready_panel(&facts).map_err(|_| Rejection::InvalidRailPanel)
}

/// The static builds have no Luau, which is C++.
#[cfg(target_env = "musl")]
fn draw(_: State, _: &[Standing]) -> Result<RailPanel, Rejection> {
    Err(Rejection::Unsupported)
}
