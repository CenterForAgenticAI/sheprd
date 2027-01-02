use super::*;
use crate::project_activity::{DORMANT_AFTER, now};
use std::path::Path;

/// w3 is the repository's main checkout; its linked worktrees w4 and w5
/// have been left alone for over a week.
fn older_window(
    cx: &mut gpui::TestAppContext,
) -> (Entity<SheprdWindow>, &mut gpui::VisualTestContext) {
    older_window_of(6, cx)
}

/// [`older_window`] with `count` workspaces; those past w5 are recent linked
/// worktrees of the same repository.
fn older_window_of(
    count: usize,
    cx: &mut gpui::TestAppContext,
) -> (Entity<SheprdWindow>, &mut gpui::VisualTestContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let old = now().saturating_sub(DORMANT_AFTER.as_secs() + 60);
    view.update(cx, |view, _| {
        let mut snap = snapshot(count);
        for index in 6..count {
            snap.workspaces[index].worktree = snap.workspaces[5].worktree.clone();
        }
        for (index, workspace) in snap.workspaces.iter_mut().enumerate() {
            workspace.new_workspace_cwd = format!("/older/w{index}");
            workspace.agent_status = AgentStatus::Idle;
        }
        view.live.status = crate::state::ConnectionStatus::Connected;
        view.live.local_daemon_peer = true;
        view.endpoints[0].connection.target = ConnectTarget::Local;
        view.live.snapshot = Some(Arc::new(snap));
        for index in 0..count {
            let touched = if (4..6).contains(&index) { old } else { now() };
            view.project_activity
                .seed(Path::new(&format!("/older/w{index}")), Some(touched));
        }
    });
    (view, cx)
}

fn listed(view: &Entity<SheprdWindow>, cx: &mut gpui::VisualTestContext) -> Vec<String> {
    view.update(cx, |view, cx| {
        view.sidebar_workspaces(cx)
            .into_iter()
            .map(|(_, id)| id)
            .collect()
    })
}

#[gpui::test]
fn shortcuts_skip_folded_worktrees_only_while_the_list_folds_them(cx: &mut gpui::TestAppContext) {
    let (view, cx) = older_window(cx);
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let key: &'static str = format!("older-local-older-shown:{REPO_KEY}").leak();
    assert!(cx.debug_bounds(key).is_some(), "the fold row is drawn");
    assert_eq!(listed(&view, cx), ["w0", "w1", "w2", "w3"]);

    // Opening the row lists them again, for the mouse and the shortcuts.
    let row = cx.debug_bounds(key).unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    assert_eq!(listed(&view, cx), ["w0", "w1", "w2", "w3", "w4", "w5"]);
    cx.simulate_click(row.center(), Modifiers::default());
    assert_eq!(listed(&view, cx), ["w0", "w1", "w2", "w3"]);

    // The compact rail draws every row, so its numbers count them all.
    view.update(cx, |view, _| view.sidebar_visible = false);
    assert_eq!(listed(&view, cx), ["w0", "w1", "w2", "w3", "w4", "w5"]);
}

#[gpui::test]
fn older_worktrees_keep_their_place_with_the_fold_turned_off(cx: &mut gpui::TestAppContext) {
    let (view, cx) = older_window_of(7, cx);
    let fold = format!("older-local-older-shown:{REPO_KEY}").leak();
    let mut draw = |fold_older: bool| {
        view.update(cx, |view, cx| {
            view.config.sidebar_style.fold_older_worktrees = fold_older;
            cx.notify();
        });
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
        (cx.debug_bounds(fold).is_some(), listed(&view, cx))
    };
    let order = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
    assert_eq!(draw(true), (true, order(&["w0", "w1", "w2", "w3", "w6"])));
    // The recent w6 stays behind the dormant w4 and w5, as the daemon lists it.
    let all = order(&["w0", "w1", "w2", "w3", "w4", "w5", "w6"]);
    assert_eq!(draw(false), (false, all));
}
