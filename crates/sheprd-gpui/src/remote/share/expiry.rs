//! How long a shared link lasts: presets adapted to the relay's maximum, a
//! custom length the owner steps through, and a reminder that sharing can stop
//! sooner.
// i18n: migrated

use super::{ShareDialog, render::segment};
use crate::{SheprdWindow, config::Theme, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_remote_control::control::sharing::{ShareCard, ShareMode};

/// The lengths offered for live shares as one click each.
pub(super) const LIFETIMES: &[(u64, &str)] = &[
    (15 * 60, "remote-share-expiry-15m"),
    (60 * 60, "remote-share-expiry-1h"),
    (6 * 60 * 60, "remote-share-expiry-6h"),
    (12 * 60 * 60, "remote-share-expiry-12h"),
];

/// Live share bounds: 15 min step, 12 hour ceiling.
const LIVE_STEP: u64 = 15 * 60;
pub(super) const MAX_LIVE: u64 = 12 * 60 * 60;
#[cfg(test)]
pub(super) const MAX: u64 = MAX_LIVE;

/// Candidate presets for static snapshots, filtered to what the selected relay
/// permits.
const STATIC_CANDIDATES: &[u64] = &[
    5 * 60,
    15 * 60,
    30 * 60,
    60 * 60,
    6 * 60 * 60,
    12 * 60 * 60,
    24 * 60 * 60,
    3 * 24 * 60 * 60,
    7 * 24 * 60 * 60,
];

/// Step size for the custom stepper given the relay's maximum lifetime.
pub(super) fn step_for(max_secs: u64) -> u64 {
    if max_secs <= 60 * 60 {
        5 * 60
    } else if max_secs <= 24 * 60 * 60 {
        LIVE_STEP
    } else {
        60 * 60
    }
}

/// Shortest selectable custom lifetime for `max_secs`.
pub(super) fn min_for(max_secs: u64) -> u64 {
    if max_secs < 60 {
        return max_secs.max(1);
    }
    step_for(max_secs).min(max_secs).max(60)
}

/// Up to four one-click presets for static snapshots capped at `max_secs`,
/// always including `max_secs` when it is at least 1 minute.
pub(super) fn static_presets(max_secs: u64) -> Vec<u64> {
    let mut fitting: Vec<u64> = STATIC_CANDIDATES
        .iter()
        .copied()
        .filter(|&secs| secs <= max_secs)
        .collect();
    if fitting.is_empty() && max_secs > 0 {
        return vec![max_secs];
    }
    if fitting.last().copied() != Some(max_secs) && max_secs > 0 {
        fitting.push(max_secs);
    }
    // Keep up to 4 well-spaced choices, always keeping the relay's maximum.
    if fitting.len() <= 4 {
        return fitting;
    }
    let last = *fitting.last().unwrap_or(&max_secs);
    let mut chosen = Vec::with_capacity(4);
    if max_secs == 24 * 60 * 60 {
        return vec![15 * 60, 60 * 60, 6 * 60 * 60, 24 * 60 * 60];
    }
    let indices = [0, fitting.len() / 3, (fitting.len() * 2) / 3];
    for idx in indices {
        if let Some(&val) = fitting.get(idx)
            && !chosen.contains(&val)
            && val < last
        {
            chosen.push(val);
        }
    }
    chosen.push(last);
    chosen
}

/// Human-readable duration label, such as "15 min", "1 hour", "2 h 30 min", or
/// "1 day".
pub(super) fn length(secs: u64) -> String {
    if secs >= 24 * 60 * 60 && secs.is_multiple_of(24 * 60 * 60) {
        return fl!("remote-share-expiry-days", days = secs / (24 * 60 * 60));
    }
    let (hours, minutes) = (secs / 3600, secs % 3600 / 60);
    match (hours, minutes) {
        (0, minutes) => fl!("remote-share-expiry-minutes", minutes = minutes.max(1)),
        (hours, 0) => fl!("remote-share-expiry-hours", hours = hours),
        (hours, minutes) => fl!(
            "remote-share-expiry-hours-minutes",
            hours = hours,
            minutes = minutes
        ),
    }
}

/// `secs` one step longer or shorter, on a step and within `[min, max]`.
pub(super) fn stepped_within(secs: u64, longer: bool, max_secs: u64) -> u64 {
    let step = step_for(max_secs);
    let min = min_for(max_secs);
    let on_step = secs / step * step;
    let next = if longer {
        on_step.saturating_add(step)
    } else if on_step < secs {
        on_step
    } else {
        on_step.saturating_sub(step)
    };
    next.clamp(min, max_secs)
}

#[cfg(test)]
pub(super) fn stepped(secs: u64, longer: bool) -> u64 {
    stepped_within(secs, longer, MAX_LIVE)
}

impl ShareDialog {
    pub(super) fn active_presets(&self) -> Vec<(u64, String, String)> {
        match self.mode {
            ShareMode::Live => LIFETIMES
                .iter()
                .map(|&(secs, id)| (secs, id.to_owned(), length(secs)))
                .collect(),
            ShareMode::Static => static_presets(self.max_lifetime_secs())
                .into_iter()
                .map(|secs| {
                    (
                        secs,
                        format!("remote-share-expiry-static-{secs}"),
                        length(secs),
                    )
                })
                .collect(),
        }
    }

    /// Whether the length is the owner's own rather than a preset.
    pub(super) fn custom_lifetime(&self) -> bool {
        self.custom_lifetime
            || !self
                .active_presets()
                .iter()
                .any(|(secs, _, _)| *secs == self.lifetime_secs)
    }
}

impl SheprdWindow {
    pub(super) fn set_share_lifetime(&mut self, lifetime_secs: u64, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        let max = dialog.max_lifetime_secs();
        let min = min_for(max);
        let lifetime_secs = lifetime_secs.clamp(min, max);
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
        let secs = stepped_within(dialog.lifetime_secs, longer, dialog.max_lifetime_secs());
        self.set_share_lifetime(secs, cx);
    }

    pub(super) fn render_share_expiry_row(
        &self,
        dialog: &ShareDialog,
        theme: &Theme,
        small: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let max = dialog.max_lifetime_secs();
        let min = min_for(max);
        let custom = dialog.custom_lifetime();
        let note = |text: String| {
            div()
                .text_size(small)
                .text_color(rgb(theme.subtext()))
                .child(text)
        };
        let presets = dialog
            .active_presets()
            .into_iter()
            .map(|(secs, id, label)| {
                let selected = !custom && dialog.lifetime_secs == secs;
                segment(theme, SharedString::from(id), label, selected).on_click(cx.listener(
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
                        dialog.lifetime_secs > min,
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
                        dialog.lifetime_secs < max,
                    )),
            );
        }
        let hint = match dialog.mode {
            ShareMode::Live => fl!("remote-share-expiry-hint"),
            ShareMode::Static => fl!("remote-share-expiry-static-hint", max = length(max)),
        };
        row.child(note(hint))
    }
}
