use super::*;

#[gpui::test]
fn sidebar_split_drag_clamps_releases_outside_and_resets(cx: &mut gpui::TestAppContext) {
    use gpui::{MouseButton, MouseDownEvent};

    let (view, cx) = cx.add_window_view(fixture_window);
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let sidebar = cx.debug_bounds("sidebar").unwrap();
    let initial_spaces = cx.debug_bounds("spaces-section").unwrap();
    let initial_agents = cx.debug_bounds("agents-section").unwrap();
    let footer = cx.debug_bounds("device-footer").unwrap();
    assert!((initial_spaces.size.height - initial_agents.size.height).abs() <= px(1.));

    for (requested, expected) in [(0.7, 0.7), (0.3, 0.3), (-0.5, 0.1), (1.5, 0.9)] {
        let divider = cx.debug_bounds("sidebar-split-resize").unwrap();
        let available = sidebar.size.height - divider.size.height - footer.size.height;
        // Move and release outside the sidebar as well as outside the divider.
        let end = point(
            sidebar.right() + px(100.),
            sidebar.top() + divider.size.height / 2. + available * requested,
        );
        cx.simulate_mouse_down(divider.center(), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
        view.read_with(cx, |view, _| {
            assert!(view.sidebar_drag.is_some());
            assert!((view.sidebar_split.unwrap() - expected).abs() < 0.0001);
            assert!(view.sidebar_split_modified);
            assert_eq!(view.sidebar_width, None);
        });
        let spaces = cx.debug_bounds("spaces-section").unwrap();
        let agents = cx.debug_bounds("agents-section").unwrap();
        let divider = cx.debug_bounds("sidebar-split-resize").unwrap();
        assert!((spaces.size.height - available * expected).abs() <= px(1.));
        assert!((agents.size.height - available * (1. - expected)).abs() <= px(1.));
        assert_eq!(spaces.bottom(), divider.top());
        assert_eq!(divider.bottom(), agents.top());
        assert_eq!(agents.bottom(), footer.top());

        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        let released = view.read_with(cx, |view, _| {
            assert!(view.sidebar_drag.is_none());
            view.sidebar_split
        });
        cx.simulate_mouse_move(sidebar.center(), None, Modifiers::default());
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
        assert_eq!(view.read_with(cx, |view, _| view.sidebar_split), released);
        assert_eq!(cx.debug_bounds("spaces-section").unwrap(), spaces);
    }

    let position = cx.debug_bounds("sidebar-split-resize").unwrap().center();
    cx.simulate_event(MouseDownEvent {
        position,
        button: MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    cx.simulate_mouse_move(sidebar.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(sidebar.center(), MouseButton::Left, Modifiers::default());
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    view.read_with(cx, |view, _| {
        assert_eq!(view.sidebar_split, None);
        assert!(view.sidebar_drag.is_none());
        assert!(view.sidebar_split_modified);
    });
    assert_eq!(cx.debug_bounds("spaces-section").unwrap(), initial_spaces);
    assert_eq!(cx.debug_bounds("agents-section").unwrap(), initial_agents);
}

#[gpui::test]
fn sidebar_split_preserves_independent_scrolling_and_agents_toggle(cx: &mut gpui::TestAppContext) {
    use gpui::{MouseButton, ScrollDelta, ScrollEvent};

    let (view, cx) = overflowing_lists(cx);
    let divider = cx.debug_bounds("sidebar-split-resize").unwrap();
    let end = divider.center() + point(px(0.), px(-80.));
    cx.simulate_mouse_down(divider.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let split = view.read_with(cx, |view, _| view.sidebar_split.unwrap());
    assert!(split < 0.5);
    let spaces = cx.debug_bounds("spaces-section").unwrap();
    let agents = cx.debug_bounds("agents-section").unwrap();

    for (index, selector) in [(0, "spaces-scroll"), (1, "agents-scroll")] {
        let before = view.read_with(cx, |view, _| {
            view.sidebar_scroll.each_ref().map(|scroll| scroll.offset())
        });
        let position = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(-40.))),
            ..Default::default()
        });
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
        view.read_with(cx, |view, _| {
            assert!(view.sidebar_scroll[index].offset().y < before[index].y);
            assert_eq!(view.sidebar_scroll[1 - index].offset(), before[1 - index]);
            assert_eq!(view.sidebar_split, Some(split));
        });
    }
    let offsets = view.read_with(cx, |view, _| {
        view.sidebar_scroll.each_ref().map(|scroll| scroll.offset())
    });
    for show_agents in [false, true] {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.config.show_agents = show_agents;
                cx.notify();
            });
            cx.default_global::<TextProbes>().0.clear();
            window.refresh();
            full_draw(window, cx).clear(cx);
            assert_eq!(
                cx.global::<TextProbes>().0.contains_key("Claude Code"),
                show_agents
            );
        });
        view.read_with(cx, |view, _| {
            assert_eq!(view.sidebar_split, Some(split));
            assert_eq!(
                view.sidebar_scroll.each_ref().map(|scroll| scroll.offset()),
                offsets
            );
        });
        let current_spaces = cx.debug_bounds("spaces-section").unwrap();
        if show_agents {
            assert_eq!(current_spaces, spaces);
            assert_eq!(cx.debug_bounds("agents-section").unwrap(), agents);
        } else {
            assert_eq!(
                current_spaces.size.height,
                cx.debug_bounds("sidebar").unwrap().size.height
                    - cx.debug_bounds("device-footer").unwrap().size.height
            );
        }
    }
}

