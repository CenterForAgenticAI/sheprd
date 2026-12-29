//! `sheprd chat rail prs-ready`: the panel that shows an agent keeps the
//! chat's pull requests going. It is drawn from what the chat watches, by a
//! script Sheprd ships, so it follows GitHub without a turn of the agent's
//! and looks the same whichever agent runs it.

use sheprd_chat_protocol::{
    PullRequest, PullRequestAction, RailPanel, Rejection,
    prs_ready::{PANEL_ID, State},
    watch::MAX_WATCHES,
};

use super::{Session, Update};
use crate::watch::Standing;

/// The work of getting pull requests ready while it is on, and what its panel last showed.
#[derive(Debug, Default)]
pub(super) struct PrsReady {
    pulls: Vec<Standing>,
    panel: Option<RailPanel>,
}

impl PrsReady {
    /// Takes where the `watched` pull requests stand and which have `ended`
    /// since; whether anything changed. One no longer watched goes, unless
    /// it was merged or closed.
    fn follow(&mut self, watched: Vec<Standing>, ended: Vec<Standing>) -> bool {
        let mut pulls = self.pulls.clone();
        pulls.retain(|pull| {
            !pull.open()
                || [&watched, &ended]
                    .into_iter()
                    .flatten()
                    .any(|new| new.url == pull.url)
        });
        for new in ended.into_iter().chain(watched) {
            match pulls.iter_mut().find(|pull| pull.url == new.url) {
                Some(pull) => *pull = new,
                None => pulls.push(new),
            }
        }
        // The oldest that ended make room for those still open.
        while pulls.len() > MAX_WATCHES {
            let at = pulls.iter().position(|pull| !pull.open()).unwrap_or(0);
            pulls.remove(at);
        }
        let changed = pulls != self.pulls;
        self.pulls = pulls;
        changed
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
        let mut pulls = urls
            .iter()
            .map(|url| PullRequest::parse(url.trim()).ok_or(Rejection::InvalidPullRequest))
            .collect::<Result<Vec<_>, _>>()?;
        let worked_on = self.transcript.pull_requests.iter().filter(|pull| {
            let did = |action| pull.actions.contains(&action);
            (did(PullRequestAction::Created) || did(PullRequestAction::Pushed))
                && !did(PullRequestAction::Merged)
                && !did(PullRequestAction::Closed)
        });
        pulls.extend(worked_on.cloned());
        // Shown first: a panel there is no room for starts nothing.
        let mode = self.prs_ready.take().unwrap_or_default();
        let panel = draw(State::On, &mode.pulls)?;
        self.upsert_rail_panel(panel.clone())?;
        self.prs_ready = Some(PrsReady {
            panel: Some(panel),
            ..mode
        });
        for pull in &pulls {
            self.watch_pull_request(&pull.url, false)?;
        }
        self.show_prs_ready();
        Ok(())
    }

    fn end_prs_ready(&mut self, state: State) -> Result<(), Rejection> {
        // Without one, as after the chat restarted, it ends what is watched.
        let mode = self.prs_ready.take();
        let pulls = mode.map_or_else(|| self.watches.standings(), |mode| mode.pulls);
        let shown = self.transcript.rail_panels.iter();
        if pulls.is_empty() && !shown.into_iter().any(|panel| panel.id == PANEL_ID) {
            return Ok(());
        }
        for pull in pulls.iter().filter(|pull| pull.open()) {
            self.unwatch_pull_request(Some(&pull.url))?;
        }
        self.upsert_rail_panel(draw(state, &pulls)?)
    }

    /// Draws the panel again when a pull request changed, or something else
    /// replaced it.
    pub(super) fn show_prs_ready(&mut self) {
        let ended = self.watches.take_ended();
        let Some(mode) = &mut self.prs_ready else {
            return;
        };
        if mode.follow(self.watches.standings(), ended) {
            // A layout that fails keeps the panel as it was.
            if let Ok(panel) = draw(State::On, &mode.pulls) {
                mode.panel = Some(panel);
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
