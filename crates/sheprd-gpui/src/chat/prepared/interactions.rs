//! Distinguish imported directives from live additions to the same reply.

use super::{Author, Part, Visuals, message};
use crate::agent_interactions::Payload;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DirectiveCounts {
    pub(crate) interactions: usize,
    pub(crate) cues: usize,
}

/// Shared across subsequent edits to a reply that was already in history.
#[derive(Debug, Default)]
pub(crate) struct ImportedDirectives {
    pub(crate) counts: DirectiveCounts,
    /// Indices among all interaction blocks, in message order.
    completed: Vec<usize>,
}

#[derive(Clone, Debug)]
pub(crate) enum InteractionOrigin {
    History,
    Live,
    Resumed(Arc<ImportedDirectives>),
}

impl InteractionOrigin {
    /// Capture the prefix once, before the first live edit to an imported
    /// reply. The pane may still be hidden and have no prepared body. Use
    /// the same bounded parser so code fences and nested blocks agree.
    pub(crate) fn after_import(text: &str) -> Self {
        let mut imported = ImportedDirectives::default();
        if text.contains("::") {
            for part in message(text, Author::Agent, false, false, &mut Visuals::default()) {
                match part {
                    Part::Interaction(block) => {
                        if matches!(block.payload, Payload::Progress { done: true, .. }) {
                            imported.completed.push(imported.counts.interactions);
                        }
                        imported.counts.interactions += 1;
                    }
                    Part::Cue(_) => imported.counts.cues += 1,
                    _ => {}
                }
            }
        }
        Self::Resumed(Arc::new(imported))
    }

    pub(crate) fn imported_completion(&self, index: usize) -> bool {
        match self {
            Self::History => true,
            Self::Live => false,
            Self::Resumed(prefix) => prefix.completed.binary_search(&index).is_ok(),
        }
    }
}
