//! Herdr 1 chat panes at the top row extend into `bottom_rows`'s sub-row
//! remainder so their header sits flush below the tab strip (modulo
//! `terminal_padding`), while terminal grids, split dividers, and non-top
//! panes stay aligned to cell rows.

use super::{
    overlay::{attach_with, expand_header, open, poll},
    terminal_input::observed,
    *,
};
use crate::{
    SheprdWindow,
    config::{Padding, Sides},
    sidebar::layout_tests::full_draw,
    terminal::viewport,
};
use gpui::{
    Entity, ExternalPaths, FileDropEvent, Modifiers, TestAppContext, VisualTestContext, point, px,
    size,
};
use sheprd_client::{
    ConnectTarget,
    protocol::{AgentStatus, PaneSurfacePane, SurfaceRect},
};

fn sync_surface_size(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        full_draw(window, cx).clear(cx);
        view.update(cx, |view, _| {
            let surface = Arc::make_mut(view.live.surface.as_mut().unwrap());
            surface.frame.width = view.options.surface_size.cols;
            surface.frame.height = view.options.surface_size.rows;
            let rect = SurfaceRect {
                x: 0,
                y: 0,
                width: surface.frame.width,
                height: surface.frame.height,
            };
            surface.panes[0].rect = rect;
            surface.panes[0].inner_rect = rect;
        });
        full_draw(window, cx).clear(cx);
    });
}

fn assert_terminal_bottom_rows(
    view: &Entity<SheprdWindow>,
    padding: Padding,
    cx: &mut VisualTestContext,
) {
    let terminal = cx.debug_bounds("terminal").unwrap();
    let (cells, asked, cw, row) = view.read_with(cx, |view, _| {
        (
            view.bounds,
            view.options.surface_size,
            view.cell_width,
            view.config.terminal.line_height(),
        )
    });
    let scale = cx.update(|window, _| window.scale_factor());
    let bottom = terminal.bottom() - px(padding.y.end());
    let overhang = (cells.bottom() - bottom) * scale;
    assert!(
        overhang > px(-1e-3) && overhang < px(1. + 1e-3),
        "cells bottom overhang {overhang:?}"
    );
    let above = cells.top() - (terminal.top() + px(padding.y.start()));
    assert!(
        above >= px(-1e-3) && above < px(row),
        "cells top remainder {above:?} outside 0..{row}"
    );
    assert_eq!(
        asked,
        viewport(
            f32::from(terminal.size.width) - padding.x.start() - padding.x.end(),
            f32::from(terminal.size.height) - padding.y.start() - padding.y.end(),
            cw,
            row,
        )
    );
}

#[gpui::test]
fn top_edge_chat_header_is_flush_with_terminal_across_fractional_heights(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, "Ready.")]),
        cx,
    );

    expand_header(&view, &program, cx);
    for line_multiple in [None, Some(1.4)] {
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.config.terminal.line_height_multiple = line_multiple;
                cx.notify();
            });
        });
        let mut saw_remainder = false;
        for height in [600., 601., 613.5, 619., 640.] {
            cx.simulate_resize(size(px(900.), px(height)));
            sync_surface_size(&view, cx);
            assert_terminal_bottom_rows(&view, Padding::default(), cx);

            let terminal = cx.debug_bounds("terminal").unwrap();
            let chat = cx.debug_bounds("chat-view").unwrap();
            let header = cx.debug_bounds("chat-header").unwrap();
            let cells = view.read_with(cx, |view, _| view.bounds);
            let row = view.read_with(cx, |view, _| view.config.terminal.line_height());
            let rows = view.read_with(cx, |view, _| {
                view.live.surface.as_ref().unwrap().panes[0]
                    .inner_rect
                    .height
            });

            if cells.top() > terminal.top() + px(1.) {
                saw_remainder = true;
            }
            assert_eq!(
                chat.top(),
                terminal.top(),
                "height={height}, line_multiple={line_multiple:?}"
            );
            assert_eq!(
                header.top(),
                terminal.top(),
                "height={height}, line_multiple={line_multiple:?}"
            );
            assert!(
                (f32::from(chat.bottom() - (cells.top() + px(f32::from(rows) * row)))).abs() <= 1.,
                "chat bottom should stay aligned with its last row"
            );
        }
        assert!(
            saw_remainder,
            "expected at least one height with a non-zero bottom_rows remainder"
        );
    }
}

