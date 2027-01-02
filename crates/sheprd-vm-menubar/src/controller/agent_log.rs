//! The worker's part of the agent log: reading it, and letting agents here and
//! on other computers write to it.

use super::{
    SharedState,
    machine_ops::{CallError, human_owner},
    worker::{WorkerRuntime, set_clipboard},
};
use crate::{
    agent_log::{Shown, View, prompt_here},
    model::THIS_COMPUTER,
};
use sheprd_machine_broker::{
    Backend,
    agent_log::prompt::{Server, setup},
};
use sheprd_machine_broker_client::protocol::{AgentLog, LogQuery, MAX_LOG_LIMIT, Reply, Request};
use std::sync::{Mutex, PoisonError};

/// Why there is no log with a broker from before it.
const OUTDATED: &str = "What runs your machines is older than this app and keeps no agent log. Update the app that runs them, then restart it";

/// Whether a page shows the log, and what of it.
#[derive(Default)]
pub(super) struct Watch(Mutex<Option<View>>);

impl Watch {
    pub(super) fn get(&self) -> Option<View> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns whether there is something new to read for it.
    pub(super) fn set(&self, shown: Option<View>) -> bool {
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let changed = *now != shown;
        *now = shown;
        changed && shown.is_some()
    }
}

impl<B: Backend + 'static> WorkerRuntime<B> {
    /// What the page shows. What keeps it from being read is part of that.
    /// `before` is what it showed until now.
    pub(super) fn read_agent_log(&self, view: View, before: Option<&Shown>) -> Shown {
        let read = read_back(view, MAX_LOG_LIMIT, |query| {
            match self.try_call_broker(Request::LogRead { query })? {
                Reply::AgentLog { log } => Ok(log),
                _ => Err(CallError {
                    message: "unexpected reply to log_read".into(),
                    outdated: false,
                }),
            }
        });
        let mut shown = shown(read, view, before);
        if let Ok(Reply::LogComputers { computers }) = self.call_broker(Request::LogComputers) {
            shown.computers = computers;
        }
        shown
    }

    /// What keeps agents from logging, if that is known.
    fn log_problem(&self) -> Option<String> {
        let query = LogQuery {
            limit: Some(1),
            ..LogQuery::default()
        };
        match self.try_call_broker(Request::LogRead { query }) {
            Ok(Reply::AgentLog { log }) => log.problem,
            Err(error) if error.outdated => Some(OUTDATED.into()),
            _ => None,
        }
    }

    pub(super) fn copy_log_prompt(&mut self, shared: &Mutex<SharedState>) {
        // An agent would set itself up, only for its first entry to fail.
        if let Some(problem) = self.log_problem() {
            self.last_error = Some(format!("Agents cannot log yet. {problem}."));
            return;
        }
        let prompt = prompt_here(&self.config.broker_bin_path, &self.config.socket_path);
        set_clipboard(shared, prompt);
        self.notice = Some(format!(
            "Copied. Paste it into an agent on {THIS_COMPUTER}."
        ));
    }

    pub(super) fn connect_log_computer(&mut self, host: String, shared: &Mutex<SharedState>) {
        let request = Request::LogConnect {
            owner: human_owner(),
            host: host.clone(),
        };
        match self.try_call_broker(request) {
            Ok(Reply::LogConnected { computer, key }) => {
                let server = Server::On {
                    computer: &computer,
                    key: &key,
                };
                set_clipboard(shared, setup(&server));
                self.notice = Some(format!("Copied. Paste it into an agent on {host}."));
            }
            Ok(_) => self.last_error = Some("unexpected reply to log_connect".into()),
            Err(error) if error.outdated => {
                self.last_error = Some(format!("Agents cannot log yet. {OUTDATED}."));
            }
            Err(error) => self.last_error = Some(error.message),
        }
    }

    pub(super) fn disconnect_log_computer(&mut self, host: String) {
        let request = Request::LogDisconnect {
            owner: human_owner(),
            host: host.clone(),
        };
        match self.call_broker(request) {
            Ok(_) => self.notice = Some(format!("Agents on {host} can no longer log here")),
            Err(error) => self.last_error = Some(error),
        }
    }
}

