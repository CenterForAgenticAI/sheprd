//! Alerts followed through the agents a window lists.

use super::{super::target::What, *};
use crate::{
    SheprdWindow,
    sidebar::layout_tests::{fixture_window, full_draw, snapshot},
    state::ConnectionStatus,
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use sheprd_backend::AgentStatus;
use std::sync::Arc;

fn agent(view: &SheprdWindow, id: &str) -> Target {
    view.pane_target(id).unwrap()
}

/// An agent's target without a window, by its ID alone.
fn ids(targets: Vec<Target>) -> Vec<String> {
    targets
        .iter()
        .map(|target| target.what.id().to_owned())
        .collect()
}

/// Two agents at work, `p0` and `p1`, both in the workspace `w0`.
fn opened(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        let mut listing = snapshot(2);
        for agent in &mut listing.agents {
            agent.workspace_id = "w0".into();
        }
        view.live.snapshot = Some(Arc::new(listing));
        view.live.status = ConnectionStatus::Connected;
        view
    });
    cx.simulate_resize(size(px(1000.), px(700.)));
    (view, cx)
}

fn status(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext, pane: &str, to: AgentStatus) {
    view.update(cx, |view, _| {
        let listing = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        for agent in &mut listing.agents {
            if agent.pane_id == pane {
                agent.agent_status = to;
            }
        }
    });
}

/// Lets the window look from `now` until the settling time has passed.
fn look(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext, now: &mut Instant) {
    let step = SETTLE / 4;
    for _ in 0..=4 {
        view.update(cx, |view, cx| view.see_finish_alerts(*now, cx));
        *now += step;
    }
}

fn finished(cx: &mut VisualTestContext) -> Vec<Target> {
    cx.update(|_, cx| {
        FinishAlerts::finished(cx)
            .map(|alert| alert.target.clone())
            .collect()
    })
}

#[gpui::test]
fn an_agent_that_asks_has_not_finished(cx: &mut TestAppContext) {
    let (view, cx) = opened(cx);
    let mut now = Instant::now();
    view.update(cx, |view, cx| {
        let mut target = agent(view, "p0");
        assert_eq!(
            view.set_finish_alert(target.clone(), true, cx),
            Asked::Waits
        );
        target.what = What::Agent("none".into());
        assert_eq!(view.set_finish_alert(target, true, cx), Asked::NotRunning);
        assert!(view.pane_target("none").is_none());
    });
    look(&view, cx, &mut now);
    status(&view, cx, "p0", AgentStatus::Blocked);
    look(&view, cx, &mut now);
    assert!(finished(cx).is_empty());
    status(&view, cx, "p0", AgentStatus::Done);
    look(&view, cx, &mut now);
    assert_eq!(ids(finished(cx)), ["p0"]);
}

#[gpui::test]
fn a_space_waits_for_every_agent_in_it(cx: &mut TestAppContext) {
    let (view, cx) = opened(cx);
    let mut now = Instant::now();
    view.update(cx, |view, cx| {
        let (space, waits) = view.space_alert("w0", cx).unwrap();
        assert!(!waits);
        assert_eq!(view.space_alert("w1", cx), None, "no agent runs there");
        assert_eq!(view.set_finish_alert(space.clone(), true, cx), Asked::Waits);
        assert_eq!(view.space_alert("w0", cx), Some((space, true)));
    });
    status(&view, cx, "p0", AgentStatus::Done);
    look(&view, cx, &mut now);
    assert!(finished(cx).is_empty());
    status(&view, cx, "p1", AgentStatus::Idle);
    look(&view, cx, &mut now);
    assert_eq!(ids(finished(cx)), ["w0"]);
}

#[gpui::test]
fn a_lost_connection_is_no_finish(cx: &mut TestAppContext) {
    let (view, cx) = opened(cx);
    let mut now = Instant::now();
    view.update(cx, |view, cx| {
        view.set_finish_alert(agent(view, "p0"), true, cx);
        view.live.status = ConnectionStatus::Disconnected;
    });
    status(&view, cx, "p0", AgentStatus::Done);
    look(&view, cx, &mut now);
    now += FORGET_AFTER;
    look(&view, cx, &mut now);
    assert!(finished(cx).is_empty());
    view.update(cx, |view, _| view.live.status = ConnectionStatus::Connected);
    look(&view, cx, &mut now);
    assert_eq!(ids(finished(cx)), ["p0"]);
}

