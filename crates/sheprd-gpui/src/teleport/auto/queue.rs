//! The automatic moves agents asked for, waiting, under way, and ended. One
//! list for the app, as the worktrees are in no one window; it lives in
//! memory, so quitting drops what waits, and only [`Ledger`] remembers whom
//! to tell.

use super::{
    History, Move, Stay,
    consent::asked_host,
    drive::epoch,
    ledger::{Entry, Ledger},
    mover::{Ending, Hosts, Mover, Note, Order, Running, stay_later, stop},
    reason::Reason,
};
use crate::{browser::Scope, dispatch::Sampling, teleport::Place, teleport::unattended::Standing};
use gpui::{App, Global, WindowId};
use sheprd_chat_protocol::{CommandId, EndpointId};
use std::{
    collections::HashSet,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// How long a queued move waits for its worktree to be idle.
pub(super) const WAIT: Duration = Duration::from_secs(30 * 60);
/// Moves queued in all: more agents than one app shows work in at once.
const MAX_QUEUED: usize = 16;
/// Ended moves kept for the person to read; the oldest make room, except for
/// the last one that asks about a host.
const MAX_ENDED: usize = 8;

/// The worktree to move, and the chat that asked.
#[derive(Clone, Debug)]
pub(crate) struct Subject {
    /// The endpoint it is on, whose ID alone may name another session in
    /// another window.
    pub scope: Scope,
    pub place: Place,
    pub workspace: String,
    pub branch: String,
    pub repo_key: String,
    pub repo_label: String,
    pub asker: EndpointId,
}

impl Subject {
    fn same(&self, other: &Self) -> bool {
        self.is(&other.scope, &other.workspace)
    }

    pub(crate) fn is(&self, scope: &Scope, workspace: &str) -> bool {
        self.scope == *scope && self.workspace == workspace
    }
}

/// What is asked of a move besides its worktree.
#[derive(Clone, Debug, Default)]
pub(crate) struct Terms {
    /// The one host it may go to, by endpoint ID and label.
    pub host: Option<(String, String)>,
    /// Whether it waits for the worktree's agents, or refuses while one
    /// works.
    pub when_idle: bool,
    /// The command that waits for the answer, if one does. When it is gone,
    /// nobody expects the move, so it must not start any more.
    pub command: Option<Weak<()>>,
}

impl Terms {
    pub(super) fn abandoned(&self) -> bool {
        let command = self.command.as_ref();
        command.is_some_and(|command| command.strong_count() == 0)
    }
}

/// What a decision needs that takes a moment: every host's load, and where
/// the worktree stands.
pub(super) struct Check {
    pub(super) sampling: Sampling,
    pub(super) standing: mpsc::Receiver<crate::teleport::error::Result<Standing>>,
    pub(super) stood: Option<Standing>,
    /// Stops the read, which a host that hangs would keep for minutes.
    pub(super) cancelled: Arc<AtomicBool>,
}

impl Drop for Check {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

/// A move that waits for its record.
pub(super) struct Saving {
    pub(super) order: Box<Order>,
    pub(super) made: Move,
    pub(super) note: Box<Note>,
    /// It is given up then.
    pub(super) until: Instant,
}

/// A host the person has not answered for.
#[derive(Clone, Debug)]
pub(super) struct Question {
    pub(super) endpoint_id: String,
    pub(super) host: String,
    /// The worktree stays without an answer then.
    pub(super) until: Instant,
}

pub(super) enum State {
    Waiting {
        /// Since when every agent has been idle.
        idle: Option<Instant>,
        /// Not checked again before this.
        after: Option<Instant>,
    },
    /// The load is sampled by one window, which decides.
    Checking {
        window: WindowId,
        check: Check,
    },
    /// The person is asked whether work may move to this host by itself.
    Asking(Question),
    /// Decided and recorded; it starts once the record is on disk.
    Saving(Saving),
    Moving(Running),
}

pub(super) struct Queued {
    pub(super) id: u64,
    /// The ID its chat hears the end under.
    pub(super) news: CommandId,
    pub(super) subject: Subject,
    pub(super) terms: Terms,
    pub(super) until: Instant,
    /// Since when the chat that asked has not been seen.
    pub(super) missing: Option<Instant>,
    /// The workspace a window opened for it, once it moved.
    pub(super) landed: Option<String>,
    pub(super) state: State,
}

pub(super) struct Ended {
    pub(super) id: u64,
    pub(super) subject: Subject,
    pub(super) ending: Ending,
}

/// Why a move was not taken on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Full {
    /// The worktree has one already.
    Already,
    Queue,
}

pub(crate) struct Queue {
    next: u64,
    pub(super) moves: Vec<Queued>,
    pub(super) ended: Vec<Ended>,
    pub(super) mover: Arc<dyn Mover>,
    pub(super) ledger: Ledger,
    /// Hosts whose question went without an answer. It stays on the card, and
    /// no other move waits for it.
    pub(super) unanswered: HashSet<String>,
    /// Tests keep the answers rather than write the user's settings.
    #[cfg(test)]
    pub(super) saved: Vec<crate::config::preferences::Preference>,
}

impl Default for Queue {
    fn default() -> Self {
        Self::with(Arc::new(Hosts))
    }
}

impl Global for Queue {}

impl Queue {
    pub(super) fn with(mover: Arc<dyn Mover>) -> Self {
        Self {
            next: 1,
            moves: Vec::new(),
            ended: Vec::new(),
            mover,
            ledger: Ledger::default(),
            unanswered: HashSet::new(),
            #[cfg(test)]
            saved: Vec::new(),
        }
    }

    /// Takes on a move. An earlier one of the worktree that ended gives way.
    pub(super) fn add(
        &mut self,
        subject: Subject,
        terms: Terms,
        now: Instant,
    ) -> Result<u64, Full> {
        if self
            .moves
            .iter()
            .any(|queued| queued.subject.same(&subject))
        {
            return Err(Full::Already);
        }
        if self.moves.len() >= MAX_QUEUED {
            return Err(Full::Queue);
        }
        self.ended.retain(|ended| !ended.subject.same(&subject));
        let id = self.next;
        self.next += 1;
        let news = CommandId::random();
        // Its chat ends its turn now. A command that waits for the answer
        // hears of a quit itself.
        if terms.when_idle {
            self.ledger.pen.put(Entry::new(news, &subject, epoch()));
        }
        self.moves.push(Queued {
            id,
            news,
            subject,
            terms,
            until: now + WAIT,
            missing: None,
            landed: None,
            state: State::Waiting {
                idle: None,
                after: None,
            },
        });
        Ok(id)
    }

    /// Whether one is under way, or about to be.
    pub(super) fn moving(&self) -> bool {
        self.moves
            .iter()
            .any(|queued| matches!(queued.state, State::Saving(_) | State::Moving(_)))
    }

    /// Ends `queued`, telling its chat when `tell`. The one place a move
    /// that never started ends, so its chat hears of it once.
    pub(super) fn end(&mut self, queued: Queued, reason: Reason, tell: bool) {
        tracing::info!(?reason, "An automatic move did not start");
        if tell && !matches!(reason, Reason::ChatGone) {
            let note = Note {
                pen: self.ledger.pen.clone(),
                entry: Entry::new(queued.news, &queued.subject, epoch()),
            };
            let place = queued.subject.place.clone();
            stay_later(self.mover.clone(), place, note, reason.for_agent());
        } else {
            self.ledger.pen.remove(queued.news);
        }
        self.finish(queued, Ending::Stayed(reason));
    }

    pub(super) fn finish(&mut self, queued: Queued, mut ending: Ending) {
        if let Ending::Moved(moved) = &mut ending {
            moved.workspace = queued.landed;
        }
        self.keep(queued.id, queued.subject, ending);
    }

    /// Lists a move of an earlier run, as [`super::late`] settles it.
    pub(super) fn show(&mut self, subject: Subject, ending: Ending) {
        let id = self.next;
        self.next += 1;
        self.keep(id, subject, ending);
    }

    fn keep(&mut self, id: u64, subject: Subject, ending: Ending) {
        self.ended.push(Ended {
            id,
            subject,
            ending,
        });
        // Nobody is asked about a host twice, so its question must not go
        // before it is answered or dismissed.
        for at in (0..self.ended.len().saturating_sub(MAX_ENDED)).rev() {
            let host = asked_host(&self.ended[at].ending);
            let again = |later: &Ended| asked_host(&later.ending) == host;
            if host.is_none() || self.ended[at + 1..].iter().any(again) {
                self.ended.remove(at);
            }
        }
    }

    /// Drops a move that waits, or stops one under way before it commits.
    /// False when there is none. `tell` leaves out the chat that cancels.
    fn cancel(&mut self, id: u64, tell: bool) -> bool {
        let Some(at) = self.moves.iter().position(|queued| queued.id == id) else {
            return false;
        };
        if let State::Moving(running) = &self.moves[at].state {
            stop(running, tell);
            if !tell {
                self.ledger.pen.remove(self.moves[at].news);
            }
        } else {
            let queued = self.moves.remove(at);
            self.end(queued, Reason::Cancelled, tell);
        }
        true
    }
}

/// [`Queue::cancel`], which also takes back the record of a move that was
/// only waiting for it.
pub(super) fn cancel(id: u64, tell: bool, cx: &mut App) -> bool {
    let queue = cx.default_global::<Queue>();
    let made = queue.moves.iter().find_map(|queued| match &queued.state {
        State::Saving(saving) if queued.id == id => Some(saving.made.clone()),
        _ => None,
    });
    let cancelled = queue.cancel(id, tell);
    if let Some(made) = made {
        cx.default_global::<History>().withdraw(&made);
    }
    cancelled
}

/// Whether an automatic move is under way.
pub(crate) fn moving(cx: &App) -> bool {
    cx.try_global::<Queue>().is_some_and(Queue::moving)
}

/// The window that opened a finished move's tabs says where they are.
pub(crate) fn landed(id: u64, workspace: String, cx: &mut App) {
    let queue = cx.default_global::<Queue>();
    // The worker leaves the tabs for a window before it tells the chat, so
    // the move is most likely still listed as under way.
    if let Some(queued) = queue.moves.iter_mut().find(|queued| queued.id == id) {
        queued.landed = Some(workspace);
    } else if let Some(ended) = queue.ended.iter_mut().find(|ended| ended.id == id)
        && let Ending::Moved(moved) = &mut ended.ending
    {
        moved.workspace = Some(workspace);
        cx.refresh_windows();
    }
}

impl From<Stay> for Reason {
    fn from(stay: Stay) -> Self {
        Self::Stay(stay)
    }
}
