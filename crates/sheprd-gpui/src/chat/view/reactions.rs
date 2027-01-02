//! Message reactions share one control. The chat layout decides whether it
//! belongs in the text column, beside it, or on the surrounding bubble.

use crate::chat::{chats::ChatPane, view::layout::Side};
use crate::{SheprdWindow, config::ChatLayoutMode, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Command, Entry, EntryKind, reaction::AGREE};

impl SheprdWindow {
    pub(super) fn chat_reaction(
        &self,
        chat: &ChatPane,
        entry: &Entry,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let id = entry.id.0;
        let agent_reply = matches!(entry.kind, EntryKind::Agent { .. });
        let offered = agent_reply && chat.next.agreement == Some(entry.id);
        let badge = chat.reactions.badge(entry.id).or_else(|| {
            // Feedback while the prompt is crossing the connection. A
            // rejection clears it, and replay only uses delivered prompts.
            (offered
                && chat.session.pending_commands().any(
                    |command| matches!(command, Command::Prompt { text, .. } if text == AGREE),
                ))
            .then_some("👍")
        });
        let base = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .h(px(24.))
            .px(px(7.))
            .text_size(px(14.))
            .text_color(rgb(self.theme.foreground));
        if let Some(emoji) = badge {
            let label = if agent_reply {
                fl!("chat-your-reaction")
            } else {
                fl!("chat-agent-reaction", emoji = emoji)
            };
            let fill = if agent_reply {
                self.theme.primary_wash()
            } else {
                self.theme.background
            };
            return Some(
                base.id(("chat-reaction", id))
                    .debug_selector(move || format!("chat-reaction-{id}"))
                    .when(
                        self.config.chat.layout != ChatLayoutMode::Terminal,
                        |badge| {
                            badge
                                .bg(rgb(fill))
                                .border_1()
                                .border_color(rgb(self.theme.active))
                        },
                    )
                    .aria_label(label.clone())
                    .tooltip(self.chat_hint(label))
                    .child(emoji),
            );
        }
        if !offered || !chat.can_agree(entry.id) {
            return None;
        }
        let pane = chat.target.pane_id.clone();
        let reply = entry.id;
        let label = fl!("chat-agree");
        Some(
            base.id(("chat-agree", id))
                .debug_selector(move || format!("chat-agree-{id}"))
                .role(Role::Button)
                .aria_label(label.clone())
                .tooltip(self.chat_hint(label))
                .cursor_pointer()
                .text_size(px(13.))
                .bg(rgb(self.theme.background))
                .border_1()
                .border_color(rgb(self.theme.active))
                .hover(|style| style.bg(rgb(self.theme.primary_wash())))
                .active(|style| style.opacity(0.65))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.agree_with_reply(&pane, reply, cx);
                }))
                .child(fl!("chat-agree-button")),
        )
    }
}

/// Leave the bubble edges and the document heading to the enclosing row.
/// Keep the hover controls separate from the reaction's hit area.
pub(super) fn message(
    layout: ChatLayoutMode,
    side: Side,
    body: Div,
    copy: Div,
    tail: Option<TextLayout>,
    reaction: &mut Option<Stateful<Div>>,
) -> Div {
    use ChatLayoutMode::{Bubbles, Cards, Document, IA, IMessage, OpenCode, Terminal, Timeline};
    let plain = |body: Div, copy: Div| div().min_w_0().child(body).child(copy);
    let Some(badge) = reaction.take() else {
        return plain(body, copy);
    };
    match (layout, side) {
        (IMessage, _) | (Bubbles | Document | OpenCode, Side::User) => {
            *reaction = Some(badge);
            plain(body, copy)
        }
        (Cards | Terminal, _) => div()
            .flex()
            .items_start()
            .gap(px(8.))
            .min_w_0()
            .child(plain(body, copy).flex_1())
            .child(badge),
        (IA, _) => inline(body, copy, tail, badge),
        (Timeline, _) | (Bubbles | Document | OpenCode, Side::Agent) => {
            div().min_w_0().child(body).child(
                div()
                    .mt(px(4.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.))
                    .when(layout == Document, |row| row.flex_row_reverse())
                    .child(badge)
                    .child(copy),
            )
        }
    }
}

/// Use the shaped end of the last paragraph, including wrapped lines.
/// When the badge doesn't fit or the message ends in a non-text block,
/// use the space next to Copy on the following line.
fn inline(body: Div, copy: Div, tail: Option<TextLayout>, badge: Stateful<Div>) -> Div {
    let mut badge = badge.into_any_element();
    div().min_w_0().child(body).child(
        div()
            .relative()
            .mt(px(3.))
            .h(px(24.))
            .flex()
            .items_center()
            .justify_end()
            .child(copy)
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let size = badge.layout_as_root(
                            size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
                            window,
                            cx,
                        );
                        let point = tail
                            .as_ref()
                            .and_then(|text| {
                                let end = text.position_for_index(text.len())?;
                                let x = end.x + px(6.);
                                let y = end.y + (text.line_height() - size.height) * 0.5;
                                (x + size.width <= bounds.right()).then_some(point(x, y))
                            })
                            .unwrap_or(bounds.origin);
                        badge.prepaint_at(point, window, cx);
                        badge
                    },
                    |_, mut badge, window, cx| badge.paint(window, cx),
                )
                .absolute()
                .inset_0(),
            ),
    )
}
