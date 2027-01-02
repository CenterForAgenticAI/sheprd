#![allow(clippy::unwrap_used)]
use super::*;
use crate::{
    browser::{Location, Shown, Store},
    menu::Page,
    sidebar::{ActivityPanel, layout_tests::full_draw},
    titlebar::tests::header_window,
};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

pub(crate) fn setup(
    cx: &mut TestAppContext,
) -> (gpui::Entity<SheprdWindow>, &mut VisualTestContext) {
    let fixture: sheprd_client::protocol::ClientShellSnapshot = serde_json::from_str(include_str!(
        "../../../../sheprd-protocol/tests/fixtures/endpoint-snapshot-v1.json"
    ))
    .unwrap();
    let (view, cx) = cx.add_window_view(header_window);
    cx.update(|_, cx| {
        if cx.try_global::<Store>().is_none() {
            cx.set_global(Store::default());
        }
        view.update(cx, |view, cx| {
            let mut snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
            snapshot.boot_id = fixture.boot_id.clone();
            let mut workspace = fixture.workspaces[0].clone();
            workspace.workspace_id = "w0".into();
            workspace.active_tab_id = "t0".into();
            workspace.focused = true;
            let mut tab = fixture.tabs[0].clone();
            tab.tab_id = "t0".into();
            tab.workspace_id = "w0".into();
            tab.focused = true;
            let mut pane = fixture.panes[0].clone();
            pane.pane_id = "p0".into();
            pane.workspace_id = "w0".into();
            pane.tab_id = "t0".into();
            pane.focused = true;
            snapshot.workspaces = vec![workspace];
            snapshot.tabs = vec![tab];
            snapshot.panes = vec![pane];
            snapshot.focused_workspace_id = Some("w0".into());
            snapshot.focused_tab_id = Some("t0".into());
            snapshot.focused_pane_id = Some("p0".into());
            let snapshot = std::sync::Arc::new(snapshot);
            view.live.snapshot = Some(snapshot.clone());
            view.endpoints[0].live.snapshot = Some(snapshot);
            view.config.sidebar_style.activity_bar = true;
            view.nav_history.clear();
            view.observe_nav_history(None, cx);
            cx.notify();
        });
    });
    cx.simulate_resize(size(px(1200.), px(600.)));
    draw(cx);
    (view, cx)
}

fn open_page_tab(
    view: &gpui::Entity<SheprdWindow>,
    cx: &mut VisualTestContext,
    location: Location,
) -> TabId {
    let id = cx.update(|window, cx| {
        let (scope, workspace) = view.read(cx).browser_key().unwrap();
        let id = cx
            .global_mut::<Store>()
            .open(scope, &workspace, Some(location), None)
            .unwrap();
        view.update(cx, |view, cx| {
            view.show_browser_tab_in(None, id, window, cx);
        });
        id
    });
    draw(cx);
    id
}

fn shown_in_active_group(view: &gpui::Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Shown {
    view.read_with(cx, |view, cx| {
        let group = view.active_group().unwrap();
        view.group_shown(group, cx)
    })
}

#[gpui::test]
fn back_and_forward_walk_across_herdr_and_page_tabs(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Terminal);

    let tab1 = open_page_tab(&view, cx, Location::Devices);
    let tab2 = open_page_tab(&view, cx, Location::DemoJournal);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(tab2));

    // Back from tab2 -> tab1.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(tab1));

    // Back from tab1 -> original Herdr terminal tab (even though the Herdr
    // daemon never moved its focused_pane_id while page tabs were shown).
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Terminal);
    assert!(!view.read_with(cx, |view, cx| view.can_travel(Step::Back, cx)));

    // Forward -> tab1 -> tab2.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(tab1));
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(tab2));
    assert!(!view.read_with(cx, |view, cx| view.can_travel(Step::Forward, cx)));
}

#[gpui::test]
fn back_and_forward_mix_tabs_and_activity_bar_screens(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let devices_tab = open_page_tab(&view, cx, Location::Devices);

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_activity_panel(ActivityPanel::Overview, window, cx);
        });
    });
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.activity_section()),
        Some(ActivityPanel::Overview)
    );

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_activity_panel(ActivityPanel::Usage, window, cx);
        });
    });
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.activity_section()),
        Some(ActivityPanel::Usage)
    );

    // Tooltip summary for Back names Overview.
    let summary = view
        .read_with(cx, |view, cx| view.next_travel_summary(Step::Back, cx))
        .unwrap();
    assert_eq!(
        summary.title,
        crate::sidebar::activity_label(ActivityPanel::Overview)
    );

    // Back: Usage -> Overview -> Devices tab -> Terminal.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.activity_section()),
        Some(ActivityPanel::Overview)
    );

    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(view.read_with(cx, |view, _| view.activity_section()), None);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(devices_tab));

    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Terminal);

    // Forward: Terminal -> Devices tab -> Overview -> Usage.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(devices_tab));

    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.activity_section()),
        Some(ActivityPanel::Overview)
    );

    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.activity_section()),
        Some(ActivityPanel::Usage)
    );
}

