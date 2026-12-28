//! What an earlier run of the app left untold. A move that was committed goes
//! on where it landed; any other one stayed, because Sheprd quit. Its chat
//! hears it now, and no move is taken up again.

use super::{
    DAY,
    drive::epoch,
    ledger::{Entry, Stage},
    mover::{Ending, Moved, Mover, Untold, told},
    queue::{Queue, Subject},
    reason::Reason,
};
use crate::{SheprdWindow, teleport::Place, teleport::host_for};
use gpui::Context;
use sheprd_chat_protocol::MoveNews;
use std::{
    sync::{
        Arc,
        mpsc::{self, TryRecvError},
    },
    time::{Duration, Instant},
};

/// The arrival's tabs open first.
const FIRST: Duration = Duration::from_secs(5);
/// Between two tries while a host does not answer, twice as long each time
/// up to the longest. After a [`DAY`] nobody waits for the news any more.
const AGAIN: Duration = Duration::from_secs(60);
const AGAIN_MOST: Duration = Duration::from_secs(10 * 60);

/// A move of an earlier run.
pub(super) struct Left {
    entry: Entry,
    after: Option<Instant>,
    tries: u32,
    /// Answers whether the chat took the news.
    asking: Option<mpsc::Receiver<bool>>,
    /// The person sees why it stayed.
    shown: bool,
}

impl From<Entry> for Left {
    fn from(entry: Entry) -> Self {
        Self {
            entry,
            after: None,
            tries: 0,
            asking: None,
            shown: false,
        }
    }
}

enum Next {
    Keep,
    /// There is nothing more to tell; how the move ended, for the card.
    Done(Option<Ending>),
}

impl SheprdWindow {
    pub(super) fn tell_late(&mut self, now: Instant, cx: &mut Context<Self>) {
        let Some(queue) = cx.try_global::<Queue>() else {
            return;
        };
        if queue.ledger.left.is_empty() {
            return;
        }
        let mover = queue.mover.clone();
        let left = std::mem::take(&mut cx.global_mut::<Queue>().ledger.left);
        for mut one in left {
            let Some(subject) = self.late_subject(&one.entry) else {
                // Another window may have its host.
                if !expired(&one.entry) {
                    cx.global_mut::<Queue>().ledger.left.push(one);
                } else {
                    cx.global_mut::<Queue>().ledger.pen.remove(one.entry.id);
                }
                continue;
            };
            let first = !std::mem::replace(&mut one.shown, true);
            let quit = match &one.entry.stage {
                Stage::Asked => Some(None),
                Stage::Started { host } => Some(Some(host.clone())),
                // The person read the reason before Sheprd quit.
                Stage::Stayed { .. } | Stage::Arrived(_) => None,
            };
            if first && let Some(copy_on) = quit {
                let ending = Ending::Stayed(Reason::Quit { copy_on });
                cx.global_mut::<Queue>().show(subject.clone(), ending);
                cx.refresh_windows();
            }
            let next = self.tell_one_late(&mut one, &subject, now, &mover);
            let queue = cx.global_mut::<Queue>();
            match next {
                Next::Keep => queue.ledger.left.push(one),
                Next::Done(ending) => {
                    queue.ledger.pen.remove(one.entry.id);
                    if let Some(ending) = ending {
                        queue.show(subject, ending);
                        cx.refresh_windows();
                    }
                }
            }
        }
    }

