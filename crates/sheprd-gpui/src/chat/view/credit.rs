//! Plan credit in the composer: what a prompt costs at the chosen model and
//! thinking level, what this chat and the last hour used, how much more or
//! less each other choice in the model and thinking menus would use, and a
//! suggestion of a lighter or stronger model from the draft. Numbers come
//! from the learned estimate (`crate::usage::credit`); percentages are of
//! the plan's five-hour window, dollars are API prices while the plan is
//! not yet measured.
// i18n: migrated

use super::super::chats::ChatPane;
use crate::{SheprdWindow, i18n::fl, notifications::safe_text};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{
    Choice, Command, ConfigOption, OptionCategory, OptionKind, OptionValue, Status, Transcript,
};
use sheprd_traces::credit::estimate::{Estimate, Factor, TurnCost};

mod suggest;
pub(in crate::chat) use suggest::{Need, need};

/// The family and thinking level a chat runs now.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::chat) struct Selection {
    pub family: String,
    pub effort: Option<String>,
}

/// What the chat's model and thinking level choices run as.
pub(in crate::chat) fn selection(
    transcript: &Transcript,
    estimate: &Estimate,
) -> Option<Selection> {
    let (id, name) = current(transcript.option(OptionCategory::Model)?)?;
    Some(Selection {
        family: estimate.family(id, name)?,
        effort: transcript
            .current_choice(OptionCategory::ThoughtLevel)
            .map(str::to_owned),
    })
}

fn current(option: &ConfigOption) -> Option<(&str, &str)> {
    let OptionKind::Select { choices, current } = &option.kind else {
        return None;
    };
    let name = choices
        .iter()
        .find(|choice| &choice.id == current)
        .map_or(current.as_str(), |choice| choice.name.as_str());
    Some((current, name))
}

/// How much credit `choice` of `option` would use against the chat's
/// selection; `None` for the current choice or one that cannot be told.
pub(in crate::chat) fn choice_factor(
    transcript: &Transcript,
    option: &ConfigOption,
    choice: &Choice,
    estimate: &Estimate,
) -> Option<Factor> {
    let selection = selection(transcript, estimate)?;
    let effort = selection.effort.as_deref();
    let from = (selection.family.as_str(), effort);
    match option.category {
        OptionCategory::Model => {
            let family = estimate.family(&choice.id, &choice.name)?;
            if family == selection.family {
                return None;
            }
            estimate.factor(from, (&family, effort))
        }
        OptionCategory::ThoughtLevel => {
            if Some(choice.id.as_str()) == effort {
                return None;
            }
            estimate.factor(from, (&selection.family, Some(&choice.id)))
        }
        _ => None,
    }
}

/// A share of the window or, while the plan is not measured, dollars.
pub(in crate::chat) fn amount(percent: Option<f64>, dollars: f64) -> String {
    match percent {
        Some(percent) if percent < 0.1 => "<0.1%".to_owned(),
        Some(percent) if percent < 10. => format!("{percent:.1}%"),
        Some(percent) => format!("{percent:.0}%"),
        None if dollars < 0.01 => "<$0.01".to_owned(),
        None => format!("${dollars:.2}"),
    }
}

/// How much of the credit line a chat's width leaves room for. The line
/// sits beside the send button, which never shrinks, so on a narrow chat it
/// gives way before the model and thinking buttons do; its tooltip always
/// says everything.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::chat) enum Room {
    Full,
    Prompt,
    None,
}

impl Room {
    /// The pane widths, in logical pixels, from which each fits.
    const FULL: f32 = 900.;
    const PROMPT: f32 = 560.;

    pub(in crate::chat) fn of(width: Pixels) -> Self {
        if width >= px(Self::FULL) {
            Self::Full
        } else if width >= px(Self::PROMPT) {
            Self::Prompt
        } else {
            Self::None
        }
    }
}

/// The composer's credit line and its hint.
pub(in crate::chat) struct Line {
    pub parts: Vec<String>,
    pub hint: Vec<String>,
}

/// What the composer says about credit for `transcript`'s chat.
pub(in crate::chat) fn line(transcript: &Transcript, estimate: &Estimate) -> Option<Line> {
    let selection = selection(transcript, estimate)?;
    let provider = sheprd_traces::credit::estimate::provider(&selection.family)?;
    let fit = estimate.provider(provider)?;
    let mut parts = Vec::new();
    let mut hint = Vec::new();
    let turn: Option<TurnCost> = estimate.turn(&selection.family, selection.effort.as_deref());
    if let Some(turn) = turn {
        let prompt = amount(turn.percent, turn.dollars);
        parts.push(fl!("chat-credit-per-prompt", amount = prompt.clone()));
        hint.push(fl!(
            "chat-credit-hint-prompt",
            amount = prompt,
            model = safe_text(&selection.family, 60)
        ));
    }
    if let Some(spend) = transcript
        .session
        .as_ref()
        .and_then(|session| estimate.session(&session.id))
    {
        let spent = amount(spend.percent, spend.dollars);
        parts.push(fl!("chat-credit-chat", amount = spent.clone()));
        hint.push(fl!(
            "chat-credit-hint-chat",
            amount = spent,
            dollars = format!("${:.2}", spend.dollars)
        ));
    }
    let hour = amount(fit.last_hour, fit.last_hour_dollars);
    parts.push(fl!("chat-credit-hour", amount = hour.clone()));
    hint.push(fl!("chat-credit-hint-hour", amount = hour));
    hint.push(match fit.per_dollar {
        Some(_) if turn.is_some_and(|turn| turn.measured) => {
            fl!("chat-credit-hint-measured", spans = fit.spans)
        }
        Some(_) => fl!("chat-credit-hint-partly", spans = fit.spans),
        None => fl!("chat-credit-hint-estimated"),
    });
    Some(Line { parts, hint })
}