#[gpui::test]
fn the_card_stays_until_each_alert_is_dismissed(cx: &mut TestAppContext) {
    let (view, cx) = opened(cx);
    let mut now = Instant::now();
    view.update(cx, |view, cx| {
        for pane in ["p0", "p1"] {
            view.set_finish_alert(agent(view, pane), true, cx);
        }
        view.poll_finish_alerts(cx);
        assert!(!view.menu.finish_alerts, "nothing to show while they work");
    });
    let draw = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.poll_finish_alerts(cx));
        cx.update(|window, cx| {
            window.refresh();
            full_draw(window, cx).clear(cx);
        });
    };
    draw(cx);
    assert!(cx.debug_bounds("agent-alert-local-p0").is_some(), "a bell");
    assert!(cx.debug_bounds("finish-alerts").is_none());

    for pane in ["p0", "p1"] {
        status(&view, cx, pane, AgentStatus::Done);
        look(&view, cx, &mut now);
    }
    assert_eq!(ids(finished(cx)), ["p1", "p0"], "latest first");
    draw(cx);
    assert!(cx.debug_bounds("agent-alert-local-p0").is_none());
    assert!(cx.debug_bounds("finish-alert-1").is_some());

    let row = cx.debug_bounds("finish-alert-0").unwrap();
    let card = cx.debug_bounds("finish-alerts").unwrap();
    assert!(row.left() >= card.left() && row.right() <= card.right());
    view.update(cx, |view, cx| {
        FinishAlerts::remove(cx, &agent(view, "p1"));
    });
    draw(cx);
    assert!(cx.debug_bounds("finish-alerts").is_some());
    let button = cx.debug_bounds("finish-alert-dismiss").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    assert!(finished(cx).is_empty());
    draw(cx);
    assert!(cx.debug_bounds("finish-alerts").is_none());
}

/// Points the window at another session of this computer, or back, whose
/// daemon gives out the same IDs.
fn attach(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext, session: &str) {
    view.update(cx, |view, _| {
        view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Session {
            name: session.into(),
            development: false,
        };
        Arc::make_mut(view.live.snapshot.as_mut().unwrap()).boot_id = session.into();
    });
}

#[gpui::test]
fn another_session_says_nothing_about_an_alert(cx: &mut TestAppContext) {
    let (view, cx) = opened(cx);
    let mut now = Instant::now();
    attach(&view, cx, "one");
    let target = view.update(cx, |view, cx| {
        let target = agent(view, "p0");
        view.set_finish_alert(target.clone(), true, cx);
        target
    });
    attach(&view, cx, "two");
    status(&view, cx, "p0", AgentStatus::Done);
    for _ in 0..10 {
        look(&view, cx, &mut now);
    }
    view.update(cx, |view, cx| {
        assert!(FinishAlerts::waits(cx, &target), "neither done nor gone");
        let other = agent(view, "p0");
        assert!(!FinishAlerts::waits(cx, &other), "another agent, same ID");
    });
    attach(&view, cx, "one");
    look(&view, cx, &mut now);
    assert_eq!(finished(cx), [target]);
}

#[gpui::test]
fn a_restarted_daemon_forgets_what_waits(cx: &mut TestAppContext) {
    let (view, cx) = opened(cx);
    let mut now = Instant::now();
    let target = view.update(cx, |view, cx| {
        let target = agent(view, "p0");
        view.set_finish_alert(target.clone(), true, cx);
        Arc::make_mut(view.live.snapshot.as_mut().unwrap()).boot_id = "later".into();
        target
    });
    for _ in 0..6 {
        look(&view, cx, &mut now);
    }
    assert!(finished(cx).is_empty());
    assert!(!cx.update(|_, cx| FinishAlerts::waits(cx, &target)));
}

#[gpui::test]
fn open_keeps_an_alert_it_cannot_follow(cx: &mut TestAppContext) {
    let (view, cx) = opened(cx);
    let mut now = Instant::now();
    attach(&view, cx, "one");
    let target = view.update(cx, |view, cx| {
        let target = agent(view, "p0");
        view.set_finish_alert(target.clone(), true, cx);
        target
    });
    status(&view, cx, "p0", AgentStatus::Done);
    look(&view, cx, &mut now);
    let open = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.flash = None;
                view.open_finish_alert(&target, window, cx);
                view.flash.is_some()
            })
        })
    };
    // Another session, where `p0` is another agent.
    attach(&view, cx, "two");
    assert!(open(cx), "it says why");
    assert_eq!(finished(cx), std::slice::from_ref(&target));
    // The same session after its daemon restarted, which reuses the ID.
    attach(&view, cx, "one");
    view.update(cx, |view, _| {
        Arc::make_mut(view.live.snapshot.as_mut().unwrap()).boot_id = "later".into();
    });
    assert!(open(cx));
    assert_eq!(finished(cx), std::slice::from_ref(&target));
    // Not connected.
    attach(&view, cx, "one");
    view.update(cx, |view, _| {
        view.live.status = ConnectionStatus::Disconnected
    });
    assert!(open(cx));
    assert_eq!(finished(cx), std::slice::from_ref(&target));
    view.update(cx, |view, _| view.live.status = ConnectionStatus::Connected);
    open(cx);
    assert!(finished(cx).is_empty(), "it is there, so it opened");
}

