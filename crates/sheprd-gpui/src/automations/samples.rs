//! The Samples view in the Automations section: ready-to-use Luau scripts
//! showing what Sheprd automations can do, with inline script previews and
//! one-click installation into a repository (where the user reviews and
//! approves them before anything runs).

mod targets;

use super::{Action, HostState, Machine};
use crate::{
    SheprdWindow,
    config::corners,
    dropdown::{self, Dropdown},
    i18n::fl,
};
use gpui::{prelude::*, *};
use sheprd_automation::{
    report::{ScriptState, ScriptStatus},
    samples::{self, Sample},
};
use targets::{RepoTarget, Targets};

/// The target picker's id and debug selector.
const PICKER: &str = "automations-sample-repo";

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
        let (targets, focused) = self.sample_repo_targets();
        let selected_index = self
            .automations
            .sample_repo
            .as_ref()
            .and_then(|(machine, repo)| {
                targets
                    .iter()
                    .position(|target| target.machine == *machine && target.repo == *repo)
            })
            .or(focused)
            .or((!targets.is_empty()).then_some(0));
        let selected = selected_index.and_then(|index| targets.get(index));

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
            )
            .child(self.sample_target_picker(&targets, selected_index, cx));

        for (index, sample) in samples::ALL.iter().enumerate() {
            body = body.child(self.sample_card(index, sample, selected, cx));
        }
        body
    }

    /// One dropdown of the repositories, rather than a chip for each.
    fn sample_target_picker(
        &self,
        targets: &[RepoTarget],
        selected: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        let Some(selected) = selected.filter(|index| *index < targets.len()) else {
            return div()
                .debug_selector(|| "automations-samples-no-repo".into())
                .px_3()
                .py_2()
                .rounded(px(corners::PANEL))
                .bg(rgb(theme.surface))
                .text_size(small)
                .text_color(rgb(theme.muted))
                .child(fl!("automations-samples-no-repo"));
        };
        let choices = targets::choices(targets);
        let current = choices[selected].clone();
        let picks: Vec<(Machine, String)> = targets
            .iter()
            .map(|target| (target.machine.clone(), target.repo.clone()))
            .collect();
        let view = cx.entity().downgrade();
        let (opener, picker, closer) = (view.clone(), view.clone(), view);
        let face = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(current.label),
            )
            .children(
                current
                    .detail
                    .map(|detail| div().truncate().text_color(rgb(theme.muted)).child(detail)),
            );
        let button = dropdown::dropdown(
            theme,
            PICKER,
            face,
            true,
            self.automations.sample_picker.as_ref(),
            move |window, cx| {
                let _ = opener.update(cx, |this, cx| {
                    let list = Dropdown::open(PICKER, choices.clone(), selected, window, cx);
                    this.automations.sample_picker = Some(list);
                    cx.notify();
                });
            },
            move |index, _, cx| {
                let _ = picker.update(cx, |this, cx| {
                    if let Some(pick) = picks.get(index) {
                        this.automations.sample_repo = Some(pick.clone());
                    }
                    this.automations.sample_picker = None;
                    cx.notify();
                });
            },
            move |_, cx| {
                let _ = closer.update(cx, |this, cx| {
                    this.automations.sample_picker = None;
                    cx.notify();
                });
            },
        )
        .text_size(small)
        .max_w(px(420.));
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(self.automation_title(fl!("automations-samples-repo")))
            .child(button)
    }

    fn sample_card(
        &self,
        index: usize,
        sample: &'static Sample,
        selected: Option<&RepoTarget>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.automation_small();
        let copy = localized(sample);
        let expanded = self.automations.sample_expanded == Some(sample.id);
        let installed =
            selected.and_then(|target| self.installed_sample_script(target, sample.filename));
        let host = selected.and_then(|target| self.automations.host(&target.machine));
        let action = selected.map(|target| Action::InstallSample {
            id: sample.id.to_owned(),
            repo: target.repo.clone(),
        });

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
                && let Some(target) = selected
            {
                let machine = target.machine.clone();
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
        } else if let (Some(host), Some(action)) = (host, action) {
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

    /// The repositories samples can go to, by name, and the one the focused
    /// workspace works in.
    fn sample_repo_targets(&self) -> (Vec<RepoTarget>, Option<usize>) {
        let mut targets = Targets::default();
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            let Some(machine) = Machine::of(&endpoint.connection.target) else {
                continue;
            };
            let Some(host) = self
                .automations
                .host(&machine)
                .filter(|host| host.status().is_some())
            else {
                continue;
            };
            let Some(snapshot) = self.endpoint_snapshot(index) else {
                continue;
            };
            let focused_id = snapshot.focused_workspace_id.as_deref();
            for workspace in &snapshot.workspaces {
                let Some((path, root)) = targets::workspace_checkout(workspace) else {
                    continue;
                };
                let focused = index == self.selected_endpoint
                    && focused_id.map_or(workspace.focused, |id| id == workspace.workspace_id);
                targets.checkout(&machine, &host.label, path, root, focused);
            }
        }
        for host in &self.automations.hosts {
            let Some(status) = host.status() else {
                continue;
            };
            for repo in &status.repos {
                targets.repo(&host.machine, &host.label, repo);
            }
            for script in &status.scripts {
                if let Some(repo) = &script.repo {
                    targets.repo(&host.machine, &host.label, repo);
                }
            }
        }
        targets.finish()
    }

    fn installed_sample_script<'a>(
        &'a self,
        target: &RepoTarget,
        filename: &str,
    ) -> Option<&'a ScriptStatus> {
        let status = self
            .automations
            .host(&target.machine)
            .and_then(HostState::status)?;
        status.scripts.iter().find(|script| {
            script
                .repo
                .as_deref()
                .is_some_and(|repo| target.holds(repo))
                && std::path::Path::new(&script.path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    == Some(filename)
        })
    }
}
