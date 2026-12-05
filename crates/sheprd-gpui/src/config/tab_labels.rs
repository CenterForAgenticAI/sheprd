//! `[tab_labels]`: what a tab strip calls a tab with no name of its own, and
//! what a tab draws over its content.
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TabLabels {
    /// Show the agent's terminal title in place of the tab's number.
    pub agent_title: bool,
    /// Draw the focused pane's backend in the tab's lower-right corner, over
    /// its content. Off, the tab's right-click menu still names it.
    pub backend: bool,
}
