//! Herdr desktop spaces stored in the core's read-only herdr-app document.

mod names;

use super::{checkouts::Checkouts, id, kept::Kept, projection};
use crate::hub::{Layout, Workspace};
use sheprd_client::protocol::AgentStatus;
use sheprd_core_client::wire::Terminal;
use sheprd_session::herdr_app;
use std::{collections::HashSet, time::Instant};

pub(super) use names::{Names, repository_name};

/// How a Herdr app space's id reads in the layout.
const SPACE: &str = "core:space:";

/// Whether `workspace` is a space of the Herdr app, which owns it: Sheprd
/// never changes one, so a phone closes it in that app.
pub(crate) fn herdr_app_space(workspace: &str) -> bool {
    workspace.starts_with(SPACE)
}

/// The desktop's document, as [`herdr_app`] reads it.
pub(super) struct Spaces(herdr_app::Spaces);

impl Spaces {
    pub(super) fn remap(
        &mut self,
        replacements: &std::collections::BTreeMap<
            sheprd_backend::TerminalId,
            sheprd_backend::TerminalId,
        >,
    ) {
        self.0.remap(replacements);
    }

    pub(super) fn read(value: serde_json::Value) -> Option<Self> {
        herdr_app::Spaces::read(value).map(Self)
    }

    /// The document's spaces around the app's own tabs: a terminal a saved
    /// tab holds stays in that tab and its split, even when a space holds it
    /// too, and spaces list the rest.
    pub(super) fn project(
        &self,
        boot: &str,
        records: &[Terminal],
        kept: Option<Kept<'_>>,
        names: &mut Names,
        checkouts: &mut Checkouts,
    ) -> Layout {
        let mut layout = Layout {
            boot: format!("core:{boot}"),
            connected: true,
            working: 0,
            workspaces: Vec::new(),
        };
        let held = kept.map(Kept::held).unwrap_or_default();
        let mut assigned = HashSet::new();
        // A local space's terminals a saved tab holds instead. A local space
        // vouches for them, so another machine's space cannot omit them.
        let mut vouched = HashSet::new();
        // Another machine's terminals are omitted, not unlisted: a phone
        // must not reach them through the Herdr 2 group.
        let mut omitted = HashSet::new();
        for space in self.0.spaces() {
            if !space.is_local() {
                for tab in space.tabs() {
                    omitted.extend(tab.terminals());
                }
                continue;
            }
            let mut workspace = Workspace {
                branch: None,
                chats: Vec::new(),
                cwd: space.folder().to_owned(),
                id: format!("{SPACE}{}", id(space.id())),
                label: space.name().to_owned(),
                session: None,
                terminals: Vec::new(),
                worktree: None,
            };
            let mut place = None;
            for (index, tab) in space.tabs().iter().enumerate() {
                let (saved_here, addresses): (Vec<_>, Vec<_>) = tab
                    .terminals()
                    .into_iter()
                    .partition(|address| held.contains(*address));
                vouched.extend(saved_here);
                let members = addresses
                    .into_iter()
                    .filter_map(|address| records.iter().find(|record| record.address == address))
                    .filter(|record| assigned.insert(record.address.as_str()))
                    .collect::<Vec<_>>();
                if place.is_none() {
                    place = members.first().and_then(|record| projection::cwd(record));
                }
                let title = if tab.name().is_empty() {
                    (index + 1).to_string()
                } else {
                    tab.name().to_owned()
                };
                if let Some(terminal) = projection::terminal(
                    boot,
                    &format!("core:app-tab:{}", id(tab.id())),
                    &title,
                    &members,
                    urgency,
                ) {
                    workspace.terminals.push(terminal);
                }
            }
            if workspace.label.is_empty() {
                // Named for the folder its first terminal is in, so listed
                // under that folder's checkout too, not its space's folder's.
                let folder = place.as_deref().unwrap_or(space.folder());
                workspace.label = names.name(folder);
                if let Some(checkout) = checkouts.checkout(folder, Instant::now()) {
                    workspace.worktree = Some(checkout.worktree);
                    workspace.branch = checkout.branch;
                }
            }
            layout.workspaces.push(workspace);
        }
        let shown = records
            .iter()
            .filter(|record| {
                let address = record.address.as_str();
                assigned.contains(address)
                    || vouched.contains(address)
                    || !omitted.contains(address)
            })
            .cloned()
            .collect::<Vec<_>>();
        layout.working = projection::working(&shown);
        let unlisted = shown
            .into_iter()
            .filter(|record| !assigned.contains(record.address.as_str()))
            .collect::<Vec<_>>();
        layout
            .workspaces
            .extend(projection::project_kept(boot, &unlisted, kept).workspaces);
        layout
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

// The Herdr desktop keeps finished work visible above work in progress.
fn urgency(status: AgentStatus) -> u8 {
    match status {
        AgentStatus::Blocked => 4,
        AgentStatus::Done => 3,
        AgentStatus::Working => 2,
        AgentStatus::Idle => 1,
        AgentStatus::Unknown => 0,
    }
}
