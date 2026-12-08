#![allow(clippy::expect_used)]

use super::*;
use crate::sidebar::layout_tests::{fixture_window, run_frames};
use gpui::{
    AnchoredPositionMode, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    MouseUpEvent, ParentElement as _, TestAppContext, VisualTestContext, anchored, deferred, div,
    point, px,
};
use std::time::Duration;

/// A host's window: a sidebar region beside the main view, and the overlay
/// over both, deferred and window-sized as `luau_window::SheprdRegion` draws
/// it, so the mark layer it holds paints after every region.
struct Shell {
    focus: gpui::FocusHandle,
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

fn renders(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        cx.default_global::<RegionRenders>().0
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

/// Working agents spin in the overlay's mark layer: their marks stay drawn
/// across animation-only frames, which redraw the layer and never rebuild
/// the cached region holding their rows.
#[gpui::test]
fn hosted_spinners_draw_in_the_overlay_without_rebuilding_their_region(cx: &mut TestAppContext) {
    let (main, cx) = hosted(Region::Agents, cx);
    let layer = cx.update(|_, cx| main.read(cx).mark_layer.clone());
    let (first, layer_renders) = cx.update(|window, cx| {
        let marks = Marks::of(window, cx).expect("the window has a layer");
        assert!(
            marks.len() > 0,
            "the fixture's working agents reserve slots from the region"
        );
        (
            cx.default_global::<RegionRenders>().0,
            layer.read(cx).renders,
        )
    });
    assert!(cx.debug_bounds("status-orbit").is_some());

    run_frames(cx, 4, Duration::from_millis(150));
    cx.update(|_, cx| {
        assert_eq!(cx.default_global::<RegionRenders>().0, first);
        assert!(layer.read(cx).renders >= layer_renders + 4);
    });
    assert!(cx.debug_bounds("status-orbit").is_some());
}

/// Opening the rename dialog in a hosted (Moonframe) window focuses the dialog
/// and preselects the workspace title so typing replaces it immediately without
/// having to click the input first.
#[gpui::test]
fn renaming_a_workspace_in_hosted_window_focuses_and_preselects_title(cx: &mut TestAppContext) {
    let (main, cx) = hosted(Region::Worktrees, cx);
    cx.simulate_resize(gpui::size(px(900.), px(700.)));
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
    cx.simulate_click(rename, gpui::Modifiers::default());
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
        let label = &view.live.snapshot.as_ref().unwrap().workspaces[3].label;
        assert_eq!(&input.text, label);
        assert_eq!(input.selection, 0..label.len());
        window.draw(cx).clear(cx);
    });

    #[cfg(feature = "moonframe")]
    cx.update(|_, cx| {
        let host = Host {
            window: main.clone(),
        };
        assert_eq!(host.idle_focus_handle(cx), main.read(cx).menu.focus);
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

    #[cfg(feature = "moonframe")]
    cx.update(|window, cx| {
        main.update(cx, |view, cx| view.dismiss_menu(window, cx));
        let host = Host {
            window: main.clone(),
        };
        assert_eq!(host.idle_focus_handle(cx), main.read(cx).focus);
    });
}

#[gpui::test]
fn double_clicking_a_workspace_in_hosted_window_focuses_and_preselects_title(
    cx: &mut TestAppContext,
) {
    let (main, cx) = hosted(Region::Worktrees, cx);
    cx.simulate_resize(gpui::size(px(900.), px(700.)));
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
        let label = &view.live.snapshot.as_ref().unwrap().workspaces[3].label;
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
