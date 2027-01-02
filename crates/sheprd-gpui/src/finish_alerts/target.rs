//! What an alert waits for, named so that it is never mistaken for another:
//! an ID alone repeats across sessions, daemon restarts, and cores.

use crate::{browser::Scope, notification_mutes::Daemon};
use serde::{Deserialize, Serialize};

/// Where a target runs, which says whose its ID is.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Place {
    /// One process of the Herdr 1 daemon of a session. IDs mean nothing in
    /// another.
    Herdr1 { daemon: Daemon, boot: String },
    /// A herdr-core, whose short terminal IDs repeat across cores.
    Core {
        endpoint: String,
        scope: Scope,
        core: String,
    },
    /// What the app keeps itself: its workspaces, and the terminals of
    /// daemons that give out unique IDs.
    App { endpoint: String, scope: Scope },
}

impl Place {
    /// The device's endpoint ID.
    pub(super) fn endpoint(&self) -> &str {
        match self {
            Self::Herdr1 { daemon, .. } => &daemon.endpoint,
            Self::Core { endpoint, .. } | Self::App { endpoint, .. } => endpoint,
        }
    }

    /// Every field, to check before it is saved.
    fn fields(&self) -> [&str; 3] {
        match self {
            Self::Herdr1 { daemon, boot } => [&daemon.endpoint, &daemon.session, boot],
            Self::Core {
                endpoint,
                scope,
                core,
            } => [endpoint, scope.as_str(), core],
            Self::App { endpoint, scope } => [endpoint, scope.as_str(), ""],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum What {
    /// The agent in one Herdr 1 pane or Herdr 2 terminal.
    Agent(String),
    /// Every agent in a workspace.
    Space(String),
}

impl What {
    pub(super) fn id(&self) -> &str {
        match self {
            Self::Agent(id) | Self::Space(id) => id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct Target {
    pub(super) place: Place,
    pub(super) what: What,
}

impl Target {
    /// Whether it names something, and every field passes `fits`.
    pub(super) fn valid(&self, fits: impl Fn(&str) -> bool) -> bool {
        !self.place.endpoint().is_empty()
            && !self.what.id().is_empty()
            && fits(self.what.id())
            && self.place.fields().into_iter().all(fits)
    }
}
