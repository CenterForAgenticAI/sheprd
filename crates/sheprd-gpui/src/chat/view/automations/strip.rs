//! The strip over the composer that follows the run a chat started: the
//! automation and where it is, the PR it checks, a row per `pr_check` with
//! a pass, fail or pending mark, and Stop while it runs or Dismiss after.

use super::super::super::chats::ChatPane;
use crate::automations::{Mark, Outcome};
use crate::i18n::fl;
use crate::{SheprdWindow, config::corners, notifications::safe_text};
use gpui::{prelude::*, *};

impl SheprdWindow {
    /// The strip, while the chat has a run to show.
    pub(in crate::chat::view) fn render_chat_automation_strip(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pane_id = chat.target.pane_id.clone();
        let run = self.automations.chats.runs.get(&pane_id)?;
        let strip = crate::automations::chat_strip(run);
        let theme = &self.theme;
        let small = self.chat_small_text();
        let (red, green, yellow) = (
            theme.ink(theme.palette[1]),
            theme.ink(theme.palette[2]),
            theme.ink(theme.palette[3]),
        );
        let name = run.name.clone();
        let (title, tone) = match strip.outcome {
            Outcome::Starting => (fl!("chat-automations-starting", name = name), yellow),
            Outcome::Running => (fl!("chat-automations-running", name = name), yellow),
            Outcome::Passed => (fl!("chat-automations-passed", name = name), green),
            Outcome::Prompted => (fl!("chat-automations-prompted", name = name), red),
            Outcome::Failed => (fl!("chat-automations-failed", name = name), red),
        };
        let status = run.summary.as_ref().and_then(|summary| {
            summary.current_step.map(|current| {
                fl!(
                    "chat-automations-step",
                    current = current,
                    total = summary.steps.max(current)
                )
            })
        });
        let going = matches!(strip.outcome, Outcome::Starting | Outcome::Running);
        let stoppable = going && run.run.is_some();
        let mark = |mark: Mark| {
            let (path, color) = match mark {
                Mark::Pass => ("icons/check.svg", green),
                Mark::Fail => ("icons/close.svg", red),
                Mark::Wait => ("icons/refresh.svg", yellow),
            };
            svg()
                .flex_none()
                .path(path)
                .size(px(12.))
                .text_color(rgb(color))
        };
        let checks = strip
            .checks
            .iter()
            .enumerate()
            .map(|(index, check)| {
                div()
                    .debug_selector(move || format!("chat-automation-check-{index}"))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .min_w_0()
                    .child(mark(check.mark))
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .child(safe_text(&check.label, 60)),
                    )
                    .when(!check.detail.is_empty(), |row| {
                        row.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(small)
                                .text_color(rgb(theme.subtext()))
                                .child(safe_text(&check.detail, 120)),
                        )
                    })
            })
            .collect::<Vec<_>>();
        let action = {
            let pane = pane_id.clone();
            let (id, icon, hint) = if stoppable {
                (
                    "chat-automation-stop",
                    "icons/stop.svg",
                    fl!("chat-automations-stop"),
                )
            } else {
                (
                    "chat-automation-dismiss",
                    "icons/close.svg",
                    fl!("chat-automations-dismiss"),
                )
            };
            let hint = SharedString::from(hint);
            let (foreground, surface) = (theme.foreground, theme.surface);
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex_none()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(corners::SMALL))
                .cursor_pointer()
                .hover(|button| button.bg(rgb(theme.active)))
                .tooltip(move |_, cx| {
                    cx.new(|_| crate::menu::SettingsHint {
                        text: hint.clone(),
                        foreground,
                        surface,
                    })
                    .into()
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    if stoppable {
                        this.stop_chat_automation_run(&pane, cx);
                    } else {
                        this.dismiss_chat_automation_run(&pane, cx);
                    }
                }))
                .child(svg().path(icon).size(px(11.)).text_color(rgb(theme.muted)))
        };
        let open = pane_id.clone();
        let heading = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                svg()
                    .flex_none()
                    .path("icons/automations.svg")
                    .size(px(12.))
                    .text_color(rgb(tone)),
            )
            .child(
                div()
                    .id("chat-automation-title")
                    .debug_selector(|| "chat-automation-title".into())
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_chat_automation_run(Some(&open), window, cx);
                    }))
                    .child(safe_text(&title, 120)),
            )
            .children(strip.pr.as_ref().map(|pr| {
                div()
                    .flex_none()
                    .px(px(6.))
                    .rounded(px(corners::CONTROL))
                    .bg(rgb(theme.active))
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(safe_text(pr, 24))
            }))
            .child(div().flex_1())
            .children(status.map(|status| {
                div()
                    .flex_none()
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(status)
            }))
            .child(action);
        let body = div()
            .flex_1()
            .min_w_0()
            .px(px(8.))
            .py(px(6.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(heading)
            .when(!checks.is_empty(), |body| {
                body.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(12.))
                        .gap_y(px(2.))
                        .children(checks),
                )
            })
            .children(strip.detail.as_ref().filter(|_| !going).map(|detail| {
                div()
                    .truncate()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(safe_text(detail, 300))
            }));
        Some(
            div()
                .id("chat-automation-strip")
                .debug_selector(|| "chat-automation-strip".into())
                .flex_none()
                .flex()
                .overflow_hidden()
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(theme.active))
                .bg(rgb(theme.surface))
                .child(div().flex_none().w(px(3.)).bg(rgb(tone)))
                .child(body)
                .into_any_element(),
        )
    }
}
