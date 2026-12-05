use super::*;
use crate::{
    browser::Pick, config::AgentsPlacement, preferences::AgentSort, reorder::Beside,
    state::ConnectionStatus,
};
use gpui::MouseButton;
use std::path::Path;

fn draw(cx: &mut gpui::VisualTestContext) {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

fn tabbed(window: &mut Window, cx: &mut Context<SheprdWindow>) -> SheprdWindow {
    let mut view = fixture_window(window, cx);
    let mut listing = snapshot(1);
    let mut third = listing.tabs[1].clone();
    third.tab_id = "t2".into();
    listing.tabs.push(third);
    let mut second_pane = listing.agents[0].clone();
    second_pane.pane_id = "p1".into();
    let mut next_tab = second_pane.clone();
    next_tab.pane_id = "p2".into();
    next_tab.tab_id = "t1".into();
    let mut last_tab = next_tab.clone();
    last_tab.pane_id = "p3".into();
    last_tab.tab_id = "t2".into();
    listing.agents = vec![listing.agents[0].clone(), second_pane, next_tab, last_tab];
    listing.focused_workspace_id = Some("w0".into());
    view.live.snapshot = Some(Arc::new(listing));
    view.live.status = ConnectionStatus::Connected;
    view.live.supports_tab_move = true;
    view.config.show_agents = true;
    view.config.agents_placement = AgentsPlacement::Nested;
    view.sidebar_width = Some(350.);
    view.endpoints.push(fixture_remote());
    view
}

#[gpui::test]
fn dragging_nested_agent_moves_its_whole_tab_and_snapshot_order_governs_both_views(
    cx: &mut gpui::TestAppContext,
) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| tabbed(window, cx));
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.simulate_resize(size(px(900.), px(800.)));
    draw(cx);
    let p0 = cx.debug_bounds("agent-local-p0").unwrap();
    let p1 = cx.debug_bounds("agent-local-p1").unwrap();
    let p2 = cx.debug_bounds("agent-local-p2").unwrap();
    assert!(p0.top() < p1.top() && p1.top() < p2.top());

    // A quick click remains a click, while a drag of either pane in t0
    // selects the one tab rather than moving an individual pane.
    cx.simulate_mouse_down(p0.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(p0.center(), MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert!(!view.sidebar_nested_tab_reorder.lifted())
    });
    cx.simulate_mouse_down(p1.center(), MouseButton::Left, Modifiers::default());
    let below_p2 = point(p2.center().x, p2.bottom() - px(2.));
    cx.simulate_mouse_move(below_p2, MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert!(view.sidebar_nested_tab_reorder.lifted());
        assert_eq!(
            view.sidebar_nested_tab_reorder.target_key(),
            Some(Beside::Before(Pick::Herdr("t2".into())))
        );
    });
    draw(cx);
    let lifted_p0 = cx.debug_bounds("agent-local-p0").unwrap();
    let lifted_p1 = cx.debug_bounds("agent-local-p1").unwrap();
    let passed_p2 = cx.debug_bounds("agent-local-p2").unwrap();
    assert_eq!(lifted_p0.top() - p0.top(), lifted_p1.top() - p1.top());
    assert_ne!(lifted_p0.top(), p0.top());
    assert!(passed_p2.top() < p2.top());
    assert!(cx.debug_bounds("nested-tab-insertion").is_some());
    // Resting spans keep the slot stable after the visual preview moves rows.
    cx.simulate_mouse_move(below_p2, MouseButton::Left, Modifiers::default());
    draw(cx);
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.sidebar_nested_tab_reorder.target_key(),
            Some(Beside::Before(Pick::Herdr("t2".into())))
        )
    });
    cx.simulate_mouse_up(below_p2, MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert!(!view.sidebar_nested_tab_reorder.lifted())
    });

    // The daemon acknowledgement changes only tabs. Agent rows project
    // that tab order without relying on the daemon to reorder agents too.
    view.update(cx, |view, cx| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.tabs.swap(0, 1);
        cx.notify();
    });
    draw(cx);
    let p0 = cx.debug_bounds("agent-local-p0").unwrap();
    let p1 = cx.debug_bounds("agent-local-p1").unwrap();
    let p2 = cx.debug_bounds("agent-local-p2").unwrap();
    assert!(p2.top() < p0.top() && p0.top() < p1.top());
    let strip: Vec<_> = view.read_with(cx, |view, _| {
        view.herdr_tabs_in_front()
            .map(|tab| tab.tab_id.clone())
            .collect()
    });
    assert_eq!(strip, ["t1", "t0", "t2"]);
    let last = cx.debug_bounds("agent-local-p3").unwrap();
    cx.simulate_mouse_down(p2.center(), MouseButton::Left, Modifiers::default());
    let after_last = point(last.center().x, last.bottom() - px(2.));
    cx.simulate_mouse_move(after_last, MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.sidebar_nested_tab_reorder.target_key(),
            Some(Beside::After(Pick::Herdr("t2".into())))
        )
    });
    cx.simulate_mouse_up(after_last, MouseButton::Left, Modifiers::default());
    draw(cx);
    let first = cx.debug_bounds("agent-local-p2").unwrap();
    let last = cx.debug_bounds("agent-local-p3").unwrap();
    cx.simulate_mouse_down(last.center(), MouseButton::Left, Modifiers::default());
    let before_first = point(first.center().x, first.top() + px(2.));
    cx.simulate_mouse_move(before_first, MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.sidebar_nested_tab_reorder.target_key(),
            Some(Beside::Before(Pick::Herdr("t1".into())))
        )
    });
    draw(cx);
    let line = cx.debug_bounds("nested-tab-insertion").unwrap();
    let target_card = cx.debug_bounds("nested-tab-card-herdr-t1").unwrap();
    assert_eq!(line.top(), target_card.top());
    cx.simulate_mouse_up(before_first, MouseButton::Left, Modifiers::default());
}

