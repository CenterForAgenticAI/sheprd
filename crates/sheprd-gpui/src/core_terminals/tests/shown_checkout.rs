//! The shown herdr-core pane's branch is read with the kept workspaces'
//! checkouts, in one batch, for the Git and pull request chips.

use crate::{
    browser::{Location, Store, TabId},
    core_terminals::{WORKSPACE, panes::Panes},
    sidebar::layout_tests::fixture_window,
};
use gpui::TestAppContext;
use sheprd_backend::{RunState, TerminalId, TerminalInfo};
use sheprd_client::protocol::AgentStatus;
use sheprd_vcs::git::Identity;
use std::path::PathBuf;

#[cfg(not(windows))]
const FOLDER: &str = "/src/app-feature";
#[cfg(not(windows))]
const KEY: &str = "/src/app/.git";
#[cfg(windows)]
const FOLDER: &str = r"C:\src\app-feature";
#[cfg(windows)]
const KEY: &str = r"C:\src\app\.git";

fn info(name: &str) -> TerminalInfo {
    TerminalInfo {
        agent: AgentStatus::Unknown,
        cwd: Some(PathBuf::from(FOLDER)),
        foreground: None,
        id: TerminalId::new(name).unwrap(),
        labels: Default::default(),
        name: None,
        reporter: None,
        state: RunState::Running,
        title: None,
    }
}

#[gpui::test]
fn the_shown_panes_branch_comes_from_the_shared_checkout_reader(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.live.snapshot = None;
        view.live.missing_installation = true;
        view
    });
    let tab: TabId = view.update(cx, |view, cx| {
        let scope = crate::browser::scope(&view.endpoints[0]);
        let id = TerminalId::new("t1").unwrap();
        let location = Location::core_terminal(Panes::single(id.clone()), false);
        let tab = Store::update(cx, |store| {
            store.open(scope, WORKSPACE, Some(location), None)
        })
        .unwrap();
        view.core_terminals
            .show_for_test(tab, Panes::single(id), false, vec![info("t1")]);
        view.core_terminals.checkouts.seed(
            FOLDER,
            Some(Identity {
                branch: Some("feature".into()),
                key: KEY.into(),
                label: "app".into(),
                linked: true,
                root: String::new(),
            }),
        );
        tab
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_browser_tab(tab, window, cx);
            view.core_terminals.shown = view.shown_core_pane(cx);
            // Its folder joins the batch, so the answer is kept.
            view.refresh_core_session(cx);
            let input = view.core_git_input().unwrap();
            assert_eq!(input.branch, "feature");
            assert_eq!(input.repo_key.as_deref(), Some(KEY));
            assert_eq!(input.checkout, None);
            // The shown core pane and kept workspace resolve to the exact same
            // canonical PR cache key so top-right titlebar and left sidebar
            // always read one PR status.
            let kept = view.kept_checkout_inputs();
            assert!(
                kept.iter().any(|(_, candidate)| candidate == &input),
                "kept workspace and shown core pane must share one cache input"
            );
            // An empty group still needs the workspace's current checkout.
            view.core_terminals.shown = None;
            view.refresh_core_session(cx);
            assert!(view.core_terminals.checkouts.get(FOLDER).is_some());
            // The persisted folder continues to drive metadata after last close.
            Store::update(cx, |store| store.close(tab));
            view.refresh_core_session(cx);
            assert!(view.core_terminals.checkouts.get(FOLDER).is_some());
        });
    });
}

#[gpui::test]
fn titlebar_and_sidebar_read_one_pr_status_for_a_shown_core_workspace(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.live.snapshot = None;
        view.live.missing_installation = true;
        view
    });
    let tab: TabId = view.update(cx, |view, cx| {
        let scope = crate::browser::scope(&view.endpoints[0]);
        let id = TerminalId::new("t1").unwrap();
        let location = Location::core_terminal(Panes::single(id.clone()), false);
        let tab = Store::update(cx, |store| {
            store.open(scope, WORKSPACE, Some(location), None)
        })
        .unwrap();
        view.core_terminals
            .show_for_test(tab, Panes::single(id), false, vec![info("t1")]);
        view.core_terminals.checkouts.seed(
            FOLDER,
            Some(Identity {
                branch: Some("feature".into()),
                key: KEY.into(),
                label: "app".into(),
                linked: true,
                root: String::new(),
            }),
        );
        tab
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_browser_tab(tab, window, cx);
            view.core_terminals.shown = view.shown_core_pane(cx);
            view.refresh_core_session(cx);
            let input = view.git_input().unwrap();
            assert_eq!(Some(&input), view.core_git_input().as_ref());
            view.git = crate::git::Git::fixture(input.clone(), crate::git::Status::default());

            let now = std::time::Instant::now();
            let pr = crate::pull_request::ready_stacked_fixture().unwrap();
            assert_eq!(pr.tone(), crate::pull_request::Tone::Ready);

            // Seed once through the kept workspace's key: both the top-right
            // titlebar (`git_checkout_status`) and the left sidebar
            // (`cached_workspace_pr` / `pr_view`) must read the exact same
            // Ready status from the single store.
            let kept = view.kept_checkout_inputs();
            let (_, kept_input) = kept
                .iter()
                .find(|(id, _)| id == WORKSPACE)
                .expect("kept workspace input");
            assert_eq!(kept_input, &input);
            view.seed_pr(kept_input.clone(), pr.clone(), now);

            let titlebar_tone = match view.git_checkout_status() {
                Some(crate::pull_request::CheckoutStatus::PullRequest(pr)) => Some(pr.tone()),
                _ => None,
            };
            let pr_view = view.endpoint_pr_view(0).unwrap();
            let workspace = view
                .sessions(0)
                .core
                .unwrap()
                .workspace(WORKSPACE)
                .unwrap()
                .clone();
            let sidebar_tone = view
                .cached_workspace_pr(&pr_view, &workspace)
                .map(|pr| pr.tone());
            assert_eq!(titlebar_tone, Some(crate::pull_request::Tone::Ready));
            assert_eq!(sidebar_tone, titlebar_tone);

            // Updating the PR state through one path updates both surfaces in lockstep.
            let mut merged = pr;
            merged.state = crate::pull_request::State::Merged;
            view.seed_pr(input, merged, now + std::time::Duration::from_secs(10));
            let titlebar_tone = match view.git_checkout_status() {
                Some(crate::pull_request::CheckoutStatus::PullRequest(pr)) => Some(pr.tone()),
                _ => None,
            };
            let sidebar_tone = view
                .cached_workspace_pr(&pr_view, &workspace)
                .map(|pr| pr.tone());
            assert_eq!(titlebar_tone, Some(crate::pull_request::Tone::Merged));
            assert_eq!(sidebar_tone, titlebar_tone);
        });
    });
}
