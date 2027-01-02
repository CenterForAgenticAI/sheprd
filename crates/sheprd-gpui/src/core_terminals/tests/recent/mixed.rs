use super::*;
use crate::{SheprdWindow, window::MockPeer};
use gpui::{Entity, VisualTestContext};
use serde_json::json;
use sheprd_client::protocol::AgentStatus;
use sheprd_client::protocol::{FrameData, PaneSurfaceFrame};
use std::sync::Arc;

const TMUX: &str = "tmux-00000000-0000-4000-8000-000000000001";

fn mixed(
    cx: &mut TestAppContext,
) -> (
    Entity<SheprdWindow>,
    &mut VisualTestContext,
    crate::browser::TabId,
    MockPeer,
) {
    let peer = MockPeer::welcoming(
        &["pane.focus", "workspace.focus", "client_shell.surface.set"],
        &["surface_interest", "presentation_effects_fence"],
    );
    let (view, cx, tab) = window_with_split(cx, &["t1", "t2"]);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let target = view.endpoints[0].connection.target.clone();
            peer.prepare(view, cx);
            view.endpoints[0].connection.target = target;
            view.live.supports_surface = true;
            view.endpoints[0].request_surface_for_test();
            view.endpoints[0].live = view.live.clone();
            *view.endpoints[0].connection.inbox.lock().unwrap() = view.live.clone();
            window.focus(&view.focus, cx);
            view.observe_recent_focus(window, cx);
            view.show_core_pane(tab, &id("t1"), window, cx);
            view.observe_recent_focus(window, cx);
            assert!(view.input_ready());
        })
    });
    (view, cx, tab, peer)
}

fn finish(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let snapshot = view.live.snapshot.as_ref().unwrap();
            let revision = snapshot.revision;
            let size = view.options.surface_size;
            view.live.surface = Some(Arc::new(PaneSurfaceFrame {
                boot_id: snapshot.boot_id.clone(),
                projection_revision: revision,
                surface_revision: 1,
                frame: FrameData {
                    width: size.cols,
                    height: size.rows,
                    cells: vec![],
                    cursor: None,
                    hyperlinks: vec![],
                    graphics: vec![],
                },
                panes: vec![],
                splits: vec![],
                popup: None,
                graphics: Default::default(),
            }));
            let activation = view.live.activation.as_mut().unwrap();
            activation.revision = Some(revision);
            activation.focus = None;
            assert!(view.input_ready());
            *view.endpoints[0].connection.inbox.lock().unwrap() = view.live.clone();
            view.observe_recent_focus(window, cx);
        })
    });
}

fn request(peer: &mut MockPeer) -> serde_json::Value {
    let request = peer.request();
    let id = request["id"].as_str().unwrap();
    peer.respond("boot-v1", id, &json!({"id": id, "result": {"type":"ok"}}));
    request
}

#[gpui::test]
fn a_focused_core_shell_does_not_link_to_the_background_herdr_pane(cx: &mut TestAppContext) {
    let (view, cx, _, _peer) = mixed(cx);
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert_eq!(
            view.live
                .snapshot
                .as_ref()
                .unwrap()
                .focused_pane_id
                .as_deref(),
            Some("w1:p1")
        );
        assert_eq!(
            view.focused_link_pane(window, cx).as_deref(),
            Some("core:t1")
        );
    });
}

#[gpui::test]
fn core_and_herdr_panes_share_a_toggle_and_preserve_keyboard_focus(cx: &mut TestAppContext) {
    let (view, cx, tab, mut peer) = mixed(cx);
    run(&view, cx, Command::RecentPane);
    let focus = request(&mut peer);
    assert_eq!(focus["method"], "pane.focus");
    assert_eq!(focus["params"]["pane_id"], "w1:p1");
    finish(&view, cx);
    run(&view, cx, Command::RecentPane);
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert_eq!(view.core_command_pane(window, cx), Some((tab, id("t1"))));
        assert_eq!(
            view.group_shown(view.active_group().unwrap(), cx),
            Shown::Page(tab)
        );
    });
}