#[gpui::test]
fn nested_tab_drag_cancels_and_does_not_override_alternate_agent_sorts(
    cx: &mut gpui::TestAppContext,
) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| tabbed(window, cx));
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.simulate_resize(size(px(900.), px(800.)));
    draw(cx);
    let p0 = cx.debug_bounds("agent-local-p0").unwrap();
    let p1 = cx.debug_bounds("agent-local-p1").unwrap();
    cx.simulate_mouse_down(p0.center(), MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert!(view.sidebar_nested_tab_reorder.armed());
        assert!(!view.sidebar_nested_tab_reorder.lifted());
    });
    view.update(cx, |view, cx| assert!(!view.cancel_nested_tab_drag(cx)));
    cx.executor().advance_clock(crate::reorder::LIFT_DELAY * 2);
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.sidebar_nested_tab_reorder.armed())
    });
    cx.simulate_mouse_up(p0.center(), MouseButton::Left, Modifiers::default());

    cx.simulate_mouse_down(p0.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(p1.center(), MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert!(view.sidebar_nested_tab_reorder.lifted());
        assert!(!view.sidebar_nested_tab_reorder.has_target());
    });
    view.update(cx, |view, cx| assert!(view.cancel_nested_tab_drag(cx)));
    view.read_with(cx, |view, _| {
        assert!(!view.sidebar_nested_tab_reorder.lifted())
    });
    cx.simulate_mouse_up(p1.center(), MouseButton::Left, Modifiers::default());

    view.update(cx, |view, cx| {
        view.agent_sort = AgentSort::Priority;
        cx.notify();
    });
    draw(cx);
    let p0 = cx.debug_bounds("agent-local-p0").unwrap();
    let p2 = cx.debug_bounds("agent-local-p2").unwrap();
    cx.simulate_mouse_down(p0.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(p2.center(), MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert!(!view.sidebar_nested_tab_reorder.lifted())
    });
    cx.simulate_mouse_up(p2.center(), MouseButton::Left, Modifiers::default());
}

