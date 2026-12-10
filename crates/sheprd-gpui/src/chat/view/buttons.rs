//! A row of action buttons in an agent's reply. A click opens the button's
//! destination through the same link policy as a link in the prose.

use super::rich::links::Links;
use crate::chat::prepared::buttons::Button;
use crate::config::mix;
use crate::{SheprdWindow, fonts::StyledFont};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::EntryId;

impl SheprdWindow {
    /// The buttons wrap to the message's width; the first is filled with the
    /// accent, the rest are tinted with it.
    pub(super) fn render_chat_buttons(
        &self,
        pane_id: &str,
        entry: EntryId,
        part: usize,
        row: &[Button],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let accent = theme.primary();
        let size = self.chat_small_text();
        let links = Links::new(self, pane_id, cx);
        let first = row.iter().position(|button| links.opens(&button.url));
        div()
            .debug_selector(|| "chat-buttons".into())
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .py(px(2.))
            .children(row.iter().enumerate().map(|(index, button)| {
                // A destination a click would not open, such as a file in an
                // SSH chat, reads as inert text, as the same link in prose.
                if !links.opens(&button.url) {
                    return div()
                        .debug_selector(move || format!("chat-button-inert-{index}"))
                        .max_w_full()
                        .py(px(5.))
                        .text_size(size)
                        .text_color(rgb(theme.ink(theme.foreground)))
                        .child(SharedString::from(format!(
                            "{} ({})",
                            button.label, button.url
                        )))
                        .into_any_element();
                }
                let primary = first == Some(index);
                let (fill, hover, pressed, ink, border) = if primary {
                    (
                        accent,
                        mix(accent, theme.foreground, 14),
                        mix(accent, theme.background, 22),
                        theme.text_on(accent),
                        accent,
                    )
                } else {
                    (
                        mix(theme.background, accent, 12),
                        mix(theme.background, accent, 22),
                        mix(theme.background, accent, 32),
                        theme.ink(theme.foreground),
                        mix(theme.background, accent, 40),
                    )
                };
                let url = button.url.clone();
                let links = links.clone();
                div()
                    .id(SharedString::from(format!(
                        "chat-button-{}-{part}-{index}",
                        entry.0
                    )))
                    .debug_selector(move || format!("chat-button-{index}"))
                    .flex_none()
                    .max_w_full()
                    .px(px(14.))
                    .py(px(5.))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(border))
                    .bg(rgb(fill))
                    .text_font(&self.config.ui)
                    .text_size(size)
                    .text_color(rgb(ink))
                    .when(primary, |button| button.font_weight(FontWeight::SEMIBOLD))
                    .when(!primary, |button| button.font_weight(FontWeight::MEDIUM))
                    .truncate()
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(hover)))
                    .active(move |style| style.bg(rgb(pressed)))
                    // The press would otherwise start a text selection.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        links.open(&url, window, cx);
                    })
                    .child(SharedString::from(button.label.clone()))
                    .into_any_element()
            }))
            .into_any_element()
    }
}
