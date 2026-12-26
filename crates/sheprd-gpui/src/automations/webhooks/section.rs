//! The Webhooks section: a card per repository saying whether its pull requests
//! follow GitHub, and which computers GitHub sends to.

use super::{
    super::{Action, HostState, Look, format},
    Link, Listing, Repository,
};
use crate::{
    SheprdWindow,
    config::corners,
    i18n::{Localize, fl},
};
use gpui::{prelude::*, *};
use sheprd_automation::report::{REPOSITORY_WEBHOOK, RepoWebhook, WebhookOwner};

/// How often a repository without a webhook is read from GitHub, in seconds
/// (`chat/rail_pulls.rs`).
const POLLED: i64 = 60;

/// What a webhook's row says after whose it is.
pub(super) struct Row {
    pub(super) name: String,
    pub(super) line: String,
    pub(super) look: Look,
    /// Whether Sheprd may delete it.
    pub(super) ours: bool,
}

/// `hook` as its row tells it, listed by the host named `label`.
pub(super) fn row(hook: &RepoWebhook, label: &str, now: i64) -> Row {
    let (name, line, look) = match hook.owner {
        WebhookOwner::ThisComputer => {
            let what = match hook.trigger.as_deref() {
                _ if hook.out_of_date => fl!("automations-webhook-old-url"),
                None => fl!("automations-webhook-no-trigger"),
                Some(REPOSITORY_WEBHOOK) => fl!("automations-webhook-refreshes"),
                Some(trigger) => fl!("automations-webhook-runs", trigger = trigger),
            };
            let good = !hook.out_of_date && hook.trigger.is_some();
            (
                label.to_owned(),
                what,
                if good { Look::Ok } else { Look::Waiting },
            )
        }
        WebhookOwner::Fleet => {
            let name = hook.computer.clone().unwrap_or_default();
            let since = hook
                .offline_since
                .and_then(|since| i64::try_from(since).ok());
            match (hook.connected, since) {
                (Some(true), _) => (name, fl!("automations-webhook-connected"), Look::Ok),
                (_, Some(since)) => (
                    name,
                    fl!(
                        "automations-webhook-offline-since",
                        when = format::when(since, now)
                    ),
                    Look::Waiting,
                ),
                _ => (name, fl!("automations-webhook-offline"), Look::Waiting),
            }
        }
        WebhookOwner::Unknown => (
            fl!("automations-webhook-unknown"),
            if hook.claimed_by.is_empty() {
                fl!("automations-webhook-unknown-note")
            } else {
                fl!(
                    "automations-webhook-claimed",
                    names = hook.claimed_by.join(", ")
                )
            },
            Look::Paused,
        ),
        WebhookOwner::Other => (
            hook.host.clone(),
            fl!("automations-webhook-not-sheprd"),
            Look::Paused,
        ),
    };
    let ours = hook.owner != WebhookOwner::Other;
    let (line, look) = if hook.active || !ours {
        (line, look)
    } else {
        (fl!("automations-webhook-turned-off"), Look::Waiting)
    };
    Row {
        name,
        line,
        look,
        ours,
    }
}

