//! Distinguish imported directives from live additions to the same reply.

use super::{Author, Part, Visuals, message};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DirectiveCounts {
    pub(crate) interactions: usize,
    pub(crate) cues: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum InteractionOrigin {
    #[default]
    History,
    /// Only directives after these imported counts can alert.
    Live(DirectiveCounts),
}

impl InteractionOrigin {
    /// Capture the prefix once, before the first live edit to an imported
    /// reply. The pane may still be hidden and have no prepared body. Use
    /// the same bounded parser so code fences and nested blocks agree.
    pub(in crate::chat) fn after_import(text: &str) -> Self {
        let mut counts = DirectiveCounts::default();
        if text.contains("::") {
            for part in message(text, Author::Agent, false, false, &mut Visuals::default()) {
                match part {
                    Part::Interaction(_) => counts.interactions += 1,
                    Part::Cue(_) => counts.cues += 1,
                    _ => {}
                }
            }
        }
        Self::Live(counts)
    }
}
