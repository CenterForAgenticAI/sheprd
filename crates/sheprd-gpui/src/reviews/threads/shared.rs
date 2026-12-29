//! Greptile's review threads as last read from GitHub, one answer per pull
//! request for every window and chat that shows its findings: chats often
//! name the same pull requests, and each used to read all of theirs.

use super::Thread;
use sheprd_chat_protocol::github_calls::Pace;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// How long an answer about an open pull request stands. A change GitHub
/// counts, or a new commit, is a new [`Need::revision`] and read at once.
const EVERY: Duration = Duration::from_secs(5 * 60);
/// The same while nudges say when it was reviewed.
const COVERED: Duration = Duration::from_secs(15 * 60);
/// The same once it merged or closed.
const SETTLED: Duration = Duration::from_secs(60 * 60);
/// The same while its counts are unknown here, so nothing tells of a change.
const UNKNOWN: Duration = Duration::from_secs(180);
/// Pull requests kept; the least recently asked about goes first.
const MAX_KEPT: usize = 64;

/// The app's one set of threads.
pub(in crate::reviews) static THREADS: LazyLock<Shared> = LazyLock::new(Shared::default);

/// The head commit, and the threads GitHub counts and those unresolved.
pub(in crate::reviews) type Revision = (String, u64, u64);

/// How fresh the threads of one pull request have to be.
#[derive(Clone, Debug)]
pub(in crate::reviews) struct Need {
    revision: Option<Revision>,
    within: Duration,
}

impl Need {
    pub(in crate::reviews) fn new(
        revision: Option<Revision>,
        settled: bool,
        covered: bool,
    ) -> Self {
        let within = match (&revision, settled, covered) {
            (None, ..) => UNKNOWN,
            (_, true, _) => SETTLED,
            (_, _, true) => COVERED,
            _ => EVERY,
        };
        Self { revision, within }
    }
}

struct Kept {
    revision: Option<Revision>,
    asked: Instant,
    threads: Arc<Vec<Thread>>,
}

/// Locked while its pull request is read, so others wait for that answer.
type Slot = Arc<Mutex<Option<Kept>>>;

#[derive(Default)]
struct Slots {
    /// By account, repository (lowercase), and number.
    slots: HashMap<(String, String, u64), (Slot, Instant)>,
    /// Those a nudge or a person said changed, and when.
    stale: HashMap<(String, u64), Instant>,
    /// The last nudge taken, as every window passes on each.
    nudged: u64,
}

#[derive(Default)]
pub(in crate::reviews) struct Shared(Mutex<Slots>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    /// The threads of `repo`'s pull request `number` as `account` sees them:
    /// the last answer when it is as fresh as `need` asks, else what `read`
    /// finds. Waits while another asks the same, so call it off the UI
    /// thread. `None` when they could not be read.
    pub(super) fn ask(
        &self,
        account: &str,
        (repo, number): (&str, u64),
        need: &Need,
        pace: Pace,
        read: impl FnOnce() -> Option<Vec<Thread>>,
    ) -> Option<Arc<Vec<Thread>>> {
        let repo = repo.to_ascii_lowercase();
        let slot = lock(&self.0).slot((account.to_owned(), repo.clone(), number));
        let mut kept = lock(&slot);
        // After the wait: a change may have been told of meanwhile.
        let stale = lock(&self.0).stale.get(&(repo, number)).copied();
        if let Some(kept) = kept.as_ref() {
            // While GitHub refuses, the last answer is the best there is.
            let fresh = kept.revision == need.revision
                && kept.asked.elapsed() < need.within.mul_f32(pace.stretch)
                && stale.is_none_or(|at| kept.asked > at);
            if fresh || pace.refused.is_some() {
                return Some(kept.threads.clone());
            }
        }
        if pace.refused.is_some() {
            return None;
        }
        let asked = Instant::now();
        let threads = Arc::new(read()?);
        *kept = Some(Kept {
            revision: need.revision.clone(),
            asked,
            threads: threads.clone(),
        });
        Some(threads)
    }

    /// Nudge number `seq` says `repo`'s pull request `number` was reviewed.
    pub(in crate::reviews) fn nudge(&self, seq: u64, repo: &str, number: u64) {
        let mut slots = lock(&self.0);
        if seq > slots.nudged {
            slots.nudged = seq;
            slots.outdate(repo, number);
        }
    }

    /// Has `repo`'s pull request `number` read again when next asked about.
    pub(in crate::reviews) fn forget(&self, repo: &str, number: u64) {
        lock(&self.0).outdate(repo, number);
    }
}

