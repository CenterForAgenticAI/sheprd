use super::*;
use crate::config::LayoutMode;
use crate::project_activity::{DORMANT_AFTER, now};
use gpui::TestAppContext;
use std::path::Path;

fn local_snapshot_with_shared_and_dormant_paths() -> ClientShellSnapshot {
    let mut snap = snapshot(5);
    snap.focused_workspace_id = Some("w0".into());
    let paths = [
        "/dormant-shared",
        "/dormant-shared",
        "/dormant-idle",
        "/dormant-busy",
        "/recent",
    ];
    for (index, (workspace, path)) in snap.workspaces.iter_mut().zip(paths).enumerate() {
        workspace.new_workspace_cwd = path.into();
        workspace.worktree = None;
        workspace.agent_status = AgentStatus::Idle;
        workspace.focused = index == 0;
    }
    snap.workspaces[3].agent_status = AgentStatus::Working;
    snap
}

#[gpui::test]
fn native_spaces_and_hosted_groups_share_dormancy_and_shared_folder_activity(
    cx: &mut TestAppContext,
) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let current = now();
    let old = current.saturating_sub(DORMANT_AFTER.as_secs() + 60);
    let recent = current.saturating_sub(60);

    view.update(cx, |view, _| {
        view.live.status = crate::state::ConnectionStatus::Connected;
        view.live.local_daemon_peer = true;
        view.endpoints[0].connection.target = ConnectTarget::Local;
        view.live.snapshot = Some(Arc::new(local_snapshot_with_shared_and_dormant_paths()));
        view.project_activity
            .seed(Path::new("/dormant-shared"), Some(old));
        view.project_activity
            .seed(Path::new("/dormant-idle"), Some(old));
        view.project_activity
            .seed(Path::new("/dormant-busy"), Some(old));
        view.project_activity
            .seed(Path::new("/recent"), Some(recent));
    });

    // Every native Spaces layout draws cleanly and computes the same dormancy
    // without launching Git scans for a shared folder that has an active session.
    for mode in [
        LayoutMode::default(),
        LayoutMode::Minimal,
        LayoutMode::Orca,
        LayoutMode::Superset,
    ] {
        view.update(cx, |view, cx| {
            view.config.layout.mode = mode;
            cx.notify();
        });
        cx.draw(point(px(0.), px(0.)), size(px(1200.), px(800.)), |_, _| {
            gpui::Empty
        });
    }

    let expected = [false, false, true, false, false];
    view.update(cx, |view, cx| {
        let sessions = view.sidebar_sessions(0, cx);
        let merged = sessions.merged();
        let activity = view.device_activity(
            0,
            &view.endpoints[0],
            true,
            &merged,
            view.kept_in_front(),
            cx,
        );
        let native_dormant: Vec<bool> = merged
            .workspaces
            .iter()
            .enumerate()
            .map(|(index, ws)| activity.dormant(ws, false, index == 0, ws.status))
            .collect();
        assert_eq!(native_dormant, expected);

        // Repeat hosted_state refreshes as Moonframe does every two seconds.
        for _ in 0..3 {
            let state = view.hosted_state(cx);
            let hosted_ws: Vec<bool> = state.main["workspaces"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row["dormant"].as_bool().unwrap())
                .collect();
            let device_ws: Vec<bool> = state.main["devices"][0]["workspaces"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row["dormant"].as_bool().unwrap())
                .collect();
            assert_eq!(hosted_ws, expected);
            assert_eq!(device_ws, expected);
            assert!(
                !view
                    .project_activity
                    .is_scanning(Path::new("/dormant-shared")),
                "idle sibling sharing an active checkout must not start a Git read"
            );
            assert!(
                !view
                    .project_activity
                    .is_checked(Path::new("/dormant-shared"))
            );
            assert!(view.project_activity.is_checked(Path::new("/dormant-idle")));
        }

        // Focusing another checkout makes both sessions on the shared folder idle.
        let mut snap = (**view.live.snapshot.as_ref().unwrap()).clone();
        snap.focused_workspace_id = Some("w4".into());
        for (index, workspace) in snap.workspaces.iter_mut().enumerate() {
            workspace.focused = index == 4;
        }
        view.live.snapshot = Some(Arc::new(snap));
        view.project_activity
            .seed(Path::new("/dormant-shared"), Some(old));

        let state = view.hosted_state(cx);
        let hosted_ws: Vec<bool> = state.main["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["dormant"].as_bool().unwrap())
            .collect();
        assert_eq!(hosted_ws, [true, true, true, false, false]);
    });
}
