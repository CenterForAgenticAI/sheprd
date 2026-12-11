//! Starting an agent on an item, and the run actions that change things:
//! the dispatch dialog, the confirmations for stopping an agent, removing a
//! worktree, or deleting a bead, and the banner with each action's outcome.

use super::{OrchestratorView, inbox::spinner, look::agent_icon};
use crate::{
    config::{corners, mix},
    i18n::{Localize, fl},
    orchestrator::{
        Action, DispatchRequest, Item, Notice, Provider,
        actions::valid_model,
        prompt::{self, MAX_EXTRA},
    },
    search_input::SearchInput,
    teleport::AgentKind,
};
use gpui::{prelude::*, *};
use sheprd_orchestrator::actions::Done;

mod chat;
mod confirm;
mod mode;
mod model;
mod shortcuts;
#[cfg(test)]
mod tests;

pub(crate) use chat::Chats;
pub(crate) use confirm::Confirm;
pub(super) use confirm::merge_action;

/// The dispatch dialog's choices.
pub(crate) struct Dialog {
    item: String,
    /// The prompt profile, by index into the snapshot's; `None` is built-in.
    profile: Option<usize>,
    kind: Option<AgentKind>,
    branch: Entity<SearchInput>,
    extra: Entity<SearchInput>,
    shortcuts: shortcuts::ShortcutsState,
    /// The model the agent is started with; when empty, the one last
    /// picked for it in a chat, else its own default.
    model: Entity<SearchInput>,
    /// The models last picked in chats on this computer, read as the
    /// dialog opens; `None` until read.
    picks: Option<model::Picks>,
    /// What each chat agent offered here and was last given, read with
    /// the picks.
    offers: mode::Offers,
    /// The mode chosen here for a chat with that agent, over the one last
    /// chosen in its chats.
    mode: Option<(sheprd_chat_protocol::Agent, String)>,
    /// Dispatch was pressed before the picks were read: it goes once they are.
    submit_on_picks: bool,
    /// Another host to start on, by endpoint; the tab's own when `None`.
    pub(super) host: Option<String>,
    problem: Option<Problem>,
    /// A read-only review of a pull request rather than work on an issue.
    review: bool,
    /// The agent starts in a chat, where one is offered, not its terminal.
    chat: bool,
}

/// Why the dialog will not dispatch yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Problem {
    /// No agent installed on the chosen host is picked.
    Agent,
    /// Git would refuse the branch name.
    Branch,
    /// The extra instructions are over [`MAX_EXTRA`].
    Extra,
    /// The model name could become another option.
    Model,
}

impl Problem {
    fn text(self) -> String {
        match self {
            Self::Agent => fl!("orchestrator-problem-agent"),
            Self::Branch => fl!("orchestrator-problem-branch"),
            Self::Extra => fl!("orchestrator-problem-extra"),
            Self::Model => fl!("orchestrator-problem-model"),
        }
    }
}

/// What a finished action did, as the banner says it.
pub(super) fn done(done: Done) -> String {
    match done {
        Done::Adopted => fl!("orchestrator-done-adopted"),
        Done::BeadDeleted => fl!("orchestrator-done-bead-deleted"),
        Done::DoltStarted => fl!("orchestrator-done-dolt-started"),
        Done::Removed => fl!("orchestrator-done-removed"),
        Done::Sent => fl!("orchestrator-done-sent"),
        Done::Started => fl!("orchestrator-done-started"),
        Done::Recovered => fl!("orchestrator-done-recovered"),
        Done::Stopped => fl!("orchestrator-done-stopped"),
    }
}

