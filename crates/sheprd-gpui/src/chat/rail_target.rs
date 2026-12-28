//! Finds the chat a command names by its pane, so any process on this
//! computer reaches it, with or without the app running: each chat keeps a
//! record of its pane and endpoint while it runs
//! ([`sheprd_chat_protocol::restore`]). A chat that keeps none, such as one
//! started with extra agent arguments, is named by its endpoint id instead.

use super::pull_requests::{self, Error, Result};
use sheprd_chat_protocol::{EndpointId, endpoint_address, restore};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    time::Duration,
};

/// How long a chat has to take a connection before it counts as gone.
const PROBE: Duration = Duration::from_millis(500);

/// Where the chat of `pane`, a pane or endpoint id, listens; the caller's
/// own chat without one.
pub(crate) fn resolve(pane: Option<&str>) -> Result<PathBuf> {
    let Some(pane) = pane else {
        return pull_requests::address(
            std::env::var_os(sheprd_chat_protocol::AGENT_CHAT_ENV).as_deref(),
        );
    };
    if let Ok(endpoint) = pane.parse::<EndpointId>() {
        return endpoint_address(&endpoint).ok_or(Error::NoEndpointDir);
    }
    let dir = restore::restore_dir().ok_or(Error::NoEndpointDir)?;
    let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let servers = [var("HERDR_SOCKET_PATH"), var("HC_TERMINAL_SOCKET")];
    let servers: Vec<&OsStr> = servers.iter().flatten().map(AsRef::as_ref).collect();
    let live = |endpoint: &EndpointId| {
        endpoint_address(endpoint).filter(|address| {
            sheprd_client::private_endpoint::Connection::connect(address, PROBE).is_ok()
        })
    };
    find(&dir, pane, &servers, live)
}

/// The one live chat recorded in `pane`. Two Herdr servers can each have a
/// pane of that name; the caller's own, among `servers`, wins.
fn find(
    dir: &Path,
    pane: &str,
    servers: &[&OsStr],
    live: impl Fn(&EndpointId) -> Option<PathBuf>,
) -> Result<PathBuf> {
    // The app puts `core:` before a Herdr 2 terminal's id; records do not.
    let recorded = pane.strip_prefix("core:").unwrap_or(pane);
    // Herdr 2's terminals keep their records apart.
    let records = [dir.to_owned(), dir.join("core")]
        .into_iter()
        .flat_map(|dir| records(&dir));
    let mut found: Vec<(bool, PathBuf)> = records
        .filter(|record| record.pane == recorded)
        .filter_map(|record| {
            let own = servers.contains(&record.socket.as_os_str());
            Some((own, live(&record.endpoint)?))
        })
        .collect();
    if found.iter().any(|(own, _)| *own) {
        found.retain(|(own, _)| *own);
    }
    match found.len() {
        0 => Err(Error::NoPaneChat(pane.to_owned())),
        1 => Ok(found.swap_remove(0).1),
        _ => Err(Error::ManyPaneChats(pane.to_owned())),
    }
}

fn records(dir: &Path) -> Vec<restore::Record> {
    let mut records = Vec::new();
    let mut after = None;
    // Pages go round the directory, so count them to stop.
    for _ in 0..restore::MAX_ENTRIES / restore::MAX_RECORDS {
        let page = restore::list(dir, after.as_ref());
        records.extend(page.records.into_iter().map(|(record, _)| record));
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    // The last page may have gone round to records already read.
    records.sort_by(|a, b| a.endpoint.as_str().cmp(b.endpoint.as_str()));
    records.dedup_by(|a, b| a.endpoint == b.endpoint);
    records
}

#[cfg(test)]
mod tests;