impl Slots {
    fn slot(&mut self, key: (String, String, u64)) -> Slot {
        if !self.slots.contains_key(&key)
            && self.slots.len() >= MAX_KEPT
            && let Some(oldest) = self
                .slots
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(key, _)| key.clone())
        {
            self.slots.remove(&oldest);
        }
        let (slot, used) = self
            .slots
            .entry(key)
            .or_insert_with(|| (Slot::default(), Instant::now()));
        *used = Instant::now();
        slot.clone()
    }

    fn outdate(&mut self, repo: &str, number: u64) {
        // No answer kept is older than the longest one stands, slowed.
        self.stale
            .retain(|_, at| at.elapsed() < SETTLED.saturating_mul(8));
        self.stale
            .insert((repo.to_ascii_lowercase(), number), Instant::now());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn need(threads: u64) -> Need {
        Need::new(Some(("abc".into(), threads, 1)), false, false)
    }

    #[test]
    fn chats_share_one_read_until_the_pull_request_changes() {
        let shared = Shared::default();
        let reads = Cell::new(0);
        let ask = |account: &str, need: &Need, pace: Pace| {
            shared
                .ask(account, ("O/r", 7), need, pace, || {
                    reads.set(reads.get() + 1);
                    Some(Vec::new())
                })
                .is_some()
        };
        let pace = Pace::default();
        assert!(ask("maya", &need(1), pace) && ask("maya", &need(1), pace));
        assert_eq!(reads.get(), 1);
        // GitHub counts another thread, or another account asks.
        assert!(ask("maya", &need(2), pace) && ask("sam", &need(2), pace));
        assert_eq!(reads.get(), 3);
        // A review came; every window tells of it once.
        shared.nudge(4, "o/R", 7);
        assert!(ask("maya", &need(2), pace));
        shared.nudge(4, "o/r", 7);
        assert!(ask("maya", &need(2), pace));
        assert_eq!(reads.get(), 4);
        shared.forget("o/r", 7);
        let refused = Pace {
            refused: Some(Duration::from_secs(60)),
            ..pace
        };
        assert!(ask("maya", &need(3), refused), "the last answer, unasked");
        assert!(!ask("ines", &need(3), refused));
        assert_eq!(reads.get(), 4);
        assert!(ask("maya", &need(3), pace));
        assert_eq!(reads.get(), 5);
    }

    #[test]
    fn a_failed_read_is_not_kept() {
        let shared = Shared::default();
        let ask = |found| {
            shared
                .ask("maya", ("o/r", 7), &need(1), Pace::default(), || found)
                .is_some()
        };
        assert!(!ask(None));
        assert!(ask(Some(Vec::new())));
        assert!(ask(None), "kept from the last read");
    }

    #[test]
    fn the_least_recently_asked_about_makes_room() {
        let shared = Shared::default();
        for number in 0..=MAX_KEPT as u64 {
            shared.ask("maya", ("o/r", number), &need(1), Pace::default(), || {
                Some(Vec::new())
            });
        }
        let slots = lock(&shared.0);
        assert_eq!(slots.slots.len(), MAX_KEPT);
        assert!(!slots.slots.contains_key(&("maya".into(), "o/r".into(), 0)));
    }
}
