//! One suggestion as the card and the list draw it: what it is about, why,
//! what, and its buttons. The card also quotes the prompt an agent would
//! start with, so the person knows what they are sending.

use super::{Action, Kind, Suggestion};
use crate::{SheprdWindow, config::corners, i18n::fl};
use gpui::{prelude::*, *};

/// The most of a prompt the card quotes.
const PROMPT_PREVIEW: usize = 280;

/// Where a row is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// The Welcome back card: roomy, with the prompt.
    Card,
    /// The status bar chip's list: one line of buttons, no prompt.
    List,
}

impl Place {
    fn name(self) -> &'static str {
        match self {
            Self::Card => "card",
            Self::List => "list",
        }
    }
}

fn id(place: Place, what: &str, key: &str) -> (ElementId, String) {
    let name = format!("suggestion-{}-{what}-{key}", place.name());
    (ElementId::Name(name.clone().into()), name)
}

impl SheprdWindow {
    /// The label of a suggestion's action button.
    pub(super) fn suggestion_action_label(&self, action: &Action) -> String {
        match action {
            Action::Chat { agent, .. } => {
                let named = agent.as_deref().and_then(|name| name.parse().ok());
                match named.or_else(|| self.suggested_agent(None)) {
                    Some(agent) => fl!(
                        "suggestions-start-agent",
                        agent = sheprd_chat_protocol::Agent::display_name(agent)
                    ),
                    None => fl!("suggestions-start"),
                }
            }
            Action::Open { panel } => fl!(
                "suggestions-open",
                panel = crate::sidebar::activity_label(*panel).to_string()
            ),
        }
    }

    fn suggestion_tile(&self, suggestion: &Suggestion, size: f32) -> Div {
        let theme = &self.theme;
        let (icon, color) = match (&suggestion.action, suggestion.kind) {
            (Action::Open { panel }, Kind::UsageSpike) => {
                (crate::sidebar::activity_icon(*panel), theme.palette[3])
            }
            (Action::Open { panel }, _) => {
                (crate::sidebar::activity_icon(*panel), theme.palette[4])
            }
            (Action::Chat { .. }, _) => ("icons/chat.svg", theme.palette[5]),
        };
        let ink = theme.ink(color);
        div()
            .flex_none()
            .size(px(size))
            .rounded(px(corners::CONTROL))
            .bg(rgba((color << 8) | 0x33))
            .flex()
            .items_center()
            .justify_center()
            .child(svg().path(icon).size(px(size * 0.55)).text_color(rgb(ink)))
    }

    fn suggestion_button(
        &self,
        place: Place,
        what: &str,
        key: &str,
        label: String,
        primary: bool,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let (id, selector) = id(place, what, key);
        div()
            .id(id)
            .debug_selector(move || selector.clone())
            .role(Role::Button)
            .aria_label(label.clone())
            .flex_none()
            .px(px(10.))
            .py(px(4.))
            .rounded(px(corners::CONTROL))
            .cursor_pointer()
            .border_1()
            .when(primary, |button| {
                button
                    .bg(rgb(theme.primary()))
                    .border_color(rgb(theme.primary()))
                    .text_color(rgb(theme.text_on(theme.primary())))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!primary, |button| {
                button
                    .border_color(rgb(theme.active))
                    .hover(|style| style.bg(rgb(theme.active)))
            })
            .child(label)
    }

    /// The row of `suggestion`, drawn in `place`.
    pub(super) fn suggestion_row(
        &self,
        suggestion: &Suggestion,
        place: Place,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let key = suggestion.key.clone();
        let (row_id, row_selector) = id(place, "row", &key);
        let card = place == Place::Card;
        let take = self
            .suggestion_button(
                place,
                "take",
                &key,
                self.suggestion_action_label(&suggestion.action),
                card,
            )
            .on_click(cx.listener({
                let key = key.clone();
                move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.take_suggestion(&key, window, cx);
                }
            }));
        let later = self
            .suggestion_button(place, "later", &key, fl!("suggestions-later"), false)
            .tooltip(self.suggestion_hint(fl!("suggestions-later-hint")))
            .on_click(cx.listener({
                let key = key.clone();
                move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.later_suggestion(&key, window, cx);
                }
            }));
        let (dismiss_id, dismiss_selector) = id(place, "dismiss", &key);
        let dismiss = div()
            .id(dismiss_id)
            .debug_selector(move || dismiss_selector.clone())
            .role(Role::Button)
            .aria_label(fl!("suggestions-dismiss"))
            .tooltip(self.suggestion_hint(fl!("suggestions-dismiss-hint")))
            .flex_none()
            .p(px(4.))
            .rounded(px(corners::SMALL))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(theme.active)))
            .child(
                svg()
                    .path("icons/close.svg")
                    .size(px(12.))
                    .text_color(rgb(theme.subtext())),
            )
            .on_click(cx.listener({
                let key = key.clone();
                move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.dismiss_suggestion(&key, window, cx);
                }
            }));
        let prompt = match (&suggestion.action, card) {
            (Action::Chat { prompt, .. }, true) => {
                Some(crate::truncate::one_line(prompt, PROMPT_PREVIEW))
            }
            _ => None,
        };
        let small = px(self.config.ui.size - 1.);
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .when(!card, |line| line.truncate())
                    .child(suggestion.reason.clone()),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(!card, |line| line.truncate())
                    .child(suggestion.title.clone()),
            )
            .when_some(prompt, |text, prompt| {
                text.child(
                    div()
                        .mt(px(6.))
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(corners::CONTROL))
                        .border_1()
                        .border_color(rgb(theme.active))
                        .text_size(small)
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("suggestions-prompt-quote", prompt = prompt)),
                )
            });
        let buttons = div()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(if card { 6. } else { 4. }))
            .child(take)
            .child(later);
        let (text, beside) = if card {
            (text.child(buttons.mt(px(8.))), None)
        } else {
            (text, Some(buttons))
        };
        div()
            .id(row_id)
            .debug_selector(move || row_selector.clone())
            .role(Role::Group)
            .aria_label(suggestion.title.clone())
            .flex()
            .items_start()
            .gap(px(10.))
            .p(px(if card { 10. } else { 6. }))
            .rounded(px(corners::CONTROL))
            .child(self.suggestion_tile(suggestion, if card { 32. } else { 26. }))
            .child(text)
            .children(beside)
            .child(dismiss)
    }

    pub(super) fn suggestion_hint(
        &self,
        text: String,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let text = SharedString::from(text);
        let (foreground, surface) = (self.theme.foreground, self.theme.surface);
        move |_, cx| {
            cx.new(|_| crate::usage::Hint {
                text: text.clone(),
                foreground,
                surface,
            })
            .into()
        }
    }
}
