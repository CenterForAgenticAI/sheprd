//! What agents say they ran, on this computer or any other.
//!
//! Unlike the machine history this keeps commands, because agents send them
//! here for the person to read. It has a file of its own, so that neither can
//! push out the other. Nothing here runs or checks a command.

pub(crate) mod computers;
pub mod prompt;
mod redact;
mod store;

use crate::{Error, Result};
use sheprd_machine_broker_client::protocol::{
    AgentLog, LogEntry, LogNote, LogQuery, LogResult, MAX_LOG_LIMIT, Owner,
};
use std::{
    path::Path,
    sync::{Mutex, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};
use store::Store;

/// The log's file, or why there is none.
pub(crate) struct Keeper(std::result::Result<Mutex<Store>, String>);

impl Keeper {
    /// Never fails: a file that cannot be used is said so in every answer.
    pub(crate) fn open(path: &Path) -> Self {
        Self(
            Store::open(path, now_ms())
                .map(Mutex::new)
                .map_err(|error| {
                    tracing::warn!(%error, "The agent log is off");
                    error.to_string()
                }),
        )
    }

    fn store(&self) -> Result<std::sync::MutexGuard<'_, Store>> {
        match &self.0 {
            Ok(store) => Ok(store.lock().unwrap_or_else(PoisonError::into_inner)),
            Err(problem) => Err(Error::Unsupported(format!(
                "nothing was logged, as the log cannot be written: {problem}"
            ))),
        }
    }

    /// Keeps `note`, and returns once it is on disk.
    pub(crate) fn write(
        &self,
        owner: Owner,
        sent_from: Option<String>,
        mut note: LogNote,
    ) -> Result<LogEntry> {
        owner.validate()?;
        note.validate().map_err(refused)?;
        note.message = redact::secrets(&note.message);
        note.command = note.command.as_deref().map(redact::secrets);
        note.task = note.task.as_deref().map(redact::secrets);
        self.store()?.write(LogEntry {
            id: 0,
            at_ms: now_ms(),
            owner,
            sent_from,
            note,
            result: None,
            finished_ms: None,
        })
    }

    pub(crate) fn finish(&self, owner: &Owner, id: i64, mut result: LogResult) -> Result<LogEntry> {
        result.validate().map_err(refused)?;
        result.message = result.message.as_deref().map(redact::secrets);
        self.store()?.finish(owner, id, &result, now_ms())
    }

    pub(crate) fn read(&self, query: LogQuery) -> Result<AgentLog> {
        let limit = query.limit.unwrap_or(200).clamp(1, MAX_LOG_LIMIT);
        match &self.0 {
            Ok(_) => self.store()?.read(query, limit as usize),
            Err(problem) => Ok(AgentLog {
                problem: Some(problem.clone()),
                ..AgentLog::default()
            }),
        }
    }
}

fn refused(error: sheprd_machine_broker_client::Error) -> Error {
    Error::InvalidRequest(error.to_string())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests;
