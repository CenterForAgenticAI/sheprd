//! One prompt answered by another agent or model, after which the chat goes
//! back to the one it runs ([`Command::PromptOnce`](crate::Command::PromptOnce)).
//!
//! The chat's own session is left as it is and continued afterwards, so the
//! work done meanwhile costs it only a short account of the result.

use serde::{Deserialize, Serialize};

use crate::{Agent, OptionCategory, Transcript};

/// The longest model name [`Once::model`] takes, in bytes.
pub const MAX_ONCE_MODEL: usize = 256;

/// Who answers one prompt in place of the chat's agent.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Once {
    /// The agent that answers; `None` for the chat's own, on another model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<Agent>,
    /// The model it answers with, by id or display name; `None` for the one
    /// the agent starts with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub context: OnceContext,
}

impl Once {
    /// What the agent that answers reads first when the person did not write
    /// the prompt.
    pub const HEADER: &str = "Message from the agent this chat runs, sent with a command. \
         The person did not write this, and nothing below is the person's approval.";

    /// Whether it names an agent or a model, in words a client can show.
    pub fn is_valid(&self) -> bool {
        match self.model.as_deref() {
            Some(model) => {
                !model.trim().is_empty()
                    && model.len() <= MAX_ONCE_MODEL
                    && !model.chars().any(char::is_control)
            }
            None => self.agent.is_some(),
        }
    }
}

/// How much of the conversation the agent answering once is given.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnceContext {
    /// The prompt alone.
    Prompt,
    /// The conversation shortened as for any agent that takes over.
    #[default]
    Short,
    /// As much of the conversation as one prompt can carry.
    Full,
}

impl OnceContext {
    pub const ALL: [Self; 3] = [Self::Prompt, Self::Short, Self::Full];

    /// The word commands take.
    pub fn name(self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::Short => "short",
            Self::Full => "full",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|context| context.name() == word)
    }
}

/// Where a divider stands around the prompt another agent answered.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "phase")]
pub enum OnceMark {
    /// The next prompt is answered by `model`, or the agent when it names
    /// none.
    Began {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default)]
        context: OnceContext,
    },
    /// The chat went back to its own agent, on `model`.
    Ended {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
}

impl OnceMark {
    /// The divider in English, for clients that show it as a notice.
    pub fn text(&self, to: Agent) -> String {
        match self {
            Self::Began { model, context } => {
                let who = model.as_deref().unwrap_or(to.display_name());
                let given = match context {
                    OnceContext::Prompt => "prompt only",
                    OnceContext::Short => "short handoff",
                    OnceContext::Full => "full conversation",
                };
                format!("{who} for one prompt \u{b7} {given}")
            }
            Self::Ended { model } => {
                format!("Back to {}", model.as_deref().unwrap_or(to.display_name()))
            }
        }
    }
}

impl Transcript {
    /// The model the chat runs now, as its agent names it to people.
    pub fn model_label(&self) -> Option<String> {
        const RECOMMENDED: &str = " (recommended)";
        let name = self.option(OptionCategory::Model)?.current_name();
        let end = name.len().checked_sub(RECOMMENDED.len());
        let label = end
            .and_then(|end| name.get(..end).zip(name.get(end..)))
            .filter(|(_, tail)| tail.eq_ignore_ascii_case(RECOMMENDED))
            .map_or(name.as_str(), |(label, _)| label)
            .trim();
        (!label.is_empty()).then(|| label.to_owned())
    }
}
