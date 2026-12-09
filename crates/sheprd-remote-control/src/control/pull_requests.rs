//! Bounded presentation data from Sheprd's existing PR lookup cache.
use serde::{Deserialize, Serialize};
pub use sheprd_github::pull_request::{State, Tone};

/// The most characters of a pull request title kept.
pub const MAX_TITLE: usize = 512;

pub const MAX_PULL_REQUESTS: usize = 128;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PullRequests {
    pub boot_id: String,
    pub entries: Vec<WorkspacePullRequest>,
    /// Workspaces whose commits no pull request carries yet. An older app
    /// sends none.
    #[serde(default)]
    pub unopened: Vec<UnopenedBranch>,
    /// Workspaces whose checkout has uncommitted changes, untracked files
    /// included, as the desktop's pencil marks them. An older app sends none.
    #[serde(default)]
    pub uncommitted: Vec<UncommittedCheckout>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WorkspacePullRequest {
    pub workspace_id: String,
    pub cwd: String,
    pub branch: String,
    pub number: u64,
    pub url: String,
    pub tone: Tone,
    /// Its title. An older app or daemon sends none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Open, closed, or merged. An older app or daemon sends none, read
    /// as unknown, and its tone alone tells how it stands.
    #[serde(default, skip_serializing_if = "is_unknown")]
    pub state: State,
}

fn is_unknown(state: &State) -> bool {
    *state == State::Unknown
}

/// A workspace's branch with commits past its default branch and, by a
/// finished lookup, no pull request carrying them.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UnopenedBranch {
    pub workspace_id: String,
    pub cwd: String,
    pub branch: String,
    pub commits: u64,
}

/// A workspace's checkout with uncommitted changes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UncommittedCheckout {
    pub workspace_id: String,
    pub cwd: String,
    pub branch: String,
}

impl PullRequests {
    pub fn valid(&self) -> bool {
        !self.boot_id.is_empty()
            && self.boot_id.len() <= 128
            && self.entries.len() <= MAX_PULL_REQUESTS
            && self.entries.iter().all(WorkspacePullRequest::valid)
            && self
                .entries
                .iter()
                .map(|entry| &entry.workspace_id)
                .collect::<std::collections::HashSet<_>>()
                .len()
                == self.entries.len()
            && self.unopened.len() <= MAX_PULL_REQUESTS
            && self.unopened.iter().all(UnopenedBranch::valid)
            && self
                .unopened
                .iter()
                .map(|entry| &entry.workspace_id)
                .collect::<std::collections::HashSet<_>>()
                .len()
                == self.unopened.len()
            && self.uncommitted.len() <= MAX_PULL_REQUESTS
            && self.uncommitted.iter().all(UncommittedCheckout::valid)
            && self
                .uncommitted
                .iter()
                .map(|entry| &entry.workspace_id)
                .collect::<std::collections::HashSet<_>>()
                .len()
                == self.uncommitted.len()
    }
}

/// The bounds both kinds of entry put on the workspace they name.
fn valid_place(workspace_id: &str, cwd: &str, branch: &str) -> bool {
    !workspace_id.is_empty()
        && workspace_id.len() <= 128
        && !cwd.is_empty()
        && cwd.len() <= 4096
        && !branch.is_empty()
        && branch.len() <= 512
}

impl UnopenedBranch {
    pub fn valid(&self) -> bool {
        self.commits > 0 && valid_place(&self.workspace_id, &self.cwd, &self.branch)
    }
}

impl UncommittedCheckout {
    pub fn valid(&self) -> bool {
        valid_place(&self.workspace_id, &self.cwd, &self.branch)
    }
}

impl WorkspacePullRequest {
    pub fn valid(&self) -> bool {
        self.number > 0
            && valid_place(&self.workspace_id, &self.cwd, &self.branch)
            && self.title.chars().count() <= MAX_TITLE
            && !self.title.chars().any(char::is_control)
            && self.url.len() <= 2048
            && url::Url::parse(&self.url).is_ok_and(|url| {
                url.scheme() == "https"
                    && url.host_str().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
            })
    }
}
