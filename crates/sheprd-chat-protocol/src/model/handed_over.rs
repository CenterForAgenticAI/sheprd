//! The divider where another agent takes over a conversation.

use serde::{Deserialize, Serialize};

use super::{EntryKind, NoticeLevel};

/// An agent taking over the conversation: the divider clients draw where
/// it began.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HandedOver {
    /// The agent that held the conversation before, when one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<crate::Agent>,
    /// Entries handed over, in full or cut.
    pub kept: usize,
    /// Entries left out of the handoff for length.
    pub omitted: usize,
    /// It continued its own earlier session and was handed only what
    /// happened since it last took part.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resumed: bool,
    pub to: crate::Agent,
    /// Set around a prompt another agent answered once (revision 23).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub once: Option<crate::OnceMark>,
}

impl HandedOver {
    /// What a client before revision 5 and the phone apps show instead, as
    /// a notice. The phone apps offer to continue by its words (`NextStep`
    /// in each), so keep them.
    pub fn notice_text(&self) -> String {
        if let Some(once) = &self.once {
            return once.text(self.to);
        }
        let what = if self.resumed {
            "what happened since it last took part"
        } else {
            "the conversation so far"
        };
        let mut text = format!(
            "{} continues this conversation and gets {what} with your next prompt",
            self.to.display_name()
        );
        if self.omitted > 0 {
            text.push_str(&format!(
                ": {} entries, {} more left out for length.",
                self.kept, self.omitted
            ));
        } else {
            text.push('.');
        }
        text
    }

    /// The entry as a client before revision 5 reads it.
    pub fn as_notice(&self) -> EntryKind {
        EntryKind::Notice {
            answers: Vec::new(),
            details: None,
            level: NoticeLevel::Info,
            text: self.notice_text(),
        }
    }
}