#[gpui::test]
fn skips_closed_tabs_without_losing_earlier_history(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let tab1 = open_page_tab(&view, cx, Location::Devices);
    let tab2 = open_page_tab(&view, cx, Location::DemoJournal);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(tab2));

    // Close tab1 from the store; Back from tab2 should skip it and land on Terminal.
    cx.update(|_, cx| {
        cx.global_mut::<Store>().close(tab1);
    });
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Terminal);
}

#[gpui::test]
fn right_click_on_back_opens_history_menu_and_jumps_multiple_steps(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let devices_tab = open_page_tab(&view, cx, Location::Devices);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_activity_panel(ActivityPanel::Overview, window, cx);
            view.show_activity_panel(ActivityPanel::Usage, window, cx);
        });
    });
    draw(cx);

    let back = cx.debug_bounds("titlebar-back").unwrap();
    cx.simulate_mouse_down(back.center(), MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(back.center(), MouseButton::Right, Modifiers::default());
    draw(cx);

    assert_eq!(
        view.read_with(cx, |view, _| view.menu.page),
        Some(Page::NavigationHistory)
    );
    assert!(cx.debug_bounds("nav-history-menu").is_some());
    // Row 0 is Overview, Row 1 is Devices tab, Row 2 is Terminal.
    let item1 = cx.debug_bounds("nav-history-item-1").unwrap();
    cx.simulate_click(item1.center(), Modifiers::default());
    draw(cx);

    assert_eq!(view.read_with(cx, |view, _| view.menu.page), None);
    assert_eq!(view.read_with(cx, |view, _| view.activity_section()), None);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(devices_tab));
    assert!(view.read_with(cx, |view, cx| view.can_travel(Step::Back, cx)));
    assert!(view.read_with(cx, |view, cx| view.can_travel(Step::Forward, cx)));
}

#[gpui::test]
fn back_and_forward_walk_across_split_groups(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let left_tab = open_page_tab(&view, cx, Location::Devices);

    // Split into a second group and show a different page tab there.
    let (left, right, right_tab) = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.command(crate::controls::Command::SplitEditor, window, cx);
        });
        let slots = view.read(cx).group_slots();
        let (left, right) = (slots[0].id, slots[1].id);
        let (scope, workspace) = view.read(cx).browser_key().unwrap();
        let right_tab = cx
            .global_mut::<Store>()
            .open(scope, &workspace, Some(Location::DemoJournal), None)
            .unwrap();
        view.update(cx, |view, cx| {
            view.show_browser_tab_in(Some(right), right_tab, window, cx);
        });
        (left, right, right_tab)
    });
    draw(cx);

    assert_eq!(
        view.read_with(cx, |view, _| view.active_group()),
        Some(right)
    );
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(right_tab));

    // Back returns focus to the left group and its tab.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.active_group()),
        Some(left)
    );
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(left_tab));

    // Forward returns focus to the right group and its tab.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    draw(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view.active_group()),
        Some(right)
    );
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(right_tab));
}

#[gpui::test]
fn back_and_forward_walk_across_core_terminal_split_panes(cx: &mut TestAppContext) {
    use crate::controls::Command;
    use crate::core_terminals::tests::commands::{id, run, window_with_split};

    let (view, cx, tab) = window_with_split(cx, &["t1", "t2", "t3"]);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_core_pane(tab, &id("t1"), window, cx);
        });
    });
    run(&view, cx, Command::FocusRight);
    run(&view, cx, Command::FocusRight);
    cx.update(|window, cx| {
        assert_eq!(
            view.read(cx).core_command_pane(window, cx),
            Some((tab, id("t3")))
        );
    });

    // Back walks t3 -> t2 -> t1.
    run(&view, cx, Command::Back);
    cx.update(|window, cx| {
        assert_eq!(
            view.read(cx).core_command_pane(window, cx),
            Some((tab, id("t2")))
        );
    });
    run(&view, cx, Command::Back);
    cx.update(|window, cx| {
        assert_eq!(
            view.read(cx).core_command_pane(window, cx),
            Some((tab, id("t1")))
        );
    });

    // Forward walks t1 -> t2 -> t3.
    run(&view, cx, Command::Forward);
    cx.update(|window, cx| {
        assert_eq!(
            view.read(cx).core_command_pane(window, cx),
            Some((tab, id("t2")))
        );
    });
    run(&view, cx, Command::Forward);
    cx.update(|window, cx| {
        assert_eq!(
            view.read(cx).core_command_pane(window, cx),
            Some((tab, id("t3")))
        );
    });
}

