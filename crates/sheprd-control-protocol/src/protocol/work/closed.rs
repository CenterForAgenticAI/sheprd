//! Closed spaces: the dotted Spaces rows the app keeps for a local folder
//! after its last tab closed, so it can reopen. Forgetting one drops only
//! that reopen entry; no folder, branch, or terminal is touched.
use serde::{Deserialize, Serialize};

/// How long the app may take to check the closed spaces' folders before it
/// answers that it timed out: a folder on a hung network volume can block
/// its check. Callers wait this long beyond the usual answer bound.
pub const CHECK_WAIT_SECONDS: u64 = 15;

/// Which closed spaces to forget. Named IDs forget exactly those; otherwise
/// every closed space matching all the given filters, and with none given,
/// only `all` forgets everything.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClosedForget {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    #[serde(default, skip_serializing_if = "ClosedFilter::is_empty")]
    pub filter: ClosedFilter,
    /// Every closed space, when no other filter narrows them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
    /// Answer what would be forgotten, and forget nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
}

/// Narrows closed spaces; every filter given must match.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClosedFilter {
    /// An absolute path naming a repository: its main checkout, its Git
    /// directory, or one closed space's folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// Only those whose folder no longer exists on this computer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
    /// Only those whose last known pull request was merged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub merged: bool,
}

impl ClosedFilter {
    pub fn is_empty(&self) -> bool {
        self.repo.is_none() && !self.gone && !self.merged
    }
}

/// One closed space as `space closed list` prints it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClosedSpaceInfo {
    pub id: String,
    pub host: String,
    pub label: String,
    pub path: String,
    /// Whether the folder exists; `None` when it is not on this computer.
    pub exists: Option<bool>,
    pub branch: Option<String>,
    /// The repository's Git directory, for a Git checkout.
    pub repository: Option<String>,
    /// A linked worktree rather than a main checkout.
    pub linked: bool,
    pub pr: Option<ClosedSpacePr>,
}

/// The pull request a closed space last knew of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClosedSpacePr {
    pub number: u64,
    /// `OPEN`, `CLOSED`, or `MERGED`, as GitHub names it.
    pub state: String,
    pub url: String,
}
