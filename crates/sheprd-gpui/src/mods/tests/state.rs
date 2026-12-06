//! What mods read of the window's hosts and their workspaces.

use crate::sidebar::layout_tests::{fixture_window, snapshot};
use std::sync::Arc;

#[gpui::test]
fn another_hosts_workspace_keeps_the_focus_its_herdr_reports(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut remote = crate::endpoint::Endpoint::new(
                "ssh:test".into(),
                "Remote".into(),
                sheprd_client::ConnectTarget::Ssh {
                    target: "unused".into(),
                    session: "default".into(),
                },
                true,
            );
            let mut reported = snapshot(2);
            reported.focused_workspace_id = Some("w1".into());
            remote.live.snapshot = Some(Arc::new(reported));
            view.endpoints.push(remote);
            let state = view.mods_state(window, cx);
            let focused: Vec<_> = state
                .workspaces
                .iter()
                .filter(|workspace| workspace.host == "ssh:test" && workspace.focused)
                .map(|workspace| workspace.id.as_str())
                .collect();
            assert_eq!(focused, ["w1"]);
        })
    });
}

#[test]
fn an_agent_names_the_backend_running_its_pane() {
    use super::super::state::pane_backend;
    use sheprd_mods::Backend;
    use sheprd_session::Keeper;
    assert_eq!(pane_backend(Keeper::Herdr1, "w1-p2"), Backend::Herdr);
    assert_eq!(pane_backend(Keeper::App, "t3"), Backend::Core);
    let tmux = "tmux-00000000-0000-4000-8000-000000000001";
    assert_eq!(pane_backend(Keeper::App, tmux), Backend::Tmux);
}

#[gpui::test]
fn a_saved_tmux_tab_names_tmux_before_its_workspace_opens(cx: &mut gpui::TestAppContext) {
    use super::super::state::tab_backend;
    use crate::browser::{Location, Store, scope};
    use sheprd_mods::Backend;
    use sheprd_session::{Keeper, panes::Panes};
    let (view, cx) = cx.add_window_view(fixture_window);
    let tmux =
        sheprd_backend::TerminalId::new("tmux-00000000-0000-4000-8000-000000000001").unwrap();
    cx.update(|_, cx| {
        let scope = scope(&view.read(cx).endpoints[0]);
        let opened = |cx: &mut gpui::App, panes| {
            let location = Location::core_terminal(panes, false);
            Store::update(cx, |store| {
                store.open(scope.clone(), "w1", Some(location), None)
            })
            .unwrap()
            .number()
            .to_string()
        };
        let tmux_tab = opened(cx, Panes::single(tmux));
        let core_tab = opened(
            cx,
            Panes::single(sheprd_backend::TerminalId::new("t3").unwrap()),
        );
        let store = cx.try_global::<Store>();
        assert_eq!(tab_backend(store, Keeper::App, &tmux_tab), Backend::Tmux);
        assert_eq!(tab_backend(store, Keeper::App, &core_tab), Backend::Core);
        assert_eq!(
            tab_backend(store, Keeper::Herdr1, &tmux_tab),
            Backend::Herdr
        );
    });
}
