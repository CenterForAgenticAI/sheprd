use super::*;
use sheprd_remote_control::control::pull_requests::UncommittedCheckout;
use std::{sync::Arc, time::Instant};

fn workspace() -> Workspace {
    let mut workspace =
        crate::session_model::of_snapshot(&crate::sidebar::layout_tests::snapshot(6))
            .workspaces
            .remove(4);
    workspace.cwd = "/checkout".into();
    workspace.branch = Some("feature".into());
    workspace
}

#[test]
fn a_local_checkout_reads_its_focused_answer_then_its_probe() {
    let workspace = workspace();
    let input = session_workspace_input(&workspace, &Origin::Local).unwrap();
    let status = crate::git::Status {
        additions: 0,
        deletions: 0,
        untracked: 1,
    };
    let git = crate::git::Git::fixture(input.clone(), status);
    assert_eq!(Source::Local(&git).of(&workspace), Some(true));

    // Another checkout is focused: this one's own probe answers.
    let other = crate::pull_request::Input {
        branch: "other".into(),
        ..input.clone()
    };
    let mut git = crate::git::Git::fixture(other, status);
    assert_eq!(Source::Local(&git).of(&workspace), None, "not probed yet");
    git.seed_probe(input, false, Instant::now());
    assert_eq!(Source::Local(&git).of(&workspace), Some(false));
}

#[test]
fn a_devices_checkout_reads_its_report() {
    let workspace = workspace();
    let mark = |cwd: &str, branch: &str| UncommittedCheckout {
        workspace_id: "w4".into(),
        cwd: cwd.into(),
        branch: branch.into(),
    };
    let report = |uncommitted| {
        Source::Reported(Some(Arc::new(PullRequests {
            boot_id: "boot".into(),
            uncommitted,
            ..PullRequests::default()
        })))
    };
    assert_eq!(
        report(vec![mark("/checkout", "feature")]).of(&workspace),
        Some(true)
    );
    // Listed only for another folder or branch: this one is clean.
    assert_eq!(
        report(vec![
            mark("/elsewhere", "feature"),
            mark("/checkout", "main")
        ])
        .of(&workspace),
        Some(false)
    );
    // No fresh report yet: nothing says.
    assert_eq!(Source::Reported(None).of(&workspace), None);
}
