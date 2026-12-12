//! The Samples view in the Automations section: ready-to-use Luau scripts
//! showing what Sheprd automations can do, with inline script previews and
//! one-click installation as a personal script, which runs on every
//! repository chosen in the header once the user reviews and approves it.

use super::{Action, HostState};
use crate::{SheprdWindow, config::corners, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_automation::{
    report::{ScriptState, ScriptStatus},
    samples::{self, Sample},
};

struct LocalizedSample {
    name: String,
    category: String,
    schedule: String,
    description: String,
}

fn localized(sample: &Sample) -> LocalizedSample {
    match sample.id {
        "pr-gate" => LocalizedSample {
            name: fl!("automations-sample-pr-gate-name"),
            category: fl!("automations-sample-pr-gate-category"),
            schedule: fl!("automations-sample-pr-gate-schedule"),
            description: fl!("automations-sample-pr-gate-description"),
        },
        "review-spaces" => LocalizedSample {
            name: fl!("automations-sample-review-spaces-name"),
            category: fl!("automations-sample-review-spaces-category"),
            schedule: fl!("automations-sample-review-spaces-schedule"),
            description: fl!("automations-sample-review-spaces-description"),
        },
        "pr-greptile-five" => LocalizedSample {
            name: fl!("automations-sample-pr-greptile-five-name"),
            category: fl!("automations-sample-pr-greptile-five-category"),
            schedule: fl!("automations-sample-pr-greptile-five-schedule"),
            description: fl!("automations-sample-pr-greptile-five-description"),
        },
        "pr-fix-ci" => LocalizedSample {
            name: fl!("automations-sample-pr-fix-ci-name"),
            category: fl!("automations-sample-pr-fix-ci-category"),
            schedule: fl!("automations-sample-pr-fix-ci-schedule"),
            description: fl!("automations-sample-pr-fix-ci-description"),
        },
        "triage-issues" => LocalizedSample {
            name: fl!("automations-sample-triage-issues-name"),
            category: fl!("automations-sample-triage-issues-category"),
            schedule: fl!("automations-sample-triage-issues-schedule"),
            description: fl!("automations-sample-triage-issues-description"),
        },
        "spare-quota-issues" => LocalizedSample {
            name: fl!("automations-sample-spare-quota-issues-name"),
            category: fl!("automations-sample-spare-quota-issues-category"),
            schedule: fl!("automations-sample-spare-quota-issues-schedule"),
            description: fl!("automations-sample-spare-quota-issues-description"),
        },
        "nightly-ci" => LocalizedSample {
            name: fl!("automations-sample-nightly-ci-name"),
            category: fl!("automations-sample-nightly-ci-category"),
            schedule: fl!("automations-sample-nightly-ci-schedule"),
            description: fl!("automations-sample-nightly-ci-description"),
        },
        "security-check" => LocalizedSample {
            name: fl!("automations-sample-security-check-name"),
            category: fl!("automations-sample-security-check-category"),
            schedule: fl!("automations-sample-security-check-schedule"),
            description: fl!("automations-sample-security-check-description"),
        },
        "local-review" => LocalizedSample {
            name: fl!("automations-sample-local-review-name"),
            category: fl!("automations-sample-local-review-category"),
            schedule: fl!("automations-sample-local-review-schedule"),
            description: fl!("automations-sample-local-review-description"),
        },
        _ => LocalizedSample {
            name: sample.name.to_owned(),
            category: sample.category.to_owned(),
            schedule: sample.schedule.to_owned(),
            description: sample.description.to_owned(),
        },
    }
}

impl SheprdWindow {
    pub(super) fn automations_samples(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        let host = self.sample_host();
        let mut body = div()
            .debug_selector(|| "automations-samples".into())
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("automations-samples-intro")),
            );
        if self.automation_repo_count() == 0 {
            body = body.child(
                div()
                    .debug_selector(|| "automations-samples-no-repo".into())
                    .px_3()
                    .py_2()
                    .rounded(px(corners::PANEL))
                    .bg(rgb(theme.surface))
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(fl!("automations-samples-no-repo")),
            );
        }
        for (index, sample) in samples::ALL.iter().enumerate() {
            body = body.child(self.sample_card(index, sample, host, cx));
        }
        body
    }

    /// The host samples are added to: the first one whose
    /// `herdr-automate` answered, which is this computer when it can.
    fn sample_host(&self) -> Option<&HostState> {
        let ready = || {
            self.automations
                .hosts
                .iter()
                .filter(|host| host.status().is_some())
        };
        ready()
            .find(|host| host.machine.is_local())
            .or_else(|| ready().next())
    }

    fn sample_card(
        &self,
        index: usize,
        sample: &'static Sample,
        host: Option<&HostState>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        let copy = localized(sample);
        let expanded = self.automations.sample_expanded == Some(sample.id);
        let installed = host.and_then(|host| installed_sample_script(host, sample.filename));
        let action = Action::InstallSample {
            id: sample.id.to_owned(),
            repo: None,
        };

        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(copy.name))
            .child(self.automation_chip(copy.category, theme.subtext()))
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(copy.schedule),
            )
            .child(div().flex_1())
            .child(
                self.automation_button(
                    format!("automations-sample-toggle-{index}"),
                    "icons/terminal.svg",
                    if expanded {
                        fl!("automations-sample-hide-script")
                    } else {
                        fl!("automations-sample-show-script")
                    },
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.automations.sample_expanded == Some(sample.id) {
                        this.automations.sample_expanded = None;
                    } else {
                        this.automations.sample_expanded = Some(sample.id);
                    }
                    cx.notify();
                })),
            );

        if let Some(script) = installed {
            if script.state == ScriptState::AwaitingApproval
                && let Some(host) = host
            {
                let machine = host.machine.clone();
                let path = script.path.clone();
                header = header.child(
                    self.automation_button(
                        format!("automations-sample-review-{index}"),
                        "icons/check.svg",
                        fl!("automations-review-approve"),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.review_automation(&machine, &path, window, cx);
                    })),
                );
            } else {
                header = header.child(
                    self.automation_chip(
                        fl!("automations-sample-added"),
                        theme.ink(theme.palette[2]),
                    )
                    .debug_selector(move || format!("automations-sample-added-{index}")),
                );
            }
        } else if let Some(host) = host {
            header = header.child(self.automation_action_button(
                format!("automations-sample-add-{index}"),
                "icons/plus.svg",
                fl!("automations-sample-add"),
                host,
                action,
                cx,
            ));
        }

        let sample_id = sample.id;
        let mut card = div()
            .debug_selector(move || sample_id.to_owned())
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(corners::PANEL))
            .bg(rgb(theme.surface))
            .child(header)
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(copy.description),
            );

        if expanded {
            card = card.child(
                div()
                    .border_t_1()
                    .border_color(rgb(theme.active))
                    .pt_2()
                    .child(self.automation_plan(sample.source, "automations-sample-source")),
            );
        }
        card
    }
}

/// The sample's script on `host`: a personal script of that file name, or a
/// copy added to a repository before samples became personal.
fn installed_sample_script<'a>(host: &'a HostState, filename: &str) -> Option<&'a ScriptStatus> {
    let scripts = &host.status()?.scripts;
    let named = |script: &&ScriptStatus| {
        std::path::Path::new(&script.path)
            .file_name()
            .and_then(|name| name.to_str())
            == Some(filename)
    };
    scripts
        .iter()
        .filter(named)
        .find(|script| script.repo.is_none())
        .or_else(|| scripts.iter().find(named))
}
