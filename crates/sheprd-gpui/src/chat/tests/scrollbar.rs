//! The chat's scrollbar: a thumb along the entries' right edge once they run
//! past it, at the bottom while the list sits at its end, and dragging it up
//! scrolls the conversation and stops following the reply.

use super::{
    overlay::{attach_with, open},
    *,
};
use crate::{SheprdWindow, window::MockPeer};
use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};
use sheprd_client::ConnectTarget;

fn redraw(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
}

fn behind(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> f32 {
    view.read_with(cx, |view, _| {
        let list = &view.chats.pane("w1:p1").unwrap().list;
        f32::from(list.max_offset_for_scrollbar().y + list.scroll_px_offset_for_scrollbar().y)
    })
}

fn opened(view: &Entity<SheprdWindow>, count: u64, cx: &mut VisualTestContext) -> (Program, Peer) {
    let program = Program::new();
    let entries = (1..=count)
        .map(|id| agent(id, "A line of an earlier reply."))
        .collect();
    let stream = attach_with(view, &program, snapshot(cursor(1, 0), entries), cx);
    redraw(view, cx);
    redraw(view, cx);
    (program, stream)
}

fn setup(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, MockPeer, &mut VisualTestContext) {
    open(cx, ConnectTarget::Local)
}

#[gpui::test]
fn a_short_chat_draws_no_thumb(cx: &mut TestAppContext) {
    let (view, _peer, cx) = setup(cx);
    let _chat = opened(&view, 1, cx);
    assert!(cx.debug_bounds("chat-thumb").is_none());
}

#[gpui::test]
fn a_long_chat_draws_the_thumb_at_the_bottom_right(cx: &mut TestAppContext) {
    let (view, _peer, cx) = setup(cx);
    let _chat = opened(&view, 40, cx);
    let chat = cx.debug_bounds("chat-view").unwrap();
    let thumb = cx
        .debug_bounds("chat-thumb")
        .expect("a long chat shows a thumb");
    assert!(thumb.size.height < chat.size.height);
    assert!(
        (chat.right() - thumb.right()).abs() < px(24.),
        "along the right edge: {thumb:?} in {chat:?}"
    );
    // At the end, the thumb rests at the bottom of the entries.
    let list = view.read_with(cx, |view, _| {
        view.chats.pane("w1:p1").unwrap().list.viewport_bounds()
    });
    assert!(
        (list.bottom() - thumb.bottom()).abs() < px(2.),
        "at the bottom: {thumb:?} in {list:?}"
    );
}

#[gpui::test]
fn dragging_the_thumb_up_scrolls_and_stops_following(cx: &mut TestAppContext) {
    let (view, _peer, cx) = setup(cx);
    let _chat = opened(&view, 40, cx);
    assert!(behind(&view, cx) <= 1.);
    let thumb = cx.debug_bounds("chat-thumb").unwrap();
    let from = thumb.center();
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        point(from.x, from.y - px(10.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_move(
        point(from.x, from.y - px(120.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_up(
        point(from.x, from.y - px(120.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    redraw(&view, cx);
    assert!(behind(&view, cx) > 100., "the drag scrolled up");
    assert!(view.read_with(cx, |view, _| {
        view.chats.pane("w1:p1").unwrap().glide.stopped()
    }));
    assert!(cx.debug_bounds("chat-jump").is_some());
}
