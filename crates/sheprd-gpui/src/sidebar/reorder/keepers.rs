//! Dragging rows of a host whose workspaces two keepers hold. The sidebar
//! lays them out as one list ([`crate::session_model::Sessions::merged`]), so
//! a worktree kept for Herdr 2 nests under its Herdr 1 checkout, but each
//! keeper orders only its own workspaces. A drag therefore reorders the rows
//! of the pressed row's keeper, less those carried under another keeper's
//! row, which move with the row they hang from. A top-level block belongs to
//! the keeper of the member that places it, its anchor: a Herdr 1 worktree
//! listed under a kept checkout places that checkout's block, so Herdr 1's
//! drag moves the block and the app's cannot.

use super::{MoveBlock, Plan};
use crate::{config::WorkspaceGroups, sidebar::workspaces::visible_workspace_rows};
use sheprd_session::{Keeper, Workspace};
use std::collections::HashSet;

/// How the merged list lays out each row, for a drag of one keeper's rows.
pub(in crate::sidebar) struct Layout {
    /// Rows laid out under a row another keeper holds, directly or under a
    /// row that is itself carried.
    pub(in crate::sidebar) carried: HashSet<usize>,
    /// Each row's top-level block's anchor: the member whose place in the
    /// list puts the block where it is, as a repository group shows at its
    /// earliest member. Only the anchor's keeper can move the block.
    pub(in crate::sidebar) anchors: Vec<usize>,
    /// Rows that could place their block: its head and its repository's
    /// members right under it. The block shows at the earliest of them, so a
    /// move of the anchor's keeper takes along those it holds, or one left
    /// behind keeps the block where it was.
    pub(in crate::sidebar) holders: HashSet<usize>,
}

impl Layout {
    pub(in crate::sidebar) fn of(workspaces: &[Workspace], roots: &WorkspaceGroups) -> Self {
        let rows = visible_workspace_rows(workspaces, &HashSet::new(), roots);
        let mut parents: Vec<(u8, usize, bool)> = Vec::new();
        let mut carried = HashSet::new();
        for &(index, depth, _) in &rows {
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
        let mut anchors: Vec<usize> = (0..workspaces.len()).collect();
        let mut holders = HashSet::new();
        let key = |index: usize| workspaces[index].worktree.as_ref().map(|tree| &tree.key);
        // Each top-level row with the rows under it.
        for block in rows.chunk_by(|_, &(_, depth, _)| depth > 0) {
            let head = block[0].0;
            // A group shows at its earliest member; a folder hub at its own
            // repository's, whatever its child projects.
            let placing: Vec<usize> = block
                .iter()
                .filter(|&&(index, depth, _)| {
                    index == head || (depth == 1 && key(head).is_some() && key(index) == key(head))
                })
                .map(|&(index, ..)| index)
                .collect();
            let anchor = placing.iter().copied().min().unwrap_or(head);
            for &(index, ..) in block {
                anchors[index] = anchor;
            }
            holders.extend(placing);
        }
        Self {
            carried,
            anchors,
            holders,
        }
    }

    /// Whether a drag of `keeper`'s rows reorders `index`: its own row,
    /// in a block it places, and not carried under the other keeper's row
    /// unless it could place that block.
    fn reorders(&self, workspaces: &[Workspace], keeper: Keeper, index: usize) -> bool {
        let anchor = self.anchors[index];
        workspaces[index].keeper == keeper
            && workspaces[anchor].keeper == keeper
            && (self.holders.contains(&index) || !self.carried.contains(&index))
    }
}

/// `keeper`'s rows a drag reorders, in order, each laid-out row's place
/// among them, and the layout they were read from.
fn own(
    workspaces: &[Workspace],
    keeper: Keeper,
    roots: &WorkspaceGroups,
) -> (Vec<Workspace>, Vec<Option<usize>>, Layout) {
    let layout = Layout::of(workspaces, roots);
    let mut rows = Vec::new();
    let of_row = workspaces
        .iter()
        .enumerate()
        .map(|(index, workspace)| {
            layout.reorders(workspaces, keeper, index).then(|| {
                rows.push(workspace.clone());
                rows.len() - 1
            })
        })
        .collect();
    (rows, of_row, layout)
}

/// [`own`]'s rows alone.
#[cfg(test)]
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
    anchors: Vec<usize>,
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
        let (rows, of_row, layout) = own(workspaces, keeper, roots);
        let live_len = live_len(&rows);
        // Rows of one laid-out block move as one, though this keeper's own
        // list may set them apart: worktrees under the other keeper's
        // checkout, which would hold the block where one was left.
        let laid_out: Vec<usize> = of_row
            .iter()
            .enumerate()
            .filter_map(|(index, own)| own.map(|_| index))
            .collect();
        let plan = Plan::new(&rows, live_len, roots, workspace)?.tied(|own| {
            laid_out
                .get(own)
                .and_then(|&index| layout.anchors.get(index).copied())
        })?;
        Some(Self {
            plan,
            rows,
            live_len,
            of_row,
            anchors: layout.anchors,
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

    /// The move that dropping the pressed row before `target` (after it with
    /// `after`) makes, as [`super::landing`] does for one keeper's list.
    pub(in crate::sidebar) fn landing(&self, target: &str, after: bool) -> Option<MoveBlock> {
        let index = self.rows.iter().position(|row| row.id == target)?;
        let unit = self.plan.unit_of(index)?;
        self.plan
            .request(&self.rows[..self.live_len], unit + usize::from(after))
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
                let own = |index: usize| self.of_row.get(index).copied().flatten();
                let unit = match own(index) {
                    Some(own) => self.plan.unit_of(own),
                    // A head the other keeper's member places moves with
                    // that member, folded under it or not, when the drag
                    // moves blocks rather than one group's children.
                    None if depth == 0 && !self.plan.children => self
                        .anchors
                        .get(index)
                        .and_then(|&anchor| own(anchor))
                        .and_then(|own| self.plan.unit_of(own)),
                    None => parents.last().and_then(|&(_, unit)| unit),
                };
                parents.push((depth, unit));
                unit
            })
            .collect()
    }
}
