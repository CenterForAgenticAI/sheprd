//! Notes the person wrote outside a chat, such as in a mockup window its
//! agent opened, sent to that chat as their next prompt. The chat program
//! gives its agent its endpoint in [`sheprd_chat_protocol::AGENT_CHAT_ENV`],
//! and a window the agent starts inherits it, so the notes reach the chat
//! directly over its attach socket, whatever terminal backend runs it and
//! whether or not the app runs.

use super::pull_requests::{Error, Result, acked, address, connect};
use sheprd_chat_protocol::{
    AGENT_CHAT_ENV, ClientMessage, Command, CommandId, Device, MAX_PROMPT_SIZE, Origin, Rejection,
    Via, write_frame,
};
use std::{
    ffi::OsStr,
    io::Write,
    path::{Path, PathBuf},
};

/// The chat this process's agent runs in, from `value`, what
/// [`AGENT_CHAT_ENV`] holds. `None` outside a chat; an error when it is set
/// but names no chat that can be found.
pub(crate) fn chat(value: Option<&OsStr>) -> Option<Result<PathBuf>> {
    value
        .filter(|value| !value.is_empty())
        .map(|value| address(Some(value)))
}

/// The chat in this process's environment; see [`chat`].
pub(crate) fn caller_chat() -> Option<Result<PathBuf>> {
    chat(std::env::var_os(AGENT_CHAT_ENV).as_deref())
}

/// Sends `text` to the chat at `chat` as the person's next prompt, typed
/// on this computer: at once while the agent is idle, else queued behind
/// its running turn. `Ok` once the chat acknowledges it.
pub(crate) fn prompt(chat: &Path, text: &str) -> Result<()> {
    if text.len() > MAX_PROMPT_SIZE {
        return Err(Error::Rejected(Rejection::PromptTooLong));
    }
    let (mut reader, mut writer) = connect(chat)?;
    let id = CommandId::random();
    let command = ClientMessage::Command {
        command: Command::Prompt {
            attachments: Vec::new(),
            origin: Some(Origin::new(Device::Desktop, Via::Local)),
            text: text.to_owned(),
        },
        id,
    };
    write_frame(&mut writer, &command)?;
    writer.flush()?;
    acked(&mut reader, id)
}

impl Error {
    /// Whether the chat certainly did not take the prompt: it could not be
    /// found or reached, or it refused it. A timeout, a closed connection,
    /// or a failed write after connecting cannot prove that, so sending
    /// the notes elsewhere too could deliver them twice.
    pub(crate) fn undelivered(&self) -> bool {
        matches!(
            self,
            Self::Connect(_)
                | Self::InvalidEndpoint
                | Self::NoChat
                | Self::NoEndpointDir
                | Self::Rejected(_)
        )
    }
}

#[cfg(test)]
mod tests;
