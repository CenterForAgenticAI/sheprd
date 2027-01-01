//! The sessions of an HTTP endpoint, and when they end.

use super::{Credentials, host};
use crate::{
    backend::Backend,
    mcp::{BrokerMcpHandler, InProcessTransport, LogHandler},
};
use sheprd_mcp::Dispatcher;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const MAX_SESSIONS: usize = 16;
const SESSION_IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// A session that only logs holds no machine, and an agent may work for hours
/// before it has something to log.
const MAX_LOG_SESSIONS: usize = 64;
const LOG_IDLE_TIMEOUT: Duration = Duration::from_secs(24 * 60 * 60);

type Sessions<B> = HashMap<String, Arc<Mutex<ActiveSession<B>>>>;

/// Whether one more session fits. Among those that only log, the one idle the
/// longest makes way.
pub(super) fn make_room<B: Backend>(sessions: &mut Sessions<B>, log: bool) -> bool {
    if !log {
        return sessions.len() < MAX_SESSIONS;
    }
    if sessions.len() < MAX_LOG_SESSIONS {
        return true;
    }
    let oldest = sessions
        .iter()
        .filter_map(|(id, session)| Some((session.try_lock().ok()?.last_used, id.clone())))
        .min();
    oldest.is_some_and(|(_, id)| sessions.remove(&id).is_some())
}

pub(super) struct ActiveSession<B: Backend> {
    pub(super) token_id: String,
    pub(super) last_used: Instant,
    pub(super) viewer: Arc<Mutex<()>>,
    pub(super) dispatcher: Dispatcher,
    pub(super) handler: Endpoint<B>,
}

pub(super) enum Endpoint<B: Backend> {
    Vm(BrokerMcpHandler<InProcessTransport<B>>),
    Host(host::Session),
    Log(LogHandler<InProcessTransport<B>>),
}

impl<B: Backend> Endpoint<B> {
    pub(super) fn release_all_leases(&mut self) {
        match self {
            Self::Vm(handler) => handler.release_all_leases(),
            Self::Host(handler) => handler.release(),
            Self::Log(_) => {}
        }
    }
}

pub(super) struct SessionTable<B: Backend> {
    pub(super) host: Option<Arc<host::Bridge>>,
    pub(super) sessions: Mutex<HashMap<String, Arc<Mutex<ActiveSession<B>>>>>,
}

impl<B: Backend> Default for SessionTable<B> {
    fn default() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            host: None,
        }
    }
}

impl<B: Backend> SessionTable<B> {
    pub(super) fn prune(&self, tokens: &Credentials, now: Instant) {
        let candidates: Vec<(String, Arc<Mutex<ActiveSession<B>>>)> = {
            let map = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            map.iter()
                .map(|(id, session)| (id.clone(), Arc::clone(session)))
                .collect()
        };
        let mut expired = Vec::new();
        for (id, entry) in candidates {
            if let Ok(session) = entry.try_lock() {
                let idle = if tokens.is_log() {
                    LOG_IDLE_TIMEOUT
                } else {
                    SESSION_IDLE_TIMEOUT
                };
                let stale = now.saturating_duration_since(session.last_used) >= idle;
                let active = tokens.is_active(&session.token_id).unwrap_or(false);
                if stale || !active {
                    expired.push(id);
                }
            }
        }
        if expired.is_empty() {
            return;
        }
        let dropped: Vec<Arc<Mutex<ActiveSession<B>>>> = {
            let mut map = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            expired
                .into_iter()
                .filter_map(|id| map.remove(&id))
                .collect()
        };
        for entry in dropped {
            if let Ok(mut session) = entry.try_lock() {
                session.handler.release_all_leases();
            }
        }
    }

    /// Removes all sessions immediately without blocking on any session
    /// currently running a long tool call (`vm_exec` / `vm_wait`). Idle
    /// sessions release their leases right away; busy sessions release theirs
    /// automatically when their in-flight request completes.
    pub(super) fn disconnect_all(&self) -> usize {
        let dropped: Vec<Arc<Mutex<ActiveSession<B>>>> = {
            let mut map = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            map.drain().map(|(_, session)| session).collect()
        };
        let count = dropped.len();
        for entry in dropped {
            if let Ok(mut session) = entry.try_lock() {
                session.handler.release_all_leases();
            }
        }
        count
    }

    pub(super) fn contains(&self, id: &str) -> bool {
        self.sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains_key(id)
    }

    pub(super) fn active_count(&self) -> usize {
        self.sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }
}