#[gpui::test]
fn open_keeps_an_alert_on_a_device_it_cannot_switch_to(cx: &mut TestAppContext) {
    let (view, cx) = opened(cx);
    let mut now = Instant::now();
    let target = view.update(cx, |view, cx| {
        let mut away = crate::endpoint::Endpoint::new(
            "ssh:box".into(),
            "box".into(),
            sheprd_client::ConnectTarget::Ssh {
                target: "me@box".into(),
                session: "default".into(),
            },
            true,
        );
        away.never_connect();
        away.live.snapshot = view.live.snapshot.clone();
        away.live.status = ConnectionStatus::Connected;
        view.endpoints.push(away);
        let index = view.endpoints.len() - 1;
        let target = Target {
            place: view.herdr_1_place(index).unwrap(),
            what: What::Agent("p0".into()),
        };
        assert_eq!(
            view.set_finish_alert(target.clone(), true, cx),
            Asked::Waits
        );
        for agent in
            &mut Arc::make_mut(view.endpoints[index].live.snapshot.as_mut().unwrap()).agents
        {
            agent.agent_status = AgentStatus::Done;
        }
        target
    });
    look(&view, cx, &mut now);
    assert_eq!(finished(cx), std::slice::from_ref(&target));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.endpoints.last_mut().unwrap().enabled = false;
            view.flash = None;
            view.open_finish_alert(&target, window, cx);
            assert!(view.flash.is_some(), "it says why");
            assert_eq!(view.selected_endpoint, 0);
        });
    });
    assert_eq!(finished(cx), [target]);
}

#[gpui::test]
fn a_window_looks_a_few_times_a_second(cx: &mut TestAppContext) {
    let (view, cx) = opened(cx);
    view.update(cx, |view, cx| {
        view.poll_finish_alerts(cx);
        let looked = view.menu.finish_alerts_looked;
        assert!(looked.is_some());
        view.menu.finish_alerts_looked = Some(Instant::now() + SETTLE);
        let later = view.menu.finish_alerts_looked;
        view.poll_finish_alerts(cx);
        assert_eq!(view.menu.finish_alerts_looked, later, "not due yet");
    });
}

#[gpui::test]
fn open_keeps_the_alert_of_a_thread_that_does_not_open(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::palette::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let scope = crate::browser::scope(&view.endpoints[0]);
            let (_, workspace) = view.browser_key().unwrap();
            let pane = "t3-thread:one";
            let agent = sheprd_session::Agent {
                focused: false,
                identity: Some("t3code".into()),
                name: "Fix login".into(),
                pane: pane.into(),
                status: AgentStatus::Working,
                tab: String::new(),
                workspace,
            };
            let session = sheprd_session::Session {
                focused: None,
                workspaces: Vec::new(),
                agents: vec![agent],
            };
            let host = crate::core_terminals::Host::Local;
            view.core_terminals.set_tmux_available_for_test(&host, true);
            view.set_core_session(scope.clone(), session);
            let target = Target {
                place: Place::App {
                    endpoint: view.endpoints[0].id.clone(),
                    scope,
                },
                what: What::Agent(pane.into()),
            };
            assert_eq!(
                view.set_finish_alert(target.clone(), true, cx),
                Asked::Waits
            );
            FinishAlerts::apply(cx, &[(target.clone(), Change::Finished)]);
            // T3 Code was not read, so the thread cannot open.
            view.open_finish_alert(&target, window, cx);
            assert_eq!(
                view.flash.as_ref().map(|(flash, _)| flash.text.to_string()),
                Some(crate::i18n::fl!("core-terminals-t3-open-failed"))
            );
            assert!(FinishAlerts::holds(cx, &target));
        });
    });
}