#[gpui::test]
fn scrolling_keeps_the_carried_tab_at_the_pointer_and_uses_resting_drop_spans(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{ScrollDelta, ScrollEvent};

    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = tabbed(window, cx);
            let extra = snapshot(24);
            Arc::make_mut(view.live.snapshot.as_mut().unwrap())
                .workspaces
                .extend(extra.workspaces.into_iter().skip(1));
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.simulate_resize(size(px(900.), px(400.)));
    draw(cx);
    let source = cx.debug_bounds("agent-local-p1").unwrap();
    let anchor = cx.debug_bounds("agent-local-p2").unwrap();
    let pointer = point(anchor.center().x, anchor.bottom() - px(2.));
    cx.simulate_mouse_down(source.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(pointer, MouseButton::Left, Modifiers::default());
    draw(cx);
    let carried = cx.debug_bounds("agent-local-p1").unwrap();
    let target = view.read_with(cx, |view, _| view.sidebar_nested_tab_reorder.target_key());
    assert!(target.is_some());
    let before_scroll = view.read_with(cx, |view, _| view.sidebar_scroll[0].offset().y);
    let list = cx.debug_bounds("spaces-scroll").unwrap();
    cx.simulate_event(ScrollEvent {
        position: list.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-8.))),
        ..Default::default()
    });
    draw(cx);
    let after_scroll = view.read_with(cx, |view, _| view.sidebar_scroll[0].offset().y);
    assert_ne!(after_scroll, before_scroll);
    assert_eq!(
        cx.debug_bounds("agent-local-p1").unwrap().top(),
        carried.top()
    );
    cx.simulate_mouse_move(pointer, MouseButton::Left, Modifiers::default());
    draw(cx);
    view.read_with(cx, |view, _| {
        let cards = view.sidebar_nested_tab_reorder.cards.borrow();
        let moved = cards
            .iter()
            .find(|card| card.key == Pick::Herdr("t0".into()))
            .unwrap()
            .resting;
        let last = cards
            .iter()
            .find(|card| card.key == Pick::Herdr("t2".into()))
            .unwrap()
            .resting;
        let lift = pointer.y - source.center().y - (after_scroll - before_scroll);
        assert!(moved.bottom() + lift > last.center().y);
    });
    assert_eq!(
        view.read_with(cx, |view, _| view.sidebar_nested_tab_reorder.target_key()),
        Some(Beside::After(Pick::Herdr("t2".into())))
    );
    draw(cx);
    assert_eq!(
        cx.debug_bounds("agent-local-p1").unwrap().top(),
        carried.top()
    );
    cx.simulate_mouse_up(pointer, MouseButton::Left, Modifiers::default());
}

