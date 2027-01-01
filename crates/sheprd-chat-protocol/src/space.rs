//! The name an agent gives the space its chat runs in, written as a hidden
//! line of its reply (`docs/rich-chat.md`, Space titles):
//!
//! ```text
//! ::title Fix login timeout
//! ```
//!
//! The chat program asks for it in a new worktree, and again when the name
//! no longer fits the work. It cuts the line out of the reply before any
//! client sees it and keeps the title in the chat's
//! [`Thread`](crate::thread::Thread). The desktop app names the space, or
//! offers the title when the person named the space themselves.

use crate::{naming, next_step};
use serde::{Deserialize, Serialize};

/// The most words a title keeps.
pub const MAX_TITLE_WORDS: usize = 4;

/// What a prompt's client knows of the name of the chat's space.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum Space {
    /// It has no name yet, or one that only stands in until it gets one.
    Unnamed,
    /// An agent gave it this title, which another may replace.
    Titled { title: String },
    /// The person gave it this name. Another is only offered to them.
    Named { title: String },
    /// It is no worktree's, or the person refused another name for it: it
    /// keeps the one it has.
    // Serde's forward-compatible fallback must be last.
    #[serde(other)]
    Kept,
}

impl Space {
    /// Whether `given` should name a space at this standing: over a name
    /// that only stands in, or the agent's title it was asked to replace.
    pub fn takes(&self, given: &SpaceTitle) -> bool {
        match self {
            Self::Unnamed => true,
            Self::Titled { title } => *title != given.title && given.over.as_ref() == Some(title),
            Self::Named { .. } | Self::Kept => false,
        }
    }
}

/// The last title a chat's agent gave its space.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct SpaceTitle {
    pub title: String,
    /// The title it was asked to replace, so that it replaces no other;
    /// `None` when the space had none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<String>,
}

impl SpaceTitle {
    /// It with its words as [`title`] keeps them; `None` when none are left.
    pub fn cleaned(&self) -> Option<Self> {
        Some(Self {
            title: title(&self.title)?,
            over: self.over.clone(),
        })
    }
}

/// What `line` of an agent's reply names the space when it is a `::title`
/// line, which reads as [`next_step::next_line`]'s does. Empty when it
/// names nothing but is still hidden; `None` when it is anything else.
pub fn title_line(line: &str) -> Option<&str> {
    next_step::directive_text(line, "::title")
}

/// `text`, a [`title_line`]'s, as a space's title: without the quotes around
/// its words or characters that change how text shows, at most [`MAX_TITLE_WORDS`] of them
/// and [`naming::MAX_CHARS`] characters. `None` when nothing is left, and
/// for a name made up for a worktree.
pub fn title(text: &str) -> Option<String> {
    let naming::SpaceName::Name(name) = naming::space_title_from(text) else {
        return None;
    };
    let words: Vec<&str> = name.split(' ').take(MAX_TITLE_WORDS).collect();
    let title = words.join(" ");
    (!naming::generated_workspace(&title)).then_some(title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_line_reads_as_a_next_line_does() {
        for (line, text) in [
            ("::title Fix login", Some("Fix login")),
            ("   ::title\tFix login  ", Some("Fix login")),
            ("::title[Fix login]", Some("Fix login")),
            ("::title", Some("")),
            ("::title[Fix login", Some("")),
            ("    ::title Fix login", None),
            ("::titles Fix login", None),
            ("See ::title Fix login", None),
        ] {
            assert_eq!(title_line(line), text, "{line:?}");
        }
    }

    #[test]
    fn a_title_is_a_few_plain_words() {
        for (text, kept) in [
            ("Fix login timeout", Some("Fix login timeout")),
            ("\"Fix login.\"", Some("Fix login")),
            ("One two three four five", Some("One two three four")),
            ("Fix\u{1b} login", Some("Fix login")),
            ("\u{202e}Fix \u{2066}login\u{200f}", Some("Fix login")),
            ("\u{202e}", None),
            ("", None),
            ("none", None),
            ("worktree-green-meadow-54ab", None),
        ] {
            assert_eq!(title(text).as_deref(), kept, "{text:?}");
        }
    }

    #[test]
    fn a_state_from_a_later_client_keeps_the_name() {
        let space = serde_json::from_str::<Space>(r#"{"state":"later","x":1}"#);
        assert_eq!(space.ok(), Some(Space::Kept));
    }
}