#[gpui::test]
fn terminal_padding_applies_cleanly_to_flush_top_chat(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, "Padded.")]),
        cx,
    );
    expand_header(&view, &program, cx);
    let padding = Padding {
        x: Sides::new(16., 8.).unwrap(),
        y: Sides::new(6., 12.).unwrap(),
    };
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.config.terminal_padding = padding;
            cx.notify();
        });
    });
    cx.simulate_resize(size(px(900.), px(613.)));
    sync_surface_size(&view, cx);
    assert_terminal_bottom_rows(&view, padding, cx);

    let terminal = cx.debug_bounds("terminal").unwrap();
    let chat = cx.debug_bounds("chat-view").unwrap();
    let header = cx.debug_bounds("chat-header").unwrap();
    let cells = view.read_with(cx, |view, _| view.bounds);
    assert!(
        cells.top() > terminal.top() + px(padding.y.start()),
        "expected a non-zero bottom_rows remainder above cells"
    );
    assert_eq!(chat.left(), terminal.left() + px(padding.x.start()));
    assert_eq!(chat.top(), terminal.top() + px(padding.y.start()));
    assert_eq!(header.top(), terminal.top() + px(padding.y.start()));
}

#[gpui::test]
fn split_panes_keep_top_edge_chat_flush_and_bottom_chat_aligned_to_divider(
    cx: &mut TestAppContext,
) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, "Split.")]),
        cx,
    );
    cx.simulate_resize(size(px(900.), px(613.)));
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    // Find a height with a clear non-zero remainder above row 0.
    let (terminal, cells, cw, row, cols, rows) = {
        let terminal = cx.debug_bounds("terminal").unwrap();
        let (cells, cw, row, size) = view.read_with(cx, |view, _| {
            (
                view.bounds,
                view.cell_width,
                view.config.terminal.line_height(),
                view.options.surface_size,
            )
        });
        (terminal, cells, cw, row, size.cols, size.rows)
    };
    assert!(
        cells.top() > terminal.top() + px(1.),
        "expected a non-zero top remainder"
    );
    let make_pane = |id: &str, rect: SurfaceRect| PaneSurfacePane {
        pane_id: id.into(),
        content_revision: 1,
        rect,
        inner_rect: rect,
        scrollbar_rect: None,
        scroll: None,
        focused: id == "w1:p1",
        mouse_reporting: false,
        sgr_pixel_mouse: false,
        alternate_screen_active: false,
        pixel_width: (f32::from(rect.width) * cw) as u32,
        pixel_height: (f32::from(rect.height) * row) as u32,
    };

    // 1. Vertical split: chat in the top pane (y = 0, height = 10), divider at row 10.
    let top_rect = SurfaceRect {
        x: 0,
        y: 0,
        width: cols,
        height: 10,
    };
    let bottom_rect = SurfaceRect {
        x: 0,
        y: 11,
        width: cols,
        height: rows.saturating_sub(11),
    };
    cx.update(|window, cx| {
        view.update(cx, |view, _| {
            let surface = Arc::make_mut(view.live.surface.as_mut().unwrap());
            surface.frame.width = cols;
            surface.frame.height = rows;
            surface.panes = vec![
                make_pane("w1:p1", top_rect),
                make_pane("w1:p2", bottom_rect),
            ];
        });
        full_draw(window, cx).clear(cx);
    });
    let top_chat = cx.debug_bounds("chat-view").unwrap();
    assert_eq!(top_chat.top(), terminal.top());
    assert_eq!(top_chat.bottom(), cells.top() + px(10. * row));

    // 2. Vertical split: chat in the bottom pane (y = 11) must stay aligned to row 11.
    cx.update(|window, cx| {
        view.update(cx, |view, _| {
            let surface = Arc::make_mut(view.live.surface.as_mut().unwrap());
            surface.panes = vec![
                make_pane("w1:p2", top_rect),
                make_pane("w1:p1", bottom_rect),
            ];
        });
        full_draw(window, cx).clear(cx);
    });
    let bottom_chat = cx.debug_bounds("chat-view").unwrap();
    assert_eq!(bottom_chat.top(), cells.top() + px(11. * row));
    assert_eq!(
        bottom_chat.bottom(),
        cells.top() + px(f32::from(11 + bottom_rect.height) * row)
    );

    // 3. Horizontal split: left chat (x = 0, y = 0) flush top, stops before divider column.
    let left_w = cols / 2;
    let left_rect = SurfaceRect {
        x: 0,
        y: 0,
        width: left_w,
        height: rows,
    };
    let right_rect = SurfaceRect {
        x: left_w + 1,
        y: 0,
        width: cols.saturating_sub(left_w + 1),
        height: rows,
    };
    cx.update(|window, cx| {
        view.update(cx, |view, _| {
            let surface = Arc::make_mut(view.live.surface.as_mut().unwrap());
            surface.panes = vec![
                make_pane("w1:p1", left_rect),
                make_pane("w1:p2", right_rect),
            ];
        });
        full_draw(window, cx).clear(cx);
    });
    let left_chat = cx.debug_bounds("chat-view").unwrap();
    assert_eq!(left_chat.top(), terminal.top());
    assert_eq!(left_chat.left(), cells.left());
    assert!(
        (f32::from(left_chat.size.width) - f32::from(left_w) * cw).abs() <= 1.,
        "left chat width should stop at divider column"
    );
}