fn ready_surface(
    snapshot: &sheprd_client::protocol::ClientShellSnapshot,
    pane: &str,
    cols: u16,
    rows: u16,
) -> std::sync::Arc<sheprd_client::protocol::PaneSurfaceFrame> {
    let rect = sheprd_client::protocol::SurfaceRect {
        x: 0,
        y: 0,
        width: cols,
        height: rows,
    };
    std::sync::Arc::new(sheprd_client::protocol::PaneSurfaceFrame {
        boot_id: snapshot.boot_id.clone(),
        projection_revision: snapshot.revision,
        surface_revision: 1,
        frame: sheprd_client::protocol::FrameData {
            width: cols,
            height: rows,
            cells: vec![],
            cursor: None,
            hyperlinks: vec![],
            graphics: vec![],
        },
        panes: vec![sheprd_client::protocol::PaneSurfacePane {
            pane_id: pane.into(),
            content_revision: 1,
            rect,
            inner_rect: rect,
            scrollbar_rect: None,
            scroll: None,
            focused: true,
            mouse_reporting: false,
            sgr_pixel_mouse: false,
            alternate_screen_active: false,
            pixel_width: u32::from(cols) * 10,
            pixel_height: u32::from(rows) * 20,
        }],
        splits: vec![],
        popup: None,
        graphics: Default::default(),
    })
}

#[gpui::test]
fn pending_jump_from_activity_menu_keeps_its_place_until_daemon_settles(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let peer = crate::window::MockPeer::advertising(&["pane.focus", "surface.activate"]);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
            let mut p1 = snapshot.panes[0].clone();
            p1.pane_id = "p1".into();
            p1.focused = true;
            snapshot.panes[0].focused = false;
            snapshot.panes.push(p1);
            snapshot.focused_pane_id = Some("p1".into());
            let snap = std::sync::Arc::new(snapshot.clone());
            view.live.status = crate::state::ConnectionStatus::Connected;
            view.live.snapshot = Some(snap.clone());
            view.endpoints[0].live.status = crate::state::ConnectionStatus::Connected;
            view.endpoints[0].live.snapshot = Some(snap);
            view.observe_nav_history(Some(window), cx);

            // Wire a ready surface and mock connection so pane.focus queues.
            let size = view.options.surface_size;
            view.live.surface = Some(ready_surface(&snapshot, "p1", size.cols, size.rows));
            view.live.supports_surface = true;
            view.live.activation = Some(crate::state::SurfaceActivation {
                request: "init".into(),
                boot: snapshot.boot_id.clone(),
                revision: Some(1),
                failed: false,
                focus: None,
                active: true,
            });
            let endpoint = &mut view.endpoints[0];
            let mut connection =
                crate::connection::ConnectionBridge::new(endpoint.connection.target.clone());
            connection.handle = Some(peer.client.handle.clone());
            *connection.inbox.lock().unwrap() = view.live.clone();
            endpoint.trade_connection(&mut connection, &mut view.live.clone());
            view.show_activity_panel(ActivityPanel::Overview, window, cx);
        });
    });
    draw(cx);
    // Sync surface frame dimensions after draw sets `options.surface_size`.
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let size = view.options.surface_size;
            let frame = &mut std::sync::Arc::make_mut(view.live.surface.as_mut().unwrap()).frame;
            frame.width = size.cols;
            frame.height = size.rows;
            view.endpoints[0].live = view.live.clone();
            *view.endpoints[0].connection.inbox.lock().unwrap() = view.live.clone();
        });
    });
    // Trail is now [p0, p1, Overview]. Jump from Overview directly to p0 (index 0).
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.input_ready());
            view.travel_to(0, window, cx);
            assert_eq!(view.nav_history.travel_index(), Some(0));
            assert!(view.nav_history.pending_reveal().is_some());
        });
    });
    // Intermediate render sees underlying p1 before daemon answers: must NOT
    // cancel travel or append p1.
    draw(cx);
    view.read_with(cx, |view, _| {
        assert_eq!(view.nav_history.travel_index(), Some(0));
        assert!(view.nav_history.pending_reveal().is_some());
    });

    // Daemon settles on p0: cursor lands at 0 and Forward still walks to p1.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let mut snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
            snapshot.focused_pane_id = Some("p0".into());
            let snap = std::sync::Arc::new(snapshot);
            view.live.snapshot = Some(snap.clone());
            view.endpoints[0].live.snapshot = Some(snap);
            if let Some(activation) = &mut view.live.activation {
                activation.focus = None;
                activation.revision = Some(2);
            }
            view.observe_nav_history(None, cx);
            assert_eq!(view.nav_history.travel_index(), None);
            let current = view.current_stop(None, cx);
            assert!(matches!(
                view.nav_history.peek(Step::Forward, current.as_ref(), |s| view.stop_reachable(s, cx)),
                Some((1, Stop::HerdrPane { pane, .. })) if pane == "p1"
            ));
        });
    });
}

