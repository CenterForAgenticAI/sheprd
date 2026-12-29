//! The role an agent acts in, as its chat said when this window last heard.

use super::{ChatPane, Chats};
use sheprd_chat_protocol::Role;

impl ChatPane {
    pub(crate) fn role(&self) -> Option<&Role> {
        self.session.transcript().roles.as_ref()?.current()
    }
}

impl Chats {
    /// The role in `pane_id`'s chat, attached or resting: only the person
    /// changes it, so a chat set aside for room still has it.
    pub(crate) fn role(&self, pane_id: &str) -> Option<&Role> {
        self.panes()
            .chain(self.resting.panes())
            .find(|pane| pane.target.pane_id == pane_id)?
            .role()
    }

    /// Every chat's role, attached or resting, by pane.
    pub(crate) fn roles(&self) -> impl Iterator<Item = (&str, &Role)> {
        self.panes()
            .chain(self.resting.panes())
            .filter_map(|pane| Some((pane.target.pane_id.as_str(), pane.role()?)))
    }
}
