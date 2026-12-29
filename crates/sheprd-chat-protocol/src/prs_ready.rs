//! Get PRs ready: an agent keeps a chat's pull requests going until they are
//! ready to merge. The chat program draws its panel from the pull requests
//! it watches ([`crate::watch`]) with a layout Sheprd ships, so it looks the
//! same whichever agent runs it.

use serde::{Deserialize, Serialize};

/// The rail panel that shows it.
pub const PANEL_ID: &str = "prs-ready";

/// How far it is, as the agent says.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// The agent works on the pull requests; the panel follows them.
    On,
    /// The agent has nothing left to do; the panel offers to merge.
    Done,
    /// The person stopped it.
    Stopped,
}

impl State {
    /// The badge its panel shows; the bundled layout writes the same.
    pub const fn badge(self) -> &'static str {
        match self {
            Self::On => "On",
            Self::Done => "Done",
            Self::Stopped => "Stopped",
        }
    }

    /// How far the work shown by one of `panels` is, if any shows it.
    pub fn of(panels: &[crate::RailPanel]) -> Option<Self> {
        let panel = panels.iter().find(|panel| panel.id == PANEL_ID)?;
        let badge = panel.badge.as_ref()?;
        [Self::On, Self::Done, Self::Stopped]
            .into_iter()
            .find(|state| state.badge() == badge.text)
    }
}
