use super::*;

#[gpui::test]
fn context_lists_direct_chats_even_without_native_activity(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| {
        hold(view, PARENT, idle());
        let chat = view.chats.pane_mut(PARENT).unwrap();
        chat.rail = true;
        chat.rail_state.tabs.front = Front::Context;
        assert!(view.chat_rail_has_content(view.chats.pane(PARENT).unwrap()));
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("chat-rail-section-0").is_some());
    assert!(cx.debug_bounds("chat-board-card-asks").is_some());
    assert!(cx.debug_bounds("chat-board-card-quiet").is_some());
    assert!(cx.debug_bounds("chat-board-card-stranger").is_none());
    assert!(cx.debug_bounds("chat-board").is_none());
}