/// Reads the newest entries, as many as `view` reaches, `page` at a time.
fn read_back(
    view: View,
    page: u32,
    mut ask: impl FnMut(LogQuery) -> Result<AgentLog, CallError>,
) -> Result<AgentLog, CallError> {
    let mut query = LogQuery {
        level: view.level,
        limit: Some(page),
        ..LogQuery::default()
    };
    let mut log = ask(query)?;
    while log.truncated && log.entries.len() < view.reach {
        query.before_id = log.entries.last().map(|entry| entry.id);
        let older = ask(query)?;
        log.truncated = older.truncated && !older.entries.is_empty();
        log.entries.extend(older.entries);
    }
    Ok(log)
}

/// What to show for `read`. A read that failed leaves what was there before.
fn shown(read: Result<AgentLog, CallError>, view: View, before: Option<&Shown>) -> Shown {
    let before = before.cloned().unwrap_or_default();
    match read {
        Ok(log) => Shown {
            log,
            reach: view.reach,
            trouble: None,
            ..before
        },
        Err(error) if error.outdated => Shown {
            log: AgentLog {
                problem: Some(OUTDATED.into()),
                ..AgentLog::default()
            },
            ..Shown::default()
        },
        Err(error) => Shown {
            trouble: Some(error.message),
            ..before
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use sheprd_machine_broker_client::protocol::{LogEntry, LogLevel, LogNote, Owner, OwnerKind};

    fn entry(id: i64) -> LogEntry {
        LogEntry {
            id,
            at_ms: 1,
            owner: Owner::new("a", "Claude", OwnerKind::Agent).unwrap(),
            sent_from: None,
            note: LogNote {
                level: LogLevel::Info,
                message: "Look around".into(),
                command: None,
                host: None,
                folder: None,
                task: None,
            },
            result: None,
            finished_ms: None,
        }
    }

    /// Five entries, as the broker returns them.
    fn broker(query: LogQuery) -> Result<AgentLog, CallError> {
        let older = (1..=5)
            .rev()
            .filter(|id| query.before_id.is_none_or(|before| *id < before));
        let limit = query.limit.unwrap() as usize;
        Ok(AgentLog {
            truncated: older.clone().count() > limit,
            entries: older.take(limit).map(entry).collect(),
            problem: None,
        })
    }

    #[test]
    fn reading_goes_as_far_back_as_the_page_asks() {
        let read = |reach| {
            let view = View { level: None, reach };
            let log = read_back(view, 2, broker).unwrap();
            let ids: Vec<i64> = log.entries.iter().map(|entry| entry.id).collect();
            (ids, log.truncated)
        };
        assert_eq!(read(2), (vec![5, 4], true));
        assert_eq!(read(4), (vec![5, 4, 3, 2], true));
        assert_eq!(read(100), (vec![5, 4, 3, 2, 1], false));
    }

    #[test]
    fn only_an_older_broker_is_called_one_and_a_failure_keeps_the_entries() {
        let view = View::default();
        let good = shown(
            broker(LogQuery {
                limit: Some(9),
                ..LogQuery::default()
            }),
            view,
            None,
        );
        let error = |outdated| {
            Err(CallError {
                message: "database is locked".into(),
                outdated,
            })
        };
        let failed = shown(error(false), view, Some(&good));
        assert_eq!(failed.log, good.log);
        assert_eq!(failed.trouble.as_deref(), Some("database is locked"));
        // It is over with the next read that works.
        let again = shown(Ok(good.log.clone()), view, Some(&failed));
        assert_eq!(again, good);

        let old = shown(error(true), view, Some(&good));
        assert!(old.log.problem.unwrap().contains("older than this app"));
        assert!(old.log.entries.is_empty() && old.trouble.is_none());
    }
}
