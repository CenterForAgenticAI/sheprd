//! Luau components the agent shows with its `show` tool: agent messages of
//! their own, which a later call with the same id updates in place.

use super::{Session, Update};
use sheprd_chat_protocol::{Change, Entry, EntryId, EntryKind, Rejection, component, rail};
use std::collections::HashMap;

/// Components kept by id for updates; one past it is shown anew.
const MAX_KNOWN: usize = 64;

/// The entry each id was last shown in.
pub(super) type Shown = HashMap<String, EntryId>;

impl<R: FnMut(Update)> Session<R> {
    /// Shows `source`, replacing what `id` showed since the person's last
    /// prompt. An older one stays as it was, so an update always lands
    /// where the person is reading.
    pub(super) fn show_component(&mut self, id: &str, source: &str) -> Result<(), Rejection> {
        if source.trim().is_empty() || !rail::valid_id(id) {
            return Err(Rejection::EmptyPrompt);
        }
        if source.len() > component::MAX_SOURCE {
            return Err(Rejection::PromptTooLong);
        }
        let asked = self
            .transcript
            .entries
            .iter()
            .rev()
            .find(|entry| matches!(entry.kind, EntryKind::User { .. }))
            .map(|entry| entry.id);
        self.components
            .retain(|_, entry| asked.is_none_or(|asked| *entry > asked));
        let kind = EntryKind::Agent {
            text: component::message(source),
        };
        if let Some(entry) = self.components.get(id).copied()
            && self.transcript.entry(entry).is_some()
        {
            self.emit(Change::Replace {
                entry: Entry { id: entry, kind },
            });
            return Ok(());
        }
        let pushed = self.projector.component(kind);
        // Pictures the message before it links go first, which gives the
        // component a later id.
        let pushed = self.pictures_before(pushed);
        if let Change::Push { entry } = &pushed
            && self.components.len() < MAX_KNOWN
        {
            self.components.insert(id.to_owned(), entry.id);
        }
        self.emit(pushed);
        Ok(())
    }
}
