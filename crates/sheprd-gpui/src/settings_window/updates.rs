//! Settings-wide updates. App updates and the standalone SSH helper
//! have different installers and separate confirmations.
// i18n: migrated
use crate::{
    SheprdWindow,
    commit_keys::CommitKeys,
    config::mix,
    i18n::fl,
    notifications::safe_text,
    remote_update::Phase,
    settings_window::{SettingsWindow, ui},
};
use gpui::{Context, Div, FontWeight, div, prelude::*, px, rgb};

#[derive(PartialEq, Eq)]
pub(super) struct LaggingHost {
    name: String,
    problem: Option<String>,
}

impl SettingsWindow {
    pub(super) fn missing_hosts(source: &SheprdWindow, cx: &gpui::App) -> Vec<String> {
        if !source.remote_updates.has_missing_suite() {
            return Vec::new();
        }
        source
            .update_hosts(cx)
            .into_iter()
            .filter(|host| host.missing_suite())
            .map(|host| safe_text(&host.label, 48))
            .collect()
    }

    pub(super) fn lagging_host(source: &SheprdWindow) -> Option<LaggingHost> {
        let host = source.remote_updates.lagging_host(crate::APP_VERSION)?;
        let problem = host
            .remote()
            .filter(|remote| matches!(remote.phase, Phase::Off | Phase::Failed))
            .and_then(|remote| remote.detail.as_deref())
            .map(|detail| safe_text(detail, 120));
        Some(LaggingHost {
            name: safe_text(&host.label, 60),
            problem,
        })
    }

    pub(super) fn update_banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        let theme = &self.theme;
        let helpers = CommitKeys::outdated_helpers(cx);
        let progress = CommitKeys::helper_progress(cx);
        let report = CommitKeys::helper_report(cx);
        let apps = self
            .lagging_host
            .as_ref()
            .filter(|_| self.source.upgrade().is_some());
        let missing = !self.missing_hosts.is_empty() && self.source.upgrade().is_some();
        if !missing
            && apps.is_none()
            && helpers.is_empty()
            && progress.is_none()
            && report.is_none()
        {
            return None;
        }
        let row = |id: &'static str, text: String| {
            div().flex().items_center().gap(px(8.)).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .id(id)
                    .max_h(px(90.))
                    .overflow_y_scroll()
                    .font_weight(FontWeight::MEDIUM)
                    .child(text),
            )
        };
        let mut banner = div()
            .debug_selector(|| "settings-host-updates".into())
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(16.))
            .py(px(8.))
            .bg(rgb(theme.primary_wash()))
            .border_b_1()
            .border_color(rgb(mix(theme.primary(), theme.background, 25)));
        if missing {
            banner = banner.child(
                row(
                    "settings-missing-message",
                    fl!("host-setup-banner", hosts = self.missing_hosts.join(", ")),
                )
                .child(
                    ui::button(
                        theme,
                        "settings-install-sheprd",
                        fl!("host-setup-repair"),
                        true,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(source) = this.source.upgrade() {
                            source.update(cx, |win, cx| win.review_missing_suites(None, cx));
                        }
                    })),
                ),
            );
        }
        if let Some(host) = apps {
            banner = banner.child(
                row(
                    "settings-host-message",
                    match &host.problem {
                        Some(detail) => fl!(
                            "update-panel-behind-error",
                            host = host.name.clone(),
                            detail = detail.clone()
                        ),
                        None => fl!("update-panel-behind", host = host.name.clone()),
                    },
                )
                .child(
                    ui::button(
                        theme,
                        "settings-update-all",
                        fl!("update-panel-update-all"),
                        true,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(source) = this.source.upgrade() {
                            source.update(cx, |win, cx| win.review_host_updates(cx));
                        }
                    })),
                ),
            );
        }
        if let Some((done, total)) = progress {
            return Some(banner.child(row(
                "settings-helper-progress",
                fl!(
                    "settings-signing-helper-progress",
                    done = done,
                    total = total
                ),
            )));
        }
        if let Some(message) = report {
            banner = banner.child(
                row("settings-helper-report", message).child(
                    ui::button(
                        theme,
                        "settings-dismiss-helper-report",
                        fl!("settings-signing-helper-dismiss"),
                        true,
                    )
                    .on_click(cx.listener(|_, _, _, cx| CommitKeys::dismiss_helper_report(cx))),
                ),
            );
        }
        if helpers.is_empty() {
            return Some(banner);
        }
        let confirming = self.confirm_helpers == helpers;
        let names = helpers
            .iter()
            .map(|h| safe_text(&h.name, 45))
            .collect::<Vec<_>>()
            .join(", ");
        let mut prompt = row(
            "settings-helper-message",
            if confirming {
                fl!("settings-signing-helper-confirm", hosts = names)
            } else {
                fl!("settings-signing-helper-old", hosts = names)
            },
        );
        if confirming {
            prompt = prompt.child(
                ui::button(
                    theme,
                    "settings-signing-helper-cancel",
                    fl!("remote-update-cancel"),
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.confirm_helpers.clear();
                    cx.notify();
                })),
            );
        }
        let label = if confirming {
            fl!("settings-signing-helper-install")
        } else {
            fl!("settings-signing-helper-review")
        };
        Some(banner.child(prompt.child(
            ui::button(theme, "settings-update-helpers", label, true).on_click(cx.listener(
                move |this, _, _, cx| {
                    if confirming {
                        CommitKeys::update_helpers(cx, std::mem::take(&mut this.confirm_helpers));
                    } else {
                        this.confirm_helpers = helpers.clone();
                    }
                    cx.notify();
                },
            )),
        )))
    }
}