/// The choice to suggest for the draft and what it would use: a lighter
/// model for a light task, a stronger one for deep work.
pub(in crate::chat) fn suggestion<'a>(
    transcript: &'a Transcript,
    draft: &str,
    estimate: &Estimate,
) -> Option<(Need, &'a Choice, Factor)> {
    if transcript.status != Status::Idle {
        return None;
    }
    let need = need(draft)?;
    let option = transcript.option(OptionCategory::Model)?;
    let OptionKind::Select { choices, .. } = &option.kind else {
        return None;
    };
    let factors = choices
        .iter()
        .filter_map(|choice| Some((choice, choice_factor(transcript, option, choice, estimate)?)));
    match need {
        // The smallest step down that still saves about half.
        Need::Light => factors
            .filter(|(_, factor)| factor.ratio <= 0.6)
            .max_by(|a, b| a.1.ratio.total_cmp(&b.1.ratio)),
        // The smallest step up.
        Need::Deep => factors
            .filter(|(_, factor)| factor.ratio >= 1.2)
            .min_by(|a, b| a.1.ratio.total_cmp(&b.1.ratio)),
    }
    .map(|(choice, factor)| (need, choice, factor))
}

impl SheprdWindow {
    /// The composer foot's credit line, beside the context meter.
    pub(super) fn render_chat_credit(
        &self,
        chat: &ChatPane,
        room: Room,
        cx: &App,
    ) -> Option<Stateful<Div>> {
        if room == Room::None {
            return None;
        }
        let estimate = crate::usage::credit::estimate(cx)?;
        let line = line(chat.session.transcript(), &estimate)?;
        let shown = match room {
            Room::Full => line.parts.join(" · "),
            _ => line.parts.first()?.clone(),
        };
        let text = SharedString::from(line.hint.join("\n"));
        let (foreground, surface) = (self.theme.foreground, self.theme.surface);
        Some(
            div()
                .id("chat-credit")
                .debug_selector(|| "chat-credit".into())
                .min_w_0()
                .flex_shrink_1()
                .truncate()
                .text_color(rgb(self.theme.subtext()))
                .child(shown)
                .tooltip(move |_, cx| {
                    cx.new(|_| crate::menu::SettingsHint {
                        text: text.clone(),
                        foreground,
                        surface,
                    })
                    .into()
                }),
        )
    }

    /// A factor beside a model or thinking level choice in its menu.
    pub(super) fn render_chat_choice_factor(
        &self,
        transcript: &Transcript,
        option: &ConfigOption,
        choice: &Choice,
        cx: &App,
    ) -> Option<Div> {
        let estimate = crate::usage::credit::estimate(cx)?;
        let factor = choice_factor(transcript, option, choice, &estimate)?;
        let hues = super::Hues::of(&self.theme);
        let color = if factor.ratio < 0.95 {
            hues.green
        } else if factor.ratio > 1.05 {
            hues.yellow
        } else {
            self.theme.subtext()
        };
        Some(
            div()
                .flex_none()
                .text_size(self.chat_small_text())
                .text_color(rgb(color))
                .child(factor.label()),
        )
    }

    /// Above the composer: a lighter model for a light draft, a stronger
    /// one for deep work. Never switches on its own.
    pub(super) fn render_chat_model_advice(
        &self,
        chat: &ChatPane,
        size: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let estimate = crate::usage::credit::estimate(cx)?;
        let draft = chat.composer.as_ref()?.read(cx).text().to_owned();
        let transcript = chat.session.transcript();
        let (need, choice, factor) = suggestion(transcript, &draft, &estimate)?;
        let option = transcript.option(OptionCategory::Model)?;
        let model = safe_text(&choice.name, 40);
        let text = match need {
            Need::Light => fl!(
                "chat-credit-suggest-light",
                model = model.clone(),
                factor = factor.label()
            ),
            Need::Deep => fl!(
                "chat-credit-suggest-deep",
                model = model.clone(),
                factor = factor.label()
            ),
        };
        let command = Command::SetOption {
            id: option.id.clone(),
            value: OptionValue::Choice {
                id: choice.id.clone(),
            },
        };
        let pane = chat.target.pane_id.clone();
        Some(
            div()
                .id("chat-model-advice")
                .debug_selector(|| "chat-model-advice".into())
                .flex()
                .gap(px(6.))
                .text_size(size)
                .text_color(rgb(self.theme.subtext()))
                .child(text)
                .child(
                    div()
                        .id("chat-model-advice-use")
                        .debug_selector(|| "chat-model-advice-use".into())
                        .cursor_pointer()
                        .text_color(rgb(self.theme.foreground))
                        .hover(|use_it| use_it.underline())
                        .child(fl!("chat-credit-suggest-use", model = model))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.chat_send(&pane, command.clone(), cx);
                        })),
                ),
        )
    }
}

#[cfg(test)]
mod tests;
