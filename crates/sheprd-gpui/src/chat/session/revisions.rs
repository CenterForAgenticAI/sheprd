//! Entry revisions and the origin of directives in each revision.

use super::Session;
use crate::chat::prepared::interactions::InteractionOrigin;
use sheprd_chat_protocol::{Change, EntryId, EntryKind, Status};

#[derive(Debug)]
pub(super) struct EntryRevision {
    pub(super) number: u64,
    origin: InteractionOrigin,
}

impl EntryRevision {
    pub(super) fn imported(number: u64) -> Self {
        Self {
            number,
            origin: InteractionOrigin::History,
        }
    }
}

impl Session {
    /// Cached, full-snapshot and paged entries have no revision yet.
    pub(crate) fn interaction_origin(&self, id: EntryId) -> InteractionOrigin {
        self.revisions
            .get(&id)
            .map_or(InteractionOrigin::History, |r| r.origin.clone())
    }

    pub(super) fn interaction_origin_before(&self, change: &Change) -> InteractionOrigin {
        // ACP session/load replays past messages while the agent starts.
        if self.transcript.status == Status::Starting {
            return InteractionOrigin::History;
        }
        let id = match change {
            Change::Push { .. } => return InteractionOrigin::Live,
            Change::Replace { entry } => entry.id,
            Change::Append { id, .. } => *id,
            _ => return InteractionOrigin::History,
        };
        match self.interaction_origin(id) {
            live @ (InteractionOrigin::Live | InteractionOrigin::Resumed(_)) => live,
            InteractionOrigin::History => {
                match self.transcript.entry(id).map(|entry| &entry.kind) {
                    Some(EntryKind::Agent { text }) => InteractionOrigin::after_import(text),
                    _ => InteractionOrigin::Live,
                }
            }
        }
    }

    pub(super) fn touch(&mut self, change: &Change, origin: InteractionOrigin) {
        self.revision += 1;
        if let Change::RailTabWrite { tab } = change {
            self.tab_written = Some(tab.id.clone());
        }
        if self.affects_summary(change) {
            self.summary_revision += 1;
        }
        let id = match change {
            Change::Push { entry } | Change::Replace { entry } => entry.id,
            Change::Append { id, .. } => *id,
            Change::Truncate { .. } => {
                let entries = &self.transcript.entries;
                self.revisions
                    .retain(|id, _| entries.binary_search_by_key(id, |entry| entry.id).is_ok());
                return;
            }
            _ => return,
        };
        self.revisions.insert(
            id,
            EntryRevision {
                number: self.revision,
                origin,
            },
        );
    }

    fn affects_summary(&self, change: &Change) -> bool {
        match change {
            Change::Push { entry } | Change::Replace { entry } => {
                !matches!(entry.kind, EntryKind::Notice { .. })
            }
            Change::Append { id, .. } => self
                .transcript
                .entry(*id)
                .is_some_and(|entry| matches!(entry.kind, EntryKind::User { .. })),
            Change::Status { .. }
            | Change::Asleep { .. }
            | Change::PermissionAsked { .. }
            | Change::PermissionResolved { .. }
            | Change::Plan { .. }
            | Change::Turn { .. }
            | Change::Session { .. }
            | Change::Activity { .. } => true,
            _ => false,
        }
    }
}
