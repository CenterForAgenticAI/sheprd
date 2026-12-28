//! What each window does for the app's automatic moves on its tick: watches
//! the worktrees it shows, decides, and starts a move. Everything that waits
//! on a host runs on a thread; a move is recorded in the same turn as the
//! decision to make it, and starts once that is saved.

use super::{
    History, Move, Request, Stay, Worktree, decide,
    ledger::{Entry, Stage},
    mover::{Ending, Note, Order, Running, stand},
    queue::{self, Check, Full, Queue, Queued, Saving, State, Subject, Terms},
    reason::Reason,
};
use crate::{
    SheprdWindow,
    browser::Location,
    dispatch::{Origin, Sampling},
    menu::Checkout,
    teleport::{
        Error, Follow, host_for,
        ui::{Handover, Room, Unclaimed},
        unattended::Standing,
    },
    window::main_window::MainWindow,
};
use gpui::{App, Context, Window};
use sheprd_backend::AgentStatus;
use sheprd_chat_protocol::EndpointId;
use std::{
    sync::{Arc, atomic::AtomicBool, mpsc::TryRecvError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Every agent is idle for this long before a queued move is decided: a
/// chat that takes its next prompt is idle for a moment too.
const SETTLE: Duration = Duration::from_secs(2);
/// After a chat turned out to run something its host does not report, it is
/// asked again this much later, over a connection of its own.
const ASK_AGAIN: Duration = Duration::from_secs(15);
/// How long the chat that asked may be out of sight, as while a host
/// reconnects, before it counts as gone.
const MISSING: Duration = Duration::from_secs(60);

/// How long a recorded move waits to be saved, a few tries, before it is
/// given up.
const SAVE_WAIT: Duration = Duration::from_secs(10);
const WAITING: State = State::Waiting {
    idle: None,
    after: None,
};

/// A window's view of a worktree.
struct Seen {
    index: usize,
    /// Every agent there says it is idle or done.
    idle: bool,
    /// The chats there, the one that asked included.
    chats: Vec<EndpointId>,
}

/// A host [`decide`] picked.
#[derive(Clone, Debug)]
pub(crate) struct Target {
    pub endpoint_id: String,
    pub label: String,
    worktree: Worktree,
}

/// What a move does next.
enum Next {
    Keep,
    End(Reason),
    Finish(Ending),
}

impl SheprdWindow {
    /// Queues a move, or says why not.
    pub(crate) fn queue_auto_move(
        &mut self,
        subject: Subject,
        terms: Terms,
        cx: &mut Context<Self>,
    ) -> Result<u64, Full> {
        let added = cx
            .default_global::<Queue>()
            .add(subject, terms, Instant::now());
        if added.is_ok() {
            self.menu.auto_teleport = true;
            cx.refresh_windows();
        }
        added
    }

    /// Goes on with the app's automatic moves.
    pub(crate) fn poll_auto_moves(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step_auto_moves(Instant::now(), window, cx);
        let shown = cx
            .try_global::<Queue>()
            .is_some_and(|queue| !queue.moves.is_empty() || !queue.ended.is_empty());
        if std::mem::replace(&mut self.menu.auto_teleport, shown) != shown {
            cx.notify();
        }
    }

    pub(super) fn step_auto_moves(
        &mut self,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tell_late(now, cx);
        let ids: Vec<u64> = match cx.try_global::<Queue>() {
            Some(queue) => queue.moves.iter().map(|queued| queued.id).collect(),
            None => return,
        };
        for id in ids {
            let queue = cx.global_mut::<Queue>();
            let Some(at) = queue.moves.iter().position(|queued| queued.id == id) else {
                continue;
            };
            let mut queued = queue.moves.remove(at);
            let next = self.step_auto_move(&mut queued, now, window, cx);
            let queue = cx.global_mut::<Queue>();
            match next {
                Next::Keep => queue.moves.insert(at.min(queue.moves.len()), queued),
                Next::End(reason) => {
                    // A command that waits for the answer hears it itself.
                    let tell = queued.terms.when_idle;
                    queue.end(queued, reason, tell);
                    cx.refresh_windows();
                }
                Next::Finish(ending) => {
                    queue.finish(queued, ending);
                    cx.refresh_windows();
                }
            }
        }
    }

    fn step_auto_move(
        &mut self,
        queued: &mut Queued,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Next {
        if let State::Moving(running) = &mut queued.state {
            if running.advance() {
                cx.refresh_windows();
            }
            return running.ending().map_or(Next::Keep, Next::Finish);
        }
        if let State::Saving(_) = queued.state {
            let State::Saving(saving) = std::mem::replace(&mut queued.state, WAITING) else {
                return Next::Keep;
            };
            let abandoned = queued.terms.abandoned();
            let (state, stay) = self.start_saved_move(saving, abandoned, now, cx);
            if matches!(state, State::Moving(_)) {
                cx.refresh_windows();
            }
            queued.state = state;
            return stay.map_or(Next::Keep, Next::End);
        }
        if queued.terms.abandoned() {
            return Next::End(Reason::Abandoned);
        }
        // The settings as they are now, not as they were when it was queued.
        if !self.config.teleport.auto_moves {
            return Next::End(Stay::Off.into());
        }
        if let Some((id, label)) = &queued.terms.host
            && !self.config.teleport.allows(id)
        {
            let host = label.clone();
            return Next::End(Reason::NotAllowed { host });
        }
        if now >= queued.until {
            return Next::End(Reason::Expired);
        }
        let seen = match self.auto_move_seen(&queued.subject, cx) {
            Some(seen) if seen.chats.contains(&queued.subject.asker) => {
                queued.missing = None;
                seen
            }
            // Only a window that has the host can miss its chat.
            Some(_) => {
                let since = *queued.missing.get_or_insert(now);
                return if now.saturating_duration_since(since) >= MISSING {
                    Next::End(Reason::ChatGone)
                } else {
                    Next::Keep
                };
            }
            None => return Next::Keep,
        };
        if !seen.idle {
            return if queued.terms.when_idle {
                queued.state = State::Waiting {
                    idle: None,
                    after: None,
                };
                Next::Keep
            } else {
                Next::End(Reason::Working)
            };
        }
        let own = window.window_handle().window_id();
        // One move at a time, whoever started the other: the second one
        // decides from the load the first leaves behind.
        let busy = cx.global::<Queue>().moving() || self.dialog_moves(window, cx);
        match &mut queued.state {
            State::Waiting { idle, after } => {
                let since = *idle.get_or_insert(now);
                let settled =
                    !queued.terms.when_idle || now.saturating_duration_since(since) >= SETTLE;
                if busy || !settled || after.is_some_and(|after| now < after) {
                    return Next::Keep;
                }
                let check = self.start_auto_check(&queued.subject, seen.chats, cx);
                queued.state = State::Checking { window: own, check };
                cx.refresh_windows();
                Next::Keep
            }
            State::Checking { window: at, .. } if *at != own => {
                if !MainWindow::all(cx)
                    .iter()
                    .any(|open| open.window_id() == *at)
                {
                    queued.state = State::Waiting {
                        idle: Some(now),
                        after: None,
                    };
                }
                Next::Keep
            }
            State::Checking { check, .. } => {
                let standing = match self.poll_auto_check(check, now) {
                    None => return Next::Keep,
                    Some(Err(error)) => return Next::End(Reason::failed(error, None)),
                    Some(Ok(standing)) => standing,
                };
                if busy || !standing.idle {
                    if !standing.idle && !queued.terms.when_idle {
                        return Next::End(Reason::Working);
                    }
                    queued.state = State::Waiting {
                        idle: Some(now),
                        after: (!standing.idle).then(|| now + ASK_AGAIN),
                    };
                    cx.refresh_windows();
                    return Next::Keep;
                }
                let sampling = check.sampling;
                match self.auto_target(&queued.subject, &queued.terms, sampling, &standing, cx) {
                    Err(reason) => Next::End(reason),
                    Ok(target) => {
                        match self.record_auto_move(queued, seen.index, target, now, cx) {
                            Ok(saving) => {
                                queued.state = State::Saving(saving);
                                cx.refresh_windows();
                                Next::Keep
                            }
                            Err(reason) => Next::End(reason),
                        }
                    }
                }
            }
            State::Saving(_) | State::Moving(_) => Next::Keep,
        }
    }

    /// The worktree as this window has it; `None` while it does not have its
    /// host, or knows nothing of it yet.
    fn auto_move_seen(&self, subject: &Subject, cx: &App) -> Option<Seen> {
        let index = self.auto_move_host(subject)?;
        let sessions = self.sessions(index);
        let snapshot = self.live_at(index).snapshot.as_deref();
        let workspace = subject.workspace.as_str();
        let idle = [&sessions.herdr_1, &sessions.core]
            .into_iter()
            .flatten()
            .flat_map(|session| session.agents_in(workspace))
            .all(|agent| matches!(agent.status, AgentStatus::Idle | AgentStatus::Done));
        let mut chats: Vec<EndpointId> = snapshot
            .into_iter()
            .flat_map(|snapshot| &snapshot.agents)
            .filter(|agent| agent.workspace_id == workspace)
            .filter_map(|agent| crate::chat::endpoint_of(&agent.tokens))
            .collect();
        for (tab, panes) in crate::menu::core_tabs(cx, &subject.scope, workspace) {
            chats.extend(
                panes
                    .terminals()
                    .into_iter()
                    .filter_map(|terminal| self.terminal_chat(tab, terminal)),
            );
        }
        Some(Seen { index, idle, chats })
    }

    /// The chat a Herdr 2 or tmux terminal runs, by its label.
    pub(crate) fn terminal_chat(
        &self,
        tab: crate::browser::TabId,
        terminal: &sheprd_backend::TerminalId,
    ) -> Option<EndpointId> {
        let info = self.core_terminals.info(tab, terminal)?;
        info.labels.get(sheprd_chat_protocol::TOKEN)?.parse().ok()
    }

    fn auto_move_host(&self, subject: &Subject) -> Option<usize> {
        self.endpoints.iter().position(|endpoint| {
            endpoint.id == subject.place.endpoint_id
                && crate::browser::scope(endpoint) == subject.scope
        })
    }

    /// Whether every agent there says it is idle, as far as this window
    /// knows.
    pub(crate) fn auto_move_idle(&self, subject: &Subject, cx: &App) -> bool {
        self.auto_move_seen(subject, cx)
            .is_some_and(|seen| seen.idle)
    }

    /// Whether an agent there says it works. Not saying so is no proof that
    /// none does.
    pub(super) fn auto_move_works(&self, subject: &Subject, cx: &App) -> bool {
        self.auto_move_seen(subject, cx)
            .is_some_and(|seen| !seen.idle)
    }

    /// Whether a move started in a dialog runs, in any window.
    fn dialog_moves(&self, window: &Window, cx: &App) -> bool {
        let own = window.window_handle().window_id();
        let moves = |view: &Self| view.teleport.as_ref().is_some_and(|dialog| dialog.moving());
        moves(self)
            || MainWindow::all(cx)
                .into_iter()
                .filter(|open| open.window_id() != own)
                .any(|open| open.read_with(cx, |view, _| moves(view)).unwrap_or(false))
    }

    /// Has every host's load sampled and the worktree read.
    fn start_auto_check(
        &mut self,
        subject: &Subject,
        chats: Vec<EndpointId>,
        cx: &mut App,
    ) -> Check {
        let mover = cx.default_global::<Queue>().mover.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        Check {
            // The real time: only load sampled after it counts.
            sampling: self.request_host_loads(Instant::now()),
            standing: stand(mover, subject.clone(), chats, cancelled.clone()),
            stood: None,
            cancelled,
        }
    }

    /// The same for a decision that starts nothing.
    pub(super) fn auto_check(&mut self, subject: &Subject, cx: &mut App) -> Check {
        let chats = self
            .auto_move_seen(subject, cx)
            .map_or_else(Vec::new, |seen| seen.chats);
        self.start_auto_check(subject, chats, cx)
    }

    /// Where the worktree stands, once the hosts have been sampled too.
    pub(super) fn poll_auto_check(
        &self,
        check: &mut Check,
        now: Instant,
    ) -> Option<Result<Standing, Error>> {
        if check.stood.is_none() {
            match check.standing.try_recv() {
                Ok(Ok(standing)) => check.stood = Some(standing),
                Ok(Err(error)) => return Some(Err(error)),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => return Some(Err(Error::WorkerStopped)),
            }
        }
        if !self.host_loads_ready(check.sampling, now) {
            return None;
        }
        check.stood.take().map(Ok)
    }

    /// The host to move to, by the settings, the load, and the moves made,
    /// all as they are now.
    pub(super) fn auto_target(
        &self,
        subject: &Subject,
        terms: &Terms,
        sampling: Sampling,
        standing: &Standing,
        cx: &App,
    ) -> Result<Target, Reason> {
        let source = subject.place.endpoint_id.as_str();
        let origin = Origin {
            endpoint_id: source.to_owned(),
            repository: Some(subject.repo_label.clone()),
            linked: true,
        };
        let mut hosts = self
            .rank_hosts(&origin, sampling, cx)
            .ok_or(Stay::SourceUnknown)?;
        if let Some((only, _)) = &terms.host {
            hosts.retain(|host| {
                let id = &host.candidate.endpoint_id;
                id == source || id == only
            });
        }
        // One that cannot be told apart later could move without limit.
        let worktree = Worktree::new(&standing.identity, &subject.branch).ok_or(Stay::Unnamed)?;
        let target = decide(&Request {
            settings: &self.config.teleport,
            hosts: &hosts,
            source,
            worktree: &worktree,
            history: cx.try_global::<History>().and_then(History::moves),
            now: epoch(),
        })?;
        Ok(Target {
            endpoint_id: target.candidate.endpoint_id.clone(),
            label: target.candidate.label.clone(),
            worktree,
        })
    }

    /// Records the move, which starts once that is saved. One that cannot be
    /// recorded, so that no limit would count it, does not start.
    fn record_auto_move(
        &mut self,
        queued: &Queued,
        index: usize,
        target: Target,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> Result<Saving, Reason> {
        let subject = &queued.subject;
        let sessions = self.sessions(index);
        let workspace = [&sessions.core, &sessions.herdr_1]
            .into_iter()
            .flatten()
            .find_map(|session| session.workspace(&subject.workspace))
            .ok_or(Reason::ChatGone)?;
        // The branch the limits are kept by must be the one that moves.
        if workspace.branch.as_deref() != Some(subject.branch.as_str()) {
            return Err(Reason::failed(Error::SourceMoved, None));
        }
        let checkout = Checkout {
            workspace: subject.workspace.clone(),
            keeper: workspace.keeper,
            repo_key: subject.repo_key.clone(),
            repo_label: subject.repo_label.clone(),
            branch: Some(subject.branch.clone()),
        };
        let (source, closing) = self
            .teleport_source(index, checkout, cx)
            .ok_or(Reason::ChatGone)?;
        // Not from `teleport_destinations`, which lists a host saved twice
        // once, perhaps under the ID the person did not allow.
        let host = self
            .endpoints
            .iter()
            .position(|endpoint| endpoint.enabled && endpoint.id == target.endpoint_id)
            .and_then(|at| {
                let host = host_for(&self.endpoints[at].connection.target).ok()?;
                (host != source.place.host).then(|| self.teleport_host(at, host))
            })
            .ok_or(Stay::NoAllowedHost)?;
        let scope = self.endpoint_scope(&target.endpoint_id);
        let order = Order {
            asker: subject.asker.clone(),
            room: Room::at(&scope, cx),
            handover: Handover {
                auto: Some(queued.id),
                label: target.label,
                scope,
                closing,
                source: source.clone(),
                source_scope: subject.scope.clone(),
            },
            source,
            host,
        };
        let made = Move {
            worktree: target.worktree,
            from: subject.place.endpoint_id.clone(),
            to: target.endpoint_id,
            from_machine: Some(order.source.place.host.machine_identity()),
            to_machine: Some(order.host.place.host.machine_identity()),
            at: epoch(),
        };
        let history = cx.default_global::<History>();
        if !history.record(made.clone()) {
            // With a history to keep it in, it is the names that do not fit.
            let stay = if history.moves().is_none() {
                Stay::HistoryUnavailable
            } else {
                Stay::Unnamed
            };
            return Err(stay.into());
        }
        let mut entry = Entry::new(queued.news, subject, epoch());
        entry.stage = Stage::Started {
            host: order.host.place.label.clone(),
        };
        let pen = cx.global::<Queue>().ledger.pen.clone();
        Ok(Saving {
            order: Box::new(order),
            made,
            note: Box::new(Note { pen, entry }),
            until: now + SAVE_WAIT,
        })
    }

    /// Starts a recorded move once a restart would keep its record, unless
    /// the person changed their mind meanwhile.
    fn start_saved_move(
        &self,
        saving: Saving,
        abandoned: bool,
        now: Instant,
        cx: &mut App,
    ) -> (State, Option<Reason>) {
        let settings = &self.config.teleport;
        let stay = if abandoned {
            Some(Reason::Abandoned)
        } else if !settings.auto_moves {
            Some(Reason::from(Stay::Off))
        } else if !settings.allows(&saving.made.to) {
            let host = saving.order.host.place.label.clone();
            Some(Reason::NotAllowed { host })
        } else if cx.default_global::<History>().saved(now) {
            let unclaimed = cx.default_global::<Unclaimed>().clone();
            let mover = cx.global::<Queue>().mover.clone();
            // From here on a command has its answer, and the chat is told.
            saving.note.pen.put(saving.note.entry.clone());
            match Running::start(mover, *saving.order, *saving.note, unclaimed) {
                Ok(running) => return (State::Moving(running), None),
                Err(error) => {
                    cx.default_global::<History>().withdraw(&saving.made);
                    return (WAITING, Some(Reason::failed(Error::LocalFile(error), None)));
                }
            }
        } else {
            (now >= saving.until).then(|| Stay::HistoryUnavailable.into())
        };
        if stay.is_some() {
            cx.default_global::<History>().withdraw(&saving.made);
        }
        (State::Saving(saving), stay)
    }

    /// The endpoint the dialog offers for the host `id` names: it lists a
    /// host saved twice once.
    pub(crate) fn auto_move_offered(&self, subject: &Subject, id: String) -> String {
        let Some(source) = self.auto_move_host(subject) else {
            return id;
        };
        let target = self.endpoints.iter().find(|endpoint| endpoint.id == id);
        target
            .and_then(|endpoint| host_for(&endpoint.connection.target).ok())
            .and_then(|host| {
                self.teleport_destinations(source, &subject.place.host)
                    .into_iter()
                    .find(|(_, offered)| *offered == host)
            })
            .map_or(id, |(at, _)| self.endpoints[at].id.clone())
    }

    /// Drops or stops a move, for the person: its chat is told, so that it
    /// goes on here.
    pub(super) fn cancel_auto_move(&mut self, id: u64, cx: &mut Context<Self>) {
        queue::cancel(id, true, cx);
        cx.refresh_windows();
    }

    pub(super) fn dismiss_auto_move(&mut self, id: u64, cx: &mut Context<Self>) {
        cx.default_global::<Queue>()
            .ended
            .retain(|ended| ended.id != id);
        cx.refresh_windows();
    }

    /// Shows the work where it runs now.
    pub(super) fn show_auto_move(&mut self, id: u64, cx: &mut Context<Self>) {
        let to = cx.try_global::<Queue>().and_then(|queue| {
            let ended = queue.ended.iter().find(|ended| ended.id == id)?;
            match &ended.ending {
                Ending::Moved(moved) => Some((moved.endpoint_id.clone(), moved.workspace.clone()?)),
                Ending::Stayed(_) => None,
            }
        });
        if let Some((endpoint, workspace)) = to {
            self.teleport_follow = Some(Follow::new(endpoint, workspace));
            self.dismiss_auto_move(id, cx);
        }
    }

    /// The chat running in the pane or terminal a command came from, if it
    /// is in `workspace` of the host at `index`.
    pub(crate) fn chat_of_caller(
        &self,
        index: usize,
        workspace: &str,
        pane: Option<&str>,
        terminal: Option<&str>,
        cx: &App,
    ) -> Option<EndpointId> {
        if let Some(terminal) = terminal {
            let terminal = sheprd_backend::TerminalId::new(terminal).ok()?;
            let scope = crate::browser::scope(&self.endpoints[index]);
            let store = cx.try_global::<crate::browser::Store>()?;
            let tab = store
                .in_workspace(&scope, workspace)
                .find(|tab| {
                    matches!(&tab.location, Some(Location::CoreTerminal { panes, observe: false, .. })
                        if panes.contains(&terminal))
                })?
                .id;
            return self.terminal_chat(tab, &terminal);
        }
        let pane = pane?;
        let snapshot = self.live_at(index).snapshot.as_ref()?;
        let agent = snapshot
            .agents
            .iter()
            .find(|agent| agent.pane_id == pane && agent.workspace_id == workspace)?;
        crate::chat::endpoint_of(&agent.tokens)
    }
}

/// Seconds since the Unix epoch.
pub(super) fn epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}
