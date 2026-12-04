#![allow(clippy::unwrap_used)]

use super::{Cull, Frame, RowKey, Shape};
use crate::{SheprdWindow, sidebar::layout_tests};
use gpui::{Bounds, Pixels, point, px, size};
use std::{collections::HashMap, sync::Arc};

fn shape() -> Shape {
    Shape::of(0., [false; 6], 0)
}

fn at(top: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(0.), px(top)), size(px(200.), px(28.)))
}

fn frame<'a>(cull: &'a Cull, rows: &[(&str, f32)]) -> Frame<'a> {
    let known = rows
        .iter()
        .map(|(workspace, top)| (RowKey::new("ssh:a", workspace), (shape(), at(*top))))
        .collect::<HashMap<_, _>>();
    // A 500 pt viewport at the top, so 500 pt either side is near.
    Frame::with(cull, known, (px(-500.), px(1000.)))
}

#[test]
fn only_a_row_far_out_of_view_and_laid_out_alike_is_a_placeholder() {
    let cull = Cull::default();
    let frame = frame(&cull, &[("near", 900.), ("far", 1200.), ("above", -600.)]);
    let key = |workspace| RowKey::new("ssh:a", workspace);
    assert!(frame.far(&key("near"), shape(), false).is_none());
    assert_eq!(frame.far(&key("far"), shape(), false), Some(px(28.)));
    assert_eq!(frame.far(&key("above"), shape(), false), Some(px(28.)));
    assert!(
        frame.far(&key("far"), shape(), true).is_none(),
        "held rows draw whole"
    );
    let grown = Shape::of(0., [false, true, false, false, false, false], 0);
    assert!(
        frame.far(&key("far"), grown, false).is_none(),
        "a new note draws it whole"
    );
    assert!(
        frame.far(&key("unseen"), shape(), false).is_none(),
        "nothing measured yet"
    );
}

#[test]
fn rows_after_one_that_changed_are_drawn_whole() {
    let cull = Cull::default();
    *cull.last.borrow_mut() = ["a", "b", "c", "d"]
        .iter()
        .enumerate()
        .map(|(index, workspace)| (index, RowKey::new("ssh:a", workspace), shape()))
        .collect();
    let frame = frame(
        &cull,
        &[("a", 2000.), ("b", 2100.), ("c", 2200.), ("d", 2300.)],
    );
    let key = |workspace| RowKey::new("ssh:a", workspace);
    assert!(frame.placeholder(0, key("a"), shape(), false).is_some());
    // "b" went, as when its host folds: "c" now sits where "b" was.
    assert!(frame.placeholder(1, key("c"), shape(), false).is_none());
    assert!(
        frame.placeholder(2, key("d"), shape(), false).is_none(),
        "rows after a change have moved"
    );
}

#[test]
fn each_frame_hands_its_rows_to_the_next() {
    let cull = Cull::default();
    {
        let frame = frame(&cull, &[]);
        frame.placeholder(3, RowKey::new("ssh:a", "w0"), shape(), false);
        frame.placeholder(4, RowKey::new("ssh:a", "w1"), shape(), true);
    }
    let last = cull.last.borrow();
    assert_eq!(last.len(), 2);
    assert_eq!(last[1].0, 4);
}

/// A window listing `hosts` hosts of eight workspaces each.
fn hosts(
    hosts: usize,
) -> impl FnOnce(&mut gpui::Window, &mut gpui::Context<SheprdWindow>) -> SheprdWindow {
    move |window, cx| {
        let mut view = layout_tests::fixture_window(window, cx);
        for index in 0..hosts {
            let mut endpoint = crate::endpoint::Endpoint::new(
                format!("ssh:build-{index:02}"),
                format!("build-{index:02}"),
                sheprd_client::ConnectTarget::Ssh {
                    target: format!("me@build-{index:02}"),
                    session: "default".into(),
                },
                true,
            );
            endpoint.never_connect();
            endpoint.live.snapshot = Some(Arc::new(layout_tests::ssh_snapshot(8)));
            view.endpoints.push(endpoint);
        }
        view
    }
}

#[gpui::test]
fn placeholders_keep_every_row_where_it_was_and_fill_in_when_scrolled_to(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(hosts(20));
    let last = "workspace-ssh:build-19-w7";
    // Every row drawn whole, to compare against.
    view.read_with(cx, |view, _| view.sidebar_cull.off.set(true));
    let whole = cx.update(|window, cx| {
        layout_tests::full_draw(window, cx).clear(cx);
        view.read(cx).sidebar_scroll[0].clone()
    });
    let rows = (0..400)
        .map_while(|index| whole.bounds_for_item(index))
        .collect::<Vec<_>>();
    assert!(rows.len() > 160, "{} rows", rows.len());
    let placed = |cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |view, _| view.sidebar_cull.placed.get())
    };
    assert_eq!(placed(cx), 0);

    view.read_with(cx, |view, _| view.sidebar_cull.off.set(false));
    cx.update(|window, cx| layout_tests::full_draw(window, cx).clear(cx));
    let far = placed(cx);
    assert!(far > 100, "rows far below are placeholders: {far}");
    for (index, bounds) in rows.iter().enumerate() {
        assert_eq!(
            whole.bounds_for_item(index).as_ref(),
            Some(bounds),
            "row {index}"
        );
    }

    // A new font forgets every measurement: one frame draws whole.
    view.update(cx, |view, _| view.config.sidebar.size += 1.);
    cx.update(|window, cx| layout_tests::full_draw(window, cx).clear(cx));
    assert_eq!(placed(cx), 0, "a new look is measured afresh");
    view.update(cx, |view, _| view.config.sidebar.size -= 1.);
    cx.update(|window, cx| layout_tests::full_draw(window, cx).clear(cx));
    cx.update(|window, cx| layout_tests::full_draw(window, cx).clear(cx));
    assert!(placed(cx) > 100);

    // Scrolled to the end, the rows now in view are drawn whole again.
    let end = rows.last().unwrap().bottom() - whole.bounds().size.height;
    whole.set_offset(point(px(0.), -end));
    cx.update(|window, cx| layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds(last).is_some(), "the last row is drawn");
    assert!(placed(cx) > 100, "and the first ones are placeholders");
    for (index, bounds) in rows.iter().enumerate() {
        assert_eq!(
            whole.bounds_for_item(index).as_ref(),
            Some(bounds),
            "row {index}"
        );
    }
}

#[gpui::test]
fn folding_a_host_draws_the_rows_that_moved_up_whole(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(hosts(20));
    let placed = |cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |view, _| view.sidebar_cull.placed.get())
    };
    cx.update(|window, cx| layout_tests::full_draw(window, cx).clear(cx));
    cx.update(|window, cx| layout_tests::full_draw(window, cx).clear(cx));
    let before = placed(cx);
    assert!(before > 100);
    // The host listed first folds: every row after its own moves up.
    view.update(cx, |view, _| {
        let first = view.sidebar_cull.last.borrow()[0].1.endpoint.clone();
        let host = view.endpoints.iter_mut().find(|e| e.id == first).unwrap();
        host.collapsed = true;
    });
    cx.update(|window, cx| layout_tests::full_draw(window, cx).clear(cx));
    assert_eq!(placed(cx), 0, "nothing after the fold is a placeholder");
    cx.update(|window, cx| layout_tests::full_draw(window, cx).clear(cx));
    assert!(placed(cx) > 90, "the next frame measures them again");
}
