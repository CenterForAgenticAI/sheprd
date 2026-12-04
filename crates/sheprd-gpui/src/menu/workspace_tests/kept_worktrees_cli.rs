//! A new worktree asked for with `sheprd worktree create --yes`: no dialog
//! opens, the made checkout lands in a workspace kept in the background,
//! and the caller hears what was made, or Git's refusal.

use super::kept_worktrees::{LINKED, NEW, window};
use crate::menu::{
    KeptAnswer, KeptCreated, KeptDone,
    workspace::{Ask, KeptLanding},
};
use gpui::TestAppContext;
use std::path::Path;

fn made(branch: &str) -> crate::Result<(Ask, String)> {
    Ok((
        Ask::Create {
            branch: branch.into(),
            base: "refs/heads/main".into(),
            label: None,
        },
        NEW.into(),
    ))
}

#[gpui::test]
fn a_creation_lands_in_the_background_and_answers_with_its_workspace(cx: &mut TestAppContext) {
    let (view, cx, id) = window(cx, LINKED, Some(true));
    let answer = KeptAnswer::default();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.focus_kept_workspace(&id, cx);
            view.kept_worktree_done.push(KeptDone::Checkout {
                request: "kept-cli-1".into(),
                landing: Box::new(KeptLanding::in_background(
                    view.endpoints[0].connection.target.clone(),
                    answer.clone(),
                    "lane",
                )),
                result: made("lane"),
            });
            view.poll_kept_worktree(window, cx);
        })
    });
    view.read_with(cx, |view, _| {
        let kept = view.kept_workspace_at(Path::new(NEW)).unwrap();
        assert_eq!(
            view.kept_in_front(),
            Some(id.as_str()),
            "the person's workspace stays in front"
        );
        assert!(view.menu.page.is_none());
        assert!(view.local_error.is_none());
        assert_eq!(
            answer.take(),
            Some(Ok(KeptCreated {
                host: view.endpoints[0].id.clone(),
                workspace: kept,
                path: NEW.into(),
                branch: "lane".into(),
            }))
        );
    });
    assert_eq!(answer.take(), None, "told once");
}

#[gpui::test]
fn a_refused_creation_answers_with_the_reason_and_leaves_the_window_alone(cx: &mut TestAppContext) {
    let (view, cx, _) = window(cx, LINKED, Some(true));
    let answer = KeptAnswer::default();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.kept_worktree_done.push(KeptDone::Checkout {
                request: "kept-cli-2".into(),
                landing: Box::new(KeptLanding::in_background(
                    view.endpoints[0].connection.target.clone(),
                    answer.clone(),
                    "lane",
                )),
                result: Err(crate::Error::InvalidBranchName),
            });
            view.poll_kept_worktree(window, cx);
        })
    });
    view.read_with(cx, |view, _| {
        assert!(view.kept_workspace_at(Path::new(NEW)).is_none());
        assert!(view.menu.error.is_none());
        assert!(view.local_error.is_none(), "the caller reports it");
    });
    assert_eq!(
        answer.take(),
        Some(Err(crate::Error::InvalidBranchName.to_string()))
    );
}

#[gpui::test]
fn a_creation_starts_without_opening_the_dialog(cx: &mut TestAppContext) {
    let (view, cx, id) = window(cx, LINKED, Some(true));
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let refused = view.create_kept_worktree_now(
                &id,
                Some("a..b".into()),
                None,
                None,
                KeptAnswer::default(),
                cx,
            );
            assert!(matches!(refused, Err(crate::Error::InvalidBranchName)));
            view.create_kept_worktree_now(
                &id,
                Some("lane".into()),
                Some("main"),
                None,
                KeptAnswer::default(),
                cx,
            )
            .unwrap();
            assert!(view.menu.page.is_none());
            assert!(
                view.menu.creation.is_none(),
                "no dialog creation is pending"
            );
        })
    });
}

/// The setup script of a creation without the dialog starts in a tab of the
/// new workspace without bringing that workspace to the front.
#[gpui::test]
fn its_setup_tab_starts_without_taking_the_front(cx: &mut TestAppContext) {
    let (view, cx, id) = window(cx, LINKED, Some(true));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.focus_kept_workspace(&id, cx);
            view.kept_worktree_done.push(KeptDone::Checkout {
                request: "kept-cli-3".into(),
                landing: Box::new(KeptLanding::in_background(
                    view.endpoints[0].connection.target.clone(),
                    KeptAnswer::default(),
                    "lane",
                )),
                result: made("lane"),
            });
            view.poll_kept_worktree(window, cx);
            let kept = view.kept_workspace_at(Path::new(NEW)).unwrap();
            view.start_in_kept_workspace(&kept, sheprd_backend::Spawn::default(), false, cx)
                .unwrap();
            assert_eq!(view.kept_in_front(), Some(id.as_str()));
            view.start_in_kept_workspace(&kept, sheprd_backend::Spawn::default(), true, cx)
                .unwrap();
            assert_eq!(
                view.kept_in_front(),
                Some(kept.as_str()),
                "a script asked for comes forward"
            );
        })
    });
}
