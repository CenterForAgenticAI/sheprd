//! What takes a chat's typing, and what its composer's round button does.

/// What takes the user's typing in a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChatInput {
    /// The chat's own composer, which sends prompts.
    Composer,
    /// Nothing: the transcript takes no prompts, and an inert focus keeps
    /// keys from reaching the terminal beneath the chat.
    ReadOnly,
    /// An observed live agent's own editor, in its terminal below the
    /// conversation. Its mirrored transcript is read-only as well.
    Terminal,
}

/// The composer's round button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SendButton {
    /// Nothing to send: shown, but does nothing.
    Off,
    /// Sends the prompt, queued behind a running turn.
    Send,
    /// Cancels the running turn.
    Stop,
}
