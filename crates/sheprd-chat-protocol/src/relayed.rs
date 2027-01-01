//! Prompts an agent wrote, told from the person's by the line they start with.

use crate::{Once, WorkerMessage};

/// The agent whose words a prompt holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Relayed {
    /// The one of the chat that started this one ([`WorkerMessage`]).
    Creator,
    /// The chat's own, for another to answer once ([`Once`]).
    Own,
}

impl Relayed {
    pub const ALL: [Self; 2] = [Self::Creator, Self::Own];

    /// What a prompt it wrote starts with.
    pub const fn header(self) -> &'static str {
        match self {
            Self::Creator => WorkerMessage::HEADER,
            Self::Own => Once::HEADER,
        }
    }

    /// Who wrote the prompt `text`, when it is an agent's.
    pub fn of(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|from| text.starts_with(from.header()))
    }
}
