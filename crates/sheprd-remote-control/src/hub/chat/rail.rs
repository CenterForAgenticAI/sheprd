//! What agents and automations put in the chat's right pane, kept beside the
//! transcript rather than in it: the transcript also reaches shared links and
//! apps that predate panels, so only a phone that asks is sent the rail.
use crate::hub::chat::{Chat, State, lock};
use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{Change, RailPanel, Transcript, WorktreeRailPanel};

/// The panels a chat's right pane shows, in its order.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Rail {
    /// This chat's own.
    #[serde(default)]
    pub(crate) panels: Vec<RailPanel>,
    /// Shared by every chat in the worktree.
    #[serde(default)]
    pub(crate) worktree_panels: Vec<WorktreeRailPanel>,
}

/// Whether `change` is to the rail alone.
pub(super) fn changes_rail(change: &Change) -> bool {
    matches!(
        change,
        Change::RailPanelUpsert { .. }
            | Change::RailPanelRemove { .. }
            | Change::WorktreeRailPanels { .. }
    )
}

impl State {
    /// Moves the panels out of a new snapshot.
    pub(super) fn take_rail(&mut self, transcript: &mut Transcript) {
        self.rail = Transcript {
            rail_panels: std::mem::take(&mut transcript.rail_panels),
            worktree_rail_panels: std::mem::take(&mut transcript.worktree_rail_panels),
            ..Transcript::default()
        };
    }
}

impl Chat {
    pub(crate) fn rail(&self) -> Rail {
        let state = lock(&self.state);
        Rail {
            panels: state.rail.rail_panels.clone(),
            worktree_panels: state.rail.worktree_rail_panels.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
