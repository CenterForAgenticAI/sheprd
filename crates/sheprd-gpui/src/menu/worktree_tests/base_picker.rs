//! The branch form's Base dropdown: `HEAD` first and chosen, then every local
//! branch by name, each with its short hash; a creation from the form sends
//! the full commit shown.
use super::*;
use crate::{
    i18n::fl,
    menu::worktree_base::BasePicker,
    repo_items::{Bases, Commit, Tip},
};

const MAIN: &str = "1111111111111111111111111111111111111111";
const FEATURE: &str = "2222222222222222222222222222222222222222";
const MOVED: &str = "3333333333333333333333333333333333333333";

fn head(branch: &str) -> String {
    fl!("worktree-base-head", branch = branch)
}

fn commit(hash: &str) -> Commit {
    Commit::parse(hash).unwrap()
}

fn tip(name: &str, hash: &str) -> Tip {
    Tip {
        name: name.into(),
        commit: commit(hash),
    }
}

fn bases(feature: Option<&str>) -> Bases {
    Bases {
        head: Some(commit(MAIN)),
        head_branch: Some("main".into()),
        branches: feature
            .map(|hash| tip("feature", hash))
            .into_iter()
            .chain([tip("main", MAIN)])
            .collect(),
    }
}

/// Hand the open dialog a listing, as the reader would.
fn install(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext, bases: Bases) {
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let source = view.menu.worktree.as_mut().unwrap();
            assert_eq!(source.base.listed(Ok(bases)), None);
            cx.notify();
        })
    });
    draw(cx);
}

/// What the dropdown shows and what a creation from the form sends.
fn shown(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> (String, Option<String>) {
    cx.update(|_, cx| {
        let view = view.read(cx);
        let picker = &view.menu.worktree.as_ref().unwrap().base;
        (picker.label(), view.form_base())
    })
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).unwrap();
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    draw(cx);
}

#[gpui::test]
fn head_is_chosen_first_and_sends_its_full_commit(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    open_dialog(&view, cx, false, Tab::New);
    install(&view, cx, bases(Some(FEATURE)));
    assert_eq!(shown(&view, cx), (head("main"), Some(MAIN.into())));
    cx.update(|_, cx| {
        let picker = &view.read(cx).menu.worktree.as_ref().unwrap().base;
        assert_eq!(picker.commit().map(Commit::short), Some("1111111"));
    });
    assert!(cx.debug_bounds("worktree-base").is_some());
    assert!(cx.debug_bounds("worktree-base-list").is_none());
}

#[gpui::test]
fn clicking_lists_head_then_branches_and_picks_one(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    open_dialog(&view, cx, false, Tab::New);
    install(&view, cx, bases(Some(FEATURE)));
    click(cx, "worktree-base");
    assert!(cx.debug_bounds("worktree-base-list").is_some());
    for row in [
        "worktree-base-option-0",
        "worktree-base-option-1",
        "worktree-base-option-2",
    ] {
        assert!(cx.debug_bounds(row).is_some(), "{row}");
    }
    click(cx, "worktree-base-option-1");
    assert!(cx.debug_bounds("worktree-base-list").is_none());
    assert_eq!(shown(&view, cx), ("feature".into(), Some(FEATURE.into())));
    // The list floats over the dialog; picking from it keeps the dialog open.
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).menu.page,
            Some(Page::Dialog(WorkspaceAction::NewWorktree))
        );
    });
    // HEAD can be chosen again.
    click(cx, "worktree-base");
    click(cx, "worktree-base-option-0");
    assert_eq!(shown(&view, cx), (head("main"), Some(MAIN.into())));
}

#[gpui::test]
fn keys_open_move_through_and_pick_from_the_list(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    open_dialog(&view, cx, false, Tab::New);
    install(&view, cx, bases(Some(FEATURE)));
    let branch = cx.update(|_, cx| view.read(cx).menu.input.as_ref().unwrap().text.clone());
    let open = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        draw(cx);
        cx.debug_bounds("worktree-base-list").is_some()
    };
    cx.simulate_keystrokes("tab");
    cx.update(|window, cx| assert!(view.read(cx).worktree_base_focused(window)));
    cx.simulate_keystrokes("down");
    assert!(open(cx));
    cx.simulate_keystrokes("down down enter");
    assert!(!open(cx));
    assert_eq!(shown(&view, cx), ("main".into(), Some(MAIN.into())));
    // Space opens it and Escape closes only the list, not the dialog.
    cx.simulate_keystrokes("space");
    assert!(open(cx));
    cx.simulate_keystrokes("up enter");
    assert_eq!(shown(&view, cx), ("feature".into(), Some(FEATURE.into())));
    cx.simulate_keystrokes("space escape");
    assert!(!open(cx));
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).menu.page,
            Some(Page::Dialog(WorkspaceAction::NewWorktree))
        );
    });
    // Typing while the dropdown has focus never reaches the branch.
    cx.simulate_input("x");
    cx.update(|_, cx| assert_eq!(view.read(cx).menu.input.as_ref().unwrap().text, branch));
}

/// A branch that already exists is checked out as it is, so the dropdown is
/// disabled and says why.
#[gpui::test]
fn an_existing_branch_disables_the_base(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    open_dialog(&view, cx, false, Tab::New);
    install(&view, cx, bases(Some(FEATURE)));
    assert!(cx.debug_bounds("worktree-base-note").is_none());
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.menu.input = Some(crate::dialog_input::DialogInput::branch("feature".into()));
            cx.notify();
        })
    });
    draw(cx);
    assert!(cx.debug_bounds("worktree-base-note").is_some());
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).worktree_base_note().as_deref(),
            Some(fl!("worktree-base-branch-exists", branch = "feature")).as_deref()
        );
    });
    click(cx, "worktree-base");
    assert!(cx.debug_bounds("worktree-base-list").is_none());
}

