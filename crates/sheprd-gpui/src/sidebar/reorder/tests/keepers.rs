//! A host whose workspaces two keepers hold lays them out as one list, so a
//! worktree kept for Herdr 2 nests under its Herdr 1 checkout. Each keeper
//! still reorders only its own rows; a row carried under the other keeper's
//! row moves with it.

use super::*;
use crate::session_model::Sessions;
use crate::sidebar::workspaces::visible_workspace_rows;
use sheprd_session::Session;
use std::sync::Arc;

fn kept(id: &str, tree: Option<(&str, bool)>) -> Workspace {
    Workspace {
        keeper: Keeper::App,
        ..workspace(id, tree)
    }
}

/// Herdr 1 keeps `a`'s checkout and `b`; the app keeps a worktree of `a`
/// for Herdr 2, and `c`.
fn sessions() -> Sessions {
    let session = |workspaces| {
        Some(Arc::new(Session {
            workspaces,
            ..Session::default()
        }))
    };
    Sessions {
        births: Default::default(),
        marks: Default::default(),
        herdr_1: session(vec![
            workspace("a", Some(("repo-a", false))),
            workspace("b", None),
        ]),
        core: session(vec![
            kept("c", None),
            kept("a-tree", Some(("repo-a", true))),
        ]),
        core_answers: true,
    }
}

fn rows(workspaces: &[Workspace]) -> Vec<(&str, u8)> {
    visible_workspace_rows(workspaces, &Default::default(), &Default::default())
        .into_iter()
        .map(|(index, depth, _)| (workspaces[index].id.as_str(), depth))
        .collect()
}

#[test]
fn a_worktree_kept_for_herdr_2_nests_under_its_herdr_1_checkout() {
    let sessions = sessions();
    let merged = sessions.merged();
    assert_eq!(
        rows(&merged.workspaces),
        [("a", 0), ("a-tree", 1), ("b", 0), ("c", 0)]
    );
    let layout =
        crate::sidebar::reorder::keepers::Layout::of(&merged.workspaces, &Default::default());
    assert_eq!(
        layout.carried,
        [3].into(),
        "only the kept worktree hangs from another keeper's row"
    );
    assert_eq!(
        layout.anchors,
        [0, 1, 2, 0],
        "its checkout places its block"
    );
}

#[test]
fn a_herdr_1_worktree_nests_under_a_kept_checkout() {
    let mut sessions = sessions();
    sessions.herdr_1 = Some(Arc::new(Session {
        workspaces: vec![
            workspace("b", None),
            workspace("c-tree", Some(("repo-c", true))),
        ],
        ..Session::default()
    }));
    sessions.core = Some(Arc::new(Session {
        workspaces: vec![kept("c", Some(("repo-c", false)))],
        ..Session::default()
    }));
    let merged = sessions.merged();
    assert_eq!(
        rows(&merged.workspaces),
        [("b", 0), ("c", 0), ("c-tree", 1)]
    );
}

#[test]
fn a_drag_moves_its_keepers_rows_and_carries_the_others() {
    let sessions = sessions();
    let merged = sessions.merged();
    let workspaces = &merged.workspaces;
    let entries = visible_workspace_rows(workspaces, &Default::default(), &Default::default());
    let plan = KeeperPlan::new(
        workspaces,
        Keeper::Herdr1,
        <[_]>::len,
        &Default::default(),
        "a",
    )
    .unwrap();
    assert_eq!(plan.len(), 2, "Herdr 1's two rows");
    assert_eq!(
        plan.units(&entries),
        [Some(0), Some(0), Some(1), None],
        "the kept worktree moves with its checkout; the app's own row stays"
    );
    assert_eq!(
        plan.requests()[2],
        request(&["a"], None),
        "only Herdr 1's ids"
    );
    // The app's rows reorder among themselves, less the carried worktree.
    assert!(
        KeeperPlan::new(
            workspaces,
            Keeper::App,
            <[_]>::len,
            &Default::default(),
            "c"
        )
        .is_none(),
        "with the worktree carried, its lone row has nowhere to go"
    );
    let own =
        crate::sidebar::reorder::keepers::own_rows(workspaces, Keeper::App, &Default::default());
    assert_eq!(own.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(), ["c"]);
}

