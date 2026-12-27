//! Starring a herdr-core agent from its tab's menu.

use super::commands::{id, window_with_split};
use crate::{
    agent_favorites::AgentFavorites,
    browser::scope,
    core_terminals::menu::{Action, Target},
};
use gpui::{TestAppContext, point, px};
use sheprd_client::protocol::AgentStatus;
use sheprd_session::{Agent, Session};

/// A tmux terminal, which favorites name without a core that answers.
const TMUX: &str = "tmux-00000000-0000-4000-8000-000000000001";

#[gpui::test]
fn a_tab_menu_stars_the_agent_in_its_tab(cx: &mut TestAppContext) {
    let (view, cx, tab) = window_with_split(cx, &["t1", TMUX]);
    let key = sheprd_remote_control::control::favorites::tmux_pane(TMUX);
    cx.update(|window, cx| {
        AgentFavorites::install(cx);
        view.update(cx, |view, cx| {
            let target = Target::Tab(tab);
            assert!(
                !view
                    .core_menu_actions(&target, cx)
                    .iter()
                    .any(|action| matches!(action, Action::Favorite { .. })),
                "a tab without an agent offers no star"
            );
            // The agent runs in the pane that is not in use.
            let session = Session {
                focused: None,
                workspaces: Vec::new(),
                agents: vec![Agent {
                    focused: false,
                    identity: Some("claude".into()),
                    name: "Claude".into(),
                    pane: id(TMUX).as_str().into(),
                    status: AgentStatus::Idle,
                    tab: tab.number().to_string(),
                    workspace: "cw1".into(),
                }],
            };
            let local = scope(&view.endpoints[0]);
            view.set_core_session(local, session);
            let device = view.endpoints[0].id.clone();
            for favorite in [false, true] {
                let row = Action::Favorite { favorite };
                assert_eq!(view.core_menu_actions(&target, cx)[2], row);
                view.open_core_menu(target.clone(), point(px(10.), px(10.)), window, cx);
                view.activate_core_menu(row, window, cx);
                view.agent_favorites = AgentFavorites::current(cx);
                assert_eq!(view.agent_favorites.contains(&device, &key), !favorite);
            }
        });
    });
}
