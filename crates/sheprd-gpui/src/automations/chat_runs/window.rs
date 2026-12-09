//! What a chat's automations button and strip ask of the window: the
//! automations offered to a chat, starting one, and following its run.

use super::{
    ChatAutomation, ChatRun, FIND_FOR, Scope, automate_pane, machine_of, offered, unix_now,
};
use crate::{
    SheprdWindow,
    automations::{Action, Error, Machine, Opened, fetch},
    chat::Target,
    sidebar::ActivityPanel,
};
use gpui::{prelude::*, *};
use sheprd_automation::report::{ForEach, ItemRef, RunDetail, RunInput, RunSummary};
use std::{sync::Arc, time::Instant};

/// What reading a chat's run found.
enum Found {
    Runs(Vec<RunSummary>),
    Detail(Box<RunDetail>),
}

impl SheprdWindow {
    /// The machine a chat's pane runs on and the automations it offers the
    /// chat, from the last status read; nothing while the section is off.
    pub(crate) fn chat_automations(
        &self,
        target: &Target,
        cwd: Option<&str>,
    ) -> Option<(Machine, Vec<ChatAutomation>)> {
        let machine = machine_of(&target.route)?;
        let status = self.automations.host(&machine)?.status()?;
        let offered = offered(status, cwd);
        (!offered.is_empty()).then_some((machine, offered))
    }

    /// Whether `machine` is doing something a click asked, so another
    /// click would be dropped.
    pub(crate) fn chat_automation_busy(&self, machine: &Machine) -> bool {
        self.automations
            .host(machine)
            .is_some_and(|host| host.busy.is_some())
    }

    pub(crate) fn set_chat_automation_scope(
        &mut self,
        pane_id: &str,
        scope: Scope,
        cx: &mut Context<Self>,
    ) {
        self.automations
            .chats
            .scope
            .insert(pane_id.to_owned(), scope);
        cx.notify();
    }

    /// Starts `automation` on `machine` for the chat over `pane_id`, for
    /// its own PR or every open one as its scope says, and follows the run.
    pub(crate) fn start_chat_automation(
        &mut self,
        pane_id: &str,
        machine: Machine,
        automation: &ChatAutomation,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane(pane_id) else {
            return;
        };
        if self.chat_automation_busy(&machine) {
            return;
        }
        let pane_target = automate_pane(&pane.target);
        let cwd = pane
            .session
            .transcript()
            .session
            .as_ref()
            .and_then(|session| session.cwd.as_deref())
            .map(str::to_owned);
        let input = match automation.kind {
            ForEach::Pr => match self.automations.chats.scope(pane_id) {
                Scope::Pane => Some(RunInput::pr_pane(pane_target)),
                Scope::All => None,
            },
            ForEach::Pane => Some(RunInput::new(
                ForEach::Pane,
                vec![ItemRef::Pane { id: pane_target }],
            )),
            ForEach::Space => cwd.map(|path| {
                RunInput::new(
                    ForEach::Space,
                    vec![ItemRef::Space {
                        id: None,
                        path: Some(path),
                        name: None,
                    }],
                )
            }),
            ForEach::Repo => {
                cwd.map(|path| RunInput::new(ForEach::Repo, vec![ItemRef::Repo { path }]))
            }
            ForEach::Issue | ForEach::File => None,
        };
        self.automation_action(
            &machine,
            Action::RunNow {
                path: automation.path.clone(),
                trigger: Some(automation.trigger.clone()),
                input: input.clone(),
            },
            cx,
        );
        let now = unix_now();
        self.automations.chats.runs.insert(
            pane_id.to_owned(),
            ChatRun::new(machine, automation, input, now),
        );
        cx.notify();
    }

    /// Hides the strip and rail card of the chat over `pane_id`.
    pub(crate) fn dismiss_chat_automation_run(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(removed) = self.automations.chats.runs.remove(pane_id)
            && let Some(run_id) = removed.run
        {
            self.automations.chats.dismiss(pane_id, run_id);
        }
        cx.notify();
    }

    /// Hides a finished daemon-reported run card on `pane_id`.
    pub(crate) fn dismiss_pane_automation_run(
        &mut self,
        pane_id: &str,
        run_id: i64,
        cx: &mut Context<Self>,
    ) {
        self.automations.chats.dismiss(pane_id, run_id);
        cx.notify();
    }

    /// Asks the host to stop the run the chat over `pane_id` started.
    pub(crate) fn stop_chat_automation_run(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(run) = self.automations.chats.runs.get(pane_id) else {
            return;
        };
        let (machine, Some(id)) = (run.machine.clone(), run.run) else {
            return;
        };
        self.automation_action(&machine, Action::Stop { run: id }, cx);
    }

    /// Shows the Automations section, at the chat's run once it is known.
    pub(crate) fn open_chat_automation_run(
        &mut self,
        pane_id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let opened = pane_id
            .and_then(|pane| self.automations.chats.runs.get(pane))
            .map(|run| match run.run {
                Some(id) => Opened::Run {
                    machine: run.machine.clone(),
                    path: run.path.clone(),
                    run: id,
                },
                None => Opened::Script {
                    machine: run.machine.clone(),
                    path: run.path.clone(),
                },
            });
        self.show_activity_panel(ActivityPanel::Automations, window, cx);
        if let Some(opened) = opened {
            self.open_automation(opened, cx);
        }
    }

    /// Reads each chat's run that is due: the script's runs until the one
    /// the click started shows, then that run until it ends.
    pub(crate) fn poll_chat_automation_runs(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let cancelled = self.automations.cancelled();
        let mut due = Vec::new();
        for (pane, run) in &mut self.automations.chats.runs {
            if run.run.is_none() && now.saturating_duration_since(run.asked) >= FIND_FOR {
                run.lost = true;
                continue;
            }
            if run.due(now) {
                due.push(pane.clone());
            }
        }
        for pane in due {
            let Some(run) = self.automations.chats.runs.get(&pane) else {
                continue;
            };
            let Some(host) = self.automations.host(&run.machine) else {
                continue;
            };
            let script_host = host.host.clone();
            let (path, id, cancelled) = (run.path.clone(), run.run, cancelled.clone());
            let work = cx.background_executor().spawn(async move {
                match id {
                    Some(id) => fetch::run_detail(&script_host, id, &cancelled)
                        .map(|detail| Found::Detail(Box::new(detail))),
                    None => fetch::runs(&script_host, &path, &cancelled).map(Found::Runs),
                }
            });
            let key = pane.clone();
            let task = cx.spawn(async move |this, cx| {
                let found = work.await;
                let _ = this.update(cx, |this, cx| this.chat_automation_read(&key, found, cx));
            });
            if let Some(run) = self.automations.chats.runs.get_mut(&pane) {
                run.last = Some(now);
                run.task = Some(task);
            }
        }
    }

    fn chat_automation_read(
        &mut self,
        pane: &str,
        found: Result<Found, Error>,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = self.automations.chats.runs.get_mut(pane) else {
            return;
        };
        run.task = None;
        match found {
            Ok(Found::Runs(runs)) => {
                run.error = None;
                if let Some(found) = run.find(&runs).cloned() {
                    run.run = Some(found.id);
                    run.summary = Some(found);
                    // Its steps at once, rather than a tick later.
                    run.last = None;
                }
            }
            Ok(Found::Detail(detail)) => {
                run.error = None;
                run.summary = Some(detail.run.clone());
                run.detail = Some(Arc::new(*detail));
            }
            Err(error) => run.error = Some(Arc::new(error)),
        }
        cx.notify();
    }
}
