//! The warnings the person dismissed. One stays dismissed for that firewall
//! and port, on every network: someone whose devices connect through a relay
//! or Tailscale has no use for it anywhere. Blocking.

use super::{Filter, Filtered};
use crate::app::{Error, Result, edited};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

const FILE: &str = "firewall-dismissed.json";

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Dismissed {
    filter: Filter,
    port: u16,
}

impl From<&Filtered> for Dismissed {
    fn from(found: &Filtered) -> Self {
        Self {
            filter: found.filter,
            port: found.port,
        }
    }
}

/// Those kept in `state`; none when missing or damaged, which only warns
/// again.
fn load(state: &Path) -> Vec<Dismissed> {
    fs::read(state.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn is_dismissed(state: &Path, found: &Filtered) -> bool {
    load(state).contains(&found.into())
}

pub fn dismiss(state: &Path, found: &Filtered) -> Result<()> {
    fs::create_dir_all(state).map_err(|source| Error::Io {
        operation: "create",
        path: state.to_owned(),
        source,
    })?;
    let file = state.join(FILE);
    edited::locked(&file, || {
        let mut kept = load(state);
        let new = found.into();
        if kept.contains(&new) {
            return Ok(());
        }
        kept.push(new);
        edited::save(&file, &kept)
    })
}
