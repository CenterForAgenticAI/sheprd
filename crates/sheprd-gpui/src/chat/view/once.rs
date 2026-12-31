//! Where a prompt another agent or model answers once shows: the lines the
//! chat is lent and given back at, and the name on a message waiting for it.

use crate::{SheprdWindow, i18n::fl, icons::AgentIcon, notifications::safe_text};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{HandedOver, Once, OnceMark};

/// Who a waiting message is for, when not the chat's agent.
pub(super) fn waits_for(once: &Once) -> Option<String> {
    let name = match (&once.model, once.agent) {
        (Some(model), _) => safe_text(model, 80),
        (None, Some(agent)) => agent.display_name().to_owned(),
        (None, None) => return None,
    };
    Some(fl!("chat-handoff-once-queued", model = name))
}

impl SheprdWindow {
    /// `text` between two rules, after the icon of the agent that takes the
    /// chat for one prompt; the way back has none.
    pub(super) fn chat_once_line(
        &self,
        entry: u64,
        handoff: &HandedOver,
        text: impl IntoElement,
    ) -> Div {
        let theme = &self.theme;
        let rule = || div().flex_1().h(px(1.)).bg(rgb(theme.active));
        let began = matches!(handoff.once, Some(OnceMark::Began { .. }));
        div()
            .debug_selector(move || format!("chat-once-{entry}"))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .pt(px(14.))
            .pb(px(4.))
            .text_size(self.chat_small_text())
            .text_color(rgb(theme.subtext()))
            .child(rule())
            .when(began, |line| {
                line.child(
                    svg()
                        .debug_selector(move || format!("chat-once-icon-{entry}"))
                        .flex_none()
                        .size(px(12.))
                        .path(AgentIcon::from_identity(Some(handoff.to.name())).path())
                        .text_color(rgb(theme.foreground)),
                )
            })
            .child(div().min_w_0().child(text))
            .child(rule())
    }
}