#[gpui::test]
fn moving_a_core_tab_in_the_store_reorders_its_nested_agent_group(cx: &mut gpui::TestAppContext) {
    use crate::{
        browser::{Location, Store},
        core_terminals::panes::Panes,
    };
    use sheprd_backend::TerminalId;

    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.config.show_agents = true;
            view.config.agents_placement = AgentsPlacement::Nested;
            view.sidebar_width = Some(350.);
            view.live.snapshot = Some(Arc::new(snapshot(1)));
            view.endpoints.push(fixture_remote());
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    let (workspace, first, second) = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let first_location =
                Location::core_terminal(Panes::single(TerminalId::new("t1").unwrap()), false);
            let workspace = view
                .open_kept_workspace(None, Path::new("/src/api"), first_location, window, cx)
                .unwrap();
            let scope = crate::browser::scope(&view.endpoints[0]);
            let first = cx
                .global::<Store>()
                .in_workspace(&scope, &workspace)
                .next()
                .unwrap()
                .id;
            let second_location =
                Location::core_terminal(Panes::single(TerminalId::new("t2").unwrap()), false);
            let second = Store::update(cx, |store| {
                store.open(scope, &workspace, Some(second_location), None)
            })
            .unwrap();
            let mut session = core_agents::session(&workspace, &first.number().to_string());
            let mut agent = session.agents[0].clone();
            agent.pane = "t2".into();
            agent.tab = second.number().to_string();
            session.agents.push(agent);
            let mut tab = session.workspaces[0].tabs[0].clone();
            tab.id = second.number().to_string();
            session.workspaces[0].tabs.push(tab);
            view.set_core_session_for_test(session);
            // Keep the native terminal page behind this sidebar-only test
            // wrapper while its workspace remains listed for navigation.
            view.leave_kept_workspace();
            cx.notify();
            (workspace, first, second)
        })
    });
    cx.simulate_resize(size(px(900.), px(800.)));
    draw(cx);
    let before_first = cx.debug_bounds("agent-local-t1").unwrap();
    let before_second = cx.debug_bounds("agent-local-t2").unwrap();
    assert!(before_first.top() < before_second.top());
    let (source, target) = view.read_with(cx, |view, _| {
        let painted = view.sidebar_nested_tab_reorder.painted.borrow();
        let core: Vec<_> = painted
            .iter()
            .filter(|row| row.workspace == workspace && matches!(row.key, Pick::Page(_)))
            .collect();
        assert_eq!(core.len(), 2);
        assert_ne!(first, second);
        assert_ne!(core[0].key, core[1].key);
        let cards = view.sidebar_nested_tab_reorder.cards.borrow();
        let source = cards
            .iter()
            .find(|row| row.key == Pick::Page(second))
            .unwrap()
            .resting
            .center();
        let first = cards
            .iter()
            .find(|row| row.key == Pick::Page(first))
            .unwrap()
            .resting;
        (source, point(first.center().x, first.center().y - px(2.)))
    });
    let viewport = cx.debug_bounds("spaces-scroll").unwrap();
    assert!(viewport.contains(&source) && viewport.contains(&target));
    let empty = point(viewport.right() - px(5.), viewport.bottom() - px(5.));
    assert!(viewport.contains(&empty));
    cx.simulate_mouse_down(source, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(target, MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert!(view.sidebar_nested_tab_reorder.has_target())
    });
    // A release away from the target, without another move event, is a cancel.
    cx.simulate_mouse_up(empty, MouseButton::Left, Modifiers::default());
    let before = view.read_with(cx, |view, cx| {
        let scope = crate::browser::scope(&view.endpoints[0]);
        cx.global::<Store>()
            .in_workspace(&scope, &workspace)
            .map(|tab| tab.id)
            .collect::<Vec<_>>()
    });
    assert_eq!(before, [first, second]);
    cx.simulate_mouse_down(source, MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, cx| {
        assert_eq!(view.selected_endpoint, 0);
        assert_eq!(view.agent_sort, AgentSort::Grouped);
        assert!(view.config.show_agents);
        assert_eq!(view.config.agents_placement, AgentsPlacement::Nested);
        assert!(view.menu.page.is_none());
        assert!(view.workspace_drag.is_none());
        assert!(view.device_drag.is_none());
        assert!(view.tab_drag.is_none());
        let page = cx.global::<Store>().get(second).unwrap();
        assert_eq!(page.workspace_id, workspace);
        assert_eq!(page.scope, crate::browser::scope(&view.endpoints[0]));
        assert!(view.sidebar_nested_tab_reorder.armed());
    });
    cx.simulate_mouse_move(target, MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert!(view.sidebar_nested_tab_reorder.lifted());
        assert_eq!(
            view.sidebar_nested_tab_reorder.target_key(),
            Some(Beside::Before(Pick::Page(first)))
        )
    });
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::default());
    draw(cx);
    assert!(
        cx.debug_bounds("agent-local-t2").unwrap().top()
            < cx.debug_bounds("agent-local-t1").unwrap().top()
    );
    let strip = view.read_with(cx, |view, cx| {
        let scope = crate::browser::scope(&view.endpoints[0]);
        cx.global::<Store>()
            .in_workspace(&scope, &workspace)
            .map(|tab| tab.id)
            .collect::<Vec<_>>()
    });
    assert_eq!(strip, [second, first]);
}

