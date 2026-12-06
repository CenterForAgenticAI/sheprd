//! A background creation's lines in the sidebar, under the workspace it was
//! asked from: its name and elapsed time, what it is doing, and a sliding
//! bar; or why it failed, with Retry and Dismiss.

use super::{Creation, Phase};
use crate::control::protocol::work::ProgressState;
use crate::{
    SheprdWindow,
    config::{FontConfig, Theme, corners},
    direction::Logical,
    i18n::fl,
    sidebar::progress,
};
use gpui::{prelude::*, *};

impl SheprdWindow {
    /// The lines of every creation shown under `anchor` on `endpoint_id`,
    /// starting at `padding.0` and ending `padding.1` before the row's edge.
    pub(crate) fn creation_lines(
        &self,
        endpoint_id: &str,
        anchor: &str,
        padding: (f32, f32),
        font: &FontConfig,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let mut column = div().flex().flex_col().w_full().min_w_0();
        let mut any = false;
        for item in self.creations.under(endpoint_id, anchor) {
            column = column.child(self.creation_line(item, padding, font, cx));
            any = true;
        }
        any.then_some(column)
    }

    fn creation_line(
        &self,
        item: &Creation,
        padding: (f32, f32),
        font: &FontConfig,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let key = item.key();
        let size = (font.size * 0.85).round();
        let line = font.size * 4. / 3.;
        let failed = match item.phase() {
            Phase::Failed(error) => Some(error.clone()),
            _ => None,
        };
        let state = match item.phase() {
            Phase::Creating => fl!("worktree-creations-creating"),
            Phase::Reusing => fl!("worktree-creations-reusing"),
            Phase::Ready { .. } => fl!("worktree-creations-ready"),
            Phase::Failed(error) => fl!("worktree-creations-failed", error = error.as_str()),
        };
        let accent = if failed.is_some() {
            theme.palette[1]
        } else {
            theme.primary()
        };
        let selector = format!("worktree-creations-{key}");
        let head = div()
            .h(px(line))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .w_full()
            .min_w_0()
            .child(dot(&selector, accent, failed.is_none(), size))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_color(rgb(theme.foreground))
                    .child(SharedString::from(item.label().to_owned())),
            );
        let head = if failed.is_some() {
            head.child(
                icon_button(
                    &format!("{selector}-retry"),
                    "icons/refresh.svg",
                    fl!("worktree-creations-retry"),
                    theme,
                    size,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.retry_creation(key, cx);
                })),
            )
            .child(
                icon_button(
                    &format!("{selector}-dismiss"),
                    "icons/close.svg",
                    fl!("worktree-creations-dismiss"),
                    theme,
                    size,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.dismiss_creation(key, cx);
                })),
            )
        } else {
            head.child(
                div()
                    .flex_none()
                    .text_size(px(size))
                    .text_color(rgb(theme.subtext()))
                    .child(fl!(
                        "worktree-creations-elapsed",
                        seconds = item.elapsed().as_secs()
                    )),
            )
        };
        // One line, as every sidebar line is; a refusal reads in full on hover.
        let (foreground, surface) = (theme.foreground, theme.surface);
        let tip = state.clone();
        let detail = div()
            .id(SharedString::from(format!("creation-{key}-detail")))
            .w_full()
            .min_w_0()
            .text_size(px(size))
            .text_color(rgb(if failed.is_some() {
                theme.ink(theme.palette[1])
            } else {
                theme.subtext()
            }))
            .whitespace_nowrap()
            .overflow_hidden()
            .text_ellipsis()
            .when(failed.is_some(), |detail| {
                detail.tooltip(move |_, cx| {
                    cx.new(|_| crate::usage::Hint {
                        text: tip.clone().into(),
                        foreground,
                        surface,
                    })
                    .into()
                })
            })
            .child(state.clone());
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector)
            .role(Role::Status)
            .aria_label(fl!(
                "worktree-creations-label",
                name = item.label(),
                state = state.as_str()
            ))
            .flex()
            .flex_col()
            .gap(px(2.))
            .w_full()
            .min_w_0()
            .ps(px(padding.0))
            .pe(px(padding.1))
            .py(px(2.))
            .rounded(px(corners::SMALL))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(head)
            .child(detail)
            // Git reports nothing until it is done, so the bar shows only
            // that the work goes on, as `sheprd progress busy` does.
            .when(failed.is_none(), |row| {
                row.child(progress::bar(
                    &format!("creation-{key}"),
                    ProgressState::Busy,
                    3.,
                    theme,
                ))
            })
    }
}

/// The creation's mark in the status column: a pulsing dot while it runs,
/// a steady one once it failed.
fn dot(selector: &str, color: u32, pulsing: bool, size: f32) -> AnyElement {
    let dot = div().size(px(size * 0.6)).rounded_full().bg(rgb(color));
    let dot = if pulsing {
        dot.with_animation(
            SharedString::from(format!("{selector}-pulse")),
            Animation::new(crate::motion::duration(std::time::Duration::from_secs(1))).repeat(),
            |dot, delta| dot.opacity(0.3 + 0.7 * (delta * std::f32::consts::PI).sin()),
        )
        .into_any_element()
    } else {
        dot.into_any_element()
    };
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(dot)
        .into_any_element()
}

fn icon_button(
    selector: &str,
    icon: &'static str,
    label: String,
    theme: &Theme,
    size: f32,
) -> Stateful<Div> {
    let id = selector.to_owned();
    div()
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .p(px(2.))
        .rounded(px(corners::SMALL))
        .cursor_pointer()
        .hover(|button| button.bg(rgb(theme.active)))
        .child(
            svg()
                .path(icon)
                .size(px(size))
                .text_color(rgb(theme.subtext())),
        )
}
