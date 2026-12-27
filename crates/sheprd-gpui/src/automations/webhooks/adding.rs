//! Connecting a trigger to GitHub: the first click asks the host which
//! repository and events its script names, the card shows them, and only the
//! second click changes the repository.

use super::super::{Action, HostState, Machine, fetch};
use crate::{SheprdWindow, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_automation::report::{WebhookAdding, WebhookStatus};

/// What the last click on a trigger's Connect asked about.
pub(in crate::automations) struct Adding {
    machine: Machine,
    script: String,
    trigger: String,
    /// `None` while the host is asked.
    would: Option<WebhookAdding>,
    _task: Task<()>,
}

impl Adding {
    #[cfg(test)]
    pub(super) fn answered(script: &str, trigger: &str, would: WebhookAdding) -> Self {
        Self {
            machine: Machine::Local,
            script: script.to_owned(),
            trigger: trigger.to_owned(),
            would: Some(would),
            _task: Task::ready(()),
        }
    }

    fn is_for(&self, machine: &Machine, script: &str, trigger: &str) -> bool {
        self.machine == *machine && self.script == script && self.trigger == trigger
    }

    /// The events GitHub would send, in words.
    fn events(would: &WebhookAdding) -> String {
        if would.events.is_empty() {
            fl!("automations-webhook-add-every-event")
        } else {
            would.events.join(", ")
        }
    }
}

impl SheprdWindow {
    /// Asks `machine` what connecting `trigger` would do; changes nothing.
    fn ask_webhook_adding(
        &mut self,
        machine: &Machine,
        script: &str,
        trigger: &str,
        cx: &mut Context<Self>,
    ) {
        let cancelled = self.automations.cancelled();
        let Some(host) = self.automations.host(machine) else {
            return;
        };
        let (asked, label) = (host.host.clone(), host.label.clone());
        let (path, name) = (script.to_owned(), trigger.to_owned());
        let work = cx
            .background_executor()
            .spawn(async move { fetch::webhook_adding(&asked, &path, &name, &cancelled) });
        let task = cx.spawn(async move |this, cx| {
            let found = work.await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Ok(would) => {
                        if let Some(adding) = &mut this.automations.webhooks.adding {
                            adding.would = Some(would);
                        }
                    }
                    Err(error) => {
                        this.automations.webhooks.adding = None;
                        this.automation_failed(&label, &error, cx);
                    }
                }
                cx.notify();
            });
        });
        self.automations.webhooks.adding = Some(Adding {
            machine: machine.clone(),
            script: script.to_owned(),
            trigger: trigger.to_owned(),
            would: None,
            _task: task,
        });
        cx.notify();
    }

    /// Connect, or Update GitHub, on the card of `hook`.
    pub(in crate::automations) fn webhook_add_button(
        &self,
        index: usize,
        host: &HostState,
        script: &str,
        hook: &WebhookStatus,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let adding = self
            .automations
            .webhooks
            .adding
            .as_ref()
            .filter(|adding| adding.is_for(&host.machine, script, &hook.trigger));
        let id = format!("automations-webhook-add-{index}");
        let icon = "icons/plus.svg";
        let label = match adding {
            Some(adding) if adding.would.is_none() => fl!("automations-webhook-add-asking"),
            _ if hook.out_of_date => fl!("automations-webhook-update"),
            _ => fl!("automations-webhook-connect"),
        };
        let (machine, path, trigger) = (
            host.machine.clone(),
            script.to_owned(),
            hook.trigger.clone(),
        );
        self.automation_button(id, icon, label)
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() == 1 {
                    this.ask_webhook_adding(&machine, &path, &trigger, cx);
                }
            }))
            .into_any_element()
    }

    /// The question below the card of `hook` once the host said what
    /// connecting it would do.
    pub(in crate::automations) fn webhook_add_question(
        &self,
        index: usize,
        host: &HostState,
        script: &str,
        hook: &WebhookStatus,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let adding = self
            .automations
            .webhooks
            .adding
            .as_ref()
            .filter(|adding| adding.is_for(&host.machine, script, &hook.trigger))?;
        let would = adding.would.as_ref()?;
        let action = Action::HookAdd {
            script: script.to_owned(),
            trigger: hook.trigger.clone(),
            repo: would.repo.clone(),
        };
        let doing = host.doing(&action);
        let label = if doing {
            action.doing()
        } else {
            fl!("automations-webhook-add-confirm")
        };
        let machine = host.machine.clone();
        Some(
            div()
                .debug_selector(move || format!("automations-webhook-add-question-{index}"))
                .w_full()
                .pt_2()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .border_t_1()
                .border_color(rgb(self.theme.active))
                .text_size(self.automation_small())
                .child(div().flex_1().min_w(px(200.)).child(fl!(
                    "automations-webhook-add-sure",
                    repo = would.repo.as_str(),
                    events = Adding::events(would)
                )))
                .child(
                    self.automation_button(
                        format!("automations-webhook-add-confirm-{index}"),
                        "icons/plus.svg",
                        label,
                    )
                    .when(host.busy.is_some() && !doing, |button| button.opacity(0.5))
                    .on_click(cx.listener(
                        move |this, event: &ClickEvent, _, cx| {
                            if event.click_count() == 1 {
                                this.automation_action(&machine, action.clone(), cx);
                            }
                        },
                    )),
                )
                .when(!doing, |row| {
                    row.child(
                        self.automation_button(
                            format!("automations-webhook-add-cancel-{index}"),
                            "icons/close.svg",
                            fl!("automations-webhook-add-cancel"),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.automations.webhooks.adding = None;
                            cx.notify();
                        })),
                    )
                }),
        )
    }
}
