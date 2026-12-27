//! The chats a chat started, found from what each one says of its creator.

use super::{ChatPane, room::thread};

impl super::Chats {
    /// The listed chats `parent` started, oldest first where that is known.
    pub(crate) fn children_of(&self, parent: &ChatPane) -> Vec<&ChatPane> {
        let id = thread(parent);
        let mut children: Vec<&ChatPane> = self
            .origin_candidates()
            .filter(|child| {
                let transcript = child.session.transcript();
                // Only one that could be the parent's is looked up in full.
                let named = transcript.creator.as_ref() == Some(&parent.chat_target)
                    || transcript
                        .creator_thread
                        .as_ref()
                        .is_some_and(|creator| Some(creator.id) == id);
                named
                    && self
                        .creator_of(child)
                        .is_some_and(|creator| creator.target == parent.target)
            })
            .collect();
        children.sort_by_key(|child| started_ms(child));
        children
    }
}

/// When the first call of `chat` that says so began, the closest thing a
/// transcript keeps to when its chat started.
fn started_ms(chat: &ChatPane) -> Option<u64> {
    chat.session
        .transcript()
        .entries
        .iter()
        .find_map(|entry| match &entry.kind {
            sheprd_chat_protocol::EntryKind::Tool(tool) => tool.started_ms,
            sheprd_chat_protocol::EntryKind::Turn(turn) => turn
                .ended_ms
                .map(|ended| ended.saturating_sub(turn.duration_ms)),
            _ => None,
        })
}

#[cfg(feature = "integration-test")]
impl super::Chats {
    /// [`super::Chats::preview`], keeping the chats already there.
    pub(in crate::chat) fn preview_beside(
        &mut self,
        target: crate::chat::Target,
        transcript: sheprd_chat_protocol::Transcript,
    ) -> crate::chat::Result<()> {
        let mut panes = std::mem::take(&mut self.panes);
        let added = self.preview(target, transcript);
        panes.append(&mut self.panes);
        self.panes = panes;
        added
    }
}
