//! The worker's part of the agent log: reading it, and letting agents here and
//! on other computers write to it.

use super::{
    SharedState,
    machine_ops::human_owner,
    worker::{WorkerRuntime, set_clipboard},
};
use crate::{
    agent_log::{Shown, prompt_here},
    model::THIS_COMPUTER,
};
use sheprd_machine_broker::{
    Backend,
    agent_log::prompt::{Server, setup},
};
use sheprd_machine_broker_client::protocol::{
    AgentLog, LogLevel, LogQuery, MAX_LOG_LIMIT, Reply, Request,
};
use std::sync::{Mutex, PoisonError};

/// Whether a page shows the log, and from which level up.
#[derive(Default)]
pub(super) struct Watch(Mutex<Option<Option<LogLevel>>>);

impl Watch {
    pub(super) fn get(&self) -> Option<Option<LogLevel>> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns whether there is something new to read for it.
    pub(super) fn set(&self, shown: Option<Option<LogLevel>>) -> bool {
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let changed = *now != shown;
        *now = shown;
        changed && shown.is_some()
    }
}

impl<B: Backend + 'static> WorkerRuntime<B> {
    /// What the page shows. What keeps it from being read is part of that.
    pub(super) fn read_agent_log(&self, level: Option<LogLevel>) -> Shown {
        let query = LogQuery {
            since_ms: None,
            level,
            limit: Some(MAX_LOG_LIMIT),
        };
        let log = match self.call_broker(Request::LogRead { query }) {
            Ok(Reply::AgentLog { log }) => log,
            // A broker from before the log refuses the request.
            Ok(_) | Err(_) => AgentLog {
                problem: Some(
                    "What runs your machines is older than this app and keeps no agent log".into(),
                ),
                ..AgentLog::default()
            },
        };
        let computers = match self.call_broker(Request::LogComputers) {
            Ok(Reply::LogComputers { computers }) => computers,
            _ => Vec::new(),
        };
        Shown { log, computers }
    }

    pub(super) fn copy_log_prompt(&mut self, shared: &Mutex<SharedState>) {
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
        match self.call_broker(request) {
            Ok(Reply::LogConnected { computer, key }) => {
                let server = Server::On {
                    computer: &computer,
                    key: &key,
                };
                set_clipboard(shared, setup(&server));
                self.notice = Some(format!("Copied. Paste it into an agent on {host}."));
            }
            Ok(_) => self.last_error = Some("unexpected reply to log_connect".into()),
            Err(error) => self.last_error = Some(error),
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
