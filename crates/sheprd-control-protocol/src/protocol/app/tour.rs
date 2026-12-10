//! The chapters of the app's welcome tour, which `ui tour` opens.
use serde::{Deserialize, Serialize};

/// A chapter of the tour. The deck lists them in declaration order, so this
/// order is what users see.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TourChapter {
    #[default]
    Welcome,
    Workspaces,
    Chats,
    Worktrees,
    PullRequests,
    Machines,
    Phone,
    MakeItYours,
}

impl TourChapter {
    pub const ALL: &[Self] = &[
        Self::Welcome,
        Self::Workspaces,
        Self::Chats,
        Self::Worktrees,
        Self::PullRequests,
        Self::Machines,
        Self::Phone,
        Self::MakeItYours,
    ];

    /// The name the CLI uses.
    pub fn name(self) -> &'static str {
        match self {
            Self::Welcome => "welcome",
            Self::Workspaces => "workspaces",
            Self::Chats => "chats",
            Self::Worktrees => "worktrees",
            Self::PullRequests => "pull-requests",
            Self::Machines => "machines",
            Self::Phone => "phone",
            Self::MakeItYours => "make-it-yours",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|chapter| chapter.name() == name)
    }

    /// Where the chapter sits in [`Self::ALL`].
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|chapter| *chapter == self)
            .unwrap_or_default()
    }
}
