use super::*;
use crate::{
    config::ChangeCounts,
    git::{Ahead, Counted, Git, Status},
    sidebar::workspaces::workspace_badge,
};
use std::time::Instant;

mod ssh_kept;

fn input(branch: &str) -> crate::pull_request::Input {
    crate::pull_request::Input {
        checkout: None,
        repo_key: Some(layout_tests::REPO_KEY.into()),
        branch: branch.into(),
    }
}

/// The row's counts as drawn, or `None` when it shows none.
fn counts(
    workspace: &sheprd_session::Workspace,
    cache: &crate::pull_request::Cache,
    git: &Git,
    mode: ChangeCounts,
) -> Option<(String, String)> {
    let marks = crate::teleport::Marks::detached();
    workspace_badge(
        workspace,
        Some((cache, &crate::pull_request::View::default())),
        (Some(git), mode),
        (&marks, crate::endpoint::LOCAL),
        (None, false),
        &Theme::default(),
    )?
    .counts
    .map(|counts| (counts.additions, counts.deletions))
}

#[test]
fn a_row_shows_only_the_change_counts_the_setting_picks() {
    let snapshot = crate::session_model::of_snapshot(&layout_tests::snapshot(6));
    let (child, head) = (&snapshot.workspaces[4], &snapshot.workspaces[3]);
    let now = Instant::now();
    let mut cache = crate::pull_request::Cache::default();
    let mut pr = crate::pull_request::fixture().unwrap();
    pr.additions = 1730;
    pr.deletions = 31;
    cache.seed(input("worktree/sidebar-child"), pr, now);
    let mut git = Git::default();
    let counted = |additions, deletions| Counted {
        lines: Status {
            additions,
            deletions,
            untracked: 0,
        },
        dirty: true,
    };
    git.seed_counts(input("worktree/sidebar-child"), counted(42, 7), now);
    // Untracked or binary changes alone have no lines to count: the dirty
    // mark shows them, and no `+0/-0` is drawn.
    git.seed_counts(input("develop"), counted(0, 0), now);

    let pull_request = Some(("+1730".to_owned(), "-31".to_owned()));
    let uncommitted = Some(("+42".to_owned(), "-7".to_owned()));
    assert_eq!(
        counts(child, &cache, &git, ChangeCounts::PullRequest),
        pull_request
    );
    assert_eq!(
        counts(child, &cache, &git, ChangeCounts::Local),
        uncommitted
    );
    assert_eq!(counts(head, &cache, &git, ChangeCounts::PullRequest), None);
    assert_eq!(counts(head, &cache, &git, ChangeCounts::Local), None);
    let marks = crate::teleport::Marks::detached();
    let badge = |workspace, git| {
        workspace_badge(
            workspace,
            None,
            (git, ChangeCounts::Local),
            (&marks, crate::endpoint::LOCAL),
            (None, false),
            &Theme::default(),
        )
    };
    assert!(badge(head, Some(&git)).unwrap().dirty);
    // A row on another device never reads this machine's Git answers, even
    // where its path and branch match a local checkout.
    assert!(badge(child, None).is_none());
    assert!(badge(head, None).is_none());
    // A checkout whose probe only knows it is dirty shows no local counts,
    // never the pull request's in their place.
    let mut git = Git::default();
    git.seed_probe(input("worktree/sidebar-child"), true, now);
    assert_eq!(counts(child, &cache, &git, ChangeCounts::Local), None);
}

/// The row's pull request slot as drawn, or `None` when it is empty.
fn pr_slot(
    workspace: &sheprd_session::Workspace,
    cache: &crate::pull_request::Cache,
    git: &Git,
) -> Option<String> {
    let marks = crate::teleport::Marks::detached();
    workspace_badge(
        workspace,
        Some((cache, &crate::pull_request::View::default())),
        (Some(git), ChangeCounts::PullRequest),
        (&marks, crate::endpoint::LOCAL),
        (None, false),
        &Theme::default(),
    )?
    .pr
    .map(|pr| pr.number)
}

