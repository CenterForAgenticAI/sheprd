//! Alerts followed through the agents a window lists.

use super::*;
use crate::{
    SheprdWindow,
    sidebar::layout_tests::{fixture_window, full_draw, snapshot},
    state::ConnectionStatus,
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use sheprd_backend::AgentStatus;
use std::sync::Arc;

fn agent(id: &str) -> Target {
    Target {
        endpoint: crate::endpoint::LOCAL.into(),
        what: What::Agent(id.into()),
    }
}

fn space(id: &str) -> Target {
    Target {
        endpoint: crate::endpoint::LOCAL.into(),
        what: What::Space(id.into()),
    }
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
        assert!(view.set_finish_alert(agent("p0"), true, cx));
        assert!(!view.set_finish_alert(agent("none"), true, cx));
    });
    look(&view, cx, &mut now);
    status(&view, cx, "p0", AgentStatus::Blocked);
    look(&view, cx, &mut now);
    assert!(finished(cx).is_empty());
    status(&view, cx, "p0", AgentStatus::Done);
    look(&view, cx, &mut now);
    assert_eq!(finished(cx), [agent("p0")]);
}

#[gpui::test]
fn a_space_waits_for_every_agent_in_it(cx: &mut TestAppContext) {
    let (view, cx) = opened(cx);
    let mut now = Instant::now();
    view.update(cx, |view, cx| {
        assert_eq!(view.space_alert("w0", cx), Some((space("w0"), false)));
        assert_eq!(view.space_alert("w1", cx), None, "no agent runs there");
        assert!(view.set_finish_alert(space("w0"), true, cx));
        assert_eq!(view.space_alert("w0", cx), Some((space("w0"), true)));
    });
    status(&view, cx, "p0", AgentStatus::Done);
    look(&view, cx, &mut now);
    assert!(finished(cx).is_empty());
    status(&view, cx, "p1", AgentStatus::Idle);
    look(&view, cx, &mut now);
    assert_eq!(finished(cx), [space("w0")]);
}

#[gpui::test]
fn a_lost_connection_is_no_finish(cx: &mut TestAppContext) {
    let (view, cx) = opened(cx);
    let mut now = Instant::now();
    view.update(cx, |view, cx| {
        view.set_finish_alert(agent("p0"), true, cx);
        view.live.status = ConnectionStatus::Disconnected;
    });
    status(&view, cx, "p0", AgentStatus::Done);
    look(&view, cx, &mut now);
    now += FORGET_AFTER;
    look(&view, cx, &mut now);
    assert!(finished(cx).is_empty());
    view.update(cx, |view, _| view.live.status = ConnectionStatus::Connected);
    look(&view, cx, &mut now);
    assert_eq!(finished(cx), [agent("p0")]);
}

#[gpui::test]
fn the_card_stays_until_each_alert_is_dismissed(cx: &mut TestAppContext) {
    let (view, cx) = opened(cx);
    let mut now = Instant::now();
    view.update(cx, |view, cx| {
        view.set_finish_alert(agent("p0"), true, cx);
        view.set_finish_alert(agent("p1"), true, cx);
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
    assert_eq!(finished(cx), [agent("p1"), agent("p0")], "latest first");
    draw(cx);
    assert!(cx.debug_bounds("agent-alert-local-p0").is_none());
    assert!(cx.debug_bounds("finish-alert-1").is_some());

    let row = cx.debug_bounds("finish-alert-0").unwrap();
    let card = cx.debug_bounds("finish-alerts").unwrap();
    assert!(row.left() >= card.left() && row.right() <= card.right());
    cx.update(|_, cx| FinishAlerts::remove(cx, &agent("p1")));
    draw(cx);
    assert!(cx.debug_bounds("finish-alerts").is_some());
    let button = cx.debug_bounds("finish-alert-dismiss").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    assert!(finished(cx).is_empty());
    draw(cx);
    assert!(cx.debug_bounds("finish-alerts").is_none());
}
