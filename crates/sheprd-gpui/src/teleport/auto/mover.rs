//! The part of an automatic move that runs off the UI thread. It is the same
//! move the dialog makes, reviewed by [`unattended`] in place of a person,
//! and ends by telling the chat that asked.

use super::{queue::Subject, reason::Reason};
use crate::teleport::{
    Step, Warning,
    error::{Error, Result},
    job::{self, Candidate, HostRepositories, Outcome, Place, Review, Source},
    ui::{Handover, Leftover, Room, Unclaimed, persist},
    unattended::{self, Standing},
};
use sheprd_chat_protocol::{CommandId, EndpointId, MoveNews};
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
};

/// What a move asks of the hosts. Tests stand in for them, since none may
/// be reached there.
pub(super) trait Mover: Send + Sync {
    /// The repository, and whether the worktree's chats are idle.
    fn standing(&self, subject: &Subject, others: &[EndpointId]) -> Result<Standing>;
    /// Where the move lands, and its review with nothing left to decide.
    fn prepare(
        &self,
        source: &Source,
        host: &HostRepositories,
        asker: &EndpointId,
        cancelled: &AtomicBool,
    ) -> Result<(Candidate, Review)>;
    fn run(
        &self,
        order: &Order,
        candidate: &Candidate,
        review: &Review,
        report: &mut dyn FnMut(Step),
        cancelled: &AtomicBool,
    ) -> Result<Outcome>;
    /// Gives the chat at `endpoint` the news, once for `id`.
    fn tell(
        &self,
        place: &Place,
        endpoint: &EndpointId,
        id: CommandId,
        news: &MoveNews,
    ) -> Result<()>;
}

/// The hosts themselves.
pub(super) struct Hosts;

impl Mover for Hosts {
    fn standing(&self, subject: &Subject, others: &[EndpointId]) -> Result<Standing> {
        unattended::standing(
            &subject.place,
            &subject.repo_key,
            &subject.repo_label,
            &subject.asker,
            others,
            &AtomicBool::new(false),
        )
    }

    fn prepare(
        &self,
        source: &Source,
        host: &HostRepositories,
        asker: &EndpointId,
        cancelled: &AtomicBool,
    ) -> Result<(Candidate, Review)> {
        unattended::tells(&host.place, cancelled)?;
        let candidate = unattended::sole(job::destinations(source, host, cancelled)?)?;
        let review = job::review(source, &candidate, cancelled)?;
        unattended::check(&candidate, &review, asker)?;
        Ok((candidate, review))
    }

    fn run(
        &self,
        order: &Order,
        candidate: &Candidate,
        review: &Review,
        report: &mut dyn FnMut(Step),
        cancelled: &AtomicBool,
    ) -> Result<Outcome> {
        job::run(
            &order.source,
            candidate,
            review,
            report,
            |outcome| persist(&order.handover.scope, outcome),
            cancelled,
        )
    }

    fn tell(
        &self,
        place: &Place,
        endpoint: &EndpointId,
        id: CommandId,
        news: &MoveNews,
    ) -> Result<()> {
        unattended::tell(place, endpoint, id, news, &AtomicBool::new(false))
    }
}

/// A decided and recorded move.
pub(super) struct Order {
    pub(super) source: Source,
    pub(super) host: HostRepositories,
    pub(super) asker: EndpointId,
    pub(super) room: Room,
    pub(super) handover: Handover,
}

/// How a move ended.
#[derive(Debug)]
pub(super) enum Ending {
    Moved(Moved),
    Stayed(Reason),
}

/// Work that runs on another host now.
#[derive(Debug)]
pub(super) struct Moved {
    pub(super) endpoint_id: String,
    pub(super) host: String,
    /// Known once a window has opened its tabs.
    pub(super) workspace: Option<String>,
    /// What did not carry over.
    pub(super) warnings: Vec<Warning>,
    /// The chat there was not told, and why: it waits for the person.
    pub(super) untold: Option<Untold>,
}

#[derive(Debug)]
pub(super) enum Untold {
    /// Somebody went on with the work here while it moved. Two agents on one
    /// branch would work against each other.
    WentOnHere,
    /// It could not be reached, or did not take the news.
    Failed,
}

#[derive(Default)]
struct Shared {
    step: Option<Step>,
    ending: Option<Ending>,
}

/// A move under way.
pub(super) struct Running {
    pub(super) host: String,
    /// The last step the window showed.
    pub(super) step: Option<Step>,
    pub(super) cancelled: Arc<AtomicBool>,
    shared: Arc<Mutex<Shared>>,
    worker: JoinHandle<()>,
}

impl Running {
    pub(super) fn start(
        mover: Arc<dyn Mover>,
        order: Order,
        unclaimed: Unclaimed,
    ) -> std::io::Result<Self> {
        let shared = Arc::<Mutex<Shared>>::default();
        let cancelled = Arc::new(AtomicBool::new(false));
        let host = order.host.place.label.clone();
        let (report, flag) = (shared.clone(), cancelled.clone());
        let worker = std::thread::Builder::new()
            .name("auto-teleport".into())
            .spawn(move || {
                let step = |step| lock(&report).step = Some(step);
                let ending = carry_out(&*mover, order, &unclaimed, step, &flag);
                lock(&report).ending = Some(ending);
            })?;
        Ok(Self {
            host,
            step: None,
            cancelled,
            shared,
            worker,
        })
    }

