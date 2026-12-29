use super::*;
use crate::pull_request::{Cache, Origin, View};
use std::sync::Arc;

#[test]
fn ssh_kept_badge_and_counts_read_the_prefetch_input_without_h1_lookup() {
    let mut workspace = crate::session_model::of_snapshot(&layout_tests::snapshot(6))
        .workspaces
        .remove(4);
    workspace.keeper = sheprd_session::Keeper::App;
    workspace.cwd = "/remote/checkout".into();
    workspace.worktree.as_mut().unwrap().key = "/remote/repo/.git".into();
    let input = crate::pull_request::kept_input(&workspace, true).unwrap();
    let view = View {
        origin: Origin::Ssh("box".into()),
        login: "remote-account".into(),
    };
    let mut cache = Cache::default();
    cache.scope(
        (0, 0, String::new()),
        Arc::new("fixture".into()),
        &view.login,
        view.origin.clone(),
    );
    let mut pr = crate::pull_request::fixture().unwrap();
    pr.additions = 1730;
    pr.deletions = 31;
    cache.seed(input.clone(), pr, Instant::now());
    assert!(
        cache
            .peek(&view, input.repo_key.as_deref().unwrap(), &input.branch)
            .is_none(),
        "no secondary H1 lookup is seeded"
    );
    let marks = crate::teleport::Marks::detached();
    let theme = Theme::default();
    // A macro rather than a closure: each call borrows its own view and
    // workspace, which a closure's single inferred lifetime cannot express.
    macro_rules! badge {
        ($workspace:expr, $view:expr) => {
            workspace_badge(
                $workspace,
                Some((&cache, $view)),
                (None, ChangeCounts::PullRequest),
                (&marks, "ssh:box"),
                (None, false),
                &theme,
            )
        };
    }
    let found = badge!(&workspace, &view).unwrap();
    assert_eq!(found.pr.unwrap().number, "#8");
    let counts = found.counts.unwrap();
    assert_eq!(
        (counts.additions.as_str(), counts.deletions.as_str()),
        ("+1730", "-31")
    );
    for wrong in [
        View {
            origin: Origin::Local,
            ..view.clone()
        },
        View {
            origin: Origin::Ssh("other".into()),
            ..view.clone()
        },
        View {
            login: "other-account".into(),
            ..view.clone()
        },
    ] {
        assert!(badge!(&workspace, &wrong).is_none());
    }
    workspace.cwd = "/remote/other-checkout".into();
    assert!(
        badge!(&workspace, &view).is_none(),
        "another checkout cannot borrow the answer"
    );
}

#[test]
fn ssh_rows_show_the_pencil_and_only_confirmed_unopened_commits() {
    use crate::{sidebar::workspaces::workspace_badge_with_saved_pr, uncommitted::Source};
    use sheprd_remote_control::control::pull_requests::{
        AbsentPullRequest, PullRequests, UncommittedCheckout, UnopenedBranch,
    };

    let mut workspace = crate::session_model::of_snapshot(&layout_tests::snapshot(6))
        .workspaces
        .remove(4);
    workspace.keeper = sheprd_session::Keeper::App;
    let branch = workspace.branch.clone().unwrap();
    let mut report = PullRequests {
        boot_id: "boot".into(),
        absent: vec![AbsentPullRequest {
            workspace_id: workspace.id.clone(),
            cwd: workspace.cwd.clone(),
            branch: branch.clone(),
        }],
        ..Default::default()
    };
    let badge = |report: &PullRequests| {
        let source = Source::Reported(Some(Arc::new(report.clone())));
        workspace_badge_with_saved_pr(
            &workspace,
            None,
            None,
            (None, ChangeCounts::PullRequest, Some(&source)),
            (&crate::teleport::Marks::detached(), "ssh:box"),
            (None, false),
            &Theme::default(),
        )
    };
    assert!(badge(&report).is_none(), "a new branch alone needs no PR");
    report.uncommitted.push(UncommittedCheckout {
        workspace_id: workspace.id.clone(),
        cwd: workspace.cwd.clone(),
        branch: branch.clone(),
    });
    let staged = badge(&report).unwrap();
    assert!(staged.dirty && staged.pr.is_none());
    report.unopened.push(UnopenedBranch {
        workspace_id: workspace.id.clone(),
        cwd: workspace.cwd.clone(),
        branch: branch.clone(),
        commits: 1,
    });
    let both = badge(&report).unwrap();
    assert!(both.dirty);
    let mark = both.pr.unwrap();
    assert_eq!(mark.number, "+PR");
    assert!(mark.url.is_none());
    report.uncommitted.clear();
    assert!(!badge(&report).unwrap().dirty);
    report.unopened[0].branch = "other".into();
    assert!(badge(&report).is_none());
    report.unopened[0].branch = branch;
    report.unopened[0].cwd = "/another".into();
    assert!(badge(&report).is_none());
}
