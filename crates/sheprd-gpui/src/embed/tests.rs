#![allow(clippy::expect_used)]

use crate::embed::*;
use crate::redraw::Counters;
use crate::sidebar::layout_tests::{fixture_window, run_frames};
use gpui::{
    AnchoredPositionMode, FocusHandle, InteractiveElement as _, IntoElement, Modifiers,
    MouseButton, MouseDownEvent, MouseUpEvent, ParentElement as _, TestAppContext,
    VisualTestContext, anchored, deferred, div, point, px, size,
};
use std::time::Duration;

/// A host's window: a sidebar region beside the main view, and the overlay
/// over both, deferred and window-sized as `luau_window::SheprdRegion` draws
/// it, so the mark layer it holds paints after every region.
struct Shell {
    focus: FocusHandle,
    main: AnyView,
    region: AnyView,
    overlay: AnyView,
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        div()
            .id("hosted-shell")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .child(div().w(px(280.)).h_full().child(self.region.clone()))
            .child(div().flex_1().h_full().child(self.main.clone()))
            .child(deferred(
                anchored()
                    .position_mode(AnchoredPositionMode::Window)
                    .position(point(px(0.), px(0.)))
                    .child(
                        div()
                            .w(size.width)
                            .h(size.height)
                            .child(self.overlay.clone()),
                    ),
            ))
    }
}

/// The hosted window and its `region`, drawn once.
fn hosted(
    region: Region,
    cx: &mut TestAppContext,
) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    Counters::enable(cx);
    let mut main = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.hosted = true;
            view
        });
        main = Some(view.clone());
        let host = Host {
            window: view.clone(),
        };
        Shell {
            focus: cx.focus_handle(),
            main: host.main(),
            region: host.region(region, cx),
            overlay: host.region(Region::Overlay, cx),
        }
    });
    let main = main.expect("the window view was built");
    renders(cx);
    (main, cx)
}

fn row_renders(cx: &App) -> u64 {
    Counters::get(cx, "render.worktrees") + Counters::get(cx, "render.agents")
}

fn renders(cx: &mut VisualTestContext) -> u64 {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        row_renders(cx)
    })
}

#[gpui::test]
fn a_cached_region_skips_terminal_frames_and_follows_the_window(cx: &mut TestAppContext) {
    let (main, cx) = hosted(Region::Worktrees, cx);
    let first = renders(cx);
    assert!(first > 0, "the region draws at first");

    // Terminal output only redraws the surface: the rows are reused.
    for _ in 0..3 {
        main.update(cx, |view, cx| view.redraw_terminal(cx));
        assert_eq!(renders(cx), first);
    }

    main.update(cx, |_, cx| cx.notify());
    let notified = renders(cx);
    assert!(
        notified > first,
        "a change to the window draws the rows again"
    );

    let sidebar = cx.update(|_, cx| main.read(cx).sidebar_view.clone());
    sidebar.update(cx, |_, cx| cx.notify());
    assert!(
        renders(cx) > notified,
        "so does a change to the sidebar alone"
    );
}

#[gpui::test]
fn braille_frames_reuse_the_body_but_terminal_and_window_changes_redraw_it(
    cx: &mut TestAppContext,
) {
    let (main, cx) = hosted(Region::Agents, cx);
    main.update(cx, |view, cx| {
        view.config.status_icons = crate::config::StatusIcons::Braille;
        cx.notify();
    });
    run_frames(cx, 2, Duration::from_millis(100));
    let counts = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            (
                Counters::get(cx, "render.body"),
                main.read(cx).mark_layer.read(cx).renders,
            )
        })
    };
    let (initial, marks) = counts(cx);
    assert!(initial > 0);
    assert!(cx.debug_bounds("status-braille").is_some());
    run_frames(cx, 5, Duration::from_millis(100));
    let (body, animated) = counts(cx);
    assert!(animated >= marks + 5);
    assert_eq!(body, initial);
    assert!(cx.debug_bounds("status-braille").is_some());
    main.update(cx, |view, cx| view.redraw_terminal(cx));
    renders(cx);
    let (surface, _) = counts(cx);
    assert!(surface > body);
    main.update(cx, |_, cx| cx.notify());
    renders(cx);
    let (changed, _) = counts(cx);
    assert!(changed > surface);

    cx.simulate_resize(size(px(1040.), px(650.)));
    renders(cx);
    assert!(counts(cx).0 > changed);
    assert!(cx.debug_bounds("window-body").is_some());
}