/// A dropped Herdr tab stays where it was dropped until the daemon's new
/// order arrives, rather than snapping back for the round trip, and falls
/// back to the old order if no answer comes.
#[gpui::test]
fn a_dropped_herdr_tab_holds_its_place_until_the_daemon_reorders(cx: &mut gpui::TestAppContext) {
    let mut peer = crate::window::MockPeer::advertising(&["tab.move"]);
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = tabbed(window, cx);
            let mut live = view.live.clone();
            crate::worktree_scripts::tests::connect(&mut view, &peer, cx);
            // Requests go to the boot the peer welcomed.
            let boot = view.live.snapshot.as_ref().unwrap().boot_id.clone();
            Arc::make_mut(live.snapshot.as_mut().unwrap()).boot_id = boot;
            view.live = live.clone();
            view.endpoints[0].live = live.clone();
            if let Ok(mut inbox) = view.endpoints[0].connection.inbox.lock() {
                *inbox = live;
                inbox.dirty = false;
            }
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.simulate_resize(size(px(900.), px(800.)));
    draw(cx);
    let p1 = cx.debug_bounds("agent-local-p1").unwrap();
    let p2 = cx.debug_bounds("agent-local-p2").unwrap();
    let below_p2 = point(p2.center().x, p2.bottom() - px(2.));
    let drop = |cx: &mut gpui::VisualTestContext| {
        cx.simulate_mouse_down(p1.center(), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(below_p2, MouseButton::Left, Modifiers::default());
        draw(cx);
        cx.simulate_mouse_up(below_p2, MouseButton::Left, Modifiers::default());
    };

    drop(cx);
    let request = peer.request();
    assert_eq!(request["method"], "tab.move");
    assert_eq!(
        request["params"],
        serde_json::json!({"tab_id": "t0", "insert_index": 2})
    );
    let id = request["id"].as_str().unwrap();
    peer.respond(
        "boot-v1",
        id,
        &serde_json::json!({"id": id, "result": {"type": "ok"}}),
    );
    view.read_with(cx, |view, _| {
        assert!(!view.sidebar_nested_tab_reorder.lifted());
        assert!(view.sidebar_nested_tab_reorder.settling());
    });
    draw(cx);
    let held_p0 = cx.debug_bounds("agent-local-p0").unwrap();
    let held_p2 = cx.debug_bounds("agent-local-p2").unwrap();
    assert!(held_p2.top() < held_p0.top());
    assert!(cx.debug_bounds("nested-tab-insertion").is_none());

    // The daemon's answer lays the rows out where the preview held them.
    view.update(cx, |view, cx| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.tabs.swap(0, 1);
        cx.notify();
    });
    draw(cx);
    assert_eq!(cx.debug_bounds("agent-local-p0").unwrap(), held_p0);
    assert_eq!(cx.debug_bounds("agent-local-p2").unwrap(), held_p2);

    // Unanswered, the preview ends and the rows keep the daemon's order.
    view.update(cx, |view, cx| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.tabs.swap(0, 1);
        cx.notify();
    });
    draw(cx);
    drop(cx);
    assert_eq!(peer.request()["method"], "tab.move");
    cx.executor().advance_clock(crate::reorder::SETTLE_TIMEOUT);
    cx.run_until_parked();
    draw(cx);
    view.read_with(cx, |view, _| {
        assert!(!view.sidebar_nested_tab_reorder.settling())
    });
    assert_eq!(cx.debug_bounds("agent-local-p1").unwrap(), p1);
}
