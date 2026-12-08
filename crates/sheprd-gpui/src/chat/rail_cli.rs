//! `sheprd chat rail`: manages agent-authored right-sidebar panels over the
//! chat's attach socket (`SHEPRD_CHAT_ENDPOINT`), matching `sheprd chat pr`.

use super::pull_requests::{self, Error, Result};
use sheprd_chat_protocol::{
    ClientMessage, Command, CommandId, RailPanel, ServerMessage, write_frame,
};
use std::{
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(5);
const MAX_MESSAGES: usize = 4096;

/// Lists the panels currently kept in the chat's right sidebar.
pub(crate) fn list(chat: &Path) -> Result<Vec<RailPanel>> {
    let (mut reader, _writer) = pull_requests::connect(chat)?;
    let deadline = Instant::now() + WAIT;
    for _ in 0..MAX_MESSAGES {
        match pull_requests::next(&mut reader, deadline)? {
            ServerMessage::Snapshot { transcript, .. } => return Ok(transcript.rail_panels),
            ServerMessage::Bye { .. } => return Err(Error::Refused),
            _ => {}
        }
    }
    Err(Error::Timeout)
}

/// Inserts or replaces `panel` in the chat's right sidebar.
pub(crate) fn upsert(chat: &Path, panel: RailPanel) -> Result<RailPanel> {
    if panel.validate().is_err() {
        return Err(Error::Rejected(
            sheprd_chat_protocol::Rejection::InvalidRailPanel,
        ));
    }
    let (mut reader, mut writer) = pull_requests::connect(chat)?;
    let id = CommandId::random();
    let command = ClientMessage::Command {
        command: Command::UpsertRailPanel {
            panel: Box::new(panel.clone()),
        },
        id,
    };
    write_frame(&mut writer, &command)?;
    writer.flush()?;
    pull_requests::acked(&mut reader, id)?;
    Ok(panel)
}

/// Removes the right-sidebar panel with `panel_id`, if present.
pub(crate) fn remove(chat: &Path, panel_id: &str) -> Result<()> {
    if !sheprd_chat_protocol::rail::valid_id(panel_id) {
        return Err(Error::Rejected(
            sheprd_chat_protocol::Rejection::InvalidRailPanel,
        ));
    }
    let (mut reader, mut writer) = pull_requests::connect(chat)?;
    let id = CommandId::random();
    let command = ClientMessage::Command {
        command: Command::RemoveRailPanel {
            id: panel_id.to_owned(),
        },
        id,
    };
    write_frame(&mut writer, &command)?;
    writer.flush()?;
    pull_requests::acked(&mut reader, id)?;
    Ok(())
}