#[gpui::test]
fn load_updates_redraw_host_rows_and_reuse_the_chat_body(cx: &mut TestAppContext) {
    let (main, cx) = hosted(Region::Worktrees, cx);
    let rows = renders(cx);
    let bodies = cx.update(|_, cx| Counters::get(cx, "render.body"));
    assert!(bodies > 0);
    main.update(cx, |view, cx| view.load_changed(cx));
    assert_eq!(
        cx.update(|_, cx| Counters::get(cx, "request.load_regions")),
        1
    );
    assert!(renders(cx) > rows);
    assert_eq!(cx.update(|_, cx| Counters::get(cx, "render.body")), bodies);
}

#[gpui::test]
fn load_updates_leave_unrelated_agent_rows_alone(cx: &mut TestAppContext) {
    let (main, cx) = hosted(Region::Agents, cx);
    let rows = renders(cx);
    main.update(cx, |view, cx| view.load_changed(cx));
    assert_eq!(renders(cx), rows);
}

#[gpui::test]
fn a_cached_body_keeps_a_viewer_until_a_render_omits_it(cx: &mut TestAppContext) {
    let (main, cx) = hosted(Region::Worktrees, cx);
    let drawn = std::time::Instant::now();
    renders(cx);
    assert!(main.read_with(cx, |view, _| view.viewer_drawn(Some(drawn))));
    main.update(cx, |view, cx| view.redraw_terminal(cx));
    renders(cx);
    assert!(!main.read_with(cx, |view, _| view.viewer_drawn(Some(drawn))));
    assert!(!main.read_with(cx, |view, _| view.viewer_drawn(None)));
}

#[gpui::test]
fn a_hidden_window_suspends_cached_viewers_and_redraws_on_return(cx: &mut TestAppContext) {
    let (main, cx) = hosted(Region::Worktrees, cx);
    let drawn = std::time::Instant::now();
    let current =
        |cx: &mut VisualTestContext| main.read_with(cx, |view, _| view.viewer_drawn(Some(drawn)));
    assert!(current(cx));
    let before = cx.update(|_, cx| Counters::get(cx, "render.body"));
    cx.simulate_visibility_change(gpui::WindowVisibility::Hidden);
    assert!(!current(cx));
    assert_eq!(cx.update(|_, cx| Counters::get(cx, "render.body")), before);

    cx.simulate_visibility_change(gpui::WindowVisibility::Visible);
    renders(cx);
    assert!(cx.update(|_, cx| Counters::get(cx, "render.body")) > before);
    assert!(
        !current(cx),
        "a stale viewer cannot resume unless it is drawn again"
    );
    assert!(main.read_with(cx, |view, _| {
        view.viewer_drawn(Some(std::time::Instant::now()))
    }));
}

/// The strip learns whether Back and Forward fit while a frame is drawn, so
/// the cached body must be drawn once more even if nothing else changes.
#[gpui::test]
fn a_resize_that_squeezes_the_strip_redraws_back_and_forward(cx: &mut TestAppContext) {
    let (main, cx) = hosted(Region::Overlay, cx);
    // With no sidebar the strip leads with the toggle, Back, and Forward.
    main.update(cx, |view, cx| {
        view.settings.shared = Some(
            crate::herdr_settings::Settings::parse_text("[ui]\nsidebar_collapsed_mode = 'hidden'")
                .expect("valid settings"),
        );
        view.toggle_sidebar();
        cx.notify();
    });
    let settle = |width: f32, cx: &mut VisualTestContext| {
        cx.simulate_resize(size(px(width), px(600.)));
        for _ in 0..3 {
            cx.run_until_parked();
            renders(cx);
        }
        (
            main.read_with(cx, |view, _| view.strip_navigation_fits),
            cx.debug_bounds("titlebar-back").is_some(),
        )
    };
    assert_eq!(settle(1400., cx), (true, true));
    let squeezed = (300..1400).rev().step_by(20).any(|width| {
        let (fits, drawn) = settle(width as f32, cx);
        assert_eq!(fits, drawn, "at {width}");
        !fits
    });
    assert!(squeezed);
    assert_eq!(settle(1400., cx), (true, true));
}

