//! What GitHub lets each signed-in account ask for, and whether it refuses
//! now, beside the allowance update checks spend without an account.
// i18n: migrated

use super::super::{action_row, clickable_button, status_pill};
use crate::{
    config::Theme,
    control::protocol::hosts::AccountQuota,
    direction::Logical,
    i18n::fl,
    menu::UnusedSignIn,
    settings_window::{Section, SettingsWindow, ui},
};
use chrono::{DateTime, Utc};
use gpui::{prelude::*, *};
use sheprd_updater::AnonymousQuota;
use std::time::Duration;

/// How often the open page reads the cached figures. Nothing is asked of
/// GitHub, and only a change redraws.
const REFRESH: Duration = Duration::from_secs(1);

/// The figures on screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::settings_window) struct Limits {
    pub(in crate::settings_window) accounts: Vec<AccountQuota>,
    pub(in crate::settings_window) anonymous: Option<AnonymousQuota>,
    pub(in crate::settings_window) unused: Vec<UnusedSignIn>,
}

/// Whole minutes left, as the page counts them down.
fn minutes(seconds: u64) -> u64 {
    seconds.div_ceil(60).max(1)
}

struct Row {
    key: String,
    name: String,
    /// Used and allowed, once GitHub reported them.
    used: Option<(u64, u64)>,
    usage: String,
    blocked: Option<String>,
    note: Option<String>,
}

impl SettingsWindow {
    /// Follows the figures while the Providers page is open.
    pub(in crate::settings_window) fn watch_github_limits(&mut self, cx: &mut Context<Self>) {
        self.refresh_github_limits(cx);
        self.providers.github.limits_watch = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(REFRESH).await;
                let open = this.update(cx, |this, cx| {
                    let open = this.section == Section::Providers;
                    if open {
                        this.refresh_github_limits(cx);
                    }
                    open
                });
                if !matches!(open, Ok(true)) {
                    return;
                }
            }
        }));
    }

    pub(in crate::settings_window) fn refresh_github_limits(&mut self, cx: &mut Context<Self>) {
        let now = Utc::now();
        let (mut accounts, unused) = self
            .source
            .upgrade()
            .map(|source| {
                let source = source.read(cx);
                (
                    source.github_quotas(),
                    source.unused_github_sign_ins(std::time::Instant::now()),
                )
            })
            .unwrap_or_default();
        for account in &mut accounts {
            // Shown in minutes, so seconds passing are not a change.
            account.retry_after_seconds = account
                .retry_after_seconds
                .map(|seconds| minutes(seconds) * 60);
        }
        let shown = &mut self.providers.github.limits;
        let limits = Limits {
            accounts,
            anonymous: sheprd_updater::anonymous_quota(now)
                .unwrap_or_else(|_| shown.anonymous.filter(|quota| quota.reset > now)),
            unused,
        };
        if *shown != limits {
            // A confirmation names the sign-ins it was asked about.
            if shown.unused != limits.unused {
                self.providers.github.confirm_unused = false;
            }
            let shown = &mut self.providers.github.limits;
            *shown = limits;
            cx.notify();
        }
    }

    /// `None` while there is neither an account nor a reported allowance.
    pub(super) fn render_github_limits(&self, cx: &mut Context<Self>) -> Option<ui::SectionCard> {
        let limits = &self.providers.github.limits;
        let theme = &self.theme;
        let rows: Vec<Row> = limits
            .accounts
            .iter()
            .map(account_row)
            .chain(limits.anonymous.map(anonymous_row))
            .collect();
        if rows.is_empty() {
            return None;
        }
        Some(
            ui::SectionCard::new(theme, &fl!("settings-providers-github-limits-section"))
                .debug_selector(|| "settings-providers-github-limits".into())
                .children(rows.into_iter().map(|row| render_row(row, theme)))
                .children(self.render_unused_sign_ins(cx)),
        )
    }

    /// Names the sign-ins nothing uses, with one button that signs them all
    /// out on a second click.
    fn render_unused_sign_ins(&self, cx: &mut Context<Self>) -> Option<Div> {
        let unused = &self.providers.github.limits.unused;
        if unused.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let names: Vec<String> = unused
            .iter()
            .map(|entry| match &entry.place {
                Some(place) => fl!(
                    "settings-providers-github-unused-place",
                    login = entry.login.as_str(),
                    place = place.as_str()
                ),
                None => format!("@{}", entry.login),
            })
            .collect();
        let confirming = self.providers.github.confirm_unused;
        let mut buttons = vec![
            clickable_button(
                theme,
                "providers-github-unused-sign-out",
                if confirming {
                    fl!(
                        "settings-providers-github-unused-confirm",
                        count = unused.len()
                    )
                } else {
                    fl!(
                        "settings-providers-github-unused-sign-out",
                        count = unused.len()
                    )
                },
                true,
                cx.listener(|this, _, _, cx| this.sign_out_unused(cx)),
            )
            .into_any_element(),
        ];
        if confirming {
            buttons.push(
                clickable_button(
                    theme,
                    "providers-github-unused-cancel",
                    fl!("settings-providers-github-unused-cancel"),
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.providers.github.confirm_unused = false;
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        Some(
            div()
                .debug_selector(|| "github-unused-sign-ins".into())
                .flex()
                .flex_col()
                .gap(px(5.))
                .min_w_0()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(theme.foreground))
                        .child(fl!("settings-providers-github-unused-title")),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .line_height(px(15.))
                        .text_color(rgb(theme.subtext()))
                        .child(fl!(
                            "settings-providers-github-unused-note",
                            names = names.join(", ")
                        )),
                )
                .child(action_row(buttons)),
        )
    }

    /// The first call asks, the second signs out what was named.
    pub(in crate::settings_window) fn sign_out_unused(&mut self, cx: &mut Context<Self>) {
        let github = &mut self.providers.github;
        if !std::mem::replace(&mut github.confirm_unused, true) {
            cx.notify();
            return;
        }
        github.confirm_unused = false;
        let confirmed = github.limits.unused.clone();
        if let Some(source) = self.source.upgrade() {
            source.update(cx, |source, cx| {
                source.sign_out_unused_github(&confirmed, cx);
            });
        }
        self.refresh_github_limits(cx);
        cx.notify();
    }
}