/// Herdr 1 on another host has no branch reader here, so the dropdown keeps
/// what the daemon starts from and says so.
#[gpui::test]
fn a_remote_herdr_1_workspace_says_why_the_base_is_disabled(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    open_dialog(&view, cx, false, Tab::New);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.live.local_daemon_peer = false;
            view.menu.worktree.as_mut().unwrap().base = BasePicker::new(None, cx);
            view.list_worktree_bases(cx);
            assert_eq!(
                view.worktree_base_note().as_deref(),
                Some(fl!("worktree-base-remote-herdr-1", base = "HEAD")).as_deref()
            );
            assert_eq!(view.form_base(), None);
        })
    });
    draw(cx);
    assert!(cx.debug_bounds("worktree-base-note").is_some());
}

/// A picked row of a listing tab keeps its own base.
#[gpui::test]
fn a_listing_tab_ignores_the_forms_base(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    open_dialog(&view, cx, false, Tab::New);
    install(&view, cx, bases(Some(FEATURE)));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.select_worktree_tab(Tab::Branches, window, cx);
            assert_eq!(view.form_base(), None);
        })
    });
}

/// The chosen branch shows, and creates from, the commit of the latest
/// listing; one that has gone keeps the commit it showed.
#[gpui::test]
fn a_chosen_branch_follows_rereads_and_keeps_its_commit_once_gone(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut picker = BasePicker::new(None, cx);
        assert_eq!(picker.commit(), None);
        picker.want("feature".into());
        assert_eq!(picker.listed(Ok(bases(Some(FEATURE)))), None);
        assert_eq!(picker.commit(), Some(&commit(FEATURE)));
        picker.listed(Ok(bases(Some(MOVED))));
        assert_eq!(picker.commit(), Some(&commit(MOVED)));
        picker.listed(Ok(bases(None)));
        assert_eq!(picker.label(), "feature");
        assert_eq!(picker.commit(), Some(&commit(MOVED)));
        picker.listed(Err(crate::Error::StaleWorkspace));
        assert_eq!(picker.commit(), Some(&commit(MOVED)));

        // A branch a command asked for that is not there is reported.
        let mut picker = BasePicker::new(None, cx);
        picker.want("missing".into());
        assert_eq!(
            picker.listed(Ok(bases(Some(FEATURE)))),
            Some("missing".into())
        );
        assert_eq!(picker.commit(), Some(&commit(MAIN)));
    });
}

/// A linked checkout, created through its main checkout, starts from its
/// own branch, which is its `HEAD`.
#[gpui::test]
fn a_linked_checkouts_head_is_its_own_branch(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut picker = BasePicker::new(Some("feature".into()), cx);
        picker.listed(Ok(bases(Some(FEATURE))));
        assert_eq!(picker.label(), head("feature"));
        assert_eq!(picker.commit(), Some(&commit(FEATURE)));
    });
}

/// A failed listing disables the dropdown with the reason, and a creation
/// starts from what the daemon would have used.
#[gpui::test]
fn a_failed_listing_disables_the_base(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut picker = BasePicker::new(None, cx);
        picker.listed(Err(crate::Error::StaleWorkspace));
        assert_eq!(picker.commit(), None);
        assert_eq!(picker.label(), "HEAD");
    });
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    open_dialog(&view, cx, false, Tab::New);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let source = view.menu.worktree.as_mut().unwrap();
            source.base = BasePicker::new(None, cx);
            source.base.listed(Err(crate::Error::StaleWorkspace));
            assert!(view.worktree_base_note().is_some());
            assert_eq!(view.form_base(), None);
        })
    });
}

/// A base a command asked for holds creation until the listing chooses it,
/// so pressing Enter early never starts from `HEAD` instead.
#[gpui::test]
fn a_requested_base_holds_creation_until_it_is_listed(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    open_dialog(&view, cx, false, Tab::New);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let source = view.menu.worktree.as_mut().unwrap();
            source.base = BasePicker::new(None, cx);
            assert_eq!(source.base.want("feature".into()), None);
            assert!(view.worktree_base_pending());
            view.menu.error = None;
            view.submit_workspace_dialog(window, cx);
            assert!(view.menu.creation.is_none(), "nothing is created yet");
            assert!(view.menu.error.is_none(), "nothing was attempted");

            let picker = &mut view.menu.worktree.as_mut().unwrap().base;
            assert_eq!(picker.listed(Ok(bases(Some(FEATURE)))), None);
            assert!(!view.worktree_base_pending());
            assert_eq!(view.form_base().as_deref(), Some(FEATURE));
        })
    });

    // A listing that cannot come leaves HEAD chosen and says so.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let source = view.menu.worktree.as_mut().unwrap();
            source.base = BasePicker::new(None, cx);
            assert_eq!(source.base.want("feature".into()), None);
            assert_eq!(
                source.base.listed(Err(crate::Error::StaleWorkspace)),
                Some("feature".into())
            );
            assert!(!view.worktree_base_pending());
            let source = view.menu.worktree.as_mut().unwrap();
            source.base.listed(Err(crate::Error::StaleWorkspace));
            assert_eq!(source.base.want("main".into()), Some("main".into()));
        })
    });
}
