//! A sentence over the page that goes away by itself: how something the person
//! did ended.

use super::{shell::AppView, theme::Palette};
use gpui::{ClickEvent, Context, FontWeight, IntoElement, Role, SharedString, div, prelude::*, px};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

const TOAST: Duration = Duration::from_secs(4);
/// A capture toast offers a Finder button, so it stays a little longer.
const CAPTURE_TOAST: Duration = Duration::from_secs(6);
/// A failure takes longer to read.
const FAILED_TOAST: Duration = Duration::from_secs(9);

pub(super) struct Toast {
    text: SharedString,
    failed: bool,
    reveal: Option<PathBuf>,
    until: Instant,
}

impl AppView {
    pub(crate) fn say(
        &mut self,
        text: impl Into<SharedString>,
        failed: bool,
        cx: &mut Context<Self>,
    ) {
        let lasts = if failed { FAILED_TOAST } else { TOAST };
        self.toast = Some(Toast {
            text: text.into(),
            failed,
            reveal: None,
            until: Instant::now() + lasts,
        });
        cx.notify();
    }

    pub(crate) fn say_capture(
        &mut self,
        text: impl Into<SharedString>,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.toast = Some(Toast {
            text: text.into(),
            failed: false,
            reveal: Some(path),
            until: Instant::now() + CAPTURE_TOAST,
        });
        cx.notify();
    }

    /// Takes the sentence away once it was there long enough to read.
    pub(super) fn expire_toast(&mut self, cx: &mut Context<Self>) {
        if self
            .toast
            .as_ref()
            .is_some_and(|toast| toast.until <= Instant::now())
        {
            self.toast = None;
            cx.notify();
        }
    }

    pub(super) fn toast(
        &self,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let toast = self.toast.as_ref()?;
        let reveal = toast.reveal.clone();
        Some(
            div()
                .absolute()
                .bottom(px(20.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("toast")
                        .role(Role::Status)
                        .aria_label(toast.text.clone())
                        .occlude()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .max_w(px(640.))
                        .px(px(14.))
                        .py(px(9.))
                        .rounded(px(8.))
                        .shadow_lg()
                        .bg(if toast.failed {
                            colors.danger
                        } else {
                            colors.ink
                        })
                        .text_color(colors.window)
                        .cursor_pointer()
                        .child(toast.text.clone())
                        .children(reveal.map(|path| {
                            div()
                                .id("toast-reveal")
                                .role(Role::Button)
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(5.))
                                .bg(colors.window.opacity(0.16))
                                .hover(|style| style.bg(colors.window.opacity(0.26)))
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .whitespace_nowrap()
                                .child("Show in Finder")
                                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    cx.reveal_path(&path);
                                    view.toast = None;
                                    cx.notify();
                                }))
                        }))
                        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                            view.toast = None;
                            cx.notify();
                        })),
                ),
        )
    }
}
