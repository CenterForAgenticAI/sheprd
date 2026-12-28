//! `[teleport]`: whether, and where, worktrees may move by themselves. Only
//! the person grants a device, when a card asks, in Settings or by editing
//! the file: the command line refuses these keys, since it cannot tell an
//! agent from the person.
use super::Error;
use serde::Deserialize;

/// Hosts kept in the list; the rest are ignored, which only narrows it.
const MAX_HOSTS: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct TeleportConfig {
    /// Whether an agent may ask for its worktree to move by itself. Where to
    /// is the person's answer for each host, given once.
    pub auto_moves: bool,
    /// The endpoint IDs worktrees may move to by themselves, `local` being
    /// this computer. Empty means none, never all. Its first name,
    /// `auto_move_hosts`, is not read: a host listed there was allowed before
    /// small ignored files went along, with the switch off until turned on, so
    /// the person is asked about it again.
    pub auto_move_allowed_hosts: Vec<String>,
    /// Those they may not, so nobody is asked about them. A host in neither
    /// list is asked about once a move there is wanted.
    pub auto_move_refused_hosts: Vec<String>,
}

impl Default for TeleportConfig {
    fn default() -> Self {
        Self {
            auto_moves: true,
            auto_move_allowed_hosts: Vec::new(),
            auto_move_refused_hosts: Vec::new(),
        }
    }
}

impl TeleportConfig {
    pub(super) fn resolved(mut self) -> Self {
        for hosts in [
            &mut self.auto_move_allowed_hosts,
            &mut self.auto_move_refused_hosts,
        ] {
            let mut seen = std::collections::HashSet::new();
            hosts.retain(|id| !id.is_empty() && seen.insert(id.clone()));
            hosts.truncate(MAX_HOSTS);
        }
        self
    }

    /// Whether worktrees may move to `endpoint_id` by themselves.
    pub(crate) fn allows(&self, endpoint_id: &str) -> bool {
        self.auto_move_allowed_hosts
            .iter()
            .any(|id| id == endpoint_id)
            && !self.refuses(endpoint_id)
    }

    /// Whether the person said they may not.
    pub(crate) fn refuses(&self, endpoint_id: &str) -> bool {
        self.auto_move_refused_hosts
            .iter()
            .any(|id| id == endpoint_id)
    }

    /// Whether the person has answered for `endpoint_id`.
    pub(crate) fn answered(&self, endpoint_id: &str) -> bool {
        self.allows(endpoint_id) || self.refuses(endpoint_id)
    }

    /// Takes the person's answer for `endpoint_id`.
    pub(crate) fn answer(&mut self, endpoint_id: &str, allowed: bool) {
        for (hosts, holds) in [
            (&mut self.auto_move_allowed_hosts, allowed),
            (&mut self.auto_move_refused_hosts, !allowed),
        ] {
            hosts.retain(|id| id != endpoint_id);
            if holds {
                hosts.push(endpoint_id.to_owned());
            }
        }
    }

    /// The same in the `[teleport]` table of a file, for the lists as they
    /// are there; one it lacks starts as it is in `self`, which has read
    /// every file.
    pub(super) fn write_answer(
        &self,
        table: &mut dyn toml_edit::TableLike,
        endpoint_id: &str,
        allowed: bool,
    ) {
        for (key, known, holds) in [
            (
                "auto_move_allowed_hosts",
                &self.auto_move_allowed_hosts,
                allowed,
            ),
            (
                "auto_move_refused_hosts",
                &self.auto_move_refused_hosts,
                !allowed,
            ),
        ] {
            let item = table.entry(key).or_insert(toml_edit::Item::None);
            if !item.is_array() {
                *item = toml_edit::value(known.iter().collect::<toml_edit::Array>());
            }
            if let Some(hosts) = item.as_array_mut() {
                hosts.retain(|id| id.as_str() != Some(endpoint_id));
                if holds {
                    hosts.push(endpoint_id);
                }
            }
        }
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
