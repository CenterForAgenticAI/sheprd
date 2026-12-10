//! The Welcome back card: the suggestions waiting when the person comes
//! back after hours away, with the first one's button taking Enter.
//! Closing it keeps them behind the status bar's chip.

use super::row::Place;
use crate::{SheprdWindow, config::corners, i18n::fl};
use gpui::{prelude::*, *};

/// The most suggestions the card lists; the rest wait in the chip's list.
const CARD_ROWS: usize = 3;

impl SheprdWindow {
    pub(crate) fn render_welcome_back(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let shown = self.shown_suggestions(cx);
        let more = shown.len().saturating_sub(CARD_ROWS);
        let intro = match self.suggestions.away {
            Some(gone) => fl!(
                "suggestions-welcome-away",
                hours = (gone.as_secs() / 3600).max(1),
                count = shown.len().min(CARD_ROWS)
            ),
            None => fl!("suggestions-welcome-waiting", count = shown.len()),
        };
        let rows: Vec<_> = shown
            .iter()
            .take(CARD_ROWS)
            .map(|suggestion| self.suggestion_row(suggestion, Place::Card, cx))
            .collect();
        let close = div()
            .id("welcome-back-close")
            .debug_selector(|| "welcome-back-close".into())
            .role(Role::Button)
            .aria_label(fl!("suggestions-not-now"))
            .px(px(10.))
            .py(px(4.))
            .rounded(px(corners::CONTROL))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(theme.active)))
            .child(fl!("suggestions-not-now"))
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.dismiss_menu(window, cx);
            }));
        div()
            .debug_selector(|| "welcome-back".into())
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(8.))
            .child(
                div()
                    .px(px(8.))
                    .pt(px(4.))
                    .text_size(px(self.config.ui.size + 4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("suggestions-welcome-title")),
            )
            .child(
                div()
                    .px(px(8.))
                    .pb(px(4.))
                    .text_color(rgb(theme.subtext()))
                    .child(intro),
            )
            .children(rows)
            .child(
                div()
                    .mt(px(4.))
                    .pt(px(8.))
                    .px(px(8.))
                    .border_t_1()
                    .border_color(rgb(theme.active))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(self.config.ui.size - 1.))
                            .text_color(rgb(theme.subtext()))
                            .child(match (self.config.status_bar.suggestions, more) {
                                (false, _) => fl!("suggestions-welcome-kept-hidden"),
                                (true, 0) => fl!("suggestions-welcome-kept"),
                                (true, more) => fl!("suggestions-welcome-more", count = more),
                            }),
                    )
                    .child(close),
            )
    }

    /// Enter on the card: takes the first suggestion it lists.
    pub(crate) fn take_first_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.shown_suggestions(cx).into_iter().next();
        match first {
            Some(suggestion) => self.take_suggestion(&suggestion.key, window, cx),
            None => self.dismiss_menu(window, cx),
        }
    }
}
