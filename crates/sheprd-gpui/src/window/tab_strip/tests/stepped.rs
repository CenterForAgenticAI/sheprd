use super::*;
use crate::{config::TabLayoutMode, sidebar::slide::Cover};

fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
}

/// Draws the window with `shown` of the sidebar left.
fn hold(
    view: &Entity<SheprdWindow>,
    shown: Option<f32>,
    cx: &mut VisualTestContext,
) -> Option<Cover> {
    view.update(cx, |view, cx| {
        view.sidebar_slide.held = shown;
        view.sidebar_view.update(cx, |_, cx| cx.notify());
        cx.notify();
    });
    redraw(cx);
    view.read_with(cx, |view, _| view.sidebar_slide.cover)
}

fn near(a: Pixels, b: Pixels) -> bool {
    (a - b).abs() <= px(0.5)
}

#[gpui::test]
fn the_card_leaves_the_controls_their_corner(cx: &mut TestAppContext) {
    let (view, cx) = layouts::strip(cx, TabLayoutMode::Stepped);
    view.update(cx, |view, cx| {
        view.toggle_sidebar();
        cx.notify();
    });
    redraw(cx);
    let controls = cx.debug_bounds("strip-titlebar-leading").unwrap();
    let recorded = view.read_with(cx, |view, _| view.browser.card_controls.get());
    assert_eq!(recorded, Some(controls));
    let tab = cx.debug_bounds("tab-w1:t1").unwrap();
    assert!(tab.left() >= controls.right(), "{tab:?} {controls:?}");
    // The chrome is kept beside and under what the card holds.
    let card = cx.debug_bounds("stepped-card").unwrap();
    let group = cx.debug_bounds("group").unwrap();
    assert!(near(group.left(), card.left()));
    assert!(near(card.right() - group.right(), px(6.)));
    assert!(near(card.bottom() - group.bottom(), px(6.)));
}

#[gpui::test]
fn the_card_slides_over_a_sidebar_that_holds_still(cx: &mut TestAppContext) {
    let (view, cx) = layouts::strip(cx, TabLayoutMode::Stepped);
    assert_eq!(hold(&view, None, cx), None);
    let open = (
        cx.debug_bounds("terminal").unwrap(),
        cx.debug_bounds("tab-w1:t1").unwrap(),
        cx.debug_bounds("strip-titlebar-trailing").unwrap(),
        cx.debug_bounds("sidebar-titlebar").unwrap(),
    );
    let mut last = open.0.left();
    let mut stopped = false;
    for shown in [0.9, 0.6, 0.3, 0.1, 0.] {
        let cover = hold(&view, Some(shown), cx).unwrap();
        let terminal = cx.debug_bounds("terminal").unwrap();
        // It moves with the edge at one size, so it is never resized.
        assert_eq!(terminal.size, open.0.size, "{shown}");
        assert!(terminal.left() < last, "{shown}");
        assert!(near(terminal.left(), open.0.left() - px(cover.reach())));
        last = terminal.left();
        // The window's own controls stay where they were, at both ends.
        assert_eq!(
            cx.debug_bounds("strip-titlebar-trailing").unwrap(),
            open.2,
            "{shown}"
        );
        let header = cx.debug_bounds("sidebar-titlebar").unwrap();
        assert_eq!(header.origin, open.3.origin);
        assert!(near(header.right(), px(cover.upper)));
        // The upper part stops at them; the lower one goes on.
        assert!(cover.upper >= cover.controls);
        stopped |= cover.upper > cover.edge;
        let tab = cx.debug_bounds("tab-w1:t1").unwrap();
        assert!(tab.left() >= px(cover.upper) && tab.left() < open.1.left());
    }
    assert!(stopped);
}