impl SheprdWindow {
    pub(crate) fn render_webhooks_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let font = &self.config.ui;
        div()
            .id("webhooks-section")
            .debug_selector(|| "webhooks-section".into())
            .flex()
            .flex_col()
            .flex_1()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(rgb(theme.background))
            .text_color(rgb(theme.foreground))
            .text_size(px(font.size))
            .child(
                div()
                    .flex_none()
                    .px_5()
                    .py_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .border_b_1()
                    .border_color(rgb(theme.active))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(font.size + 3.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(fl!("sidebar-activity-webhooks")),
                    )
                    .child(
                        self.automation_button(
                            "webhooks-refresh",
                            "icons/refresh.svg",
                            if self.automations.busy() || self.automations.webhooks.reading() {
                                fl!("automations-updating")
                            } else {
                                fl!("automations-refresh")
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.automations.refresh();
                            this.poll_automations(cx);
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .id("webhooks-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.automations.webhooks.scroll)
                    .child(self.webhook_repositories(cx)),
            )
            .into_any_element()
    }

    fn webhook_repositories(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        let mut body = div()
            .debug_selector(|| "automations-webhooks".into())
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("automations-webhook-section-intro")),
            );
        if !self.receives_webhooks() {
            body = body.child(
                div()
                    .debug_selector(|| "automations-webhooks-off".into())
                    .px_3()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(corners::PANEL))
                    .bg(rgb(theme.surface))
                    .text_size(small)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(fl!("automations-webhook-section-off")),
                    )
                    .child(
                        self.automation_button(
                            "automations-webhooks-settings",
                            "icons/settings.svg",
                            fl!("automations-webhook-section-open-settings"),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_webhook_settings(window, cx);
                        })),
                    ),
            );
        }
        let repositories = self
            .automations
            .webhooks
            .repositories(&self.automations.hosts, self.receives_webhooks());
        if repositories.is_empty() {
            let reading = self.automations.webhooks.reading()
                || self
                    .automations
                    .hosts
                    .iter()
                    .any(|host| host.status().is_none() && host.reading());
            body = body.child(
                div()
                    .debug_selector(|| "automations-webhooks-empty".into())
                    .text_color(rgb(theme.muted))
                    .child(if reading {
                        fl!("automations-reading")
                    } else {
                        fl!("automations-webhook-section-none")
                    }),
            );
        }
        for (index, repository) in repositories.iter().enumerate() {
            body = body.child(self.automation_repository_card(index, repository, cx));
        }
        for host in &self.automations.hosts {
            if let Some(error) = self.automations.webhooks.host_error(&host.machine) {
                body = body.child(
                    div()
                        .text_size(small)
                        .text_color(rgb(theme.ink(theme.palette[3])))
                        .child(super::super::actions::failure(&host.label, error)),
                );
            }
        }
        body
    }

    fn automation_repository_card(
        &self,
        index: usize,
        repository: &Repository,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        let now = format::now();
        let (state, color) = match repository.link {
            Link::Live(at) => (
                fl!("automations-webhook-live", ago = ago(at, now)),
                theme.ink(theme.palette[2]),
            ),
            Link::Waiting => (
                fl!("automations-webhook-waiting"),
                theme.ink(theme.palette[2]),
            ),
            Link::Stopped => (
                fl!("automations-webhook-stopped", seconds = POLLED),
                theme.ink(theme.palette[3]),
            ),
            Link::Polled => (
                fl!("automations-webhook-polled", seconds = POLLED),
                theme.muted,
            ),
        };
        let host = self.automations.host(&repository.machine);
        let connect = host
            .filter(|_| repository.link == Link::Polled)
            .map(|host| {
                self.automation_action_button(
                    format!("automations-webhook-connect-{index}"),
                    "icons/plus.svg",
                    fl!("automations-webhook-connect"),
                    host,
                    Action::HookConnect {
                        repo: repository.slug.clone(),
                    },
                    cx,
                )
            });
        let mut card = div()
            .debug_selector(move || format!("automations-repository-{index}"))
            .flex()
            .flex_col()
            .rounded(px(corners::PANEL))
            .bg(rgb(theme.surface))
            .py_1()
            .child(
                div()
                    .px_3()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(repository.slug.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(small)
                            .text_color(rgb(color))
                            .child(state),
                    )
                    .children(connect),
            );
        let note = |text: String, color: u32| {
            div()
                .px_3()
                .py(px(6.))
                .border_t_1()
                .border_color(rgb(theme.active))
                .text_size(small)
                .text_color(rgb(color))
                .child(text)
        };
        let Some(Listing { machine, found, .. }) =
            self.automations.webhooks.lists.get(&repository.slug)
        else {
            return card;
        };
        let list = match found {
            None => return card.child(note(fl!("automations-webhook-asking"), theme.muted)),
            Some(Err(error)) => {
                return card.child(note(error.localize(), theme.ink(theme.palette[3])));
            }
            Some(Ok(list)) => list,
        };
        let Some(host) = self.automations.host(machine) else {
            return card;
        };
        for (at, hook) in list.hooks.iter().enumerate() {
            card = card.child(self.automation_webhook_row(
                (index, at),
                host,
                &repository.slug,
                hook,
                now,
                cx,
            ));
        }
        let unknown = list
            .hooks
            .iter()
            .any(|hook| hook.owner == WebhookOwner::Unknown);
        if unknown && !list.fleet_known {
            card = card.child(note(fl!("automations-webhook-fleet-unknown"), theme.muted));
        } else if unknown && !list.not_heard_from.is_empty() {
            card = card.child(note(
                fl!(
                    "automations-webhook-maybe",
                    names = list.not_heard_from.join(", ")
                ),
                theme.muted,
            ));
        }
        card
    }

    fn automation_webhook_row(
        &self,
        (index, at): (usize, usize),
        host: &HostState,
        slug: &str,
        hook: &RepoWebhook,
        now: i64,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        let row = row(hook, &host.label, now);
        let sure = fl!(
            "automations-webhook-remove-sure",
            repo = slug,
            computer = row.name.as_str()
        );
        let here = hook.owner == WebhookOwner::ThisComputer && host.machine.is_local();
        div()
            .debug_selector(move || format!("automations-webhook-{index}-{at}"))
            .px_3()
            .py(px(6.))
            .flex()
            .items_center()
            .gap_3()
            .border_t_1()
            .border_color(rgb(theme.active))
            .child(self.automation_icon(row.look, 13.))
            .child(div().w(px(200.)).flex_none().truncate().child(row.name))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(small)
                    .text_color(rgb(row.look.detail_color(theme)))
                    .child(row.line),
            )
            .when(here, |row| {
                row.child(self.automation_chip(fl!("automations-this-computer"), theme.subtext()))
            })
            .when(row.ours, |el| {
                el.child(self.automation_sure_button(
                    format!("automations-webhook-remove-{index}-{at}"),
                    "icons/close.svg",
                    fl!("automations-webhook-remove"),
                    sure,
                    host,
                    Action::HookRemove {
                        repo: slug.to_owned(),
                        id: hook.id,
                    },
                    cx,
                ))
            })
    }
}

/// How long before `now` something happened: "2 min ago".
pub(crate) fn ago(at: i64, now: i64) -> String {
    crate::ago::text(u64::try_from(now - at).unwrap_or(0))
}
