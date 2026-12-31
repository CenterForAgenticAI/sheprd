//! Permission requests, between the entries and the composer.

use crate::chat::{chats::ChatPane, view::Hues};
use crate::{SheprdWindow, config::corners, notifications::safe_text};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Command, PermissionKind};

impl SheprdWindow {
    pub(super) fn render_chat_permissions(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let theme = &self.theme;
        let hues = Hues::of(theme);
        chat.session
            .transcript()
            .permissions
            .iter()
            .map(|permission| {
                let buttons = permission
                    .options
                    .iter()
                    .enumerate()
                    .map(|(index, option)| {
                        let color = match option.kind {
                            kind if kind.allows() => hues.green,
                            PermissionKind::RejectOnce | PermissionKind::RejectAlways => hues.red,
                            _ => theme.foreground,
                        };
                        let pane_id = chat.target.pane_id.clone();
                        let command = Command::Answer {
                            option: option.id.clone(),
                            permission: permission.id,
                        };
                        div()
                            .id(("chat-answer", permission.id.0 * 64 + index as u64))
                            .debug_selector(move || format!("chat-answer-{index}"))
                            .flex_none()
                            .px(px(10.))
                            .py(px(3.))
                            .rounded(px(corners::CONTROL))
                            .border_1()
                            .border_color(rgb(color))
                            .text_color(rgb(color))
                            .cursor_pointer()
                            .hover(|button| button.bg(rgb(theme.active)))
                            .child(safe_text(&option.name, 60))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.chat_send(&pane_id, command.clone(), cx);
                            }))
                    });
                div()
                    .debug_selector(|| "chat-permission".into())
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .mx(px(12.))
                    .mb(px(6.))
                    .p(px(8.))
                    .rounded(px(corners::CONTROL))
                    .border_1()
                    .border_color(rgb(hues.yellow))
                    .bg(rgb(theme.surface))
                    .child(match &permission.guest {
                        Some(prompt) => self.render_chat_guest_ask(permission.id.0, prompt),
                        None => div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .children(permission_lines(permission)),
                    })
                    .child(div().flex().flex_wrap().gap(px(6.)).children(buttons))
            })
            .collect()
    }
}

/// A request's title as shown. A commit's names what is signed and where,
/// each on its own line.
fn permission_lines(permission: &sheprd_chat_protocol::Permission) -> Vec<Div> {
    let commit = permission
        .options
        .iter()
        .any(|option| option.id == sheprd_chat_protocol::COMMIT_SIGN);
    if commit {
        let lines = permission.title.lines();
        return lines
            .map(|line| div().child(safe_text(line, 240)))
            .collect();
    }
    vec![div().child(safe_text(&permission.title, 400))]
}