fn ahead(head: &str) -> Ahead {
    Ahead {
        commits: 2,
        head: head.into(),
    }
}

#[test]
fn commits_without_a_pull_request_take_the_number_slot_once_a_lookup_finished() {
    let snapshot = crate::session_model::of_snapshot(&layout_tests::snapshot(6));
    let child = &snapshot.workspaces[4];
    let branch = input("worktree/sidebar-child");
    let now = Instant::now();
    let mut cache = crate::pull_request::Cache::default();
    let mut git = Git::default();
    git.seed_ahead(branch.clone(), ahead("tip"), now);
    assert_eq!(pr_slot(child, &cache, &git), None, "not looked up yet");
    cache.seed_none(branch.clone(), now);
    assert_eq!(pr_slot(child, &cache, &git).as_deref(), Some("+PR"));
    // Nothing ahead, as on a branch just cut or the default branch.
    assert_eq!(pr_slot(child, &cache, &Git::default()), None);
}

#[test]
fn the_tracked_folder_shows_counts_without_branch_metadata() {
    let mut workspace = crate::session_model::of_snapshot(&layout_tests::snapshot(1))
        .workspaces
        .remove(0);
    workspace.branch = None;
    workspace.worktree = None;
    workspace.cwd = std::env::temp_dir()
        .join("chrome-extension")
        .to_string_lossy()
        .into_owned();
    let git = Git::fixture(
        crate::pull_request::Input {
            checkout: Some(workspace.cwd.clone()),
            repo_key: None,
            branch: "main".into(),
        },
        Status {
            additions: 30,
            deletions: 51,
            untracked: 2,
        },
    );
    let marks = crate::teleport::Marks::detached();
    let badge = workspace_badge(
        &workspace,
        None,
        (Some(&git), ChangeCounts::Local),
        (&marks, crate::endpoint::LOCAL),
        (None, false),
        &Theme::default(),
    )
    .unwrap();
    let counts = badge.counts.unwrap();
    assert_eq!(
        (counts.additions.as_str(), counts.deletions.as_str()),
        ("+30", "-51")
    );
    assert!(badge.dirty);
}

/// Each session has its own focused row. A row whose own folder or lookup
/// key does not name the tracked checkout must not borrow its counts.
#[test]
fn a_project_without_metadata_never_borrows_another_checkouts_counts() {
    let mut workspace = crate::session_model::of_snapshot(&layout_tests::snapshot(1))
        .workspaces
        .remove(0);
    workspace.branch = None;
    workspace.worktree = None;
    workspace.cwd = "/projects/herdr-one".into();
    let git = Git::fixture(
        crate::pull_request::Input {
            checkout: Some("/projects/herdr-two".into()),
            repo_key: None,
            branch: "main".into(),
        },
        Status {
            additions: 42,
            deletions: 7,
            untracked: 0,
        },
    );
    let marks = crate::teleport::Marks::detached();
    let badge = workspace_badge(
        &workspace,
        None,
        (Some(&git), ChangeCounts::Local),
        (&marks, crate::endpoint::LOCAL),
        (None, false),
        &Theme::default(),
    );
    assert!(badge.is_none());
}

#[test]
fn a_directory_opened_project_keeps_local_counts_when_another_project_is_focused() {
    let mut workspace = crate::session_model::of_snapshot(&layout_tests::snapshot(1))
        .workspaces
        .remove(0);
    workspace.branch = Some("main".into());
    workspace.cwd = std::env::temp_dir()
        .join("chrome-extension")
        .to_string_lossy()
        .into_owned();
    workspace.worktree = None;
    let input = crate::pull_request::Input {
        checkout: Some(workspace.cwd.clone()),
        repo_key: None,
        branch: "main".into(),
    };
    let now = Instant::now();
    let mut git = Git::default();
    git.seed_counts(
        input,
        Counted {
            lines: Status {
                additions: 42,
                deletions: 7,
                untracked: 0,
            },
            dirty: true,
        },
        now,
    );
    let cache = crate::pull_request::Cache::default();

    assert_eq!(
        counts(&workspace, &cache, &git, ChangeCounts::Local),
        Some(("+42".into(), "-7".into()))
    );
    let marks = crate::teleport::Marks::detached();
    let badge = workspace_badge(
        &workspace,
        None,
        (Some(&git), ChangeCounts::Local),
        (&marks, crate::endpoint::LOCAL),
        (None, false),
        &Theme::default(),
    )
    .unwrap();
    assert!(badge.dirty);
}

