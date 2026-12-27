//! The built-in window layouts the Moonframe window's switcher offers.
use serde::Deserialize;

/// One built-in window layout, by the name `window_layouts` lists it under.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum WindowLayout {
    Classic,
    AgentView,
    ThreePane,
    ProjectDock,
    HostDock,
    HostMatrix,
    Pipeline,
    WarRoom,
    FleetTable,
    ChronoRiver,
    SpacesPeek,
    IssueLedger,
    AgentArena,
    SwarmRadar,
}

impl WindowLayout {
    /// The layouts offered unless the config names others: the finished ones.
    pub const DEFAULT: &'static [Self] = &[Self::Classic, Self::AgentView];

    /// Its id in `moonframe/app/main.luau`, which saved windows remember.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::AgentView => "settled_stream",
            Self::ThreePane => "three_pane",
            Self::ProjectDock => "project_dock",
            Self::HostDock => "host_dock",
            Self::HostMatrix => "host_matrix",
            Self::Pipeline => "pipeline",
            Self::WarRoom => "war_room",
            Self::FleetTable => "fleet_table",
            Self::ChronoRiver => "chrono_river",
            Self::SpacesPeek => "spaces_peek",
            Self::IssueLedger => "issue_ledger",
            Self::AgentArena => "agent_arena",
            Self::SwarmRadar => "swarm_radar",
        }
    }
}
