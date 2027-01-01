//! A live view of the window's machines. Review freezes the targets, while
//! status reads and updates on the other machines continue in the background.
// i18n: migrated
use super::*;
use crate::{
    notifications::safe_text,
    remote_update::{
        Activity, Batch, BatchItem, HostUpdate, Phase, Scope, Step, local_update_pending,
    },
};

struct Status {
    text: String,
    progress: Option<Progress>,
    warning: bool,
}

impl Status {
    fn plain(text: String) -> Self {
        Self {
            text,
            progress: None,
            warning: false,
        }
    }

    fn warning(text: String) -> Self {
        Self {
            warning: true,
            ..Self::plain(safe_text(&text, 400))
        }
    }

    fn download(received: u64, total: u64) -> Self {
        let state = State::Downloading { received, total };
        let Some((amount, percent)) = download_caption(&state) else {
            return Self::plain(fl!("update-panel-verifying"));
        };
        let mut text = format!("{} · {amount}", fl!("update-panel-downloading"));
        if let Some(percent) = percent {
            text.push_str(&format!(" · {percent}"));
        }
        Self {
            text,
            progress: taskbar_progress(&state).filter(|p| matches!(p, Progress::Fraction(_))),
            warning: false,
        }
    }

    fn remote(host: &HostUpdate) -> Self {
        let remote = match host.activity() {
            Activity::Reading => return Self::plain(fl!("update-panel-refreshing")),
            Activity::Sending => return Self::plain(fl!("update-panel-sending")),
            Activity::Waiting(None) => return Self::plain(fl!("update-panel-waiting")),
            Activity::Waiting(Some(error)) => {
                return Self::warning(fl!("update-panel-reconnecting", reason = error.localize()));
            }
            Activity::Failed(crate::remote_update::Error::Missing) => {
                return Self::plain(fl!("host-setup-missing"));
            }
            Activity::Failed(error) => return Self::warning(error.localize()),
            Activity::Report(remote) => remote,
        };
        match remote.phase {
            Phase::Working(step) => Self::plain(match step {
                Step::Checking => fl!("update-panel-checking"),
                Step::Downloading(Some(bytes)) => {
                    return Self::download(bytes.received, bytes.total);
                }
                Step::Downloading(None) => fl!("update-panel-downloading"),
                Step::Installing => fl!("update-panel-installing-host"),
                Step::Upgrading => remote
                    .detail
                    .clone()
                    .unwrap_or_else(|| fl!("update-panel-installing-host")),
                Step::Restarting => fl!("update-panel-restarting"),
                Step::Cancelling => fl!("update-panel-cancelling"),
            }),
            Phase::Authorizing => Self::warning(fl!("remote-update-pill-password")),
            Phase::Rejected => Self::warning(fl!("remote-update-password-rejected")),
            Phase::Failed => Self::warning(remote.detail.as_deref().map_or_else(
                || fl!("remote-update-pill-failed"),
                |error| fl!("update-panel-failed", error = error),
            )),
            Phase::Off => Self::warning(
                remote
                    .detail
                    .clone()
                    .unwrap_or_else(|| fl!("update-panel-not-known")),
            ),
            Phase::Idle => Self::plain(fl!("update-panel-not-known")),
            Phase::Current => Self::plain(fl!("settings-fleet-host-up-to-date")),
            Phase::Offered => Self::plain(remote.latest.as_deref().map_or_else(
                || fl!("remote-update-item-offered"),
                |latest| fl!("settings-fleet-host-update-to", latest = latest),
            )),
        }
    }
}

