//! A setup from start to end, kept by its window: reading this computer and
//! the hosts, installing on them a few at a time, and the sign-ins after.

use super::{
    Answer, HostRow, PARALLEL, Progress, Read, Row, Run, SignIn, Stage, install, local, plan,
    view::HostSetupWindow,
};
use crate::{core_terminals, window::main_window::MainWindow};
use gpui::Context;
use std::sync::{Arc, atomic::AtomicBool};

impl HostSetupWindow {
    /// Starts a new setup of `hosts`, reading this computer and the
    /// repositories behind `roots` at once. One under way stops.
    pub(super) fn start(
        &mut self,
        hosts: Vec<HostRow>,
        roots: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        self.next_id += 1;
        let id = self.next_id;
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut run = Run {
            id,
            suite_only: roots.is_none(),
            stage: Stage::Checking,
            wanted: None,
            local_failed: None,
            hosts,
            sign_ins: Vec::new(),
            current: 0,
            cancelled: cancelled.clone(),
            tasks: Vec::new(),
        };
        let Some(roots) = roots else {
            run.wanted = Some(plan::Wanted::default());
            self.run = Some(run);
            self.pump(cx);
            cx.notify();
            return;
        };
        let home = std::env::home_dir().unwrap_or_default();
        let work = cx
            .background_executor()
            .spawn(async move { local::survey(&home, &roots, &cancelled) });
        run.tasks.push(cx.spawn(async move |this, cx| {
            let read = work.await;
            let _ = this.update(cx, |this, cx| {
                let Some(run) = this.run_of(id) else {
                    return;
                };
                match read {
                    Ok(survey) => run.wanted = Some(plan::Wanted::from_local(&survey)),
                    Err(error) => {
                        tracing::warn!(%error, "Host setup could not read this computer");
                        run.local_failed = Some(Arc::new(error));
                        run.stage = Stage::Done;
                    }
                }
                this.pump(cx);
                cx.notify();
            });
        }));
        self.run = Some(run);
        cx.notify();
    }

    fn run_of(&mut self, id: u64) -> Option<&mut Run> {
        self.run.as_mut().filter(|run| run.id == id)
    }

    /// Starts reading or installing on the next hosts while fewer than
    /// [`PARALLEL`] are busy, and moves the stage on once all are done.
    fn pump(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else {
            return;
        };
        let (stage, read_this_computer) = (run.stage, run.wanted.is_some());
        match stage {
            Stage::Checking if read_this_computer => {
                let busy = (run.hosts.iter())
                    .filter(|host| matches!(host.read, Read::Reading))
                    .count();
                let next: Vec<usize> = (run.hosts.iter().enumerate())
                    .filter(|(_, host)| matches!(host.read, Read::Waiting))
                    .map(|(index, _)| index)
                    .take(PARALLEL.saturating_sub(busy))
                    .collect();
                for index in next {
                    self.read_host(index, cx);
                }
                let Some(run) = &mut self.run else {
                    return;
                };
                if run.read_count().0 == run.hosts.len() {
                    run.stage = Stage::Review;
                }
            }
            Stage::Installing => {
                let busy = run.hosts.iter().filter(|host| host.installing).count();
                let next: Vec<usize> = (run.hosts.iter().enumerate())
                    .filter(|(_, host)| !host.installing && !host.installed)
                    .map(|(index, _)| index)
                    .take(PARALLEL.saturating_sub(busy))
                    .collect();
                for index in next {
                    self.install_host(index, cx);
                }
                let Some(run) = &mut self.run else {
                    return;
                };
                if run.hosts.iter().all(|host| host.installed) {
                    ask_sign_ins(run);
                }
            }
            _ => {}
        }
    }

    fn read_host(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else {
            return;
        };
        let Some(wanted) = run.wanted.clone() else {
            return;
        };
        let (id, cancelled) = (run.id, run.cancelled.clone());
        let host = &mut run.hosts[index];
        host.read = Read::Reading;
        let script_host = host.host.clone();
        let repos = (!run.suite_only).then(|| wanted.repos.clone());
        let work = cx
            .background_executor()
            .spawn(async move { install::survey(&script_host, repos.as_deref(), &cancelled) });
        run.tasks.push(cx.spawn(async move |this, cx| {
            let read = work.await;
            let _ = this.update(cx, |this, cx| {
                let Some(run) = this.run_of(id) else {
                    return;
                };
                let host = &mut run.hosts[index];
                match read {
                    Ok(survey) => {
                        host.rows = plan::plan(&wanted, &survey)
                            .into_iter()
                            .map(|(item, cell)| Row {
                                item,
                                cell,
                                picked: matches!(cell, plan::Cell::Install(_)),
                                progress: Progress::Idle,
                            })
                            .collect();
                        host.read = Read::Ready(survey);
                    }
                    Err(error) => host.read = Read::Failed(Arc::new(error)),
                }
                this.pump(cx);
                cx.notify();
            });
        }));
    }

