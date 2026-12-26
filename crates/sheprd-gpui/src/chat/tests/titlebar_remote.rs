//! A remote device's checkout shows its pull request and pencil in the top
//! bar, read-only, from the device's report: the same answers its sidebar
//! row and the chat's right pane give.

use super::{
    overlay::{attach_with, open},
    *,
};
use crate::{
    config::HeaderLayout,
    pull_request::{State, Tone},
    remote::host_pull_requests::HostPullRequests,
};
use gpui::TestAppContext;
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::pull_requests::{
    PullRequests, UncommittedCheckout, WorkspacePullRequest,
};

#[gpui::test]
fn a_remote_checkout_shows_its_pull_request_and_pencil_in_the_top_bar(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(
        cx,
        ConnectTarget::Ssh {
            target: "me@studio".into(),
            session: "default".into(),
        },
    );
    let (endpoint_id, boot_id, workspace_id, cwd) = view.update(cx, |view, _| {
        view.config.header_layout = HeaderLayout::TwoRows;
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let ws = &mut snapshot.workspaces[0];
        // SSH origins require a POSIX repository key even when tests run on Windows.
        ws.worktree.as_mut().unwrap().key = "/fixture/agent-launcher/.git".into();
        ws.branch = Some("fix-ci".into());
        (
            view.endpoints[0].id.clone(),
            snapshot.boot_id.clone(),
            ws.workspace_id.clone(),
            ws.new_workspace_cwd.clone(),
        )
    });
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, "Done.")]),
        cx,
    );
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    };
    draw(cx);
    assert!(
        cx.debug_bounds("titlebar-remote-pr").is_none(),
        "no report yet"
    );

    view.update(cx, |view, cx| {
        HostPullRequests::seed(
            cx,
            &endpoint_id,
            PullRequests {
                boot_id: boot_id.clone(),
                entries: vec![WorkspacePullRequest {
                    workspace_id: workspace_id.clone(),
                    cwd: cwd.clone(),
                    branch: "fix-ci".into(),
                    number: 42,
                    url: "https://github.com/acme/api/pull/42".into(),
                    tone: Tone::Attention,
                    title: "Fix checks".into(),
                    state: State::Open,
                    details: None,
                    facts: None,
                    head_oid: String::new(),
                }],
                uncommitted: vec![UncommittedCheckout {
                    workspace_id: workspace_id.clone(),
                    cwd: cwd.clone(),
                    branch: "fix-ci".into(),
                }],
                ..PullRequests::default()
            },
        );
        assert!(view.apply_reported_pull_requests(cx));
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("titlebar-remote-pr").is_some());
    assert!(cx.debug_bounds("titlebar-git-pr-link").is_some());
    assert!(cx.debug_bounds("titlebar-remote-dirty").is_some());
    // No Git control: its actions run only on this computer's checkouts.
    assert!(cx.debug_bounds("titlebar-git").is_none());

    // One header row keeps the number too, even beside the right pane.
    view.update(cx, |view, cx| {
        view.config.header_layout = HeaderLayout::OneRow;
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("titlebar-git-pr-link").is_some());
}
