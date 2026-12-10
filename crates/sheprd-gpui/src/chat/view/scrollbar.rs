//! The chat's scrollbar: a thumb along the entries' right edge, as a
//! terminal pane draws one, which shows where the conversation sits and how
//! much of it shows, and drags it. Entries are measured as they lay out, so
//! its size settles as the conversation scrolls.

use super::*;
use crate::browser::Thumb;

/// The painted thumb's width and margin, as a pane draws it.
const WIDTH: f32 = 4.;
const INSET: f32 = 1.;
/// How wide the thumb can be grabbed, wider than it draws.
const GRIP: f32 = 8.;
/// How opaque the thumb draws over the muted color, then hovered.
const ALPHA: u32 = 0x80;
const HOVER_ALPHA: u32 = 0xc0;

/// What a chat's thumb drags: the chat's pane.
#[derive(Clone, Debug)]
struct ChatThumb(String);

/// The thumb for `list` as it last laid out, with the list's bounds and how
/// far it scrolls; none while it all fits.
fn thumb(list: &ListState) -> Option<(Thumb, Bounds<Pixels>, f32)> {
    let bounds = list.viewport_bounds();
    let max = f32::from(list.max_offset_for_scrollbar().y);
    let thumb = Thumb::of(
        f32::from(bounds.size.height),
        max,
        -f32::from(list.scroll_px_offset_for_scrollbar().y),
    )?;
    Some((thumb, bounds, max))
}

/// Draws again when the list, laid out after the thumb was placed, moved it:
/// the first frame, a resize, a streamed reply, or rows measured on the way.
fn keep_current(list: ListState, drawn: Option<Thumb>) -> impl IntoElement {
    canvas(
        move |_, window, _| {
            if thumb(&list).map(|(thumb, _, _)| thumb) != drawn {
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
}

impl SheprdWindow {
    fn grab_chat_thumb(&mut self, pane_id: &str, y: Pixels) {
        let Some(chat) = self.chats.pane_mut(pane_id) else {
            return;
        };
        if let Some((thumb, bounds, _)) = thumb(&chat.list) {
            chat.thumb_grab = f32::from(y - bounds.top()) - thumb.left;
        }
    }

    /// Moves `pane_id`'s thumb with the pointer at `y`; whether the list
    /// scrolled. Dragging away from the end stops following the reply, as
    /// the wheel does.
    fn drag_chat_thumb(&mut self, pane_id: &str, y: Pixels) -> bool {
        let Some(chat) = self.chats.pane_mut(pane_id) else {
            return false;
        };
        let Some((thumb, bounds, max)) = thumb(&chat.list) else {
            return false;
        };
        let top = f32::from(y - bounds.top()) - chat.thumb_grab;
        let scrolled = thumb.scrolled_at(f32::from(bounds.size.height), max, top);
        let offset = chat.list.scroll_px_offset_for_scrollbar();
        if (f32::from(offset.y) + scrolled).abs() < 0.5 {
            return false;
        }
        chat.list
            .set_offset_from_scrollbar(point(offset.x, px(-scrolled)));
        chat.glide.user_scrolled();
        true
    }

    /// The chat's `entries` with the scrollbar over their right edge. The
    /// thumb is the list's sibling, so it stays put while entries scroll
    /// beneath it.
    pub(super) fn chat_scroll_area(
        &self,
        chat: &ChatPane,
        entries: AnyElement,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let muted = self.theme.muted;
        let color = move |alpha: u32| rgba((muted << 8) | alpha);
        let pane_id = chat.target.pane_id.clone();
        let drawn = thumb(&chat.list).map(|(thumb, _, _)| thumb);
        let grip = drawn.map(|thumb| {
            let grab_pane = pane_id.clone();
            div()
                .id(SharedString::from(format!("chat-thumb-{pane_id}")))
                .debug_selector(|| "chat-thumb".into())
                .absolute()
                .right_0()
                .top(px(thumb.left))
                .w(px(GRIP))
                .h(px(thumb.width))
                .group("chat-thumb")
                // The wheel still scrolls the conversation over the thumb.
                .block_mouse_except_scroll()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right(px(INSET))
                        .w(px(WIDTH))
                        .rounded_full()
                        .bg(color(ALPHA))
                        .group_hover("chat-thumb", |s| s.bg(color(HOVER_ALPHA))),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.grab_chat_thumb(&grab_pane, event.position.y);
                    }),
                )
                .on_drag(ChatThumb(pane_id.clone()), |_, _, _, cx| {
                    cx.new(|_| EmptyView)
                })
        });
        let drag_pane = pane_id.clone();
        div()
            .id(SharedString::from(format!("chat-scroll-area-{pane_id}")))
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            // Margins rather than padding: the list leaves its padding out
            // of the end it reports, which would stop the glide short. On
            // this area rather than the list, the thumb's top is the list's.
            .my(px(8.))
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<ChatThumb>, _, cx| {
                    if event.drag(cx).0 == drag_pane
                        && this.drag_chat_thumb(&drag_pane, event.event.position.y)
                    {
                        this.redraw_terminal(cx);
                        cx.notify();
                    }
                }),
            )
            .child(entries)
            .child(keep_current(chat.list.clone(), drawn))
            .children(grip)
    }
}
