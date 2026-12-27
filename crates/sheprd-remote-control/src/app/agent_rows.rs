//! `sheprd-remote-control rows`, which Sheprd runs over SSH on another
//! computer for its agents' rows (`control::agent_rows`). Only a running
//! daemon reads its chats, so without one there are none and the command
//! prints nothing.

use crate::control::{self, Request, Response, agent_rows::AgentRows};
use std::path::Path;

/// The rows of the daemon of `state_dir`; `None` when none runs, or it
/// predates them. Blocking.
pub fn read(state_dir: &Path) -> super::Result<Option<AgentRows>> {
    match control::request(&control::address(state_dir), &Request::AgentRows) {
        Ok(Response::AgentRows(rows)) => Ok(Some(rows.bounded())),
        Ok(_) => Err(super::Error::Unexpected),
        // An older daemon drops a request it cannot read.
        Err(control::Error::Connect(_) | control::Error::NoAnswer) => Ok(None),
        Err(error) => Err(error.into()),
    }
}
