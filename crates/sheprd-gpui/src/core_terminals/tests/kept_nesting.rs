//! A worktree kept for Herdr 2 lists under its repository's Herdr 1
//! checkout, as a Herdr 1 worktree does, and folds with it.

use crate::{
    SheprdWindow,
    sidebar::layout_tests::{REPO_KEY, SidebarFixture, fixture_window, snapshot},
};
use gpui::{Entity, TestAppContext, VisualTestContext, prelude::*};
use sheprd_vcs::git::Identity;
use std::{path::Path, sync::Arc};

#[cfg(not(windows))]
const FOLDER: &str = "/fixture/trees/kept-feature";
#[cfg(windows)]
const FOLDER: &str = r"C:\fixture\trees\kept-feature";

/// Herdr 1's `w3` is the repository's checkout, with worktrees `w4` and
/// `w5` and an unrelated `w6` after them; the app keeps another worktree.
fn window(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext, String) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| fixture_window(window, cx));
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    let id = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut snapshot = snapshot(7);
            snapshot.focused_workspace_id = Some("w0".into());
            view.live.snapshot = Some(Arc::new(snapshot));
            view.core_terminals.checkouts.seed(
                FOLDER,
                Some(Identity {
                    branch: Some("kept-feature".into()),
                    key: REPO_KEY.into(),
                    label: "agent-launcher".into(),
                    linked: true,
                    root: String::new(),
                }),
            );
            let location = super::kept_workspaces::core_tab("t1");
            view.open_kept_workspace(None, Path::new(FOLDER), location, window, cx)
        })
    });
    (view, cx, id.unwrap())
}

fn listed(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, cx| {
        view.sidebar_workspaces(cx)
            .into_iter()
            .map(|(_, id)| id)
            .collect()
    })
}

#[gpui::test]
fn a_kept_worktree_lists_under_its_herdr_1_checkout(cx: &mut TestAppContext) {
    let (view, cx, id) = window(cx);
    assert_eq!(
        listed(&view, cx),
        ["w0", "w1", "w2", "w3", "w4", "w5", id.as_str(), "w6"],
        "after the checkout's own worktrees, before the next repository"
    );
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.sidebar_fold_key(&id, cx),
            None,
            "a child, not the group's head"
        );
        assert_eq!(view.sidebar_fold_key("w3", cx).as_deref(), Some(REPO_KEY));
    });
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.collapsed_repos.insert(REPO_KEY.to_owned());
        })
    });
    assert_eq!(
        listed(&view, cx),
        ["w0", "w1", "w2", "w3", "w6"],
        "folding the checkout hides the kept worktree too"
    );
}
