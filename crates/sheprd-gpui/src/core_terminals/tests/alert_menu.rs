//! Asking for an alert when a Herdr 2 agent finishes, from its tab's menu.

use super::{
    commands::{id, window_with_split},
    reported_names::shell,
};
use crate::{
    SheprdWindow,
    browser::scope,
    core_terminals::{
        Host,
        menu::{Action, Target},
    },
    finish_alerts::{Asked, FinishAlerts},
};
use gpui::{Context, TestAppContext, point, px};
use sheprd_backend::{Exit, RunState};
use sheprd_client::protocol::AgentStatus;
use sheprd_session::{Agent, Session};
use std::time::{Duration, Instant};

/// A tmux terminal, whose agents need no core to answer.
const TMUX: &str = "tmux-00000000-0000-4000-8000-000000000001";

/// Lets the window look twice a second for `seconds` after `now`.
fn look(view: &mut SheprdWindow, now: Instant, seconds: u32, cx: &mut Context<SheprdWindow>) {
    for step in 1..=seconds * 2 {
        view.see_finish_alerts(now + Duration::from_millis(500) * step, cx);
    }
}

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
            view.core_terminals.infos.list_for_test(vec![shell(TMUX)]);
            let menu = Target::Tab(tab);
            let agent = view.terminal_target(tab, &id(TMUX)).unwrap();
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
            look(view, now, 3, cx);
            assert!(!FinishAlerts::waits(cx, &agent));
            view.poll_finish_alerts(cx);
            assert!(view.menu.finish_alerts, "its card shows");
        });
    });
}

#[gpui::test]
fn a_lost_daemon_says_nothing_while_another_answers(cx: &mut TestAppContext) {
    // `t1` runs in herdr-core, which does not answer here; tmux does.
    let (view, cx, _) = window_with_split(cx, &["t1", TMUX]);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let local = scope(&view.endpoints[0]);
            let (_, workspace) = view.browser_key().unwrap();
            // The space is one the app keeps, with no Herdr 1 beside it.
            view.live.snapshot = None;
            let session = |agents| Session {
                focused: None,
                workspaces: Vec::new(),
                agents,
            };
            let agent = |status| Agent {
                focused: false,
                identity: Some("claude".into()),
                name: "Claude".into(),
                pane: id(TMUX).as_str().into(),
                status,
                tab: "1".into(),
                workspace: workspace.clone(),
            };
            view.core_terminals.infos.set_tmux_available_for_test(true);
            let host = Host::Local;
            assert!(view.core_terminals.answers(&host));
            assert!(view.core_terminals.answers_for(&host, &id(TMUX)));
            assert!(!view.core_terminals.answers_for(&host, &id("t1")));

            view.set_core_session(local.clone(), session(vec![agent(AgentStatus::Working)]));
            let (space, _) = view.space_alert(&workspace, cx).unwrap();
            let asked = view.set_finish_alert(space.clone(), true, cx);
            assert_eq!(asked, Asked::Waits);
            let mut now = Instant::now();
            // The agent that answers rests, then is gone; the one in the lost
            // daemon may still work, so neither finishes nor forgets it.
            for agents in [vec![agent(AgentStatus::Idle)], Vec::new()] {
                view.set_core_session(local.clone(), session(agents));
                look(view, now, 15, cx);
                now += Duration::from_secs(15);
                assert!(FinishAlerts::waits(cx, &space));
            }
        });
    });
}

#[gpui::test]
fn a_space_waits_for_the_list_of_the_daemon_it_runs_in(cx: &mut TestAppContext) {
    let (view, cx, _) = window_with_split(cx, &[TMUX]);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let local = scope(&view.endpoints[0]);
            let (_, workspace) = view.browser_key().unwrap();
            view.live.snapshot = None;
            let mut session = working(TMUX);
            session.agents[0].workspace = workspace.clone();
            view.set_core_session(local.clone(), session.clone());
            // Tmux answers but has not listed its terminals; herdr-core has.
            view.core_terminals.infos.set_tmux_available_for_test(true);
            let mut now = Instant::now();
            let host = Host::Local;
            view.core_terminals.apply_core_list(&host, Vec::new(), now);
            assert!(!view.core_terminals.lists_for(&host, &id(TMUX)));

            let (space, _) = view.space_alert(&workspace, cx).unwrap();
            view.set_finish_alert(space.clone(), true, cx);
            look(view, now, 1, cx);
            now += Duration::from_secs(1);
            session.agents.clear();
            view.set_core_session(local, session);
            look(view, now, 15, cx);
            assert!(FinishAlerts::waits(cx, &space), "its agents are not read");

            now += Duration::from_secs(15);
            view.core_terminals.infos.list_for_test(vec![shell(TMUX)]);
            look(view, now, 15, cx);
            assert!(!FinishAlerts::waits(cx, &space));
        });
    });
}

/// A `claude` at work in `terminal`, as the window's own session lists it.
fn working(terminal: &str) -> Session {
    Session {
        focused: None,
        workspaces: Vec::new(),
        agents: vec![Agent {
            focused: false,
            identity: Some("claude".into()),
            name: "Claude".into(),
            pane: id(terminal).as_str().into(),
            status: AgentStatus::Working,
            tab: "1".into(),
            workspace: "cw1".into(),
        }],
    }
}

#[gpui::test]
fn an_agent_is_named_by_the_daemon_that_runs_it(cx: &mut TestAppContext) {
    // No herdr-core answers here. Only its own terminals need its ID, so one
    // of the Sheprd daemon is the same agent whether or not it does.
    let (view, cx, tab) = window_with_split(cx, &["t1", "sheprd-a"]);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let local = scope(&view.endpoints[0]);
            for (terminal, named) in [("t1", false), ("sheprd-a", true)] {
                view.set_core_session(local.clone(), working(terminal));
                let target = view.terminal_target(tab, &id(terminal));
                assert_eq!(target.is_some(), named, "{terminal}");
            }
        });
    });
}

#[gpui::test]
fn an_agent_that_ends_its_terminal_has_finished(cx: &mut TestAppContext) {
    for (state, waits, card) in [
        (RunState::Exited(Exit { code: Some(0) }), false, true),
        // Its daemon stopped under it, which is no finish.
        (RunState::Lost, false, false),
        (RunState::Running, false, true),
    ] {
        let (view, cx, tab) = window_with_split(cx, &["t1", TMUX]);
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                let local = scope(&view.endpoints[0]);
                view.core_terminals.infos.set_tmux_available_for_test(true);
                view.core_terminals.infos.list_for_test(vec![shell(TMUX)]);
                view.set_core_session(local.clone(), working(TMUX));
                let agent = view.terminal_target(tab, &id(TMUX)).unwrap();
                view.set_finish_alert(agent.clone(), true, cx);

                let mut ended = shell(TMUX);
                ended.state = state;
                view.core_terminals.infos.list_for_test(vec![ended]);
                view.set_core_session(
                    local,
                    Session {
                        agents: Vec::new(),
                        ..working(TMUX)
                    },
                );
                look(view, Instant::now(), 12, cx);
                view.poll_finish_alerts(cx);
                assert_eq!(FinishAlerts::waits(cx, &agent), waits, "{state:?}");
                assert_eq!(view.menu.finish_alerts, card, "{state:?}");
                FinishAlerts::remove(cx, &agent);
            });
        });
    }
}