fn overflowing_lists(
    cx: &mut gpui::TestAppContext,
) -> (Entity<SheprdWindow>, &mut gpui::VisualTestContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.agents = (0..40)
            .map(|i| {
                let mut agent = snapshot.agents[0].clone();
                agent.pane_id = format!("p{i}");
                agent
            })
            .collect();
        view
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    (view, cx)
}

#[gpui::test]
fn dragging_each_sidebar_thumb_scrolls_only_its_list(cx: &mut gpui::TestAppContext) {
    use gpui::MouseButton;

    let (view, cx) = overflowing_lists(cx);
    let resize = cx.debug_bounds("sidebar-resize").unwrap();
    for (index, selector) in [(0, "spaces-scroll"), (1, "agents-scroll")] {
        let list = cx.debug_bounds(selector).unwrap();
        let before = view.read_with(cx, |view, _| {
            view.sidebar_scroll.each_ref().map(|scroll| scroll.offset())
        });
        // Grab just clear of the resize strip, then leave the sidebar.
        let from = point(resize.left() - px(5.), list.top() + px(5.));
        let to = point(resize.right() + px(40.), list.bottom());
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
        view.read_with(cx, |view, _| {
            let scroll = &view.sidebar_scroll[index];
            assert!(scroll.max_offset().y > px(0.));
            assert_eq!(scroll.offset().y, -scroll.max_offset().y);
            assert_eq!(view.sidebar_scroll[1 - index].offset(), before[1 - index]);
            assert_eq!(view.sidebar_width, None);
            assert!(view.sidebar_drag.is_none());
        });
    }
}

#[gpui::test]
fn a_fresh_press_releases_a_stale_sidebar_grab(cx: &mut gpui::TestAppContext) {
    use gpui::{MouseButton, MouseDownEvent};

    let (view, cx) = overflowing_lists(cx);
    let resize = cx.debug_bounds("sidebar-resize").unwrap();
    for selector in ["spaces-scroll", "agents-scroll"] {
        let list = cx.debug_bounds(selector).unwrap();
        // No button-up or unpressed move between these two presses.
        cx.simulate_event(MouseDownEvent {
            position: point(resize.left() - px(5.), list.top() + px(5.)),
            button: MouseButton::Left,
            ..Default::default()
        });
    }
    let end = cx.debug_bounds("agents-scroll").unwrap().bottom_right();
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    view.read_with(cx, |view, _| {
        let [spaces, agents] = &view.sidebar_scroll;
        assert_eq!(spaces.offset().y, px(0.));
        assert_eq!(agents.offset().y, -agents.max_offset().y);
    });
}