#[test]
fn a_merged_pull_request_keeps_its_number_until_the_branch_moves_past_it() {
    let snapshot = crate::session_model::of_snapshot(&layout_tests::snapshot(6));
    let child = &snapshot.workspaces[4];
    let branch = input("worktree/sidebar-child");
    let now = Instant::now();
    let mut pr = crate::pull_request::fixture().unwrap();
    pr.state = crate::pull_request::State::Merged;
    pr.head_ref_oid = "merged".into();
    let number = format!("#{}", pr.number);
    let mut cache = crate::pull_request::Cache::default();
    cache.seed(branch.clone(), pr, now);
    let mut git = Git::default();
    git.seed_ahead(branch.clone(), ahead("merged"), now);
    assert_eq!(pr_slot(child, &cache, &git), Some(number));
    git.seed_ahead(branch, ahead("newer"), now);
    assert_eq!(pr_slot(child, &cache, &git).as_deref(), Some("+PR"));
    assert_eq!(
        counts(child, &cache, &git, ChangeCounts::PullRequest),
        None,
        "the merged pull request's counts do not describe the new commits"
    );
}

#[test]
fn a_moved_main_checkout_keeps_cached_counts_and_pr_when_unfocused() {
    let mut workspace = crate::session_model::of_snapshot(&layout_tests::snapshot(6))
        .workspaces
        .remove(3);
    assert!(!workspace.worktree.as_ref().unwrap().linked);
    let moved_dir = std::env::temp_dir()
        .join("moved-other-repo")
        .to_string_lossy()
        .into_owned();
    workspace.cwd = moved_dir.clone();
    workspace.branch = Some("feature".into());

    let moved_input = crate::pull_request::Input {
        checkout: Some(moved_dir),
        repo_key: None,
        branch: "feature".into(),
    };
    let original_input = input("feature");
    let now = Instant::now();

    let mut git = Git::default();
    git.seed_counts(
        moved_input.clone(),
        Counted {
            lines: Status {
                additions: 12,
                deletions: 3,
                untracked: 0,
            },
            dirty: true,
        },
        now,
    );

    // When only the original repository has a cached PR (e.g., another tab
    // stayed in the kept repository via Source::Repository), the row still
    // shows that PR while reading cached local counts from the moved cwd.
    let mut cache = crate::pull_request::Cache::default();
    let mut original_pr = crate::pull_request::fixture().unwrap();
    original_pr.number = 41;
    cache.seed(original_input, original_pr, now);

    let badge = workspace_badge(
        &workspace,
        Some((&cache, &crate::pull_request::View::default())),
        (Some(&git), ChangeCounts::Local),
        (&crate::teleport::Marks::detached(), crate::endpoint::LOCAL),
        (None, false),
        &Theme::default(),
    )
    .unwrap();
    assert!(badge.dirty);
    assert_eq!(badge.pr.as_ref().map(|pr| pr.number.as_str()), Some("#41"));
    let local_counts = badge.counts.as_ref().unwrap();
    assert_eq!(
        (
            local_counts.additions.as_str(),
            local_counts.deletions.as_str()
        ),
        ("+12", "-3")
    );

    // Once the moved repository itself has a cached PR, it takes precedence.
    let mut moved_pr = crate::pull_request::fixture().unwrap();
    moved_pr.number = 99;
    moved_pr.url = "https://github.com/example/other/pull/99".into();
    cache.seed(moved_input, moved_pr, now);
    assert_eq!(pr_slot(&workspace, &cache, &git).as_deref(), Some("#99"));
}