/// A hosted SVG spinner stays in its cached region across frames.
#[gpui::test]
fn hosted_spinners_stay_in_their_cached_region(cx: &mut TestAppContext) {
    let (_main, cx) = hosted(Region::Agents, cx);
    let first = renders(cx);
    cx.update(|window, cx| {
        let marks = Marks::of(window, cx).expect("the window has a layer");
        assert_eq!(marks.len(), 0);
    });
    assert!(cx.debug_bounds("status-orbit").is_some());

    run_frames(cx, 4, Duration::from_millis(150));
    cx.update(|_, cx| {
        assert_eq!(row_renders(cx), first);
    });
    assert!(cx.debug_bounds("status-orbit").is_some());
}

/// Opening the rename dialog in a hosted (Moonframe) window focuses the dialog
/// and preselects the workspace title so typing replaces it immediately without
/// having to click the input first.
#[gpui::test]
fn renaming_a_workspace_in_hosted_window_focuses_and_preselects_title(cx: &mut TestAppContext) {
    let (main, cx) = hosted(Region::Worktrees, cx);
    cx.simulate_resize(size(px(900.), px(700.)));
    cx.update(|window, cx| {
        crate::bind_keys(cx);
        window.activate_window();
        main.update(cx, |view, cx| {
            view.live.status = crate::state::ConnectionStatus::Connected;
            let elsewhere = cx.focus_handle();
            window.focus(&elsewhere, cx);
            view.open_workspace_menu("w3", point(px(20.), px(40.)), window, cx);
            // Even if focus drifted while the popover was open, clicking
            // Rename in the popover restores focus and selects the full title.
            window.focus(&elsewhere, cx);
        });
        window.draw(cx).clear(cx);
    });

    let rename = cx
        .debug_bounds("workspace-menu-Rename")
        .expect("Rename tile in workspace popover")
        .center();
    cx.simulate_click(rename, Modifiers::default());
    cx.update(|window, cx| {
        let view = main.read(cx);
        assert_eq!(
            view.menu.page,
            Some(crate::menu::Page::Dialog(
                crate::menu::WorkspaceAction::Rename
            ))
        );
        assert!(
            view.menu.focus.is_focused(window),
            "rename dialog should hold focus"
        );
        let input = view.menu.input.as_ref().expect("rename input");
        let label = &view.live.snapshot.as_ref().expect("snapshot").workspaces[3].label;
        assert_eq!(&input.text, label);
        assert_eq!(input.selection, 0..label.len());
        window.draw(cx).clear(cx);
    });

    // Typing replaces the preselected title without clicking the input.
    cx.simulate_keystrokes("x");
    cx.update(|window, cx| {
        let view = main.read(cx);
        assert!(view.menu.focus.is_focused(window));
        assert_eq!(
            view.menu.input.as_ref().map(|input| input.text.as_str()),
            Some("x")
        );
    });
}

#[gpui::test]
fn double_clicking_a_workspace_in_hosted_window_focuses_and_preselects_title(
    cx: &mut TestAppContext,
) {
    let (main, cx) = hosted(Region::Worktrees, cx);
    cx.simulate_resize(size(px(900.), px(700.)));
    cx.update(|window, cx| {
        crate::bind_keys(cx);
        window.activate_window();
        main.update(cx, |view, _| {
            view.live.status = crate::state::ConnectionStatus::Connected;
        });
        window.draw(cx).clear(cx);
    });

    let position = cx
        .debug_bounds("row-agent-launcher")
        .expect("workspace row in hosted Region::Worktrees")
        .center();
    for click_count in 1..=2 {
        cx.simulate_event(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count,
            ..Default::default()
        });
        cx.simulate_event(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count,
            ..Default::default()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    cx.update(|window, cx| {
        let view = main.read(cx);
        assert_eq!(
            view.menu.page,
            Some(crate::menu::Page::Dialog(
                crate::menu::WorkspaceAction::Rename
            ))
        );
        assert!(
            view.menu.focus.is_focused(window),
            "rename dialog should be focused inside hosted shell"
        );
        let input = view.menu.input.as_ref().expect("rename input");
        let label = &view.live.snapshot.as_ref().expect("snapshot").workspaces[3].label;
        assert_eq!(&input.text, label);
        assert_eq!(input.selection, 0..label.len());
    });

    cx.simulate_keystrokes("z");
    cx.update(|_, cx| {
        assert_eq!(
            main.read(cx)
                .menu
                .input
                .as_ref()
                .map(|input| input.text.as_str()),
            Some("z")
        );
    });
}