/// Herdr 1 rows `[b, c-tree]` and kept rows `[c, d]` show as
/// `[b, c, c-tree, d]`: `c-tree` places `c`'s block, so reordering the app's
/// rows cannot move it, and Herdr 1's drag carries it.
#[test]
fn a_block_moves_only_with_the_keeper_of_the_member_that_places_it() {
    let mut sessions = sessions();
    sessions.herdr_1 = Some(Arc::new(Session {
        workspaces: vec![
            workspace("b", None),
            workspace("c-tree", Some(("repo-c", true))),
        ],
        ..Session::default()
    }));
    sessions.core = Some(Arc::new(Session {
        workspaces: vec![kept("c", Some(("repo-c", false))), kept("d", None)],
        ..Session::default()
    }));
    let merged = sessions.merged();
    let workspaces = &merged.workspaces;
    assert_eq!(
        rows(workspaces),
        [("b", 0), ("c", 0), ("c-tree", 1), ("d", 0)]
    );
    let roots = Default::default();
    let own = crate::sidebar::reorder::keepers::own_rows(workspaces, Keeper::App, &roots);
    assert_eq!(own.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(), ["d"]);
    assert!(KeeperPlan::new(workspaces, Keeper::App, <[_]>::len, &roots, "c").is_none());
    assert!(KeeperPlan::new(workspaces, Keeper::App, <[_]>::len, &roots, "d").is_none());
    let plan = KeeperPlan::new(workspaces, Keeper::Herdr1, <[_]>::len, &roots, "b").unwrap();
    let entries = visible_workspace_rows(workspaces, &Default::default(), &roots);
    assert_eq!(plan.units(&entries), [Some(0), Some(1), Some(1), None]);
    assert_eq!(plan.requests()[2], request(&["b"], None));
    // Folded, the checkout still moves with the worktree that places it.
    let folded = visible_workspace_rows(workspaces, &["repo-c".to_owned()].into(), &roots);
    assert_eq!(plan.units(&folded), [Some(0), Some(1), None]);
}

/// Herdr 1 rows `[b, c1, c2, e]` and a kept checkout `c` show as
/// `[b, c, c1, c2, e]`. The group shows at its earliest worktree, so a move
/// past `e` takes both: one left behind would hold the group in place.
#[test]
fn a_group_moves_with_every_member_that_could_place_it() {
    let mut sessions = sessions();
    sessions.herdr_1 = Some(Arc::new(Session {
        workspaces: vec![
            workspace("b", None),
            workspace("c1", Some(("repo-c", true))),
            workspace("c2", Some(("repo-c", true))),
            workspace("e", None),
        ],
        ..Session::default()
    }));
    sessions.core = Some(Arc::new(Session {
        workspaces: vec![kept("c", Some(("repo-c", false)))],
        ..Session::default()
    }));
    let merged = sessions.merged();
    let workspaces = &merged.workspaces;
    assert_eq!(
        rows(workspaces),
        [("b", 0), ("c", 0), ("c1", 1), ("c2", 1), ("e", 0)]
    );
    let roots = Default::default();
    let own = crate::sidebar::reorder::keepers::own_rows(workspaces, Keeper::Herdr1, &roots);
    assert_eq!(
        own.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
        ["b", "c1", "c2", "e"]
    );
    let entries = visible_workspace_rows(workspaces, &Default::default(), &roots);
    for pressed in ["c1", "c2"] {
        let plan =
            KeeperPlan::new(workspaces, Keeper::Herdr1, <[_]>::len, &roots, pressed).unwrap();
        assert_eq!(plan.len(), 3, "{pressed}");
        assert_eq!(plan.dragged(), 1, "{pressed}");
        assert_eq!(
            plan.units(&entries),
            [Some(0), Some(1), Some(1), Some(1), Some(2)],
            "{pressed}: the checkout and both worktrees move as one"
        );
        assert_eq!(
            plan.requests()[3],
            request(&["c1", "c2"], None),
            "{pressed}: past `e`, both worktrees go"
        );
        // Dropped on a row, as a host's drag sends it, the same.
        assert_eq!(
            plan.landing("e", true),
            request(&["c1", "c2"], None),
            "{pressed}"
        );
    }
}
