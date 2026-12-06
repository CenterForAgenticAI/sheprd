#![allow(clippy::unwrap_used)]
use super::*;
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_client::protocol::ClientShellSnapshot;
use std::sync::Arc;

/// A repository's Git directory under `root`, as a worktree's key names it.
fn repo(root: &Path) -> String {
    let key = root.join("repo").join(".git");
    std::fs::create_dir_all(key.join("worktrees")).unwrap();
    key.to_string_lossy().into_owned()
}

fn path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn only_checkouts_gone_from_a_repository_still_present_count_as_removed() {
    let root = tempfile::tempdir().unwrap();
    let key = repo(root.path());
    let present = root.path().join("present");
    std::fs::create_dir(&present).unwrap();
    // A row saved below the checkout's root, whose parent went with it.
    let removed = root.path().join("lane").join("src");
    // A checkout Git still lists, as when its volume is not mounted.
    let unmounted = root.path().join("volume").join("checkout");
    let registration = Path::new(&key).join("worktrees").join("checkout");
    std::fs::create_dir(&registration).unwrap();
    std::fs::write(
        registration.join("gitdir"),
        format!("{}\n", unmounted.join(".git").display()),
    )
    .unwrap();
    let missing_repo = path(&root.path().join("gone").join(".git"));
    assert_eq!(
        removed_checkouts(vec![
            (path(&present), key.clone()),
            (path(&removed), key.clone()),
            (path(&unmounted.join("src")), key.clone()),
            (path(&root.path().join("elsewhere")), missing_repo),
        ]),
        vec![path(&removed)]
    );
}

fn closed_workspace(cwd: &str, key: &str) -> sheprd_session::Workspace {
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
            key: key.into(),
            label: "repo".into(),
            linked: true,
        }),
    }
}

fn fixture(
    window: &mut gpui::Window,
    cx: &mut Context<SheprdWindow>,
    cwd: &str,
    key: &str,
) -> SheprdWindow {
    let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
    let mut snapshot: ClientShellSnapshot = serde_json::from_str(include_str!(
        "../../../../../sheprd-protocol/tests/fixtures/endpoint-snapshot-v1.json"
    ))
    .unwrap();
    snapshot.workspaces[0].new_workspace_cwd = cwd.to_owned();
    snapshot.workspaces[0].worktree.as_mut().unwrap().key = key.to_owned();
    view.live.snapshot = Some(Arc::new(snapshot));
    view
}

fn window<'a>(
    cx: &'a mut TestAppContext,
    cwd: &str,
    key: &str,
) -> (Entity<SheprdWindow>, &'a mut VisualTestContext) {
    let (cwd, key) = (cwd.to_owned(), key.to_owned());
    cx.add_window_view(move |window, cx| fixture(window, cx, &cwd, &key))
}

fn local_scope(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Scope {
    view.read_with(cx, |view, _| {
        crate::browser::scope(&view.endpoints[view.selected_endpoint])
    })
}

/// Drops every workspace from the selected endpoint's snapshot, as the
/// daemon does once a removal closes it.
fn close_all(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| view.update(cx, close_all_in));
}

fn close_all_in(view: &mut SheprdWindow, cx: &mut Context<SheprdWindow>) {
    let mut snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
    snapshot.workspaces.clear();
    snapshot.tabs.clear();
    snapshot.panes.clear();
    view.live.snapshot = Some(Arc::new(snapshot));
    view.forget_closed_workspaces(cx);
}