fn account_row(account: &AccountQuota) -> Row {
    Row {
        key: account.login.clone(),
        name: format!("@{}", account.login),
        used: account.quota.map(|quota| (quota.used, quota.limit)),
        usage: match account.quota {
            Some(quota) => with_reset(
                fl!(
                    "settings-providers-github-limits-points",
                    used = quota.used,
                    limit = quota.limit,
                    remaining = quota.remaining
                ),
                quota.reset,
            ),
            None => fl!("settings-providers-github-limits-unknown"),
        },
        blocked: account.retry_after_seconds.map(|seconds| {
            fl!(
                "settings-providers-github-limits-retry",
                minutes = minutes(seconds)
            )
        }),
        note: None,
    }
}

fn anonymous_row(quota: AnonymousQuota) -> Row {
    Row {
        key: "anonymous".into(),
        name: fl!("settings-providers-github-limits-updates"),
        used: Some((quota.used(), quota.limit)),
        usage: with_reset(
            fl!(
                "settings-providers-github-limits-requests",
                used = quota.used(),
                limit = quota.limit,
                remaining = quota.remaining
            ),
            Some(quota.reset),
        ),
        blocked: quota
            .blocked
            .then(|| fl!("settings-providers-github-limits-updates-blocked")),
        note: Some(fl!("settings-providers-github-limits-updates-note")),
    }
}

/// Adds when the allowance refills, unless that has passed.
fn with_reset(usage: String, reset: Option<DateTime<Utc>>) -> String {
    match reset.filter(|reset| *reset > Utc::now()) {
        Some(reset) => fl!(
            "settings-providers-github-limits-reset",
            usage = usage,
            time = crate::i18n::errors::retry_time(reset)
        ),
        None => usage,
    }
}

fn render_row(row: Row, theme: &Theme) -> Div {
    let blocked = row.blocked.is_some();
    let red = theme.palette[1];
    let small = |color: u32, text: String| {
        div()
            .text_size(px(11.))
            .line_height(px(15.))
            .text_color(rgb(color))
            .child(text)
    };
    let key = row.key;
    div()
        .debug_selector(move || format!("github-limit-{key}"))
        .flex()
        .flex_col()
        .gap(px(5.))
        .min_w_0()
        .child(
            div()
                .row()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(theme.foreground))
                        .child(row.name),
                )
                .child(if blocked {
                    status_pill(theme, fl!("settings-providers-github-limits-blocked"), red)
                } else {
                    status_pill(
                        theme,
                        fl!("settings-providers-github-limits-ok"),
                        theme.palette[2],
                    )
                }),
        )
        .children(row.used.map(|(used, limit)| {
            let share = (used as f32 / limit.max(1) as f32).clamp(0., 1.);
            let color = if blocked || share >= 0.95 {
                theme.ink(red)
            } else if share >= 0.8 {
                theme.ink(theme.palette[3])
            } else {
                theme.muted
            };
            div()
                .w_full()
                .h(px(5.))
                .rounded_full()
                .overflow_hidden()
                .bg(rgb(theme.active))
                .child(
                    div()
                        .h_full()
                        .w(relative(share))
                        .rounded_full()
                        .bg(rgb(color)),
                )
        }))
        .child(small(theme.subtext(), row.usage))
        .children(row.blocked.map(|text| small(theme.ink(red), text)))
        .children(row.note.map(|text| small(theme.subtext(), text)))
}