#[gpui::test]
fn agent_actions_clear_the_scrollbar_in_both_directions(cx: &mut gpui::TestAppContext) {
    use sheprd_i18n::{Locale, Pseudo};

    let (view, cx) = overflowing_lists(cx);
    view.update(cx, |view, cx| {
        let pane = [(crate::endpoint::LOCAL, &["p0"][..])];
        view.agent_favorites = Arc::new(crate::agent_favorites::Sets::starred(&pane));
        view.agent_read = Arc::new(crate::agent_read::Sets::unread(&pane));
        view.live.status = crate::state::ConnectionStatus::Connected;
        Arc::make_mut(view.live.snapshot.as_mut().unwrap()).agents[0].agent_status =
            AgentStatus::Working;
        let target = view.pane_target("p0").unwrap();
        assert_eq!(
            view.set_finish_alert(target, true, cx),
            crate::finish_alerts::Asked::Waits
        );
    });
    for locale in [Locale::FALLBACK, Pseudo::Bidi.locale()] {
        crate::i18n::show(&locale);
        for grab in [16, 48] {
            view.update(cx, |view, _| {
                view.config.scrollbar_grab_width = toml::Value::Integer(grab).try_into().unwrap();
            });
            cx.update(|window, cx| full_draw(window, cx).clear(cx));
            let resize = cx.debug_bounds("sidebar-resize").unwrap();
            let row = cx.debug_bounds("row-agent-p0").unwrap();
            for selector in [
                "agent-star-local-p0",
                "agent-unread-local-p0",
                "agent-alert-local-p0",
            ] {
                let button = cx.debug_bounds(selector).unwrap();
                assert!(row.contains(&button.center()));
                let clearance = if crate::direction::is_rtl() {
                    button.left() - resize.right()
                } else {
                    resize.left() - button.right()
                };
                assert!(clearance >= px(grab as f32), "{selector}: {clearance:?}");
            }
        }
    }
    crate::i18n::show(&Locale::FALLBACK);
}

#[gpui::test]
fn hosted_complete_sidebar_keeps_the_native_resize_strip(cx: &mut gpui::TestAppContext) {
    use crate::window::host_regions::Region;
    use gpui::MouseButton;

    struct Hosted(Entity<SheprdWindow>);
    impl Render for Hosted {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |view, cx| {
                view.render_region(Region::Sidebar, window, cx)
            })
        }
    }
    let (host, cx) = cx.add_window_view(|window, cx| {
        Hosted(cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.hosted = true;
            view.config.agents_placement = crate::config::AgentsPlacement::Nested;
            view.live.snapshot = Some(Arc::new(snapshot(60)));
            view
        }))
    });
    let view = cx.update(|_, cx| host.read(cx).0.clone());
    cx.simulate_resize(size(px(800.), px(400.)));
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let resize = cx.debug_bounds("sidebar-resize").unwrap();
    let list = cx.debug_bounds("spaces-scroll").unwrap();
    // Inside the minimum grab area only if it clears the resize strip.
    let from = point(resize.left() - px(13.), list.top() + px(5.));
    let to = point(from.x, list.bottom());
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    let scroll = view.read_with(cx, |view, _| view.sidebar_scroll[0].clone());
    assert!(scroll.max_offset().y > px(0.));
    assert_eq!(scroll.offset().y, -scroll.max_offset().y);
    assert_eq!(view.read_with(cx, |view, _| view.sidebar_width), None);
    let from = point(resize.center().x, list.bottom() - px(5.));
    let to = from + point(px(30.), px(0.));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    assert!(view.read_with(cx, |view, _| view.sidebar_width.is_some()));
    assert_eq!(scroll.offset().y, -scroll.max_offset().y);
}
