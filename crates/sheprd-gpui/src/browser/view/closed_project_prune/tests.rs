#![allow(clippy::unwrap_used)]
use super::*;
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_client::protocol::ClientShellSnapshot;
use std::sync::Arc;

#[test]
fn only_checkouts_missing_under_an_existing_folder_count_as_removed() {
    let root = tempfile::tempdir().unwrap();
    let present = root.path().join("present");
    std::fs::create_dir(&present).unwrap();
    let removed = root.path().join("removed");
    let unmounted = root.path().join("volume").join("checkout");
    let path = |path: &Path| path.to_string_lossy().into_owned();
    assert_eq!(
        removed_checkouts(vec![path(&present), path(&removed), path(&unmounted)]),
        vec![path(&removed)]
    );
}

fn closed_workspace(cwd: &str) -> sheprd_session::Workspace {
    sheprd_session::Workspace {
        ahead_behind: None,
        branch: Some("feature".into()),
        cwd: cwd.into(),
        custom_label: false,
        id: "w_old".into(),
        keeper: sheprd_session::Keeper::Herdr1,
        label: "feature".into(),
        status: sheprd_client::protocol::AgentStatus::Idle,
        tabs: Vec::new(),
        tokens: Vec::new(),
        worktree: Some(sheprd_session::Worktree {
            key: "/work/repo/.git".into(),
            label: "repo".into(),
            linked: true,
        }),
    }
}

fn window<'a>(
    cx: &'a mut TestAppContext,
    cwd: &str,
) -> (Entity<SheprdWindow>, &'a mut VisualTestContext) {
    let cwd = cwd.to_owned();
    cx.add_window_view(move |window, cx| {
        let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
        let mut snapshot: ClientShellSnapshot = serde_json::from_str(include_str!(
            "../../../../../sheprd-protocol/tests/fixtures/endpoint-snapshot-v1.json"
        ))
        .unwrap();
        snapshot.workspaces[0].new_workspace_cwd = cwd;
        view.live.snapshot = Some(Arc::new(snapshot));
        view
    })
}

fn local_scope(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Scope {
    view.read_with(cx, |view, _| {
        crate::browser::scope(&view.endpoints[view.selected_endpoint])
    })
}

/// Drops every workspace from the selected endpoint's snapshot, as the
/// daemon does once a removal closes it.
fn close_all(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let mut snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
            snapshot.workspaces.clear();
            snapshot.tabs.clear();
            snapshot.panes.clear();
            view.live.snapshot = Some(Arc::new(snapshot));
            view.forget_closed_workspaces(cx);
        });
    });
}

#[gpui::test]
fn a_worktree_the_app_removed_leaves_no_row(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let checkout = root.path().join("merged").to_string_lossy().into_owned();
    std::fs::create_dir(&checkout).unwrap();
    let (view, cx) = window(cx, &checkout);
    let scope = local_scope(&view, cx);
    cx.update(|_, cx| view.update(cx, |view, cx| view.forget_closed_workspaces(cx)));
    // Merged cleanup marks the workspace when it sends `worktree.remove`.
    cx.update(|_, cx| {
        Store::update(cx, |store| {
            store.mark_closing_herdr_workspaces(&scope, &["w1".into()])
        })
    });
    close_all(&view, cx);
    cx.run_until_parked();
    cx.update(|_, cx| {
        Store::update(cx, |store| {
            assert_eq!(store.closed_projects(&scope).count(), 0)
        });
    });
}

#[gpui::test]
fn a_worktree_removed_outside_the_app_is_dropped_once_its_folder_is_gone(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let checkout = root.path().join("cli").to_string_lossy().into_owned();
    let (view, cx) = window(cx, &checkout);
    let scope = local_scope(&view, cx);
    cx.update(|_, cx| view.update(cx, |view, cx| view.forget_closed_workspaces(cx)));
    // `herdr worktree remove` deletes the folder before the workspace goes.
    close_all(&view, cx);
    cx.run_until_parked();
    cx.update(|_, cx| {
        Store::update(cx, |store| {
            assert_eq!(store.closed_projects(&scope).count(), 0)
        });
    });
}

#[gpui::test]
fn rows_kept_from_earlier_sessions_are_pruned_when_the_daemon_is_first_seen(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let live = root.path().join("live").to_string_lossy().into_owned();
    let present = root.path().join("present").to_string_lossy().into_owned();
    let removed = root.path().join("removed").to_string_lossy().into_owned();
    std::fs::create_dir(&present).unwrap();
    let (view, cx) = window(cx, &live);
    let scope = local_scope(&view, cx);
    cx.update(|_, cx| {
        Store::update(cx, |store| {
            for cwd in [&present, &removed] {
                store.remember_closed_project(&scope, "old", &closed_workspace(cwd), None);
            }
        })
    });
    cx.update(|_, cx| view.update(cx, |view, cx| view.forget_closed_workspaces(cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        Store::update(cx, |store| {
            let left: Vec<_> = store
                .closed_projects(&scope)
                .map(|project| project.cwd.clone())
                .collect();
            assert_eq!(left, vec![present.clone()]);
        });
    });
}
