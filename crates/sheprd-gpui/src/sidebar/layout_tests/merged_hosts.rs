use super::*;

#[gpui::test]
fn merged_hosts_groups_multiple_hosts_under_one_project_and_toggles_cleanly(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.sidebar_style.merge_hosts = true;
        // Local checkout of `sheprd`.
        let local_snap = Arc::make_mut(
            view.live
                .snapshot
                .as_mut()
                .unwrap_or_else(|| panic!("missing local snapshot")),
        );
        local_snap.workspaces[0].label = "main".into();
        local_snap.workspaces[0].branch = Some("main".into());
        local_snap.workspaces[0].worktree = serde_json::from_value(serde_json::json!({
            "key": "/Users/me/sheprd/.git",
            "label": "sheprd",
            "is_linked_worktree": false,
        }))
        .unwrap_or_else(|e| panic!("worktree json failed: {e}"));
        local_snap.workspaces.truncate(1);

        // Remote checkout of the same `sheprd` repo on another machine.
        let mut remote = crate::endpoint::Endpoint::new(
            "ssh:studio".into(),
            "studio".into(),
            ConnectTarget::Ssh {
                target: "studio.invalid".into(),
                session: "default".into(),
            },
            true,
        );
        let mut remote_snap = local_snap.clone();
        remote_snap.workspaces[0].workspace_id = "w-remote".into();
        remote_snap.workspaces[0].label = "feat-remote".into();
        remote_snap.workspaces[0].branch = Some("feat/remote".into());
        remote_snap.workspaces[0].worktree = serde_json::from_value(serde_json::json!({
            "key": "/home/me/sheprd/.git",
            "label": "sheprd",
            "is_linked_worktree": true,
        }))
        .unwrap_or_else(|e| panic!("remote worktree json failed: {e}"));
        remote.live.snapshot = Some(Arc::new(remote_snap));
        view.endpoints.push(remote);
        view
    });

    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    // One unified project header replaces separate per-host headers, with both hosts' chips.
    assert!(
        cx.debug_bounds("merged-project-name:sheprd").is_some(),
        "expected unified project header for `sheprd`"
    );
    assert!(
        cx.debug_bounds("merged-chip-local-w0").is_some(),
        "expected Local host chip when project spans >1 host"
    );
    assert!(
        cx.debug_bounds("merged-chip-ssh:studio-w-remote").is_some(),
        "expected studio host chip for remote worktree"
    );
    assert!(
        cx.debug_bounds("host-ssh:studio").is_none(),
        "per-host header should be hidden while merge_hosts is enabled"
    );
    assert!(
        cx.debug_bounds("sidebar-merge-hosts").is_some(),
        "expected quick Merged toggle button in the Spaces heading"
    );

    // Turning merge_hosts off restores per-host headers immediately.
    view.update(cx, |view, cx| {
        view.config.sidebar_style.merge_hosts = false;
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(
        cx.debug_bounds("host-ssh:studio").is_some(),
        "expected per-host header after disabling merge_hosts"
    );
}
