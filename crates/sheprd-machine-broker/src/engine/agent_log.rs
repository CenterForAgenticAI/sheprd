//! The agent log's place in the broker.

use super::{BrokerEngine, manage::only_a_person};
use crate::{
    Backend, Error, HttpMcpConfig, Result, TokenStore,
    agent_log::{
        Keeper,
        computers::{Computers, Listener},
    },
    mcp::http::serve_log,
};
use sheprd_machine_broker_client::{
    paths,
    protocol::{AgentLog, LogComputer, Owner, Reply, Request},
};
use std::{path::Path, sync::Arc};

const OFF: &str = "this broker keeps no agent log";

/// The log's file, and the computers that reach it.
pub(super) struct Log {
    keeper: Keeper,
    tokens: Arc<TokenStore>,
    computers: Computers,
}

impl<B: Backend + 'static> BrokerEngine<B> {
    /// Starts keeping what agents say they ran, in `folder`, and connects to
    /// the computers whose agents log here. Call it once this broker has its
    /// socket, so that two never hold the same connections.
    pub fn keep_agent_log(self: &Arc<Self>, folder: &Path, tokens: Arc<TokenStore>) {
        self.keep_agent_log_with(folder, tokens, "ssh".into());
    }

    pub(crate) fn keep_agent_log_with(
        self: &Arc<Self>,
        folder: &Path,
        tokens: Arc<TokenStore>,
        ssh: std::ffi::OsString,
    ) {
        // Weak, or the log and the engine would keep each other.
        let engine = Arc::downgrade(self);
        let keys = Arc::clone(&tokens);
        let listen = Box::new(move || {
            let engine = engine
                .upgrade()
                .ok_or_else(|| Error::Busy("the broker is stopping".into()))?;
            let handle = serve_log(HttpMcpConfig::loopback(0), engine, Arc::clone(&keys))?;
            Ok(Listener {
                port: handle.addr().port(),
                _keep: Box::new(handle),
            })
        });
        let log = Log {
            keeper: Keeper::open(&folder.join(paths::AGENT_LOG_NAME)),
            tokens,
            computers: Computers::open(folder.join(paths::LOG_COMPUTERS_NAME), ssh, listen),
        };
        if self.agent_log.set(log).is_err() {
            tracing::warn!("The agent log is kept already");
        }
    }
}

impl<B: Backend> BrokerEngine<B> {
    /// Ends the connections to other computers.
    pub fn close_log_connections(&self) {
        if let Some(log) = self.agent_log.get() {
            log.computers.close();
        }
    }

    fn log(&self) -> Result<&Log> {
        self.agent_log
            .get()
            .ok_or_else(|| Error::Unsupported(OFF.into()))
    }

    /// Handles the requests about the agent log.
    pub(super) fn agent_log(&self, request: Request) -> Result<Reply> {
        match request {
            Request::LogWrite {
                owner,
                note,
                sent_from,
            } => Ok(Reply::Logged {
                entry: self.log()?.keeper.write(owner, sent_from, note)?,
            }),
            Request::LogFinish { owner, id, result } => Ok(Reply::Logged {
                entry: self.log()?.keeper.finish(&owner, id, result)?,
            }),
            Request::LogRead { query } => Ok(Reply::AgentLog {
                log: match self.agent_log.get() {
                    Some(log) => log.keeper.read(query)?,
                    None => AgentLog {
                        problem: Some(OFF.into()),
                        ..AgentLog::default()
                    },
                },
            }),
            Request::LogComputers => Ok(Reply::LogComputers {
                computers: self.log_computers(),
            }),
            Request::LogConnect { owner, host } => self.log_connect(&owner, host.trim()),
            Request::LogDisconnect { owner, host } => {
                only_a_person(&owner, "remove a computer from the log")?;
                let log = self.log()?;
                // First, so that a failure below leaves no key that works.
                log.tokens.revoke_for_log(&host)?;
                log.computers.remove(&host)?;
                Ok(Reply::LogComputers {
                    computers: self.log_computers(),
                })
            }
            _ => Err(Error::Internal("not a request about the agent log".into())),
        }
    }

    fn log_computers(&self) -> Vec<LogComputer> {
        self.agent_log
            .get()
            .map_or_else(Vec::new, |log| log.computers.list())
    }

    fn log_connect(&self, owner: &Owner, host: &str) -> Result<Reply> {
        only_a_person(owner, "let another computer log here")?;
        let log = self.log()?;
        let computer = log.computers.add(host)?;
        let (_, key) = log.tokens.create_for_log(host)?;
        Ok(Reply::LogConnected { computer, key })
    }
}
