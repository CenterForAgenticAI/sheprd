//! Control-socket operations for suggestions (`sheprd suggest list|add|dismiss|show`):
//! what the app proposes to do next, outside any prompt, such as starting an
//! agent with a prompt or opening a section of the window.

use super::app::ActivityPanel;
use serde::{Deserialize, Serialize};

/// The longest key, title, or reason, in bytes.
pub const MAX_TEXT: usize = 200;
/// The longest prompt a suggestion starts an agent with, in bytes.
pub const MAX_PROMPT: usize = 8 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SuggestOp {
    /// The suggestions waiting, newest first.
    List,
    /// Offer a suggestion; one with the same key is replaced.
    Add { suggestion: NewSuggestion },
    /// Withdraw a suggestion; the same key is not offered again for a day.
    Dismiss { key: String },
    /// Open the window's list of suggestions.
    Show,
}

/// A suggestion a script or an agent offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewSuggestion {
    /// What identifies it, so offering it again replaces it; one is made
    /// up when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub title: String,
    /// Why it is offered, shown above the title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub action: SuggestAction,
}

impl NewSuggestion {
    /// Why the suggestion cannot be offered, if it cannot.
    pub fn invalid(&self) -> Option<&'static str> {
        let too_long = |text: &str| text.len() > MAX_TEXT;
        if self.title.trim().is_empty() {
            return Some("A suggestion needs a title");
        }
        if too_long(&self.title)
            || self.reason.as_deref().is_some_and(too_long)
            || self.key.as_deref().is_some_and(too_long)
        {
            return Some("A suggestion's key, title, and reason are at most 200 bytes");
        }
        if self.key.as_deref().is_some_and(|key| key.trim().is_empty()) {
            return Some("A suggestion's key cannot be empty");
        }
        match &self.action {
            SuggestAction::Chat { prompt, .. } if prompt.trim().is_empty() => {
                Some("A suggestion's prompt cannot be empty")
            }
            SuggestAction::Chat { prompt, .. } if prompt.len() > MAX_PROMPT => {
                Some("A suggestion's prompt is at most 8 KB")
            }
            _ => None,
        }
    }
}

/// What taking a suggestion does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SuggestAction {
    /// Start a chat with `prompt`; `agent` by name, else the first one the
    /// window offers.
    Chat {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        prompt: String,
    },
    /// Show a section of the window.
    Open { panel: ActivityPanel },
}

/// Who offered a suggestion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestKind {
    /// Back after hours away.
    Away,
    /// More usage today than on a usual day.
    UsageSpike,
    /// A script or an agent, through `sheprd suggest add`.
    Command,
}

impl SuggestKind {
    pub const ALL: [Self; 3] = [Self::Away, Self::UsageSpike, Self::Command];

    pub fn name(self) -> &'static str {
        match self {
            Self::Away => "away",
            Self::UsageSpike => "usage_spike",
            Self::Command => "command",
        }
    }
}

/// One suggestion waiting, as `list` reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionInfo {
    pub key: String,
    pub kind: SuggestKind,
    pub title: String,
    pub reason: String,
    pub action: SuggestAction,
    /// How long ago it was offered.
    pub age_seconds: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    Suggestions {
        suggestions: Vec<SuggestionInfo>,
    },
    /// `offered` is false when the user muted its kind or recently
    /// dismissed or snoozed its key.
    Added {
        key: String,
        offered: bool,
    },
    Dismissed {
        key: String,
        found: bool,
    },
    Shown {
        count: usize,
    },
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn chat(prompt: &str) -> NewSuggestion {
        NewSuggestion {
            key: None,
            title: "Ask an agent".into(),
            reason: None,
            action: SuggestAction::Chat {
                agent: None,
                prompt: prompt.into(),
            },
        }
    }

    #[test]
    fn add_round_trips_on_the_wire() {
        let op = SuggestOp::Add {
            suggestion: NewSuggestion {
                key: Some("deploy".into()),
                reason: Some("The deploy finished".into()),
                ..chat("Check the deploy")
            },
        };
        let json = serde_json::to_string(&op).unwrap();
        assert_eq!(
            json,
            r#"{"op":"add","suggestion":{"key":"deploy","title":"Ask an agent","reason":"The deploy finished","action":{"kind":"chat","prompt":"Check the deploy"}}}"#
        );
        assert_eq!(serde_json::from_str::<SuggestOp>(&json).unwrap(), op);
        let open = SuggestAction::Open {
            panel: ActivityPanel::Usage,
        };
        assert_eq!(
            serde_json::to_string(&open).unwrap(),
            r#"{"kind":"open","panel":"usage"}"#
        );
    }

    #[test]
    fn invalid_suggestions_are_named() {
        assert_eq!(chat("Go").invalid(), None);
        assert!(chat(" ").invalid().is_some());
        assert!(chat(&"x".repeat(MAX_PROMPT + 1)).invalid().is_some());
        let untitled = NewSuggestion {
            title: " ".into(),
            ..chat("Go")
        };
        assert!(untitled.invalid().is_some());
        let long = NewSuggestion {
            reason: Some("x".repeat(MAX_TEXT + 1)),
            ..chat("Go")
        };
        assert!(long.invalid().is_some());
        let blank_key = NewSuggestion {
            key: Some(String::new()),
            ..chat("Go")
        };
        assert!(blank_key.invalid().is_some());
    }
}
