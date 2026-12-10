//! Destructive-action confirmations over the orchestrator view (stop, remove,
//! restart, adopt, merge, land, delete bead).

use super::{OrchestratorView, card};
use crate::{
    config::corners,
    i18n::fl,
    orchestrator::{Action, SourceKey},
    pull_request::MergeMethod,
};
use gpui::{prelude::*, *};

/// A destructive action waiting for the user to confirm it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Confirm {
    Adopt {
        run: String,
        receipt: Box<crate::orchestrator::actions::legacy::Receipt>,
    },
    Restart {
        run: String,
    },
    Stop {
        run: String,
        agent: String,
    },
    Remove {
        run: String,
        branch: String,
    },
    DeleteBead {
        source: SourceKey,
        id: String,
    },
    /// Merging the pull request and head commit shown when it was asked.
    Merge {
        method: MergeMethod,
        target: crate::pr_actions::Target,
    },
    /// Merging a stack, or adding to or taking out of the merge queue;
    /// `lands` names the pull requests a merge or queueing lands, bottom
    /// first.
    Land {
        change: super::super::stack::Change,
        target: crate::pr_actions::Target,
        lands: Vec<u64>,
    },
}

/// A merge method's confirming button, as GitHub words it.
pub(in crate::orchestrator::view) fn merge_action(method: MergeMethod) -> String {
    match method {
        MergeMethod::Merge => fl!("orchestrator-merge-commit"),
        MergeMethod::Squash => fl!("orchestrator-merge-squash"),
        MergeMethod::Rebase => fl!("orchestrator-merge-rebase"),
    }
}

impl Confirm {
    /// Its title, what it does, its button, and the button's ID.
    fn text(&self) -> (String, String, String, &'static str) {
        match self {
            Self::Adopt { receipt, .. } => (
                fl!("orchestrator-adopt"),
                fl!(
                    "orchestrator-confirm-adopt-body",
                    host = format!("{:?}", receipt.target),
                    terminal = receipt.process.address.as_str(),
                    cwd = format!("{:?}", receipt.process.cwd),
                    process = format!(
                        "{:?} (PID {}, terminal PID {}): {:?}",
                        receipt.process.foreground.name,
                        receipt.process.foreground.pid,
                        receipt.process.pid,
                        receipt.process.foreground.argv
                    )
                ),
                fl!("orchestrator-adopt"),
                "adopt",
            ),
            Self::Restart { .. } => (
                fl!("orchestrator-restart"),
                fl!("orchestrator-confirm-restart-body"),
                fl!("orchestrator-restart"),
                "restart",
            ),
            Self::Stop { agent, .. } => (
                fl!("orchestrator-confirm-stop-title", agent = agent.as_str()),
                fl!("orchestrator-confirm-stop-body"),
                fl!("orchestrator-stop"),
                "stop",
            ),
            Self::Remove { branch, .. } if branch.is_empty() => (
                fl!("orchestrator-confirm-remove-run-title"),
                fl!("orchestrator-confirm-remove-run-body"),
                fl!("orchestrator-remove"),
                "remove",
            ),
            Self::Remove { branch, .. } => (
                fl!("orchestrator-confirm-remove-worktree-title"),
                fl!(
                    "orchestrator-confirm-remove-worktree-body",
                    branch = branch.as_str()
                ),
                fl!("orchestrator-remove"),
                "remove",
            ),
            Self::Merge { method, target } => (
                fl!(
                    "orchestrator-confirm-merge-title",
                    action = merge_action(*method),
                    number = target.number
                ),
                fl!(
                    "orchestrator-confirm-merge-body",
                    number = target.number,
                    head = target.head().get(..12).unwrap_or(target.head())
                ),
                fl!("orchestrator-merge"),
                "merge",
            ),
            Self::Land {
                change,
                target,
                lands,
            } => super::super::stack::confirm_text(*change, target, lands),
            Self::DeleteBead { id, .. } => (
                fl!("orchestrator-confirm-delete-bead-title", id = id.as_str()),
                fl!("orchestrator-confirm-delete-bead-body"),
                fl!("orchestrator-delete"),
                "delete",
            ),
        }
    }

    /// The worker action it confirms; a merge goes through `pr_actions`.
    fn action(self) -> Option<Action> {
        match self {
            Self::Adopt { run, receipt } => Some(Action::Adopt { run, receipt }),
            Self::Restart { run } => Some(Action::Restart { run }),
            Self::Stop { run, .. } => Some(Action::Stop { run }),
            Self::Remove { run, .. } => Some(Action::Remove { run }),
            Self::DeleteBead { source, id } => Some(Action::DeleteBead { source, id }),
            Self::Merge { .. } | Self::Land { .. } => None,
        }
    }
}

impl OrchestratorView {
    pub(super) fn render_confirm(&self, confirm: &Confirm, cx: &mut Context<Self>) -> AnyElement {
        let look = &self.look;
        let (title, body, verb, key) = confirm.text();
        let confirm = confirm.clone();
        card(look)
            .w(px(420.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(
                div()
                    .text_size(look.small())
                    .text_color(rgb(look.theme.subtext()))
                    .child(body),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1())
                    .child(
                        look.button(
                            "orchestrator-confirm-cancel",
                            fl!("orchestrator-cancel"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_overlays(window, cx);
                        })),
                    )
                    .child(danger(look, key, verb).on_click(cx.listener(
                        move |this, _, window, cx| {
                            match confirm.clone() {
                                Confirm::Merge { method, target } => this.run_pr_action(
                                    crate::pr_actions::Action::Merge(method),
                                    &target,
                                    cx,
                                ),
                                Confirm::Land { change, target, .. } => {
                                    this.run_pr_action(change.into(), &target, cx)
                                }
                                confirm => {
                                    if let Confirm::Remove { run, .. } = &confirm {
                                        this.follow_core_removal(run);
                                    }
                                    if let Some(action) = confirm.action() {
                                        this.act(action);
                                    }
                                }
                            }
                            this.close_overlays(window, cx);
                        },
                    ))),
            )
            .into_any_element()
    }
}

fn danger(look: &super::super::Look, key: &'static str, label: String) -> Stateful<Div> {
    let fill = look.hue(super::super::look::RED);
    div()
        .id(SharedString::from(format!("orchestrator-confirm-{key}")))
        .px_3()
        .py(px(4.))
        .rounded(px(corners::CONTROL))
        .bg(rgb(fill))
        .cursor_pointer()
        .text_color(rgb(look.theme.text_on(fill)))
        .text_size(look.small())
        .child(label)
}