impl SheprdWindow {
    fn host_button(&self, id: &'static str, label: String, primary: bool) -> Stateful<Div> {
        let theme = &self.theme;
        div()
            .id(id)
            .debug_selector(move || id.into())
            .role(Role::Button)
            .aria_label(label.clone())
            .flex_none()
            .cursor_pointer()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(crate::config::corners::CONTROL))
            .when(primary, |button| {
                button
                    .bg(rgb(theme.primary()))
                    .text_color(rgb(theme.text_on(theme.primary())))
            })
            .when(!primary, |button| button.bg(rgb(theme.active)))
            .hover(|button| button.opacity(0.8))
            .child(label)
    }

    fn update_host_row(
        &self,
        index: usize,
        label: &str,
        current: Option<&str>,
        status: Status,
        button: Option<Stateful<Div>>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let color = if status.warning {
            theme.ink(0xe06c75)
        } else {
            theme.subtext()
        };
        div()
            .id(("update-host", index))
            .debug_selector(move || format!("update-host-{index}"))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .border_b_1()
            .border_color(rgb(theme.active))
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(130.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_wrap()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .min_w_0()
                                            .truncate()
                                            .child(safe_text(label, 80)),
                                    )
                                    .children(current.map(|v| {
                                        div().text_color(rgb(theme.muted)).child(safe_text(v, 40))
                                    })),
                            )
                            .child(div().text_color(rgb(color)).child(status.text)),
                    )
                    .children(button),
            )
            .children(status.progress.map(|progress| {
                progress::bar(
                    "update-host-progress",
                    progress,
                    crate::menu::accent(theme).into(),
                    rgb(theme.active).into(),
                )
            }))
    }

    fn review_button(&self, item: &BatchItem, retry: bool, cx: &Context<Self>) -> Stateful<Div> {
        let item = item.clone();
        let label = if retry {
            fl!("update-panel-retry")
        } else if item.offered {
            fl!("remote-update-confirm")
        } else {
            fl!("update-panel-check-install")
        };
        self.host_button("update-host-action", label, item.offered)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.update_window.confirming = Some(Batch {
                    scope: Scope::Everywhere,
                    items: vec![item.clone()],
                    skipped: Vec::new(),
                });
                cx.notify();
            }))
    }

    pub(super) fn render_host_updates(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let batch = self.plan_batch_remote_update(Scope::Everywhere, None, cx);
        let review = self.update_window.confirming.as_ref();
        let mut header = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(8.))
            .p(px(12.))
            .flex_none()
            .border_b_1()
            .border_color(rgb(theme.active))
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(self.config.ui.size * 1.25))
                    .child(if review.is_some() {
                        fl!("update-panel-review")
                    } else {
                        fl!("update-panel-host-title")
                    }),
            );
        let mut body = div()
            .id("host-updates-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let mut footer = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_end()
            .flex_wrap()
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(theme.active))
            .p(px(12.));
        if let Some(review) = review {
            let valid =
                !review.is_empty() && review.items.iter().all(|item| batch.items.contains(item));
            body = body.child(div().p(px(12.)).child(fl!("remote-update-all-note")));
            for (index, item) in review.items.iter().enumerate() {
                let mut detail = crate::remote_update::batch_item_detail(item);
                if item.machine.is_local() {
                    let tag = if review.items.len() == 1 {
                        fl!("remote-update-item-this-computer-only")
                    } else {
                        fl!("remote-update-item-this-computer")
                    };
                    detail = format!("{detail} · {tag}");
                }
                body = body.child(self.update_host_row(
                    index,
                    &item.label,
                    None,
                    Status::plain(detail),
                    None,
                ));
            }
            if !review.skipped.is_empty() {
                body = body.child(
                    div()
                        .p(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(fl!("remote-update-skipped-heading")),
                );
                for skip in &review.skipped {
                    body = body.child(div().px(px(12.)).child(format!(
                        "{} · {}",
                        safe_text(&skip.label, 80),
                        safe_text(&skip.reason, 300)
                    )));
                }
            }
            footer = footer.child(
                self.host_button("update-host-cancel", fl!("remote-update-cancel"), false)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.update_window.confirming = None;
                        window.focus(&this.update_window.focus, cx);
                        cx.notify();
                    })),
            );
            if valid {
                let button = self.host_button(
                    "update-host-confirm",
                    fl!("remote-update-all-confirm", count = review.items.len()),
                    true,
                );
                footer = footer.child(self.update_window.confirmation(button, theme).on_click(
                    cx.listener(|this, _, window, cx| {
                        let Some(review) = this.update_window.confirming.take() else {
                            return;
                        };
                        let live = this.plan_batch_remote_update(Scope::Everywhere, None, cx);
                        if review.items.iter().all(|item| live.items.contains(item)) {
                            this.start_batch_remote_update(review, cx);
                        } else {
                            this.update_window.confirming = Some(review);
                        }
                        window.focus(&this.update_window.focus, cx);
                        cx.notify();
                    }),
                ));
            } else {
                body = body.child(
                    div()
                        .p(px(12.))
                        .text_color(rgb(theme.ink(0xe06c75)))
                        .child(fl!("update-panel-changed")),
                );
            }
        } else {
            header = header.child(
                self.host_button(
                    "update-host-releases",
                    fl!("update-panel-release-notes"),
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.update_window.hosts = false;
                    this.refresh_changelog(cx);
                    cx.notify();
                })),
            );
            let (state, _) = self.local_update_state(cx);
            let local = if local_update_pending(cx) {
                Status::plain(fl!("update-panel-wait-local"))
            } else {
                match &state {
                    State::Downloading { received, total } => Status::download(*received, *total),
                    State::Error(_) => Status::warning(self.update_message_action(&state).0),
                    State::Checking | State::Cancelling => {
                        Status::plain(self.update_message_action(&state).0)
                    }
                    _ => Status {
                        text: self.update_message_action(&state).0,
                        progress: None,
                        warning: false,
                    },
                }
            };
            let action = batch
                .items
                .iter()
                .find(|item| item.machine.is_local())
                .map(|item| self.review_button(item, local.warning, cx));
            body = body.child(self.update_host_row(
                0,
                &fl!("automations-this-computer"),
                Some(APP_VERSION),
                local,
                action,
            ));
            let hosts = self.update_hosts(cx);
            for (index, &host) in hosts.iter().enumerate() {
                let status = Status::remote(host);
                let action = if host.missing_suite() {
                    let machine = host.machine.clone();
                    Some(
                        self.host_button("update-host-setup", fl!("host-setup-repair"), true)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.review_missing_suites(Some(&machine), cx);
                            })),
                    )
                } else if matches!(
                    host.pill(),
                    Some(crate::remote_update::Pill::Password { .. })
                ) {
                    let machine = host.machine.clone();
                    Some(
                        self.host_button(
                            "update-host-password",
                            fl!("remote-update-pill-password"),
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_host_password(machine.clone(), cx)
                        })),
                    )
                } else {
                    batch
                        .items
                        .iter()
                        .find(|item| item.machine == host.machine)
                        .map(|item| self.review_button(item, status.warning, cx))
                };
                body = body.child(self.update_host_row(
                    index + 1,
                    &host.label,
                    host.current_version(),
                    status,
                    action,
                ));
            }
            if hosts.iter().any(|host| host.refreshing()) {
                footer = footer.child(
                    div()
                        .text_color(rgb(theme.muted))
                        .child(fl!("update-panel-refreshing")),
                );
            } else if !hosts.is_empty() {
                footer = footer.child(
                    self.host_button("update-host-refresh", fl!("update-panel-refresh"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_remote_updates(cx))),
                );
            }
            if !batch.is_empty()
                && !hosts
                    .iter()
                    .any(|host| matches!(host.activity(), Activity::Reading))
            {
                footer = footer.child(
                    self.host_button("app-update-all", fl!("update-panel-update-all"), true)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.update_window.confirming = Some(batch.clone());
                            cx.notify();
                        })),
                );
            }
        }
        div()
            .debug_selector(|| "app-update-panel".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(header.child(self.app_update_close()))
            .child(body)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::{Progress, Status};

    #[test]
    fn only_known_unfinished_downloads_show_a_fraction() {
        assert_eq!(
            Status::download(25, 100).progress,
            Some(Progress::Fraction(0.25))
        );
        for (received, total) in [(100, 100), (10, 0), (u64::MAX, 10)] {
            assert_eq!(Status::download(received, total).progress, None);
        }
    }
}
