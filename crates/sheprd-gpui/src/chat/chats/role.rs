//! The role an agent acts in, as its chat said when this window last heard.

use super::{ChatPane, Chats};
use crate::i18n::Localize;
use sheprd_chat_protocol::{Command, Role, RoleBrief};

impl ChatPane {
    pub(crate) fn role(&self) -> Option<&Role> {
        self.session.transcript().roles.as_ref()?.current()
    }
}

impl Chats {
    /// A saved edit applies across hosts. The session queues the command
    /// until reconnect, when the program checks the chat still has this role.
    pub(crate) fn role_edited(&mut self, brief: &RoleBrief) {
        for pane in self.panes.iter_mut().chain(self.resting.panes_mut()) {
            if pane.role().is_some_and(|role| role.id == brief.role.id)
                && !pane.session.transcript().read_only
                && let Err(error) = pane.send(Command::UpdateRole {
                    role: Box::new(brief.clone()),
                })
            {
                pane.error = Some(error.localize());
            }
        }
    }

    fn foreground_chats(&self) -> impl Iterator<Item = &ChatPane> {
        self.panes()
            .chain(self.resting.panes().filter(|pane| self.is_foreground(pane)))
    }

    /// The role in `pane_id`'s chat, attached or resting: only the person
    /// changes it, so a chat set aside for room still has it.
    pub(crate) fn role(&self, pane_id: &str) -> Option<&Role> {
        self.foreground_chats()
            .find(|pane| pane.target.pane_id == pane_id)?
            .role()
    }

    /// Every chat's role, attached or resting, by pane.
    pub(crate) fn roles(&self) -> impl Iterator<Item = (&str, &Role)> {
        self.foreground_chats()
            .filter_map(|pane| Some((pane.target.pane_id.as_str(), pane.role()?)))
    }
}