impl OrchestratorView {
    pub(crate) fn confirm_restart(&mut self, run: &str, cx: &mut Context<Self>) -> bool {
        let snapshot = self.snapshot();
        if !snapshot
            .runs
            .iter()
            .any(|found| found.id == run && found.owner == crate::orchestrator::Owner::Sheprd)
            || !snapshot.sessions.iter().any(|session| {
                session.run_id == run
                    && matches!(session.pane, crate::orchestrator::Pane::Herdr2 { .. })
            })
        {
            return false;
        }
        self.ask(
            Confirm::Restart {
                run: run.to_owned(),
            },
            cx,
        );
        true
    }
    pub(crate) fn load_agents(
        &mut self,
        endpoint: Option<String>,
        target: sheprd_client::ConnectTarget,
        cx: &mut Context<Self>,
    ) {
        if !self
            .service()
            .is_some_and(|service| service.load_agents(endpoint, target))
        {
            self.report(crate::orchestrator::Error::Busy, cx);
        }
    }

    pub(super) fn select_agent_host(&mut self, cx: &mut Context<Self>) {
        if let Some(dialog) = &mut self.dialog {
            dialog.kind = None;
            if let Some(repo) = self.repos.get_mut(self.active) {
                repo.snapshot.installed = None;
            }
            if let Some(repo) = self.repos.get_mut(self.active) {
                repo.snapshot.installed_error = None;
            }
            cx.emit(super::Event::LoadAgents {
                endpoint: dialog.host.clone(),
            });
        }
    }

    pub(super) fn reconcile_agents(&mut self) {
        let Some(repo) = self.repos.get(self.active) else {
            return;
        };
        let snapshot = &repo.snapshot;
        if let Some(dialog) = &mut self.dialog
            && dialog.host == snapshot.installed_endpoint
            && let Some(installed) = &snapshot.installed
            && !dialog.kind.is_some_and(|kind| installed.contains(&kind))
        {
            dialog.kind = installed.first().copied();
        }
        self.fit_chat_agent();
    }

    /// Opens the dispatch dialog for the item with canonical key `item`.
    pub(super) fn open_dispatch(
        &mut self,
        item: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_dialog(item, false, window, cx);
    }

    /// Opens the dialog for a read-only review of the pull request `item`.
    pub(super) fn open_review(
        &mut self,
        item: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_dialog(item, true, window, cx);
    }

