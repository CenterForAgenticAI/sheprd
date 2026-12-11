//! Dragging rows of a host whose workspaces two keepers hold. The sidebar
//! lays them out as one list ([`crate::session_model::Sessions::merged`]), so
//! a worktree kept for Herdr 2 nests under its Herdr 1 checkout, and a drag
//! reorders that whole list: a row may land among the other keeper's rows.
//! Each keeper still orders only its own, so a drop sends each the move that
//! puts its rows in the new order ([`Landing::of`]), and the list's order is
//! saved on this computer to interleave the two by
//! ([`crate::session_model::Order`]).

use super::{MoveBlock, Plan};
use crate::config::WorkspaceGroups;
use sheprd_session::{Keeper, Workspace};

/// A drag's [`Plan`] over the laid-out list, its live rows first.
pub(in crate::sidebar) struct MixedPlan {
    plan: Plan,
    rows: Vec<Workspace>,
    live_len: usize,
    /// Each laid-out row's place in `rows`.
    of_row: Vec<usize>,
}

impl MixedPlan {
    /// `live` tells live rows from retained ones, which follow every live
    /// row and are never moved. `None` when the pressed row has nowhere to go.
    pub(in crate::sidebar) fn new(
        workspaces: &[Workspace],
        live: impl Fn(&Workspace) -> bool,
        roots: &WorkspaceGroups,
        workspace: &str,
    ) -> Option<Self> {
        let (alive, retained): (Vec<usize>, Vec<usize>) =
            (0..workspaces.len()).partition(|&index| live(&workspaces[index]));
        let live_len = alive.len();
        let order: Vec<usize> = alive.into_iter().chain(retained).collect();
        let mut of_row = vec![0; workspaces.len()];
        for (own, &index) in order.iter().enumerate() {
            of_row[index] = own;
        }
        let rows: Vec<Workspace> = order.iter().map(|&i| workspaces[i].clone()).collect();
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

    /// The live rows, in the order the list has them now.
    pub(in crate::sidebar) fn live(&self) -> &[Workspace] {
        &self.rows[..self.live_len]
    }

    /// The move each gap makes, as [`Plan::request`] gives it.
    pub(in crate::sidebar) fn requests(&self) -> Vec<Option<MoveBlock>> {
        (0..=self.plan.len())
            .map(|slot| self.plan.request(self.live(), slot))
            .collect()
    }

    /// The move that dropping the pressed row before `target` (after it with
    /// `after`) makes, as [`super::landing`] does for one list.
    pub(in crate::sidebar) fn landing(&self, target: &str, after: bool) -> Option<MoveBlock> {
        let index = self.rows.iter().position(|row| row.id == target)?;
        let unit = self.plan.unit_of(index)?;
        self.plan.request(self.live(), unit + usize::from(after))
    }

    /// The unit of each laid-out row, given as `(index, depth, _)` into the
    /// list the plan was made from.
    pub(in crate::sidebar) fn units(
        &self,
        entries: &[(usize, u8, Option<String>)],
    ) -> Vec<Option<usize>> {
        entries
            .iter()
            .map(|&(index, ..)| {
                let own = self.of_row.get(index)?;
                self.plan.unit_of(*own)
            })
            .collect()
    }
}

/// What dropping a row does: the list's new order, and each keeper's move.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::sidebar) struct Landing {
    /// The live rows' ids in their new order.
    pub(in crate::sidebar) order: Vec<String>,
    /// The move that puts Herdr 1's rows in the new order, if they moved.
    pub(in crate::sidebar) herdr_1: Option<MoveBlock>,
    /// The move that puts the app's rows in the new order, if they moved.
    pub(in crate::sidebar) app: Option<MoveBlock>,
}

impl Landing {
    /// `request` made against `live`, the live rows in the list's order.
    pub(in crate::sidebar) fn of(live: &[Workspace], request: &MoveBlock) -> Self {
        let moved = |row: &&Workspace| request.workspace_ids.contains(&row.id);
        let mut order: Vec<&Workspace> = live.iter().filter(|row| !moved(row)).collect();
        let at = (request.before.as_ref())
            .and_then(|before| order.iter().position(|row| &row.id == before))
            .unwrap_or(order.len());
        let block =
            (request.workspace_ids.iter()).filter_map(|id| live.iter().find(|row| &row.id == id));
        order.splice(at..at, block);
        let keeper_move = |keeper: Keeper| {
            let own = |rows: &mut dyn Iterator<Item = &Workspace>| -> Vec<String> {
                rows.filter(|row| row.keeper == keeper)
                    .map(|row| row.id.clone())
                    .collect()
            };
            let after = own(&mut order.iter().copied());
            if after == own(&mut live.iter()) {
                return None;
            }
            let workspace_ids: Vec<String> = (request.workspace_ids.iter())
                .filter(|id| after.contains(id))
                .cloned()
                .collect();
            let last = after.iter().rposition(|id| workspace_ids.contains(id))?;
            Some(MoveBlock {
                before: after.get(last + 1).cloned(),
                workspace_ids,
            })
        };
        Self {
            herdr_1: keeper_move(Keeper::Herdr1),
            app: keeper_move(Keeper::App),
            order: order.iter().map(|row| row.id.clone()).collect(),
        }
    }

    /// Whether the list holds rows of both keepers, so only the saved order
    /// can keep the new one.
    pub(in crate::sidebar) fn mixes(live: &[Workspace]) -> bool {
        let first = live.first().map(|row| row.keeper);
        live.iter().any(|row| Some(row.keeper) != first)
    }
}
