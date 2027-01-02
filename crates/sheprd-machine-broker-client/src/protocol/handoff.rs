//! Reviewed text for one resumed agent. Never include the text in diagnostics.
use serde::{Deserialize, Serialize};

pub const MAX_HANDOFF_BYTES: usize = 2048;

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HandoffNote {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub screen_summary: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub user_note: String,
}

impl std::fmt::Debug for HandoffNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HandoffNote([redacted])")
    }
}

impl HandoffNote {
    pub fn validate(&self) -> crate::Result<()> {
        if self.screen_summary.trim().is_empty() && self.user_note.trim().is_empty() {
            return Err(crate::Error::Protocol(
                "Add a note or hand back without one",
            ));
        }
        if self.screen_summary.len() + self.user_note.len() > MAX_HANDOFF_BYTES {
            return Err(crate::Error::Protocol(
                "Shorten the note to 2,048 bytes or less",
            ));
        }
        if self
            .screen_summary
            .chars()
            .chain(self.user_note.chars())
            .any(|c| c.is_control() && c != '\n')
        {
            return Err(crate::Error::Protocol(
                "Remove control characters from the note",
            ));
        }
        Ok(())
    }
}