    fn open_dialog(
        &mut self,
        item: String,
        review: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.activate(&item);
        let Some(found) = self.item(&item) else {
            return;
        };
        let preferred_branch = match (&found.pull_request, review) {
            (Some(_), true) => crate::orchestrator::naming::review_branch(found),
            _ => crate::orchestrator::naming::branch(found),
        };
        let branch_name = crate::orchestrator::naming::unique_branch(preferred_branch, |name| {
            self.snapshot().branches.iter().any(|b| b == name)
                || self.snapshot().runs.iter().any(|run| {
                    run.workspace
                        .as_ref()
                        .is_some_and(|workspace| workspace.branch == name)
                })
                || self.live_branches.iter().any(|live| live.branch == name)
                || self
                    .repo()
                    .is_some_and(|repo| repo.attempted_branches.iter().any(|b| b == name))
        });
        let field = |placeholder: fn() -> String, text: &str, cx: &mut Context<Self>| {
            let (ui, theme) = (self.look.ui.clone(), self.look.theme.clone());
            cx.new(|cx| {
                let mut input = SearchInput::new(cx);
                input.set_placeholder_with(placeholder, cx);
                input.set_appearance(ui, theme, cx);
                if !text.is_empty() {
                    input.set_text_selected(text, cx);
                }
                input
            })
        };
        let branch = field(|| fl!("orchestrator-branch-placeholder"), &branch_name, cx);
        let extra = field(|| fl!("orchestrator-extra-placeholder"), "", cx);
        let shortcuts = shortcuts::ShortcutsState::new(&extra, &self.look, cx);
        let model = field(|| fl!("orchestrator-model-placeholder"), "", cx);
        let kind = self
            .snapshot()
            .installed
            .as_ref()
            .and_then(|installed| installed.first().copied());
        let focus = extra.read(cx).focus.clone();
        self.dialog = Some(Dialog {
            item,
            profile: None,
            kind,
            branch,
            extra,
            shortcuts,
            model,
            picks: None,
            offers: Vec::new(),
            mode: None,
            submit_on_picks: false,
            host: None,
            problem: None,
            review,
            chat: self.chat_dispatch,
        });
        self.select_agent_host(cx);
        self.load_picks(window, cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn close_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let open = self.dialog.take().is_some() | self.confirm.take().is_some();
        if open {
            window.focus(&self.focus, cx);
            cx.notify();
        }
        open
    }

    pub(super) fn submit_dispatch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The dialog's item is in the active repository, which the dialog
        // made active when it opened.
        let terminals = self.repo_terminals();
        let (snapshot, workspace_id) = match self.repos.get(self.active) {
            Some(repo) => (&repo.snapshot, repo.request.workspace_id.clone()),
            None => (&self.blank, String::new()),
        };
        let here = self.dispatches_here();
        let chat = self
            .dialog
            .as_ref()
            .map(|dialog| self.dialog_chat(dialog, cx));
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let chat = match chat {
            Some(Ok(chat)) => chat,
            Some(Err(problem)) => {
                dialog.problem = Some(problem);
                cx.notify();
                return;
            }
            None => None,
        };
        let Some(kind) = dialog.kind.filter(|kind| {
            dialog.host == snapshot.installed_endpoint
                && snapshot
                    .installed
                    .as_ref()
                    .is_some_and(|agents| agents.contains(kind))
        }) else {
            dialog.problem = Some(Problem::Agent);
            cx.notify();
            return;
        };
        let branch = dialog.branch.read(cx).text().trim().to_owned();
        if !prompt::valid_branch(&branch) {
            dialog.problem = Some(Problem::Branch);
            cx.notify();
            return;
        }
        let extra = dialog.extra.read(cx).text().to_owned();
        if extra.len() > MAX_EXTRA {
            dialog.problem = Some(Problem::Extra);
            cx.notify();
            return;
        }
        // A chat starts with the model last picked in its own picker.
        let model = match chat {
            Some(_) => String::new(),
            None => dialog.model.read(cx).text().trim().to_owned(),
        };
        if !model.is_empty() && !valid_model(&model) {
            dialog.problem = Some(Problem::Model);
            cx.notify();
            return;
        }
        if dialog.awaits_picks(here, &model) {
            // Sent once the picks are read, so the saved model is not missed:
            // a terminal's when its field is empty, a chat's always.
            dialog.submit_on_picks = true;
            return;
        }
        let host = dialog.host.clone();
        let Some(item) = snapshot
            .items
            .iter()
            .find(|item| item.key.canonical() == dialog.item)
        else {
            return;
        };
        let profile = dialog
            .profile
            .and_then(|index| snapshot.profiles.get(index));
        let remote = snapshot
            .repo
            .as_ref()
            .and_then(|info| info.remote.as_ref())
            .map(|remote| remote.url.as_str());
        let text = match (&item.pull_request, dialog.review) {
            (Some(pr), true) => prompt::compose_review(item, pr, remote, profile, &extra),
            _ => prompt::compose(item, profile, &extra),
        };
        let request = DispatchRequest {
            item_key: dialog.item.clone(),
            kind,
            model: (!model.is_empty()).then_some(model).or_else(|| {
                dialog
                    .picked_model(here)
                    .filter(|_| chat.is_none())
                    .map(str::to_owned)
            }),
            prompt: text,
            title: crate::orchestrator::naming::title(item),
            branch,
            workspace_id,
            base: None,
            elsewhere: None,
            terminals,
            chat,
        };
        let attempted_branch = request.branch.clone();
        self.notice = None;
        match host {
            // The window knows the other host and sets the request up for it.
            Some(endpoint) => {
                if let Some(repo) = self.repos.get_mut(self.active) {
                    repo.pending_dispatches += 1;
                    cx.emit(super::Event::Dispatch {
                        repo_key: repo.key.clone(),
                        request: Box::new(request),
                        endpoint,
                    });
                }
            }
            None => {
                let taken = self
                    .service()
                    .is_some_and(|service| service.act(Action::Dispatch(Box::new(request))));
                if taken {
                    if let Some(repo) = self.repos.get_mut(self.active) {
                        repo.pending_dispatches += 1;
                        repo.record_attempted_branch(attempted_branch);
                    }
                } else {
                    self.notice = Some(Notice {
                        outcome: Err(std::sync::Arc::new(crate::orchestrator::Error::Busy)),
                        dispatch: true,
                    });
                }
            }
        }
        self.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Hands `action` to the worker, or says why it could not take it.
    pub(super) fn act(&mut self, action: Action) {
        let taken = self.service().is_some_and(|service| service.act(action));
        if !taken {
            self.notice = Some(Notice {
                outcome: Err(std::sync::Arc::new(crate::orchestrator::Error::Busy)),
                dispatch: false,
            });
        }
    }

    /// Sends the message field's text to the newest run of the open item.
    pub(super) fn send_message(&mut self, cx: &mut Context<Self>) {
        let text = self.message.read(cx).text().trim().to_owned();
        let Some(detail) = &self.detail else {
            return;
        };
        let runs =
            super::rows::Runs::new(&self.snapshot().runs, &self.snapshot().sessions, &self.live);
        let Some(run) = runs
            .of_item(&detail.key)
            .first()
            .map(|row| runs.runs[row.run].id.clone())
        else {
            return;
        };
        if text.is_empty() {
            return;
        }
        self.act(Action::Send { run, text });
        self.message.update(cx, |input, cx| input.clear(cx));
    }

    pub(super) fn ask(&mut self, confirm: Confirm, cx: &mut Context<Self>) {
        self.confirm = Some(confirm);
        cx.notify();
    }

    /// The outcome of the newest action, alongside a live indicator while any
    /// dispatch is still starting.
    pub(super) fn render_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let look = &self.look;
        let starting = self.dispatching().then(|| {
            div()
                .id("orchestrator-notice-dispatching")
                .debug_selector(|| "orchestrator-notice-dispatching".into())
                .flex_none()
                .mx_4()
                .mb_2()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .rounded(px(corners::CONTROL))
                .bg(rgb(look.theme.surface))
                .border_1()
                .border_color(rgb(look.theme.active))
                .child(spinner(
                    "orchestrator-dispatching-spin".into(),
                    12.,
                    look.theme.subtext(),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(look.small())
                        .text_color(rgb(look.theme.subtext()))
                        .child(fl!("orchestrator-starting-agent")),
                )
                .into_any_element()
        });
        let outcome = self.notice.as_ref().map(|notice| {
            let (hue, text) = match &notice.outcome {
                Ok(text) => (super::look::GREEN, done(*text)),
                Err(error) => (super::look::RED, error.localize()),
            };
            div()
                .id("orchestrator-notice")
                .flex_none()
                .mx_4()
                .mb_2()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .rounded(px(corners::CONTROL))
                .bg(rgb(look.wash(hue)))
                .child(look.dot(look.hue(hue), 7.))
                .child(div().flex_1().min_w_0().text_size(look.small()).child(text))
                .child(
                    look.icon_button(
                        "orchestrator-notice-close",
                        "icons/close.svg",
                        fl!("orchestrator-dismiss"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.notice = None;
                        cx.notify();
                    })),
                )
                .into_any_element()
        });
        match (starting, outcome) {
            (None, None) => None,
            (Some(banner), None) | (None, Some(banner)) => Some(banner),
            (Some(starting), Some(outcome)) => Some(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .child(starting)
                    .child(outcome)
                    .into_any_element(),
            ),
        }
    }

