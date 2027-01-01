//! `sheprd chat message`: an agent tells a chat it started something more.
//! The words go straight to that chat's program on this computer, with or
//! without the app running, and it takes them only from its creator.

use super::{
    pull_requests::{self, Result},
    rail_target,
};
use sheprd_chat_protocol::{Command, Once, WorkerMessage};
use std::ffi::OsStr;

/// Sends `text` from the chat `own` names to the one in `pane`.
pub(crate) fn send(own: Option<&OsStr>, pane: &str, text: String) -> Result<()> {
    let from = pull_requests::endpoint(own)?;
    let worker = rail_target::resolve(Some(pane))?;
    let own = pull_requests::address(own)?;
    let (mut reader, _writer) = pull_requests::connect(&own)?;
    let (_, sender) = pull_requests::read_snapshot(&mut reader)?;
    let message = WorkerMessage {
        from,
        thread: sender.thread.map(|thread| thread.id),
        agent: sender.harnesses.and_then(|harnesses| harnesses.current),
        text,
    };
    pull_requests::send(
        &worker,
        Command::MessageWorker {
            message: Box::new(message),
        },
    )
}

/// `sheprd chat once`: queues `text` in the chat `own` names, for the agent
/// or model `once` names to answer. It shows as the agent's words, never as
/// the person's.
pub(crate) fn send_once(own: Option<&OsStr>, once: Once, text: String) -> Result<()> {
    pull_requests::send(
        &pull_requests::address(own)?,
        Command::PromptOnce {
            text,
            attachments: Vec::new(),
            origin: None,
            once,
            relayed: true,
        },
    )
}

#[cfg(all(test, unix))]
mod tests;
