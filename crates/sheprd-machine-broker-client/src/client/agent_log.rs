//! Calls for what agents say they ran.

use crate::{
    Client, Error, Result,
    protocol::{
        AgentLog, LogComputer, LogEntry, LogNote, LogQuery, LogResult, Owner, Reply, Request,
    },
};

impl Client {
    /// Keeps a note. It is on disk once this returns.
    pub fn log_write(&mut self, owner: Owner, note: LogNote) -> Result<LogEntry> {
        self.logged(&Request::LogWrite {
            owner,
            note,
            sent_from: None,
        })
    }

    pub fn log_finish(&mut self, owner: Owner, id: i64, result: LogResult) -> Result<LogEntry> {
        self.logged(&Request::LogFinish { owner, id, result })
    }

    fn logged(&mut self, request: &Request) -> Result<LogEntry> {
        match self.call(request)? {
            Reply::Logged { entry } => Ok(entry),
            _ => Err(Error::Protocol("expected logged reply")),
        }
    }

    pub fn log_read(&mut self, query: LogQuery) -> Result<AgentLog> {
        match self.call(&Request::LogRead { query })? {
            Reply::AgentLog { log } => Ok(log),
            _ => Err(Error::Protocol("expected agent log reply")),
        }
    }

    pub fn log_computers(&mut self) -> Result<Vec<LogComputer>> {
        match self.call(&Request::LogComputers)? {
            Reply::LogComputers { computers } => Ok(computers),
            _ => Err(Error::Protocol("expected log computers reply")),
        }
    }

    /// Returns the computer and a key for the agents there.
    pub fn log_connect(&mut self, owner: Owner, host: String) -> Result<(LogComputer, String)> {
        match self.call(&Request::LogConnect { owner, host })? {
            Reply::LogConnected { computer, key } => Ok((computer, key)),
            _ => Err(Error::Protocol("expected log connected reply")),
        }
    }

    pub fn log_disconnect(&mut self, owner: Owner, host: String) -> Result<Vec<LogComputer>> {
        match self.call(&Request::LogDisconnect { owner, host })? {
            Reply::LogComputers { computers } => Ok(computers),
            _ => Err(Error::Protocol("expected log computers reply")),
        }
    }
}