fn second_workspace(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            let mut workspace = snapshot.workspaces[0].clone();
            workspace.workspace_id = "w2".into();
            workspace.active_tab_id = "w2:t2".into();
            snapshot.workspaces.push(workspace);
            let mut tab = snapshot.tabs[0].clone();
            tab.tab_id = "w2:t2".into();
            tab.workspace_id = "w2".into();
            snapshot.tabs.push(tab);
            let mut pane = snapshot.panes[0].clone();
            pane.pane_id = "w2:p2".into();
            pane.tab_id = "w2:t2".into();
            pane.workspace_id = "w2".into();
            snapshot.panes.push(pane);
            let layout = view.ensure_layout().unwrap();
            layout.follow_terminal(layout.active());
            window.focus(&view.focus, cx);
            view.observe_recent_focus(window, cx);
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.focused_workspace_id = Some("w2".into());
            snapshot.focused_tab_id = Some("w2:t2".into());
            snapshot.focused_pane_id = Some("w2:p2".into());
            view.observe_recent_focus(window, cx);
        })
    });
}

#[gpui::test]
fn pane_link_waits_for_the_workspace_and_restores_the_named_split(cx: &mut TestAppContext) {
    let (view, cx, tab) = window_with_split(cx, &["t1", "t2"]);
    second_workspace(&view, cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            // Only the saved layout knows this tab, with t1 active by default.
            view.core_terminals.tabs.remove(&tab);
            let target = crate::chat::screen_link::target("sheprd://chat/t2").unwrap();
            view.open_place(None, &target, window, cx);
            view.reveal_linked_pane(window, cx);
            assert_eq!(view.browser_key().unwrap().1, "w2");
            assert!(view.focus.is_focused(window));
            let focus = view.pending_navigation.take();
            assert_eq!(focus, Some(crate::NavigationTarget::Workspace("w1".into())));
            view.live.activation = Some(crate::state::SurfaceActivation {
                request: "link".into(),
                boot: "boot-v1".into(),
                revision: None,
                failed: false,
                focus,
                active: true,
            });
            view.reveal_linked_pane(window, cx);
            assert!(view.core_terminals.pending_link.is_some());
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.focused_workspace_id = Some("w1".into());
            snapshot.focused_tab_id = Some("w1:t1".into());
            snapshot.focused_pane_id = Some("w1:p1".into());
            let activation = view.live.activation.as_mut().unwrap();
            activation.revision = Some(7);
            activation.focus = None;
            // Reuse the fixture's scripted views rather than starting a backend.
            view.load_core_tab(tab, cx);
            assert_eq!(view.core_tab_active_terminal(tab), Some(id("t1")));
            view.sync_core_tabs(window, cx);
            view.reveal_linked_pane(window, cx);
            assert_eq!(
                view.group_shown(view.active_group().unwrap(), cx),
                Shown::Page(tab)
            );
            assert_eq!(view.core_command_pane(window, cx), Some((tab, id("t2"))));
        })
    });
}

#[gpui::test]
fn a_finished_alert_opens_the_split_of_a_tab_not_loaded_yet(cx: &mut TestAppContext) {
    use crate::finish_alerts::FinishAlerts;
    use sheprd_session::{Agent, Session};
    let (view, cx, tab) = window_with_split(cx, &["t1", TMUX]);
    second_workspace(&view, cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let local = crate::browser::scope(&view.endpoints[0]);
            let session = |status| Session {
                focused: None,
                workspaces: Vec::new(),
                agents: vec![Agent {
                    focused: false,
                    identity: Some("claude".into()),
                    name: "Claude".into(),
                    pane: TMUX.into(),
                    status,
                    tab: tab.number().to_string(),
                    workspace: "w1".into(),
                }],
            };
            view.live.status = crate::state::ConnectionStatus::Connected;
            view.core_terminals.infos.set_tmux_available_for_test(true);
            let listed = vec![super::super::reported_names::shell(TMUX)];
            view.core_terminals.infos.list_for_test(listed);
            view.set_core_session(local.clone(), session(AgentStatus::Working));
            let target = view.terminal_target(tab, &id(TMUX)).unwrap();
            view.set_finish_alert(target.clone(), true, cx);
            view.set_core_session(local, session(AgentStatus::Idle));
            let now = std::time::Instant::now();
            for step in 0..8 {
                let at = now + std::time::Duration::from_millis(500) * step;
                view.see_finish_alerts(at, cx);
            }
            assert!(FinishAlerts::holds(cx, &target) && !FinishAlerts::waits(cx, &target));

            // Only the saved layout knows this tab, with t1 active by default.
            view.core_terminals.tabs.remove(&tab);
            view.open_finish_alert(&target, window, cx);
            let link = view.core_terminals.pending_link.as_ref();
            assert!(link.is_some(), "the split waits for its workspace");
            assert!(!FinishAlerts::holds(cx, &target));
        })
    });
}