    fn tell_one_late(
        &self,
        left: &mut Left,
        subject: &Subject,
        now: Instant,
        mover: &Arc<dyn Mover>,
    ) -> Next {
        let ended = |untold| match &left.entry.stage {
            Stage::Arrived(arrived) => Some(Ending::Moved(Moved {
                endpoint_id: arrived.endpoint.clone(),
                host: arrived.host.clone(),
                files: arrived.files,
                workspace: None,
                warnings: Vec::new(),
                untold,
            })),
            _ => None,
        };
        // Somebody may have gone on in any file or chat of the source since.
        // Two agents on one branch would work against each other, so which
        // copy goes on is the person's choice.
        if matches!(&left.entry.stage, Stage::Arrived(arrived) if !arrived.cleared) {
            return Next::Done(ended(Some(Untold::Unsure)));
        }
        if let Some(asking) = &left.asking {
            let heard = match asking.try_recv() {
                Err(TryRecvError::Empty) => return Next::Keep,
                Ok(heard) => heard,
                Err(TryRecvError::Disconnected) => false,
            };
            left.tries += 1;
            if heard {
                return Next::Done(ended(None));
            }
            left.asking = None;
            let wait = AGAIN.saturating_mul(1 << (left.tries - 1).min(8));
            left.after = Some(now + wait.min(AGAIN_MOST));
        }
        if expired(&left.entry) {
            return Next::Done(ended(Some(Untold::Failed)));
        }
        if now < *left.after.get_or_insert(now + FIRST) {
            return Next::Keep;
        }
        let there = match &left.entry.stage {
            Stage::Arrived(arrived) => match self.late_place(&arrived.endpoint) {
                Some(place) => Some(place),
                None => return Next::Keep,
            },
            _ => None,
        };
        let (mover, entry) = (mover.clone(), left.entry.clone());
        let here = subject.place.clone();
        let (sender, asking) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("auto-teleport-late".into())
            .spawn(move || {
                // The window may be gone by then.
                let _ = sender.send(tell(&*mover, &entry, &here, there));
            });
        if let Err(error) = started {
            tracing::warn!(%error, "Could not tell a chat how its automatic move ended");
        }
        // Without a thread this reads as a try that failed.
        left.asking = Some(asking);
        Next::Keep
    }

    /// The worktree as it was named, while this window has its host.
    fn late_subject(&self, entry: &Entry) -> Option<Subject> {
        let endpoint = self.endpoints.iter().find(|endpoint| {
            endpoint.enabled
                && endpoint.id == entry.endpoint
                && crate::browser::scope(endpoint) == entry.scope
        })?;
        Some(Subject {
            scope: entry.scope.clone(),
            place: Place {
                endpoint_id: entry.endpoint.clone(),
                label: entry.label.clone(),
                host: host_for(&endpoint.connection.target).ok()?,
            },
            workspace: entry.workspace.clone(),
            branch: entry.branch.clone(),
            repo_key: entry.repo_key.clone(),
            repo_label: entry.repo_label.clone(),
            asker: entry.asker.clone(),
        })
    }

    fn late_place(&self, id: &str) -> Option<Place> {
        let endpoint = self
            .endpoints
            .iter()
            .find(|endpoint| endpoint.enabled && endpoint.id == id)?;
        Some(Place {
            endpoint_id: endpoint.id.clone(),
            label: endpoint.label.clone(),
            host: host_for(&endpoint.connection.target).ok()?,
        })
    }
}

fn expired(entry: &Entry) -> bool {
    epoch().saturating_sub(entry.at) >= DAY.as_secs()
}

/// One try, on a thread of its own: whether the chat took the news.
fn tell(mover: &dyn Mover, entry: &Entry, here: &Place, there: Option<Place>) -> bool {
    let stayed = |reason: String| {
        let news = MoveNews::Stayed {
            host: entry.label.clone(),
            reason,
        };
        told(mover, here, &entry.asker, entry.id, &news)
    };
    match (&entry.stage, there) {
        (Stage::Asked, _) => stayed(Reason::Quit { copy_on: None }.for_agent()),
        (Stage::Started { host }, _) => {
            let copy_on = Some(host.clone());
            stayed(Reason::Quit { copy_on }.for_agent())
        }
        (Stage::Stayed { reason }, _) => stayed(reason.clone()),
        (Stage::Arrived(_), None) => false,
        (Stage::Arrived(arrived), Some(there)) => {
            let news = arrived.news(&entry.label);
            told(mover, &there, &arrived.chat, entry.id, &news)
        }
    }
}