    /// Takes the latest step; true when it is another one.
    pub(super) fn advance(&mut self) -> bool {
        let step = lock(&self.shared).step;
        std::mem::replace(&mut self.step, step) != step
    }

    /// How it ended, once.
    pub(super) fn ending(&self) -> Option<Ending> {
        // Asked first: a worker that finishes in between has left its answer.
        let stopped = self.worker.is_finished();
        let ending = lock(&self.shared).ending.take();
        ending
            .or_else(|| stopped.then(|| Ending::Stayed(Reason::failed(Error::WorkerStopped, None))))
    }
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The whole move, and the one message that ends it.
fn carry_out(
    mover: &dyn Mover,
    order: Order,
    unclaimed: &Unclaimed,
    mut step: impl FnMut(Step),
    cancelled: &AtomicBool,
) -> Ending {
    step(Step::Review);
    let mut last = None;
    let moved = mover
        .prepare(&order.source, &order.host, &order.asker, cancelled)
        .map_err(|error| Reason::failed(error, None))
        .and_then(|(candidate, review)| {
            let closing = order.handover.closing.len();
            order
                .room
                .fits(&order.source, &candidate, &review, closing)
                .map_err(Reason::NoRoom)?;
            let mut report = |at| {
                last = Some(at);
                step(at);
            };
            let ran = mover.run(&order, &candidate, &review, &mut report, cancelled);
            match ran {
                Ok(outcome) => Ok((candidate, outcome)),
                Err(error) => {
                    // From here on the destination may hold a worktree that
                    // nothing uses. The move before it is known to end leaves
                    // removing it to the person, who can see it there.
                    let made =
                        last.is_some_and(|at| at.progress() >= Step::CreateWorktree.progress());
                    Err(Reason::failed(
                        error,
                        made.then(|| candidate.place.label.clone()),
                    ))
                }
            }
        });
    let (candidate, mut outcome) = match moved {
        Ok(moved) => moved,
        Err(reason) => {
            stay(mover, &order.source.place, &order.asker, &reason);
            return Ending::Stayed(reason);
        }
    };
    let warnings = std::mem::take(&mut outcome.warnings);
    for warning in &warnings {
        tracing::warn!(%warning, "automatic move");
    }
    let went_on = !outcome.source_retired
        && warnings.iter().any(|warning| {
            matches!(
                warning,
                Warning::SourcePaneOpen {
                    source: Error::SessionAgentWorking | Error::SourceSessionChanged
                }
            )
        });
    let endpoint_id = outcome.endpoint_id.clone();
    // Confirmed there by the move, which carried this chat or was refused.
    let arrival = std::mem::take(&mut outcome.chats)
        .into_iter()
        .find(|chat| chat.from == order.asker);
    // First, so the programs that run there have tabs while the chat is told.
    unclaimed.push(Leftover {
        outcome,
        handover: order.handover,
    });
    let untold = if went_on {
        Some(Untold::WentOnHere)
    } else {
        let heard = arrival.is_some_and(|chat| {
            let news = MoveNews::Moved {
                host: candidate.place.label.clone(),
                path: chat.cwd,
                from: order.source.place.label.clone(),
                left: chat.tools,
            };
            told(mover, &candidate.place, &chat.to, &news)
        });
        (!heard).then_some(Untold::Failed)
    };
    Ending::Moved(Moved {
        endpoint_id,
        host: candidate.place.label,
        workspace: None,
        warnings,
        untold,
    })
}

/// Tells the chat that asked why its worktree stays.
fn stay(mover: &dyn Mover, place: &Place, asker: &EndpointId, reason: &Reason) {
    let news = MoveNews::Stayed {
        host: place.label.clone(),
        reason: reason.for_agent(),
    };
    told(mover, place, asker, &news);
}

fn told(mover: &dyn Mover, place: &Place, chat: &EndpointId, news: &MoveNews) -> bool {
    match mover.tell(place, chat, CommandId::random(), news) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "Could not tell a chat how its automatic move ended");
            false
        }
    }
}

/// Tells the chat why a move that never started ended, on a thread of its
/// own.
pub(super) fn stay_later(mover: Arc<dyn Mover>, subject: &Subject, reason: &Reason) {
    let (place, asker) = (subject.place.clone(), subject.asker.clone());
    let news = MoveNews::Stayed {
        host: place.label.clone(),
        reason: reason.for_agent(),
    };
    let started = std::thread::Builder::new()
        .name("auto-teleport-tell".into())
        .spawn(move || {
            told(&*mover, &place, &asker, &news);
        });
    if let Err(error) = started {
        tracing::warn!(%error, "Could not tell a chat how its automatic move ended");
    }
}

/// Reads where the worktree stands, on a thread of its own.
pub(super) fn stand(
    mover: Arc<dyn Mover>,
    subject: Subject,
    others: Vec<EndpointId>,
) -> mpsc::Receiver<Result<Standing>> {
    let (sender, receiver) = mpsc::channel();
    // Without a thread the sender drops, which reads as a stopped worker.
    if let Err(error) = std::thread::Builder::new()
        .name("auto-teleport-check".into())
        .spawn(move || drop(sender.send(mover.standing(&subject, &others))))
    {
        tracing::warn!(%error, "Could not check a worktree for its automatic move");
    }
    receiver
}

/// Stops `running` at its next chance; a move that committed goes on.
pub(super) fn stop(running: &Running) {
    running.cancelled.store(true, Ordering::Release);
}
