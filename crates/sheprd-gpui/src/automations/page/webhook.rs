//! The script page's webhooks: for each trigger GitHub starts, whether
//! GitHub sends to it, what can be done to its URL and secret, and what each
//! recent delivery did, which is why the script ran or did not.

use super::super::{
    Action, HostState, Look, Opened, format,
    webhooks::{Delivered, What, ago, kind},
};
use crate::{SheprdWindow, config::corners, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_automation::report::{ScriptStatus, WebhookDelivery, WebhookStatus};

impl SheprdWindow {
    /// A card and its deliveries for each webhook of `script`.
    pub(super) fn automation_script_webhooks(
        &self,
        host: &HostState,
        script: &ScriptStatus,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let hooks: Vec<&WebhookStatus> = host
            .status()
            .into_iter()
            .flat_map(|status| &status.webhooks)
            .filter(|hook| hook.script.as_ref() == Some(&script.path))
            .collect();
        let several = hooks.len() > 1;
        hooks
            .into_iter()
            .enumerate()
            .map(|(index, hook)| {
                let title = if several {
                    fl!(
                        "automations-webhook-title-named",
                        trigger = hook.trigger.as_str()
                    )
                } else {
                    fl!("automations-webhook-title")
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.automation_title(title))
                    .child(self.automation_webhook_card(index, host, script, hook, cx))
                    .child(self.automation_title(fl!("automations-webhook-deliveries")))
                    .child(self.automation_deliveries(index, host, script, hook, cx))
            })
            .collect()
    }

    fn automation_webhook_card(
        &self,
        index: usize,
        host: &HostState,
        script: &ScriptStatus,
        hook: &WebhookStatus,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        let now = format::now();
        let (state, look) = match &hook.repo {
            _ if hook.unused => (fl!("automations-webhook-no-trigger"), Look::Waiting),
            None => (fl!("automations-webhook-not-on-github"), Look::Paused),
            Some(_) if hook.out_of_date => (fl!("automations-webhook-old-url"), Look::Waiting),
            Some(_) if !self.host_receives(host) => {
                (fl!("automations-webhook-not-receiving"), Look::Waiting)
            }
            Some(_) => (fl!("automations-webhook-connected"), Look::Ok),
        };
        let last = hook.last_delivery.map_or_else(
            || fl!("automations-webhook-no-delivery"),
            |at| fl!("automations-webhook-last-delivery", ago = ago(at, now)),
        );
        let copy = |what: What, id: &str, cx: &mut Context<Self>| {
            let (machine, path, trigger) = (
                host.machine.clone(),
                script.path.clone(),
                hook.trigger.clone(),
            );
            self.automation_button(
                format!("automations-webhook-copy-{id}-{index}"),
                "icons/copy.svg",
                self.copy_webhook_label(&script.path, &hook.trigger, what),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.copy_webhook(&machine, &path, &trigger, what, cx);
            }))
        };
        let connect = (!hook.unused && (hook.repo.is_none() || hook.out_of_date))
            .then(|| self.webhook_add_button(index, host, &script.path, hook, cx));
        let question = self.webhook_add_question(index, host, &script.path, hook, cx);
        let remove = hook.repo.as_ref().map(|repo| {
            self.automation_sure_button(
                format!("automations-webhook-remove-{index}"),
                "icons/close.svg",
                fl!("automations-webhook-remove"),
                fl!(
                    "automations-webhook-remove-sure",
                    repo = repo.as_str(),
                    computer = host.label.as_str()
                ),
                host,
                Action::HookDrop {
                    script: script.path.clone(),
                    trigger: hook.trigger.clone(),
                },
                cx,
            )
        });
        div()
            .debug_selector(move || format!("automations-webhook-card-{index}"))
            .px_3()
            .py_2()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .rounded(px(corners::PANEL))
            .bg(rgb(theme.surface))
            .child(self.automation_icon(look, 13.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(200.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(
                                        hook.repo.clone().unwrap_or_else(|| hook.trigger.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .debug_selector(move || {
                                        format!("automations-webhook-state-{index}-{look:?}")
                                    })
                                    .flex_none()
                                    .text_size(small)
                                    .text_color(rgb(look.color(theme)))
                                    .child(state),
                            ),
                    )
                    .child(
                        div()
                            .text_size(small)
                            .text_color(rgb(theme.muted))
                            .child(last),
                    ),
            )
            .children(connect)
            // Nothing takes what comes to it: it can only go.
            .when(!hook.unused, |card| {
                card.child(copy(What::Url, "url", cx))
                    .child(copy(What::Secret, "secret", cx))
                    .child(self.automation_sure_button(
                        format!("automations-webhook-rotate-{index}"),
                        "icons/refresh.svg",
                        fl!("automations-webhook-rotate"),
                        fl!("automations-webhook-rotate-sure"),
                        host,
                        Action::HookRotate {
                            script: script.path.clone(),
                            trigger: hook.trigger.clone(),
                        },
                        cx,
                    ))
            })
            .children(remove)
            .children(question)
    }

    fn automation_deliveries(
        &self,
        index: usize,
        host: &HostState,
        script: &ScriptStatus,
        hook: &WebhookStatus,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        if hook.deliveries.is_empty() {
            return div()
                .text_size(small)
                .text_color(rgb(theme.muted))
                .child(fl!("automations-webhook-no-deliveries"));
        }
        let now = format::now();
        let mut list = div().flex().flex_col();
        for (at, delivery) in hook.deliveries.iter().enumerate() {
            let said = Delivered::of(delivery);
            let key = (
                script.path.clone(),
                hook.trigger.clone(),
                delivery.at,
                // Two may come in one second; the place from the oldest
                // stays the same as newer ones arrive.
                hook.deliveries[at..]
                    .iter()
                    .filter(|other| other.at == delivery.at)
                    .count(),
            );
            let open = self.automations.webhooks.open_delivery.as_ref() == Some(&key);
            let hover = theme.active;
            list = list.child(
                div()
                    .id(SharedString::from(format!(
                        "automations-delivery-{index}-{at}"
                    )))
                    .debug_selector(move || format!("automations-delivery-{index}-{at}"))
                    .py(px(4.))
                    .flex()
                    .items_center()
                    .gap_3()
                    .border_b_1()
                    .border_color(rgb(theme.active))
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(hover)))
                    .text_size(small)
                    .child(self.automation_icon(said.look, 13.))
                    .child(
                        div()
                            .w(px(96.))
                            .flex_none()
                            .truncate()
                            .text_color(rgb(theme.muted))
                            .child(ago(delivery.at, now)),
                    )
                    .child(
                        div()
                            .w(px(190.))
                            .flex_none()
                            .truncate()
                            .child(kind(delivery)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(said.look.detail_color(theme)))
                            .child(said.text),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let open = &mut this.automations.webhooks.open_delivery;
                        *open = if open.as_ref() == Some(&key) {
                            None
                        } else {
                            Some(key.clone())
                        };
                        cx.notify();
                    })),
            );
            if open {
                list = list.child(self.automation_delivery_details(host, script, delivery, cx));
            }
        }
        list
    }

    fn automation_delivery_details(
        &self,
        host: &HostState,
        script: &ScriptStatus,
        delivery: &WebhookDelivery,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let mut facts = vec![format::when(delivery.at, format::now())];
        if !delivery.about.branch.is_empty() {
            facts.push(fl!(
                "automations-delivery-branch",
                branch = delivery.about.branch.as_str()
            ));
        }
        if delivery.status > 0 {
            facts.push(fl!(
                "automations-delivery-answered",
                status = delivery.status.to_string()
            ));
        }
        if delivery.late {
            facts.push(fl!("automations-delivery-late"));
        }
        let run = delivery.run.map(|run| {
            let target = Opened::Run {
                machine: host.machine.clone(),
                path: script.path.clone(),
                run,
            };
            self.automation_button(
                "automations-delivery-run",
                "icons/play.svg",
                fl!("automations-delivery-open-run", run = run),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_automation(target.clone(), cx);
            }))
        });
        div()
            .debug_selector(|| "automations-delivery-details".into())
            .pl(px(25.))
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(rgb(theme.active))
            .text_size(self.automation_small())
            .text_color(rgb(theme.subtext()))
            .child(div().flex_1().min_w_0().child(facts.join(" · ")))
            .children(run)
    }
}