#[gpui::test]
fn the_slide_ends_where_the_closed_window_begins(cx: &mut TestAppContext) {
    let (view, cx) = layouts::strip(cx, TabLayoutMode::Stepped);
    hold(&view, Some(0.), cx);
    let parts = ["terminal", "tab-w1:t1"];
    let slid = parts.map(|part| cx.debug_bounds(part).unwrap().left());
    view.update(cx, |view, _| view.toggle_sidebar());
    assert_eq!(hold(&view, None, cx), None);
    let settled = parts.map(|part| cx.debug_bounds(part).unwrap().left());
    for ((part, slid), settled) in parts.iter().zip(slid).zip(settled) {
        assert!(near(slid, settled), "{part}: {slid:?} then {settled:?}");
    }
}

#[gpui::test]
fn the_panel_fades_out_and_only_a_rail_fades_in(cx: &mut TestAppContext) {
    let (view, cx) = layouts::strip(cx, TabLayoutMode::Stepped);
    let cover = hold(&view, Some(1.), cx).unwrap();
    let at = |shown, rail| Cover {
        shown,
        rail,
        ..cover
    };
    assert_eq!(at(1., true).opacity(), 1.);
    assert!(at(0.27, true).opacity() < 0.05);
    assert!(!at(0.27, true).shows_rail());
    assert!(at(0.25, true).opacity() < 0.05);
    assert!(at(0., true).shows_rail() && at(0., true).opacity() > 0.99);
    // A sidebar that closes to nothing never comes back into sight.
    for shown in [0.25, 0.1, 0.] {
        assert!(!at(shown, false).shows_rail());
        assert_eq!(at(shown, false).opacity(), 0.);
    }
}

#[gpui::test]
fn other_layouts_slide_their_sidebar_as_before(cx: &mut TestAppContext) {
    for &mode in TabLayoutMode::ALL {
        let (view, cx) = layouts::strip(cx, mode);
        let covered = hold(&view, Some(0.5), cx).is_some();
        assert_eq!(covered, mode == TabLayoutMode::Stepped, "{mode}");
        assert_eq!(cx.debug_bounds("stepped-card").is_some(), covered, "{mode}");
    }
}

#[gpui::test]
fn translucent_card_has_no_rectangular_fill_under_its_top_inset(cx: &mut TestAppContext) {
    let (view, cx) = layouts::strip(cx, TabLayoutMode::Stepped);
    assert!(cx.debug_bounds("stepped-background").is_none());
    view.update(cx, |view, cx| {
        view.config.backdrop.opacity = 0.5;
        cx.notify();
    });
    for shown in [None, Some(0.5), Some(0.)] {
        hold(&view, shown, cx);
        let frame = cx.debug_bounds("stepped-card").unwrap();
        assert!(cx.debug_bounds("stepped-background").is_some());
        let strip = cx.debug_bounds("tab-scroller").unwrap();
        // The two shaped paths supply the only background here. A strip
        // quad or a margin quad would darken the inset a second time.
        let sample = point(strip.center().x, frame.top() + px(2.));
        cx.update(|window, _| {
            let sample = sample.scale(window.scale_factor());
            assert!(
                !window.painted_quads().iter().any(|quad| {
                    quad.bounds.contains(&sample)
                        && quad.content_mask.bounds.contains(&sample)
                        && quad.background.as_solid().is_some_and(|color| color.a > 0.)
                }),
                "{shown:?}"
            );
        });
    }
}

#[gpui::test]
fn starting_a_slide_does_not_darken_the_translucent_sidebar(cx: &mut TestAppContext) {
    let (view, cx) = layouts::strip(cx, TabLayoutMode::Stepped);
    view.update(cx, |view, cx| {
        view.config.backdrop.opacity = 0.5;
        cx.notify();
    });
    for shown in [None, Some(1.)] {
        let cover = hold(&view, shown, cx);
        assert_eq!(cover.is_some(), shown.is_some());
        let sidebar = cx.debug_bounds("sidebar").unwrap();
        let layers = crate::window::tests::backdrop::layers(cx, sidebar);
        assert_eq!(layers, [0.5], "{shown:?}");
    }
}
