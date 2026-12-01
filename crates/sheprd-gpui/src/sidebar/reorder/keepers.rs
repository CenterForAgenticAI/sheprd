//! Dragging rows of a host whose workspaces two keepers hold. The sidebar
//! lays them out as one list ([`crate::session_model::Sessions::merged`]), so
//! a worktree kept for Herdr 2 nests under its Herdr 1 checkout, but each
//! keeper orders only its own workspaces. A drag therefore reorders the rows
//! of the pressed row's keeper, less those carried under another keeper's
//! row: those move with the row they hang from, where the layout puts them.

use super::{MoveBlock, Plan};
use crate::{config::WorkspaceGroups, sidebar::workspaces::visible_workspace_rows};
use sheprd_session::{Keeper, Workspace};
use std::collections::HashSet;

/// The rows laid out under a row another keeper holds, directly or under a
/// row that is itself carried.
pub(in crate::sidebar) fn carried(
    workspaces: &[Workspace],
    roots: &WorkspaceGroups,
) -> HashSet<usize> {
    let mut parents: Vec<(u8, usize, bool)> = Vec::new();
    let mut carried = HashSet::new();
    for (index, depth, _) in visible_workspace_rows(workspaces, &HashSet::new(), roots) {
        while parents.last().is_some_and(|&(above, ..)| above >= depth) {
            parents.pop();
        }
        let moved = parents.last().is_some_and(|&(_, parent, parent_carried)| {
            parent_carried || workspaces[parent].keeper != workspaces[index].keeper
        });
        if moved {
            carried.insert(index);
        }
        parents.push((depth, index, moved));
    }
    carried
}

/// `keeper`'s rows a drag reorders, in order, and each laid-out row's place
/// among them.
fn own(
    workspaces: &[Workspace],
    keeper: Keeper,
    roots: &WorkspaceGroups,
) -> (Vec<Workspace>, Vec<Option<usize>>) {
    let carried = carried(workspaces, roots);
    let mut rows = Vec::new();
    let of_row = workspaces
        .iter()
        .enumerate()
        .map(|(index, workspace)| {
            (workspace.keeper == keeper && !carried.contains(&index)).then(|| {
                rows.push(workspace.clone());
                rows.len() - 1
            })
        })
        .collect();
    (rows, of_row)
}

/// [`own`]'s rows alone, for a drag that only asks for its move.
pub(in crate::sidebar) fn own_rows(
    workspaces: &[Workspace],
    keeper: Keeper,
    roots: &WorkspaceGroups,
) -> Vec<Workspace> {
    own(workspaces, keeper, roots).0
}

/// A drag's [`Plan`] over its keeper's rows, read against the laid-out list.
pub(in crate::sidebar) struct KeeperPlan {
    plan: Plan,
    rows: Vec<Workspace>,
    live_len: usize,
    of_row: Vec<Option<usize>>,
}

impl KeeperPlan {
    /// `live_len` counts the live rows among the keeper's, which retained
    /// projects follow. `None` when the pressed row has nowhere to go.
    pub(in crate::sidebar) fn new(
        workspaces: &[Workspace],
        keeper: Keeper,
        live_len: impl FnOnce(&[Workspace]) -> usize,
        roots: &WorkspaceGroups,
        workspace: &str,
    ) -> Option<Self> {
        let (rows, of_row) = own(workspaces, keeper, roots);
        let live_len = live_len(&rows);
        let plan = Plan::new(&rows, live_len, roots, workspace)?;
        Some(Self {
            plan,
            rows,
            live_len,
            of_row,
        })
    }

    pub(in crate::sidebar) fn len(&self) -> usize {
        self.plan.len()
    }

    pub(in crate::sidebar) fn dragged(&self) -> usize {
        self.plan.dragged()
    }

    /// The move each gap makes, as [`Plan::request`] gives it.
    pub(in crate::sidebar) fn requests(&self) -> Vec<Option<MoveBlock>> {
        (0..=self.plan.len())
            .map(|slot| self.plan.request(&self.rows[..self.live_len], slot))
            .collect()
    }

    /// The unit of each laid-out row, given as `(index, depth, _)` into the
    /// list the plan was made from. A row the plan does not reorder, of the
    /// other keeper or carried under its row, moves with the row it hangs
    /// from.
    pub(in crate::sidebar) fn units(
        &self,
        entries: &[(usize, u8, Option<String>)],
    ) -> Vec<Option<usize>> {
        let mut parents: Vec<(u8, Option<usize>)> = Vec::new();
        entries
            .iter()
            .map(|&(index, depth, _)| {
                while parents.last().is_some_and(|&(above, _)| above >= depth) {
                    parents.pop();
                }
                let unit = match self.of_row.get(index).copied().flatten() {
                    Some(own) => self.plan.unit_of(own),
                    None => parents.last().and_then(|&(_, unit)| unit),
                };
                parents.push((depth, unit));
                unit
            })
            .collect()
    }
}