#[gpui::test]
fn a_worktree_the_app_removed_leaves_no_row(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let key = repo(root.path());
    let checkout = path(&root.path().join("merged"));
    std::fs::create_dir(&checkout).unwrap();
    let (view, cx) = window(cx, &checkout, &key);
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
    let key = repo(root.path());
    let checkout = path(&root.path().join("cli"));
    let (view, cx) = window(cx, &checkout, &key);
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
    let key = repo(root.path());
    let live = path(&root.path().join("live"));
    let present = path(&root.path().join("present"));
    let removed = path(&root.path().join("removed"));
    std::fs::create_dir(&present).unwrap();
    let (view, cx) = window(cx, &live, &key);
    let scope = local_scope(&view, cx);
    cx.update(|_, cx| {
        Store::update(cx, |store| {
            for cwd in [&present, &removed] {
                store.remember_closed_project(&scope, "old", &closed_workspace(cwd, &key), None);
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

#[gpui::test]
fn a_worktree_the_app_removed_leaves_no_row_in_any_window(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let key = repo(root.path());
    let checkout = path(&root.path().join("merged"));
    std::fs::create_dir(&checkout).unwrap();
    let windows: Vec<_> = (0..2)
        .map(|_| {
            let (checkout, key) = (checkout.clone(), key.clone());
            cx.add_window(move |window, cx| fixture(window, cx, &checkout, &key))
        })
        .collect();
    for handle in &windows {
        handle
            .update(cx, |view, _, cx| view.forget_closed_workspaces(cx))
            .unwrap();
    }
    let scope = windows[0]
        .update(cx, |view, _, _| {
            crate::browser::scope(&view.endpoints[view.selected_endpoint])
        })
        .unwrap();
    // A phone's close marks the workspace once, in the shared store.
    cx.update(|cx| {
        Store::update(cx, |store| {
            store.mark_closing_herdr_workspaces(&scope, &["w1".into()])
        })
    });
    // The first window to see it go clears the mark; the second must not
    // keep the row either.
    for handle in &windows {
        handle
            .update(cx, |view, _, cx| close_all_in(view, cx))
            .unwrap();
    }
    cx.run_until_parked();
    cx.update(|cx| {
        Store::update(cx, |store| {
            assert_eq!(store.closed_projects(&scope).count(), 0)
        });
    });
}

#[test]
fn a_recheck_waits_out_the_rest_of_its_interval() {
    let now = Instant::now();
    assert_eq!(Recheck::default().wait(now), None);
    let recheck = Recheck {
        last: Some(now),
        next: None,
    };
    assert_eq!(recheck.wait(now), Some(RECHECK_EVERY));
    let later = now + Duration::from_secs(4);
    assert_eq!(
        recheck.wait(later),
        Some(RECHECK_EVERY - Duration::from_secs(4))
    );
    assert_eq!(recheck.wait(now + RECHECK_EVERY), None);
}

/// A new session for the same snapshot, as any change on the daemon gives.
fn touch_session(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
            view.live.snapshot = Some(Arc::new(snapshot));
            view.forget_closed_workspaces(cx);
        })
    });
}

fn retained(scope: &Scope, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        Store::update(cx, |store| {
            store
                .closed_projects(scope)
                .map(|project| project.cwd.clone())
                .collect()
        })
    })
}

#[gpui::test]
fn checkouts_removed_while_the_app_runs_are_dropped_on_the_next_session_change(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let key = repo(root.path());
    let live = path(&root.path().join("live"));
    let first = path(&root.path().join("first"));
    let second = path(&root.path().join("second"));
    for folder in [&first, &second] {
        std::fs::create_dir(folder).unwrap();
    }
    let (view, cx) = window(cx, &live, &key);
    let scope = local_scope(&view, cx);
    cx.update(|_, cx| view.update(cx, |view, cx| view.forget_closed_workspaces(cx)));
    cx.update(|_, cx| {
        Store::update(cx, |store| {
            for cwd in [&first, &second] {
                store.remember_closed_project(&scope, "old", &closed_workspace(cwd, &key), None);
            }
        })
    });
    cx.run_until_parked();
    // `git worktree remove` in a terminal closes no workspace.
    std::fs::remove_dir(&first).unwrap();
    touch_session(&view, cx);
    cx.run_until_parked();
    assert_eq!(retained(&scope, cx), vec![second.clone()]);

    // A second removal right after waits out the interval, then goes.
    std::fs::remove_dir(&second).unwrap();
    touch_session(&view, cx);
    cx.run_until_parked();
    assert_eq!(retained(&scope, cx), vec![second.clone()]);
    cx.executor().advance_clock(RECHECK_EVERY);
    cx.run_until_parked();
    assert!(retained(&scope, cx).is_empty());
}

#[test]
fn only_a_sooner_recheck_replaces_the_one_waited_for() {
    let now = Instant::now();
    assert!(Recheck::default().sooner(now));
    let recheck = Recheck {
        last: Some(now),
        next: Some(now + POLL_EVERY),
    };
    assert!(recheck.sooner(now + RECHECK_EVERY));
    assert!(!recheck.sooner(now + POLL_EVERY));
}

#[gpui::test]
fn a_window_in_front_drops_removed_checkouts_without_any_session_change(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let key = repo(root.path());
    let live = path(&root.path().join("live"));
    let removed = path(&root.path().join("removed"));
    std::fs::create_dir(&removed).unwrap();
    let (view, cx) = window(cx, &live, &key);
    let scope = local_scope(&view, cx);
    cx.update(|_, cx| view.update(cx, |view, cx| view.forget_closed_workspaces(cx)));
    cx.update(|_, cx| {
        Store::update(cx, |store| {
            store.remember_closed_project(&scope, "old", &closed_workspace(&removed, &key), None);
        })
    });
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.active = true;
            view.recheck_removed_closed_projects(cx);
        })
    });
    cx.run_until_parked();
    assert_eq!(retained(&scope, cx), vec![removed.clone()]);
    // A plain shell in one of the window's own terminals removes it.
    std::fs::remove_dir(&removed).unwrap();
    cx.executor().advance_clock(POLL_EVERY);
    cx.run_until_parked();
    assert!(retained(&scope, cx).is_empty());
}