    /// The dialog or confirmation over the view, if one is open.
    pub(super) fn render_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = match (&self.dialog, &self.confirm) {
            (Some(dialog), _) => self.render_dialog(dialog, cx),
            (None, Some(confirm)) => self.render_confirm(confirm, cx),
            (None, None) => return None,
        };
        let theme = &self.look.theme;
        let backdrop = (mix(theme.background, theme.foreground, 12) << 8) | 0xB0;
        Some(
            div()
                .id("orchestrator-overlay")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(rgba(backdrop))
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // A short window or large text scrolls the card rather than
                // pushing its fields and buttons out of reach.
                .child(
                    div()
                        .id("orchestrator-overlay-card")
                        .debug_selector(|| "orchestrator-overlay-card".into())
                        .max_h_full()
                        .max_w_full()
                        .overflow_y_scroll()
                        .child(card),
                )
                .into_any_element(),
        )
    }

    fn render_dialog(&self, dialog: &Dialog, cx: &mut Context<Self>) -> AnyElement {
        let look = &self.look;
        let theme = &look.theme;
        let item = self
            .snapshot()
            .items
            .iter()
            .find(|item| item.key.canonical() == dialog.item);
        let bead = item.is_some_and(|item| item.key.source.provider == Provider::Beads);
        let host = match self
            .target()
            .cloned()
            .unwrap_or(sheprd_client::ConnectTarget::Local)
        {
            sheprd_client::ConnectTarget::Ssh { target, .. } => target.clone(),
            sheprd_client::ConnectTarget::Wsl { distro, .. } => distro,
            _ => fl!("orchestrator-this-machine"),
        };
        let section = |title: String, body: AnyElement| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(look.label(title))
                .child(body)
        };
        let field = |input: &Entity<SearchInput>| {
            div()
                .px_2()
                .py(px(4.))
                .rounded(px(corners::CONTROL))
                .bg(rgb(theme.background))
                .border_1()
                .border_color(rgb(theme.active))
                .child(input.clone())
        };
        let profiles = std::iter::once((None, fl!("orchestrator-profile-built-in"))).chain(
            self.snapshot()
                .profiles
                .iter()
                .enumerate()
                .map(|(index, profile)| (Some(index), profile_label(profile, dialog.review))),
        );
        let segmented = div()
            .flex()
            .flex_wrap()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(corners::CONTROL))
            .bg(rgb(theme.surface))
            .children(profiles.map(|(index, name)| {
                let on = index == dialog.profile;
                div()
                    .id(SharedString::from(format!(
                        "orchestrator-profile-{}",
                        index.map_or(0, |index| index + 1)
                    )))
                    .px_3()
                    .py(px(3.))
                    .rounded(px(corners::SMALL))
                    .cursor_pointer()
                    .when(on, |el| el.bg(rgb(theme.background)))
                    .text_size(look.small())
                    .text_color(rgb(if on { theme.foreground } else { theme.muted }))
                    .child(name)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(dialog) = &mut this.dialog {
                            dialog.profile = index;
                        }
                        cx.notify();
                    }))
            }));
        let agents: Vec<AgentKind> = self
            .snapshot()
            .installed
            .as_ref()
            .filter(|_| dialog.host == self.snapshot().installed_endpoint)
            .map(|installed| {
                installed
                    .iter()
                    .copied()
                    .filter(|&kind| self.offers_agent(dialog, kind))
                    .collect()
            })
            .unwrap_or_default();
        let chat = self.dispatches_chat(dialog);
        let tiles = if agents.is_empty() {
            look.muted(
                if dialog.host == self.snapshot().installed_endpoint
                    && self.snapshot().installed_error.is_some()
                {
                    fl!("orchestrator-agents-failed")
                } else if self.snapshot().installed.is_none()
                    || dialog.host != self.snapshot().installed_endpoint
                {
                    fl!("orchestrator-agents-looking")
                } else if chat {
                    fl!("orchestrator-agents-no-chat")
                } else {
                    fl!("orchestrator-agents-none")
                },
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(agents.into_iter().map(|kind| {
                    let on = dialog.kind == Some(kind);
                    div()
                        .id(SharedString::from(format!(
                            "orchestrator-agent-{}",
                            kind.name()
                        )))
                        .w(px(84.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .py_2()
                        .rounded(px(corners::CONTROL))
                        .border_1()
                        .border_color(rgb(if on { theme.primary() } else { theme.active }))
                        .when(on, |el| el.bg(rgb(theme.primary_wash())))
                        .cursor_pointer()
                        .child(look.icon(agent_icon(kind.name()), 20., theme.foreground))
                        .child(div().text_size(look.small()).child(kind.name()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(dialog) = &mut this.dialog {
                                dialog.kind = Some(kind);
                            }
                            cx.notify();
                        }))
                }))
                .into_any_element()
        };
        card(look)
            .w(px(600.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(look.ui.size + 3.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if dialog.review {
                                fl!("orchestrator-review-with-agent")
                            } else {
                                fl!("orchestrator-dispatch-agent")
                            }),
                    )
                    .child(look.chip(fl!("orchestrator-on-host", host = host)))
                    .child(
                        look.icon_button(
                            "orchestrator-dialog-close",
                            "icons/close.svg",
                            fl!("orchestrator-close"),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_overlays(window, cx);
                        })),
                    ),
            )
            .when_some(item, |el, item| el.child(item_line(look, item)))
            .when(bead, |el| {
                el.child(
                    look.muted(fl!("orchestrator-claims-task"))
                        .debug_selector(|| "orchestrator-claims-task".into()),
                )
            })
            .child(section(
                fl!("orchestrator-section-prompt"),
                segmented.into_any_element(),
            ))
            .child(section(
                fl!("orchestrator-section-agent"),
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(self.render_run_in(dialog, cx))
                    .child(tiles)
                    .into_any_element(),
            ))
            // A bead's database stays on its own host, out of an agent's
            // reach on any other.
            .when_some(
                (!bead).then(|| self.render_hosts(dialog, cx)).flatten(),
                |el, hosts| el.child(section(fl!("orchestrator-section-host"), hosts)),
            )
            .children(self.render_chat_mode(dialog, cx))
            .when(!chat, |el| {
                el.child(section(
                    fl!("orchestrator-section-model"),
                    self.render_model(dialog, field(&dialog.model), cx),
                ))
            })
            .child(section(
                fl!("orchestrator-section-branch"),
                field(&dialog.branch).into_any_element(),
            ))
            .child(self.render_extra_section(dialog, field(&dialog.extra), cx))
            .when_some(dialog.problem, |el, problem| {
                el.child(
                    div()
                        .text_size(look.small())
                        .text_color(rgb(look.hue(super::look::RED)))
                        .child(problem.text()),
                )
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1())
                    .child(
                        look.button(
                            "orchestrator-dialog-cancel",
                            fl!("orchestrator-cancel"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_overlays(window, cx);
                        })),
                    )
                    .child(
                        look.button(
                            "orchestrator-dialog-dispatch",
                            fl!("orchestrator-dispatch"),
                            true,
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.submit_dispatch(window, cx)),
                        ),
                    ),
            )
            .into_any_element()
    }

    /// Keys while the dialog is open: shortcut picker/slash completion first,
    /// then Enter dispatches and Escape cancels.
    pub(super) fn dialog_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.dialog.is_some() && self.shortcuts_key(key, window, cx) {
            return true;
        }
        match (key, self.dialog.is_some(), self.confirm.is_some()) {
            ("escape", true, _) | ("escape", _, true) => self.close_overlays(window, cx),
            ("enter", true, _) => {
                self.submit_dispatch(window, cx);
                true
            }
            _ => false,
        }
    }
}

/// A profile's name in the dialog. Only a review has a built-in prompt a
/// profile may keep, so only there is replacing it worth saying.
fn profile_label(profile: &prompt::Profile, review: bool) -> String {
    match (review, profile.review) {
        (true, prompt::Review::Replace) => {
            fl!(
                "orchestrator-profile-replaces",
                name = profile.name.as_str()
            )
        }
        _ => profile.name.clone(),
    }
}

pub(super) fn card(look: &super::Look) -> Div {
    let theme = &look.theme;
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded(px(corners::PANEL))
        .bg(rgb(theme.background))
        .border_1()
        .border_color(rgb(theme.active))
        .shadow_lg()
}

fn item_line(look: &super::Look, item: &Item) -> Div {
    let theme = &look.theme;
    div()
        .flex()
        .items_center()
        .gap_2()
        .p_2()
        .rounded(px(corners::CONTROL))
        .bg(rgb(theme.surface))
        .child(super::list::source_mark(look, item.key.source.provider))
        .child(
            look.mono(item.identifier.clone())
                .text_color(rgb(theme.muted)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(item.title.clone()),
        )
}