    /// Ticks or unticks one item, before the setup is confirmed.
    pub(crate) fn toggle(&mut self, host: usize, row: usize, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else {
            return;
        };
        if !matches!(run.stage, Stage::Checking | Stage::Review) {
            return;
        }
        if let Some(row) = (run.hosts.get_mut(host)).and_then(|host| host.rows.get_mut(row))
            && matches!(row.cell, plan::Cell::Install(_))
        {
            row.picked = !row.picked;
            cx.notify();
        }
    }

    /// Installs every ticked item, the hosts side by side.
    pub(crate) fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else {
            return;
        };
        if run.stage != Stage::Review {
            return;
        }
        run.stage = Stage::Installing;
        for host in &mut run.hosts {
            for row in host.rows.iter_mut().filter(|row| row.picked) {
                row.progress = Progress::Waiting;
            }
            // A host that could not be read has nothing to install.
            host.installed = !host.rows.iter().any(|row| row.picked);
        }
        self.pump(cx);
        cx.notify();
    }

    fn install_host(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else {
            return;
        };
        let repos = (run.wanted.as_ref())
            .map(|wanted| wanted.repos.clone())
            .unwrap_or_default();
        let (id, cancelled) = (run.id, run.cancelled.clone());
        let host = &mut run.hosts[index];
        host.installing = true;
        let steps: Vec<(usize, plan::Item, plan::Method)> = (host.rows.iter().enumerate())
            .filter(|(_, row)| row.picked)
            .filter_map(|(at, row)| match row.cell {
                plan::Cell::Install(method) => Some((at, row.item, method)),
                _ => None,
            })
            .collect();
        let (target, script_host) = (host.target.clone(), host.host.clone());
        let core = core_terminals::Host::of(&host.scope);
        run.tasks.push(cx.spawn(async move |this, cx| {
            let mut core_installed = false;
            for (at, item, method) in steps {
                let started = this.update(cx, |this, cx| {
                    this.set_progress(id, index, at, Progress::Running);
                    cx.notify();
                });
                if started.is_err() {
                    return;
                }
                let (target, script_host) = (target.clone(), script_host.clone());
                let (repos, cancelled) = (repos.clone(), cancelled.clone());
                let (tx, rx) = async_channel::bounded(1);
                let work = cx.background_executor().spawn(async move {
                    install::install(&target, &script_host, item, method, &repos, &cancelled, &tx)
                });
                while let Ok(status) = rx.recv().await {
                    if this
                        .update(cx, |this, cx| {
                            this.set_progress(id, index, at, Progress::Suite(status));
                            cx.notify();
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                let result = work.await;
                if let Err(error) = &result {
                    tracing::warn!(?item, ?error, "Host setup could not install an item");
                }
                core_installed |=
                    matches!(item, plan::Item::Core | plan::Item::Suite) && result.is_ok();
                if item == plan::Item::Suite && result.is_ok() {
                    cx.update(crate::host_setup::suite::refresh);
                }
                let progress = match result {
                    Ok(()) => Progress::Done,
                    Err(error) => Progress::Failed(Arc::new(error)),
                };
                let _ = this.update(cx, |this, cx| {
                    this.set_progress(id, index, at, progress);
                    cx.notify();
                });
            }
            // Every window that found no core there dials it again.
            if core_installed {
                cx.update(|cx| {
                    for handle in MainWindow::all(cx) {
                        let _ = handle.update(cx, |view, _, _| view.core_installed(&core));
                    }
                });
            }
            let _ = this.update(cx, |this, cx| {
                if let Some(run) = this.run_of(id) {
                    let host = &mut run.hosts[index];
                    host.installing = false;
                    host.installed = true;
                }
                this.pump(cx);
                cx.notify();
            });
        }));
    }

    fn set_progress(&mut self, id: u64, host: usize, row: usize, progress: Progress) {
        if let Some(row) = (self.run_of(id))
            .and_then(|run| run.hosts.get_mut(host))
            .and_then(|host| host.rows.get_mut(row))
        {
            row.progress = progress;
        }
    }

    /// Opens the sign-in asked for now in a tab on its host, in the main
    /// window this setup came from, else any, and brings that window up.
    pub(crate) fn open_sign_in(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &self.run else {
            return;
        };
        let Some(asking) = run.asking() else {
            return;
        };
        let agent = asking.agent;
        let host = &run.hosts[asking.host];
        let (endpoint, label) = (host.endpoint.clone(), host.label.clone());
        let main = (self.origin.clone())
            .filter(|origin| MainWindow::all(cx).contains(origin))
            .or_else(|| MainWindow::all(cx).into_iter().next());
        let opened = main.is_some_and(|main| {
            main.update(cx, |view, window, cx| {
                view.open_host_sign_in(&endpoint, &label, agent, window, cx)
            })
            .unwrap_or(false)
        });
        if let Some(run) = &mut self.run
            && let Some(asking) = run.sign_ins.get_mut(run.current)
        {
            asking.answer = if opened {
                Answer::Opened
            } else {
                Answer::NotOpened
            };
        }
        cx.notify();
    }

    /// Checks the sign-in asked for now, moving on once the host has it.
    pub(crate) fn check_sign_in(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else {
            return;
        };
        let (id, cancelled) = (run.id, run.cancelled.clone());
        let current = run.current;
        let Some(asking) = run.sign_ins.get_mut(current) else {
            return;
        };
        if asking.answer == Answer::Checking {
            return;
        }
        asking.answer = Answer::Checking;
        let agent = asking.agent;
        let host = run.hosts[asking.host].host.clone();
        let work = cx
            .background_executor()
            .spawn(async move { install::signed_in(&host, agent, &cancelled) });
        run.tasks.push(cx.spawn(async move |this, cx| {
            let signed = work.await;
            let _ = this.update(cx, |this, cx| {
                let Some(run) = this.run_of(id) else {
                    return;
                };
                settle_check(run, current, matches!(signed, Ok(true)));
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Skips the sign-in asked for now, or every one left on its host.
    pub(crate) fn skip_sign_in(&mut self, whole_host: bool, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else {
            return;
        };
        let Some(host) = run.asking().map(|asking| asking.host) else {
            return;
        };
        let current = run.current;
        for (index, sign_in) in run.sign_ins.iter_mut().enumerate() {
            let this_one = index == current;
            let left_on_host = whole_host && index > current && sign_in.host == host;
            if this_one || left_on_host {
                sign_in.answer = Answer::Skipped;
            }
        }
        advance(run);
        cx.notify();
    }
}

/// Lists the sign-ins every host still needs, and asks for the first.
pub(super) fn ask_sign_ins(run: &mut Run) {
    let Some(wanted) = &run.wanted else {
        run.stage = Stage::Done;
        return;
    };
    let mut sign_ins = Vec::new();
    for (index, host) in run.hosts.iter().enumerate() {
        let Read::Ready(survey) = &host.read else {
            continue;
        };
        let installed: Vec<_> = (host.rows.iter())
            .filter(|row| matches!(row.progress, Progress::Done))
            .filter_map(|row| match row.item {
                plan::Item::Agent(agent) => Some(agent),
                _ => None,
            })
            .collect();
        sign_ins.extend(
            plan::sign_ins(wanted, survey, &installed)
                .into_iter()
                .map(|agent| SignIn {
                    host: index,
                    agent,
                    answer: Answer::Asked,
                }),
        );
    }
    run.sign_ins = sign_ins;
    run.current = 0;
    run.stage = if run.sign_ins.is_empty() {
        Stage::Done
    } else {
        Stage::SignIn
    };
}

/// Takes the answer of the check of sign-in `index`. A sign-in skipped
/// while its check ran keeps that answer, and the setup stays where the
/// skip moved it.
pub(super) fn settle_check(run: &mut Run, index: usize, signed: bool) {
    let Some(asking) = run.sign_ins.get_mut(index) else {
        return;
    };
    if asking.answer != Answer::Checking {
        return;
    }
    asking.answer = if signed {
        Answer::Signed
    } else {
        Answer::NotYet
    };
    if signed && run.current == index {
        advance(run);
    }
}

/// Moves to the next sign-in not yet answered, or ends the setup.
pub(super) fn advance(run: &mut Run) {
    let next = (run.sign_ins.iter().enumerate())
        .skip(run.current + 1)
        .find(|(_, sign_in)| sign_in.answer == Answer::Asked)
        .map(|(index, _)| index);
    match next {
        Some(next) => run.current = next,
        None => {
            run.current = run.sign_ins.len();
            run.stage = Stage::Done;
        }
    }
}
