//! An agent row that keeps its working spinner while the agent's chat still
//! has work running after its turn: a background shell, a sub-agent, or a
//! monitor, as the chat's "still running" row counts them.
//!
//! Herdr hears only the turn: `sheprd-acp` reports the pane idle once the
//! turn ends, which releases its locks, ends waits on the agent, and lets
//! "finished" notifications fire once. Only the row's look changes here, so
//! none of those move, and it settles back to the daemon's status as soon
//! as the chat says the work ended.

use super::listed::Listed;
use crate::SheprdWindow;
use crate::chat::drafts::Place;
use sheprd_chat_protocol::Transcript;
use sheprd_client::protocol::AgentStatus;

/// What an agent's row shows for `reported`, the daemon's status, when its
/// chat's transcript is `transcript`: working while the chat's agent is
/// still up and something it started runs on, else `reported`. An agent
/// waiting on the user keeps saying so.
fn shown_status(reported: AgentStatus, transcript: Option<&Transcript>) -> AgentStatus {
    reported.while_running(transcript.map_or(0, Transcript::still_running))
}

impl SheprdWindow {
    /// The status `agent`'s row shows, of the host at `index`: the daemon's,
    /// or working while its chat in this window still runs something
    /// ([`shown_status`]).
    pub(crate) fn listed_status(&self, index: usize, agent: &Listed<'_>) -> AgentStatus {
        shown_status(agent.status(), self.listed_transcript(index, agent))
    }

    /// The chat pane of `agent`, while this window attaches to it.
    /// The window's Herdr 1 chats are those of its selected host, whose pane
    /// ids another host may repeat; a herdr-core chat's key names its host.
    pub(crate) fn listed_chat_pane(
        &self,
        index: usize,
        agent: &Listed<'_>,
    ) -> Option<&crate::chat::chats::ChatPane> {
        let pane = match self.listed_draft_place(index, agent)? {
            Place::Herdr { pane, .. } if index == self.selected_endpoint => pane,
            Place::Herdr { .. } => return None,
            Place::Core { key } => key,
        };
        self.chats.pane(&pane)
    }

    /// The transcript of `agent`'s chat, while this window attaches to it.
    fn listed_transcript(&self, index: usize, agent: &Listed<'_>) -> Option<&Transcript> {
        Some(self.listed_chat_pane(index, agent)?.session.transcript())
    }
}

#[cfg(test)]
mod tests;
