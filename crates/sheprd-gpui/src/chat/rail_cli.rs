//! `sheprd chat rail`: manages agent-authored right-sidebar panels over the
//! chat's attach socket (`SHEPRD_CHAT_ENDPOINT`), matching `sheprd chat pr`.

use super::pull_requests::{self, Error, Result};
use sheprd_chat_protocol::{
    ClientMessage, Command, CommandId, RailPanel, RailSource, ServerMessage, WorktreeRailPanel,
    worktree_rail, write_frame,
};
use std::{
    io::Write,
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const WAIT: Duration = Duration::from_secs(5);
const MAX_MESSAGES: usize = 4096;

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

/// Lists the tab-scoped panels currently kept in the chat's right sidebar.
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

/// Lists the worktree-scoped panels currently shown in the chat's right sidebar.
pub(crate) fn list_worktree_over_chat(chat: &Path) -> Result<Vec<WorktreeRailPanel>> {
    let (mut reader, _writer) = pull_requests::connect(chat)?;
    let deadline = Instant::now() + WAIT;
    for _ in 0..MAX_MESSAGES {
        match pull_requests::next(&mut reader, deadline)? {
            ServerMessage::Snapshot { transcript, .. } => {
                return Ok(transcript.worktree_rail_panels);
            }
            ServerMessage::Bye { .. } => return Err(Error::Refused),
            _ => {}
        }
    }
    Err(Error::Timeout)
}

/// Inserts or replaces a tab-scoped `panel` in the chat's right sidebar.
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

/// Inserts or replaces a worktree-scoped panel over the chat's attach socket.
pub(crate) fn upsert_worktree_over_chat(
    chat: &Path,
    panel: RailPanel,
) -> Result<WorktreeRailPanel> {
    let entry = WorktreeRailPanel {
        panel,
        source: RailSource::Agent,
        owner: None,
        run_id: None,
        updated_at: Some(unix_now()),
    };
    if entry.validate().is_err() {
        return Err(Error::Rejected(
            sheprd_chat_protocol::Rejection::InvalidRailPanel,
        ));
    }
    let (mut reader, mut writer) = pull_requests::connect(chat)?;
    let id = CommandId::random();
    let command = ClientMessage::Command {
        command: Command::UpsertWorktreeRailPanel {
            panel: Box::new(entry.clone()),
        },
        id,
    };
    write_frame(&mut writer, &command)?;
    writer.flush()?;
    pull_requests::acked(&mut reader, id)?;
    Ok(entry)
}

/// Removes the tab-scoped right-sidebar panel with `panel_id`, if present.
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

/// Removes the worktree-scoped right-sidebar panel with `panel_id` over the
/// chat's attach socket.
pub(crate) fn remove_worktree_over_chat(chat: &Path, panel_id: &str) -> Result<()> {
    if !sheprd_chat_protocol::rail::valid_id(panel_id) {
        return Err(Error::Rejected(
            sheprd_chat_protocol::Rejection::InvalidRailPanel,
        ));
    }
    let (mut reader, mut writer) = pull_requests::connect(chat)?;
    let id = CommandId::random();
    let command = ClientMessage::Command {
        command: Command::RemoveWorktreeRailPanel {
            id: panel_id.to_owned(),
        },
        id,
    };
    write_frame(&mut writer, &command)?;
    writer.flush()?;
    pull_requests::acked(&mut reader, id)?;
    Ok(())
}

fn map_store_error(error: worktree_rail::Error) -> Error {
    match error {
        worktree_rail::Error::InvalidPanel(_) => {
            Error::Rejected(sheprd_chat_protocol::Rejection::InvalidRailPanel)
        }
        worktree_rail::Error::Limit => {
            Error::Rejected(sheprd_chat_protocol::Rejection::TooManyRailPanels)
        }
        worktree_rail::Error::NoDir => Error::NoEndpointDir,
        worktree_rail::Error::Io(io) => Error::Io(io),
        worktree_rail::Error::Json(_) => {
            Error::Rejected(sheprd_chat_protocol::Rejection::InvalidRailPanel)
        }
    }
}

/// Lists worktree-scoped panels directly from the host's worktree store.
pub(crate) fn list_worktree_dir(cwd: &Path) -> Result<Vec<WorktreeRailPanel>> {
    worktree_rail::list(cwd).map_err(map_store_error)
}

/// Upserts a worktree-scoped panel directly into the host's worktree store.
pub(crate) fn upsert_worktree_dir(cwd: &Path, panel: RailPanel) -> Result<WorktreeRailPanel> {
    let entry = WorktreeRailPanel {
        panel,
        source: RailSource::Agent,
        owner: None,
        run_id: None,
        updated_at: Some(unix_now()),
    };
    worktree_rail::upsert(cwd, &entry).map_err(map_store_error)?;
    Ok(entry)
}

/// Removes a worktree-scoped panel directly from the host's worktree store.
pub(crate) fn remove_worktree_dir(cwd: &Path, panel_id: &str) -> Result<()> {
    worktree_rail::remove(cwd, panel_id)
        .map(|_| ())
        .map_err(map_store_error)
}