#[gpui::test]
fn a_legacy_workspace_link_waits_for_the_snapshot_but_not_a_reconnect(cx: &mut TestAppContext) {
    let (view, cx, _) = window_with_split(cx, &["t1", "t2"]);
    second_workspace(&view, cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.supports_surface = false;
            assert!(view.show_local_core_terminal(&id("t2"), window, cx));
            view.pending_navigation = None;
            view.reveal_linked_pane(window, cx);
            assert!(view.core_terminals.pending_link.is_some());
            view.selection_epoch += 1;
            view.reveal_linked_pane(window, cx);
            assert!(view.core_terminals.pending_link.is_none());
        })
    });
}

#[gpui::test]
fn a_newer_navigation_cancels_a_waiting_pane_link(cx: &mut TestAppContext) {
    let (view, cx, tab) = window_with_split(cx, &["t1", "t2"]);
    second_workspace(&view, cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.show_local_core_terminal(&id("t2"), window, cx));
            assert!(view.core_terminals.pending_link.is_some());
            view.pending_navigation = Some(crate::NavigationTarget::Pane("w2:p2".into()));
            view.reveal_linked_pane(window, cx);
            assert!(view.core_terminals.pending_link.is_none());
            assert_eq!(view.core_tab_active_terminal(tab), Some(id("t1")));
        })
    });
}

#[gpui::test]
fn coalesced_workspace_completion_cannot_confirm_a_core_pane_never_shown(cx: &mut TestAppContext) {
    let (view, cx, tab, mut peer) = mixed(cx);
    second_workspace(&view, cx);
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        view.update(cx, |view, _| {
            let size = view.options.surface_size;
            let surface = Arc::make_mut(view.live.surface.as_mut().unwrap());
            (surface.frame.width, surface.frame.height) = (size.cols, size.rows);
            *view.endpoints[0].connection.inbox.lock().unwrap() = view.live.clone();
        });
        let view = view.read(cx);
        assert!(
            view.input_ready(),
            "the second workspace has a coherent surface"
        );
        assert_eq!(view.browser_key().unwrap().1, "w2");
        assert!(view.recent_core_panes(cx).contains(&(
            crate::core_terminals::recent::RecentCorePane::Tab {
                tab,
                terminal: id("t1"),
            },
            true,
        )));
    });
    run(&view, cx, Command::RecentPaneReverse);
    let workspace = request(&mut peer);
    assert_eq!(workspace["method"], "workspace.focus");
    assert_eq!(workspace["params"]["workspace_id"], "w1");
    finish(&view, cx);
    cx.update(|window, cx| {
        assert_eq!(view.read(cx).browser_key().unwrap().1, "w2");
        assert_eq!(view.read(cx).core_command_pane(window, cx), None);
    });
    run(&view, cx, Command::RecentPane);
    assert_eq!(request(&mut peer)["method"], "client_shell.surface.set");
    let focus = request(&mut peer);
    assert_eq!(focus["method"], "pane.focus");
    assert_eq!(focus["params"]["pane_id"], "w1:p1");
}

#[gpui::test]
fn an_inaccessible_core_workspace_is_skipped_for_a_reachable_mru_pane(cx: &mut TestAppContext) {
    let (view, cx, tab, mut peer) = mixed(cx);
    run(&view, cx, Command::FocusRight);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.observe_recent_panes(cx);
            assert!(Store::update(cx, |store| store.move_to_workspace(tab, "gone-workspace")));
        })
    });
    run(&view, cx, Command::RecentPane);
    let focus = request(&mut peer);
    assert_eq!(focus["method"], "pane.focus");
    assert_eq!(focus["params"]["pane_id"], "w1:p1");
}