#[gpui::test]
fn deferred_core_pane_reveal_without_window_restores_keyboard_focus(cx: &mut TestAppContext) {
    use crate::core_terminals::tests::commands::{id, window_with_split};

    let (view, cx, tab) = window_with_split(cx, &["t1"]);
    let peer = crate::window::MockPeer::advertising(&["workspace.focus", "surface.activate"]);
    let (w0_snapshot, w1_snapshot) = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.sidebar_style.activity_bar = true;
            let mut w0 = (**view.live.snapshot.as_ref().unwrap()).clone();
            let mut ws1 = w0.workspaces[0].clone();
            ws1.workspace_id = "other-ws".into();
            ws1.active_tab_id = "t_other".into();
            ws1.focused = false;
            w0.workspaces.push(ws1);
            let w0_arc = std::sync::Arc::new(w0.clone());
            view.live.status = crate::state::ConnectionStatus::Connected;
            view.live.snapshot = Some(w0_arc.clone());
            view.endpoints[0].live.status = crate::state::ConnectionStatus::Connected;
            view.endpoints[0].live.snapshot = Some(w0_arc);
            view.nav_history.clear();
            view.show_core_pane(tab, &id("t1"), window, cx);

            // Switch to Overview (taking keyboard focus onto section_focus) and
            // move the Herdr snapshot onto another workspace.
            view.show_activity_panel(ActivityPanel::Overview, window, cx);
            let mut w1 = w0.clone();
            w1.focused_workspace_id = Some("other-ws".into());
            w1.workspaces[0].focused = false;
            w1.workspaces.last_mut().unwrap().focused = true;
            let w1_arc = std::sync::Arc::new(w1.clone());
            view.live.snapshot = Some(w1_arc.clone());
            view.endpoints[0].live.snapshot = Some(w1_arc);

            let size = view.options.surface_size;
            view.live.surface = Some(ready_surface(&w1, "p0", size.cols, size.rows));
            view.live.supports_surface = true;
            view.live.activation = Some(crate::state::SurfaceActivation {
                request: "init".into(),
                boot: w1.boot_id.clone(),
                revision: Some(1),
                failed: false,
                focus: None,
                active: true,
            });
            let endpoint = &mut view.endpoints[0];
            let mut connection =
                crate::connection::ConnectionBridge::new(endpoint.connection.target.clone());
            connection.handle = Some(peer.client.handle.clone());
            *connection.inbox.lock().unwrap() = view.live.clone();
            endpoint.trade_connection(&mut connection, &mut view.live.clone());
            (w0, w1)
        })
    });
    let _ = w1_snapshot;
    draw(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let size = view.options.surface_size;
            let frame = &mut std::sync::Arc::make_mut(view.live.surface.as_mut().unwrap()).frame;
            frame.width = size.cols;
            frame.height = size.rows;
            view.endpoints[0].live = view.live.clone();
            *view.endpoints[0].connection.inbox.lock().unwrap() = view.live.clone();
        });
    });

    // Travel Back from Overview to the CorePane in w0 (queues workspace.focus("w0")).
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.input_ready());
            view.travel(Step::Back, window, cx);
            assert!(matches!(
                view.nav_history.pending_reveal(),
                Some(PendingReveal::CorePane { .. })
            ));
        });
    });

    // Simulate poll_endpoints observing w0 arrival WITHOUT a Window.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let w0_arc = std::sync::Arc::new(w0_snapshot);
            view.live.snapshot = Some(w0_arc.clone());
            view.endpoints[0].live.snapshot = Some(w0_arc);
            if let Some(activation) = &mut view.live.activation {
                activation.focus = None;
                activation.revision = Some(2);
            }
            view.observe_nav_history(None, cx);
        });
    });
    // Next frame must both display the core tab AND give its pane keyboard focus.
    draw(cx);
    assert_eq!(shown_in_active_group(&view, cx), Shown::Page(tab));
    cx.update(|window, cx| {
        assert_eq!(
            view.read(cx).core_command_pane(window, cx),
            Some((tab, id("t1")))
        );
    });
}
