//! `sheprd chat review`: manages worktree-scoped agent review reports over the
//! chat's attach socket or directly in the host's worktree store.

use super::pull_requests::{self, Error, Result};
use sheprd_chat_protocol::{
    ClientMessage, Command, CommandId, ReviewStatus, ServerMessage, WorktreeReviewReport,
    worktree_reviews::{self, StoreError},
    write_frame,
};
use std::{
    io::Write,
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const WAIT: Duration = Duration::from_secs(5);
const MAX_MESSAGES: usize = 4096;

pub(crate) fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

/// Lists the worktree-scoped agent review reports shown in `chat`'s rail.
pub(crate) fn list_over_chat(chat: &Path) -> Result<Vec<WorktreeReviewReport>> {
    let (mut reader, _writer) = pull_requests::connect(chat)?;
    let deadline = Instant::now() + WAIT;
    for _ in 0..MAX_MESSAGES {
        match pull_requests::next(&mut reader, deadline)? {
            ServerMessage::Snapshot { transcript, .. } => return Ok(transcript.worktree_reviews),
            ServerMessage::Bye { .. } => return Err(Error::Refused),
            _ => {}
        }
    }
    Err(Error::Timeout)
}

/// Publishes or replaces a worktree review `report` over `chat`'s attach socket.
pub(crate) fn publish_over_chat(
    chat: &Path,
    mut report: WorktreeReviewReport,
) -> Result<WorktreeReviewReport> {
    if report.updated_at.is_none() {
        report.updated_at = Some(unix_now());
    }
    report.sanitize();
    report.validate()?;
    let (mut reader, mut writer) = pull_requests::connect(chat)?;
    let id = CommandId::random();
    let command = ClientMessage::Command {
        command: Command::UpsertWorktreeReview {
            report: Box::new(report.clone()),
        },
        id,
    };
    write_frame(&mut writer, &command)?;
    writer.flush()?;
    pull_requests::acked(&mut reader, id)?;
    Ok(report)
}

/// Updates one finding's status (`open` or `resolved`) over `chat`'s attach socket.
pub(crate) fn set_status_over_chat(
    chat: &Path,
    report_id: &str,
    finding_id: &str,
    status: ReviewStatus,
) -> Result<()> {
    let (mut reader, mut writer) = pull_requests::connect(chat)?;
    let id = CommandId::random();
    let command = ClientMessage::Command {
        command: Command::SetWorktreeReviewStatus {
            report_id: report_id.to_owned(),
            finding_id: finding_id.to_owned(),
            status,
        },
        id,
    };
    write_frame(&mut writer, &command)?;
    writer.flush()?;
    pull_requests::acked(&mut reader, id)
}

/// Removes a worktree review report by `report_id` over `chat`'s attach socket.
pub(crate) fn clear_over_chat(chat: &Path, report_id: &str) -> Result<()> {
    let (mut reader, mut writer) = pull_requests::connect(chat)?;
    let id = CommandId::random();
    let command = ClientMessage::Command {
        command: Command::RemoveWorktreeReview {
            id: report_id.to_owned(),
        },
        id,
    };
    write_frame(&mut writer, &command)?;
    writer.flush()?;
    pull_requests::acked(&mut reader, id)
}

fn map_store_error(error: StoreError) -> Error {
    match error {
        StoreError::Invalid(error) => Error::Review(error),
        StoreError::Limit => Error::Rejected(sheprd_chat_protocol::Rejection::TooManyReviews),
        StoreError::NoDir => Error::NoEndpointDir,
        StoreError::Io(io) => Error::Io(io),
        StoreError::Json(error) => Error::ReviewJson(error),
    }
}

pub(crate) fn list_dir(cwd: &Path) -> Result<Vec<WorktreeReviewReport>> {
    worktree_reviews::list(cwd).map_err(map_store_error)
}

pub(crate) fn publish_dir(
    cwd: &Path,
    mut report: WorktreeReviewReport,
) -> Result<WorktreeReviewReport> {
    if report.updated_at.is_none() {
        report.updated_at = Some(unix_now());
    }
    report.sanitize();
    worktree_reviews::upsert(cwd, &report).map_err(map_store_error)?;
    Ok(report)
}

pub(crate) fn set_status_dir(
    cwd: &Path,
    report_id: &str,
    finding_id: &str,
    status: ReviewStatus,
) -> Result<bool> {
    worktree_reviews::set_finding_status(cwd, report_id, finding_id, status, Some(unix_now()))
        .map_err(map_store_error)
}

pub(crate) fn clear_dir(cwd: &Path, report_id: &str) -> Result<bool> {
    worktree_reviews::remove(cwd, report_id).map_err(map_store_error)
}
