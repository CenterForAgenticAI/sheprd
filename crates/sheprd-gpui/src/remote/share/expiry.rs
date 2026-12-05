//! How long a shared link lasts: a few presets, a custom length the owner
//! steps through, and a reminder that sharing can stop sooner.
// i18n: migrated

use super::{ShareDialog, render::segment};
use crate::{SheprdWindow, config::Theme, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_remote_control::control::sharing::ShareCard;

/// The lengths offered as one click each, by their message ids.
pub(super) const LIFETIMES: &[(u64, &str)] = &[
    (15 * 60, "remote-share-expiry-15m"),
    (60 * 60, "remote-share-expiry-1h"),
    (6 * 60 * 60, "remote-share-expiry-6h"),
    (12 * 60 * 60, "remote-share-expiry-12h"),
];

/// A custom length moves by this much, between these bounds; the host
/// refuses a share past [`MAX`].
const STEP: u64 = 15 * 60;
const MIN: u64 = STEP;
pub(super) const MAX: u64 = 12 * 60 * 60;

/// The words for one of [`LIFETIMES`], by its id.
pub(super) fn lifetime_label(id: &str) -> String {
    match id {
        "remote-share-expiry-15m" => fl!("remote-share-expiry-15m"),
        "remote-share-expiry-6h" => fl!("remote-share-expiry-6h"),
        "remote-share-expiry-12h" => fl!("remote-share-expiry-12h"),
        _ => fl!("remote-share-expiry-1h"),
    }
}

/// A custom length in words, such as "2 h 30 min".
pub(super) fn length(secs: u64) -> String {
    let (hours, minutes) = (secs / 3600, secs % 3600 / 60);
    match (hours, minutes) {
        (0, minutes) => fl!("remote-share-expiry-minutes", minutes = minutes),
        (hours, 0) => fl!("remote-share-expiry-hours", hours = hours),
        (hours, minutes) => fl!(
            "remote-share-expiry-hours-minutes",
            hours = hours,
            minutes = minutes
        ),
    }
}

/// `secs` one step longer or shorter, on a step and within the bounds.
pub(super) fn stepped(secs: u64, longer: bool) -> u64 {
    let on_step = secs / STEP * STEP;
    let next = if longer {
        on_step + STEP
    } else if on_step < secs {
        on_step
    } else {
        on_step.saturating_sub(STEP)
    };
    next.clamp(MIN, MAX)
}

impl ShareDialog {
    /// Whether the length is the owner's own rather than a preset.
    pub(super) fn custom_lifetime(&self) -> bool {
        self.custom_lifetime
            || !LIFETIMES
                .iter()
                .any(|(secs, _)| *secs == self.lifetime_secs)
    }
}

impl SheprdWindow {
    pub(super) fn set_share_lifetime(&mut self, lifetime_secs: u64, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        let lifetime_secs = lifetime_secs.clamp(MIN, MAX);
        if dialog.lifetime_secs == lifetime_secs {
            return;
        }
        dialog.lifetime_secs = lifetime_secs;
        // The card shows the expiry, so draw it again.
        if dialog.card != ShareCard::None {
            self.refresh_share_preview(cx);
        }
        cx.notify();
    }

    /// Picks a preset, or the custom length with its stepper (`None`).
    pub(super) fn pick_share_lifetime(&mut self, preset: Option<u64>, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        dialog.custom_lifetime = preset.is_none();
        match preset {
            Some(secs) => self.set_share_lifetime(secs, cx),
            None => cx.notify(),
        }
    }

    /// Moves the custom length one step.
    pub(super) fn step_share_lifetime(&mut self, longer: bool, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_ref() else {
            return;
        };
        let secs = stepped(dialog.lifetime_secs, longer);
        self.set_share_lifetime(secs, cx);
    }

    pub(super) fn render_share_expiry_row(
        &self,
        dialog: &ShareDialog,
        theme: &Theme,
        small: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let custom = dialog.custom_lifetime();
        let note = |text: String| {
            div()
                .text_size(small)
                .text_color(rgb(theme.subtext()))
                .child(text)
        };
        let presets = LIFETIMES.iter().map(|&(secs, id)| {
            let selected = !custom && dialog.lifetime_secs == secs;
            segment(theme, id, lifetime_label(id), selected).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.pick_share_lifetime(Some(secs), cx);
                },
            ))
        });
        let custom_choice = segment(
            theme,
            "remote-share-expiry-custom",
            fl!("remote-share-expiry-custom"),
            custom,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.pick_share_lifetime(None, cx);
        }));
        let mut row = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(note(fl!("remote-share-expiry-label")))
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .children(presets)
                    .child(custom_choice),
            );
        if custom {
            let step = |id: &'static str, label: &str, longer: bool, enabled: bool| {
                segment(theme, id, label.to_owned(), false)
                    .flex_none()
                    .w(px(32.))
                    .when(!enabled, |button| button.opacity(0.4))
                    .when(enabled, |button| {
                        button.on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.step_share_lifetime(longer, cx);
                        }))
                    })
            };
            row = row.child(
                div()
                    .debug_selector(|| "remote-share-expiry-stepper".into())
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(step(
                        "remote-share-expiry-shorter",
                        "−",
                        false,
                        dialog.lifetime_secs > MIN,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .justify_center()
                            .font_weight(FontWeight::MEDIUM)
                            .child(length(dialog.lifetime_secs)),
                    )
                    .child(step(
                        "remote-share-expiry-longer",
                        "+",
                        true,
                        dialog.lifetime_secs < MAX,
                    )),
            );
        }
        row.child(note(fl!("remote-share-expiry-hint")))
    }
}
