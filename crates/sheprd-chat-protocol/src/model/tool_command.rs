//! The command a tool call ran, read out of how a bridge titles it.

use crate::display::unticked;
use crate::{Tool, ToolContent, ToolKind};

/// How the call ids open of the rows Claude's bridge adds for work left in
/// the background: they tell how a command goes, and are none themselves.
pub const BACKGROUND_ROW: &str = "claude-task:";

impl Tool {
    /// A shell command the person ran independently of the agent.
    pub fn is_user_command(&self) -> bool {
        self.kind == ToolKind::UserCommand
    }

    /// Old runners used Execute and a generated v4 UUID. An agent can
    /// choose the same ID, so this is a reason to withhold sensitive text,
    /// never proof of authorship or permission to ignore a failed check.
    pub fn has_private_command_text(&self) -> bool {
        match self.kind {
            ToolKind::UserCommand => true,
            ToolKind::Execute => self.call_id.strip_prefix("sheprd-run-").is_some_and(|id| {
                id.len() == 36
                    && uuid::Uuid::try_parse(id).is_ok_and(|uuid| {
                        uuid.get_version_num() == 4
                            && uuid.get_variant() == uuid::Variant::RFC4122
                            && uuid
                                .hyphenated()
                                .encode_lower(&mut uuid::Uuid::encode_buffer())
                                == id
                    })
            }),
            _ => false,
        }
    }

    /// Whether it tells of a command another call ran, by its description.
    pub fn is_background_row(&self) -> bool {
        self.call_id.starts_with(BACKGROUND_ROW)
    }

    /// The command it runs, whole when its content keeps it: a bridge titles a
    /// command of many lines by its first, as "`first` (+2 more lines)", and
    /// puts the whole command first in the call's content.
    pub fn command(&self) -> &str {
        let title = self.title.trim();
        let first = title.strip_prefix('`').and_then(|inner| {
            let end = inner.rfind('`')?;
            let more = inner[end + 1..].trim();
            (more.starts_with("(+")
                && (more.ends_with(" more line)") || more.ends_with(" more lines)")))
            .then(|| &inner[..end])
        });
        let Some(first) = first else {
            return unticked(title);
        };
        match self.content.first() {
            Some(ToolContent::Text { text })
                if text.lines().next().map(str::trim_end) == Some(first.trim_end()) =>
            {
                text
            }
            _ => first,
        }
    }
}