#[gpui::test]
fn observed_chat_conversation_is_flush_top_and_meets_terminal_input_divider(
    cx: &mut TestAppContext,
) {
    let (view, _peer, _program, _stream, cx) = observed(cx);
    cx.simulate_resize(size(px(900.), px(613.)));
    sync_surface_size(&view, cx);

    let terminal = cx.debug_bounds("terminal").unwrap();
    let chat = cx.debug_bounds("chat-view").unwrap();
    let header = cx.debug_bounds("chat-header").unwrap();
    let divider = cx.debug_bounds("chat-terminal-input").unwrap();
    let (cells, row, divider_y) = view.read_with(cx, |view, _| {
        let surface = view.live.surface.as_ref().unwrap();
        let layout = view
            .chat_terminal_layout(&surface.panes[0], surface)
            .unwrap();
        (
            view.bounds,
            view.config.terminal.line_height(),
            layout.divider.y,
        )
    });
    assert!(
        cells.top() > terminal.top() + px(1.),
        "expected a non-zero top remainder"
    );
    assert_eq!(chat.top(), terminal.top());
    assert_eq!(header.top(), terminal.top());
    assert_eq!(divider.top(), cells.top() + px(f32::from(divider_y) * row));
    assert_eq!(chat.bottom(), divider.top());
}

#[gpui::test]
fn chat_switch_and_file_drop_work_in_the_top_remainder_band(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(
        &view,
        &program,
        snapshot(cursor(1, 0), vec![agent(1, "Drop here.")]),
        cx,
    );
    cx.simulate_resize(size(px(900.), px(613.)));
    sync_surface_size(&view, cx);

    let terminal = cx.debug_bounds("terminal").unwrap();
    let cells = view.read_with(cx, |view, _| view.bounds);
    let chat = cx.debug_bounds("chat-view").unwrap();
    assert!(
        cells.top() > terminal.top() + px(2.),
        "expected a non-zero top remainder above cells"
    );
    assert_eq!(chat.top(), terminal.top());

    // Drop a file directly inside the top remainder band (above `view.bounds.top()`).
    let in_top_band = point(chat.center().x, terminal.top() + px(2.));
    assert!(in_top_band.y < cells.top());
    let file = PathBuf::from("/work/top-band.png");
    cx.simulate_event(FileDropEvent::Entered {
        position: in_top_band,
        paths: ExternalPaths(std::iter::once(file.clone()).collect()),
    });
    cx.simulate_event(FileDropEvent::Submit {
        position: in_top_band,
    });
    poll(&view, &program, cx);
    let attachments = view.read_with(cx, |view, _| {
        view.chats.panes().next().unwrap().attachments.clone()
    });
    assert_eq!(attachments, vec![file]);

    // Switching to raw terminal places `chat-switch` flush at the top (with its
    // 6px inset) and clicking it brings the chat back.
    expand_header(&view, &program, cx);
    let toggle = cx.debug_bounds("chat-terminal").unwrap();
    cx.simulate_click(toggle.center(), Modifiers::default());
    poll(&view, &program, cx);
    let switch = cx.debug_bounds("chat-switch").unwrap();
    assert_eq!(switch.top(), terminal.top() + px(6.));
    cx.simulate_click(switch.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-view").is_some());
}

#[gpui::test]
fn chat_loading_overlay_starts_flush_at_terminal_top(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    cx.simulate_resize(size(px(900.), px(613.)));
    sync_surface_size(&view, cx);
    cx.update(|window, cx| {
        view.update(cx, |view, _| {
            Arc::make_mut(view.live.snapshot.as_mut().unwrap()).agents[0].agent_status =
                AgentStatus::Idle;
            Arc::make_mut(view.live.surface.as_mut().unwrap())
                .frame
                .cursor = None;
            view.chats.existing = existing::Existing::pending("w1:p1");
        });
        full_draw(window, cx).clear(cx);
    });
    let terminal = cx.debug_bounds("terminal").unwrap();
    let loading = cx.debug_bounds("chat-loading").unwrap();
    let cells = view.read_with(cx, |view, _| view.bounds);
    assert!(
        cells.top() > terminal.top() + px(1.),
        "expected a non-zero top remainder above cells"
    );
    assert_eq!(loading.top(), terminal.top());
    assert_eq!(loading.left(), cells.left());
}
