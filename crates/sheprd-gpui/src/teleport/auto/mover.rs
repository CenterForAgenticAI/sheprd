//! The part of an automatic move that runs off the UI thread. It is the same
//! move the dialog makes, reviewed by [`unattended`] in place of a person,
//! and ends by telling the chat that asked.

use super::{
    ledger::{Arrived, Entry, Pen, Stage},
    queue::Subject,
    reason::Reason,
};
use crate::teleport::{
    Step, Warning,
    error::{Error, Result},
    job::{self, Candidate, HostRepositories, Outcome, Place, Review, Source},
    ui::{Handover, Leftover, Room, Unclaimed, persist_with},
    unattended::{self, Standing},
};
use sheprd_chat_protocol::{CommandId, EndpointId, MoveNews, thread::transfer::Live};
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
    fn standing(
        &self,
        subject: &Subject,
        others: &[EndpointId],
        cancelled: &AtomicBool,
    ) -> Result<Standing>;
    /// What the chat at `endpoint` says of itself.
    fn live(&self, place: &Place, endpoint: &EndpointId) -> Result<Live>;
    /// Where the move lands, and its review with nothing left to decide.
    fn prepare(
        &self,
        source: &Source,
        host: &HostRepositories,
        asker: &EndpointId,
        cancelled: &AtomicBool,
    ) -> Result<(Candidate, Review)>;
    /// Moves. `arrived` is part of the commit: the move fails when it does.
    fn run(
        &self,
        order: &Order,
        candidate: &Candidate,
        review: &Review,
        report: &mut dyn FnMut(Step),
        arrived: &mut dyn FnMut(&Outcome) -> Result<()>,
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
    fn standing(
        &self,
        subject: &Subject,
        others: &[EndpointId],
        cancelled: &AtomicBool,
    ) -> Result<Standing> {
        unattended::standing(
            &subject.place,
            &subject.repo_key,
            &subject.repo_label,
            &subject.asker,
            others,
            cancelled,
        )
    }

    fn live(&self, place: &Place, endpoint: &EndpointId) -> Result<Live> {
        unattended::live(place, endpoint, &AtomicBool::new(false))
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
        arrived: &mut dyn FnMut(&Outcome) -> Result<()>,
        cancelled: &AtomicBool,
    ) -> Result<Outcome> {
        job::run(
            &order.source,
            candidate,
            review,
            report,
            |outcome| persist_with(&order.handover.scope, outcome, || arrived(outcome)),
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

/// A move's entry in the ledger: what its chat is told by, also after a
/// restart.
pub(super) struct Note {
    pub(super) pen: Pen,
    pub(super) entry: Entry,
}

impl Note {
    /// Answers once a restart would know of `stage`.
    fn commit(&mut self, stage: Stage) -> std::io::Result<()> {
        self.entry.stage = stage;
        self.pen.commit(self.entry.clone())
    }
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
    /// Nobody could check whether somebody did.
    Unsure,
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
    /// The chat that asked cancelled it, and needs no message that it stays.
    quiet: Arc<AtomicBool>,
    shared: Arc<Mutex<Shared>>,
    worker: JoinHandle<()>,
}

impl Running {
    pub(super) fn start(
        mover: Arc<dyn Mover>,
        order: Order,
        note: Note,
        unclaimed: Unclaimed,
    ) -> std::io::Result<Self> {
        let shared = Arc::<Mutex<Shared>>::default();
        let cancelled = Arc::new(AtomicBool::new(false));
        let quiet = Arc::new(AtomicBool::new(false));
        let host = order.host.place.label.clone();
        let report = shared.clone();
        let flags = (cancelled.clone(), quiet.clone());
        let worker = std::thread::Builder::new()
            .name("auto-teleport".into())
            .spawn(move || {
                let step = |step| lock(&report).step = Some(step);
                let ending = carry_out(&*mover, order, note, &unclaimed, step, &flags.0, &flags.1);
                lock(&report).ending = Some(ending);
            })?;
        Ok(Self {
            host,
            step: None,
            cancelled,
            quiet,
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
    mut note: Note,
    unclaimed: &Unclaimed,
    mut step: impl FnMut(Step),
    cancelled: &AtomicBool,
    quiet: &AtomicBool,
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
            // Unknown, a restart cannot tell whether somebody went on here.
            let newest = mover
                .live(&order.source.place, &order.asker)
                .ok()
                .and_then(|live| live.last);
            let mut report = |at| {
                last = Some(at);
                step(at);
            };
            let mut arrived = |outcome: &Outcome| {
                let label = &candidate.place.label;
                match Arrived::of(outcome, &order.asker, label, newest) {
                    Some(arrived) => note
                        .commit(Stage::Arrived(arrived))
                        .map_err(Error::LocalFile),
                    None => Ok(()),
                }
            };
            let ran = mover.run(
                &order,
                &candidate,
                &review,
                &mut report,
                &mut arrived,
                cancelled,
            );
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
            if quiet.load(Ordering::Acquire) {
                note.pen.remove(note.entry.id);
            } else {
                stay(mover, &order.source.place, note, reason.for_agent());
            }
            return Ending::Stayed(reason);
        }
    };
    let warnings = std::mem::take(&mut outcome.warnings);
    for warning in &warnings {
        tracing::warn!(%warning, "automatic move");
    }
    let held = held_back(outcome.source_retired, &warnings);
    let endpoint_id = outcome.endpoint_id.clone();
    // Confirmed there by the move, which carried this chat or was refused.
    let arrived = match &note.entry.stage {
        Stage::Arrived(arrived) => Some(Arrived {
            retired: outcome.source_retired,
            ..arrived.clone()
        }),
        _ => None,
    };
    if held.is_none()
        && let Some(arrived) = &arrived
        && let Err(error) = note.commit(Stage::Arrived(arrived.clone()))
    {
        tracing::warn!(%error, "A restart would not know that a move has ended");
    }
    // First, so the programs that run there have tabs while the chat is told.
    unclaimed.push(Leftover {
        outcome,
        handover: order.handover,
    });
    let untold = held.or_else(|| {
        let heard = arrived.is_some_and(|arrived| {
            let news = arrived.news(&order.source.place.label);
            told(mover, &candidate.place, &arrived.chat, note.entry.id, &news)
        });
        (!heard).then_some(Untold::Failed)
    });
    note.pen.remove(note.entry.id);
    Ending::Moved(Moved {
        endpoint_id,
        host: candidate.place.label,
        workspace: None,
        warnings,
        untold,
    })
}

/// Why the chat on the destination must not be told to go on: its source was
/// not stopped, and is not known to be idle either. Two agents on one branch
/// would work against each other.
fn held_back(retired: bool, warnings: &[Warning]) -> Option<Untold> {
    if retired {
        return None;
    }
    let cause = warnings.iter().find_map(|warning| match warning {
        Warning::SourcePaneOpen { source } => Some(source),
        _ => None,
    });
    match cause {
        Some(Error::SessionAgentWorking | Error::SourceSessionChanged | Error::SourceMoved) => {
            Some(Untold::WentOnHere)
        }
        // Stopping its programs begins only once each was seen idle.
        Some(
            Error::Script {
                step: Step::Retire, ..
            }
            | Error::Tmux {
                step: Step::Retire, ..
            }
            | Error::Decode {
                step: Step::Retire, ..
            },
        ) => None,
        _ => Some(Untold::Unsure),
    }
}

/// Tells the chat that asked why its worktree stays. Blocks.
fn stay(mover: &dyn Mover, place: &Place, mut note: Note, reason: String) {
    let news = MoveNews::Stayed {
        host: place.label.clone(),
        reason: reason.clone(),
    };
    if let Err(error) = note.commit(Stage::Stayed { reason }) {
        tracing::warn!(%error, "A restart would not know why a worktree stayed");
    }
    told(mover, place, &note.entry.asker, note.entry.id, &news);
    note.pen.remove(note.entry.id);
}

/// Whether the chat took the news, once for `id`.
pub(super) fn told(
    mover: &dyn Mover,
    place: &Place,
    chat: &EndpointId,
    id: CommandId,
    news: &MoveNews,
) -> bool {
    match mover.tell(place, chat, id, news) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "Could not tell a chat how its automatic move ended");
            false
        }
    }
}

/// Tells the chat why a move that never started ended, on a thread of its
/// own.
pub(super) fn stay_later(mover: Arc<dyn Mover>, place: Place, note: Note, reason: String) {
    let started = std::thread::Builder::new()
        .name("auto-teleport-tell".into())
        .spawn(move || stay(&*mover, &place, note, reason));
    if let Err(error) = started {
        tracing::warn!(%error, "Could not tell a chat how its automatic move ended");
    }
}

/// Reads where the worktree stands, on a thread of its own, until
/// `cancelled`.
pub(super) fn stand(
    mover: Arc<dyn Mover>,
    subject: Subject,
    others: Vec<EndpointId>,
    cancelled: Arc<AtomicBool>,
) -> mpsc::Receiver<Result<Standing>> {
    let (sender, receiver) = mpsc::channel();
    // Without a thread the sender drops, which reads as a stopped worker.
    if let Err(error) = std::thread::Builder::new()
        .name("auto-teleport-check".into())
        .spawn(move || drop(sender.send(mover.standing(&subject, &others, &cancelled))))
    {
        tracing::warn!(%error, "Could not check a worktree for its automatic move");
    }
    receiver
}

/// Stops `running` at its next chance; a move that committed goes on. With
/// `tell` off its chat gets no message that it stays.
pub(super) fn stop(running: &Running, tell: bool) {
    if !tell {
        running.quiet.store(true, Ordering::Release);
    }
    running.cancelled.store(true, Ordering::Release);
}
