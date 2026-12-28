//! `[teleport]`: whether, and where, worktrees may move by themselves. Only
//! the person grants this, in Settings or by editing the file: the command
//! line refuses these keys, since it cannot tell an agent from the person.
use super::Error;
use serde::Deserialize;

/// Hosts kept in the list; the rest are ignored, which only narrows it.
const MAX_HOSTS: usize = 256;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct TeleportConfig {
    /// Whether an agent's worktree may move to another host without asking.
    pub auto_moves: bool,
    /// The endpoint IDs worktrees may move to by themselves, `local` being
    /// this computer. Empty means none, never all.
    pub auto_move_hosts: Vec<String>,
}

impl TeleportConfig {
    pub(super) fn resolved(mut self) -> Self {
        let mut seen = std::collections::HashSet::new();
        self.auto_move_hosts
            .retain(|id| !id.is_empty() && seen.insert(id.clone()));
        self.auto_move_hosts.truncate(MAX_HOSTS);
        self
    }

    /// Whether worktrees may move to `endpoint_id` by themselves.
    pub(crate) fn allows(&self, endpoint_id: &str) -> bool {
        self.auto_move_hosts.iter().any(|id| id == endpoint_id)
    }

    /// The allowed hosts with `endpoint_id` added, or taken out.
    pub(crate) fn hosts_with(&self, endpoint_id: &str, allowed: bool) -> Vec<String> {
        let mut hosts = self.auto_move_hosts.clone();
        hosts.retain(|id| id != endpoint_id);
        if allowed {
            hosts.push(endpoint_id.to_owned());
        }
        hosts
    }
}

/// Refuses an edit by dotted key of what only the person may grant: the
/// `[teleport]` table and anything in it. The command line runs the edit in
/// its own process, where nothing about the caller can be trusted (an agent
/// can clear the variables that name its pane), so everyone is refused.
pub(super) fn check_editable(key: &str) -> Result<(), Error> {
    if key.split('.').next() == Some("teleport") {
        return Err(Error::PersonOnly {
            key: key.to_owned(),
        });
    }
    Ok(())
}
