//! Asking for an alert when a Herdr 2 agent finishes, from its tab's menu.

use super::commands::{id, window_with_split};
use crate::{
    browser::scope,
    core_terminals::menu::{Action, Target},
    finish_alerts::{self, FinishAlerts},
};
use gpui::{TestAppContext, point, px};
use sheprd_client::protocol::AgentStatus;
use sheprd_session::{Agent, Session};
use std::time::{Duration, Instant};

/// A tmux terminal, whose agents need no core to answer.
const TMUX: &str = "tmux-00000000-0000-4000-8000-000000000001";

#[gpui::test]
fn a_tab_menu_watches_the_agent_in_its_tab(cx: &mut TestAppContext) {
    let (view, cx, tab) = window_with_split(cx, &["t1", TMUX]);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let session = |status| Session {
                focused: None,
                workspaces: Vec::new(),
                agents: vec![Agent {
                    focused: false,
                    identity: Some("claude".into()),
                    name: "Claude".into(),
                    pane: id(TMUX).as_str().into(),
                    status,
                    tab: tab.number().to_string(),
                    workspace: "cw1".into(),
                }],
            };
            let local = scope(&view.endpoints[0]);
            view.set_core_session(local.clone(), session(AgentStatus::Working));
            view.core_terminals.infos.set_tmux_available_for_test(true);
            let menu = Target::Tab(tab);
            let agent = finish_alerts::Target::agent(&view.core_tab_favorite(tab).unwrap());
            for waits in [false, true, false] {
                let row = Action::Alert { waits };
                assert_eq!(view.core_menu_actions(&menu, cx)[3], row);
                view.open_core_menu(menu.clone(), point(px(10.), px(10.)), window, cx);
                view.activate_core_menu(row, window, cx);
                assert_eq!(FinishAlerts::waits(cx, &agent), !waits);
            }

            let now = Instant::now();
            view.see_finish_alerts(now, cx);
            view.set_core_session(local, session(AgentStatus::Idle));
            view.see_finish_alerts(now, cx);
            assert!(FinishAlerts::waits(cx, &agent), "not settled yet");
            view.see_finish_alerts(now + Duration::from_secs(5), cx);
            assert!(!FinishAlerts::waits(cx, &agent));
            view.poll_finish_alerts(cx);
            assert!(view.menu.finish_alerts, "its card shows");
        });
    });
}
