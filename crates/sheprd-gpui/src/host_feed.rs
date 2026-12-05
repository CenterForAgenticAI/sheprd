//! One background worker per host for the whole app, however many windows
//! read it. System load and listening ports each keep a shell open on every
//! host they watch; a window of its own per host would open as many shells,
//! and take as many channels of the host's shared SSH connection, as there
//! are windows. Instead each window holds a [`Reader`] of the host's
//! [`Feed`]: the first reader starts the worker, every answer reaches every
//! reader, a reader joining late is handed the latest answer at once, and the
//! worker ends once the last reader is gone.

use crate::system_load::Stop;
use std::{
    collections::HashMap,
    hash::Hash,
    sync::{Arc, Mutex, PoisonError, Weak, mpsc},
    time::Instant,
};

/// A worker's answer, shared by every reader.
pub(crate) type Answer<T> = Arc<crate::Result<T>>;

/// The feeds of one kind of worker, by host.
pub(crate) struct Pool<K, T> {
    feeds: Mutex<HashMap<K, Weak<Feed<T>>>>,
}

impl<K, T> Default for Pool<K, T> {
    fn default() -> Self {
        Self {
            feeds: Mutex::new(HashMap::new()),
        }
    }
}

impl<K: Eq + Hash + Clone, T> Pool<K, T> {
    /// A reader of `key`'s feed, holding up to `capacity` answers it has not
    /// taken. When no worker feeds `key`, `start` is given a new feed to run
    /// one on, and returns false when it could not.
    pub(crate) fn read(
        &self,
        key: &K,
        capacity: usize,
        start: impl FnOnce(Arc<Feed<T>>) -> bool,
    ) -> Option<Reader<T>> {
        let mut feeds = self.feeds.lock().unwrap_or_else(PoisonError::into_inner);
        feeds.retain(|_, feed| feed.strong_count() > 0);
        if let Some(reader) = feeds
            .get(key)
            .and_then(Weak::upgrade)
            .and_then(|feed| Feed::join(&feed, capacity))
        {
            return Some(reader);
        }
        let feed = Arc::new(Feed {
            stop: Stop::default(),
            readers: Mutex::default(),
        });
        let reader = Feed::join(&feed, capacity)?;
        if !start(feed.clone()) {
            return None;
        }
        feeds.insert(key.clone(), Arc::downgrade(&feed));
        Some(reader)
    }

    /// How many hosts a worker feeds.
    #[cfg(test)]
    pub(crate) fn running(&self) -> usize {
        let feeds = self.feeds.lock().unwrap_or_else(PoisonError::into_inner);
        feeds
            .values()
            .filter_map(Weak::upgrade)
            .filter(|feed| !feed.stop.stopped())
            .count()
    }
}

/// What one host's worker answers, and who reads it.
pub(crate) struct Feed<T> {
    stop: Stop,
    readers: Mutex<Readers<T>>,
}

struct Readers<T> {
    next: u64,
    senders: Vec<(u64, mpsc::SyncSender<Answer<T>>)>,
    latest: Option<Answer<T>>,
}

impl<T> Default for Readers<T> {
    fn default() -> Self {
        Self {
            next: 0,
            senders: Vec::new(),
            latest: None,
        }
    }
}

impl<T> Feed<T> {
    fn readers(&self) -> std::sync::MutexGuard<'_, Readers<T>> {
        self.readers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A new reader, unless the feed was stopped: its worker is ending.
    fn join(feed: &Arc<Self>, capacity: usize) -> Option<Reader<T>> {
        let mut readers = feed.readers();
        if feed.stop.stopped() {
            return None;
        }
        let (sender, results) = mpsc::sync_channel(capacity.max(1));
        if let Some(latest) = &readers.latest {
            let _ = sender.try_send(latest.clone());
        }
        let id = readers.next;
        readers.next += 1;
        readers.senders.push((id, sender));
        Some(Reader {
            feed: feed.clone(),
            id,
            results,
        })
    }

    /// Hands `answer` to every reader; one that is behind takes the next.
    /// False once no reader is left, when the worker should end.
    pub(crate) fn publish(&self, answer: crate::Result<T>) -> bool {
        let answer = Arc::new(answer);
        let mut readers = self.readers();
        readers.latest = Some(answer.clone());
        readers.senders.retain(|(_, sender)| {
            !matches!(
                sender.try_send(answer.clone()),
                Err(mpsc::TrySendError::Disconnected(_))
            )
        });
        !readers.senders.is_empty()
    }

    /// Waits until `due`; false once the last reader is gone.
    pub(crate) fn wait(&self, due: Instant) -> bool {
        self.stop.wait(due)
    }
}

/// One window's view of a host's feed. Dropping it leaves the feed, and the
/// last reader leaving stops the worker after its current step.
pub(crate) struct Reader<T> {
    feed: Arc<Feed<T>>,
    id: u64,
    results: mpsc::Receiver<Answer<T>>,
}

impl<T> Reader<T> {
    pub(crate) fn try_recv(&self) -> Result<Answer<T>, mpsc::TryRecvError> {
        self.results.try_recv()
    }

    /// Whether `other` reads the same worker.
    #[cfg(test)]
    pub(crate) fn shares(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.feed, &other.feed)
    }
}

impl<T> Drop for Reader<T> {
    fn drop(&mut self) {
        let mut readers = self.feed.readers();
        readers.senders.retain(|(id, _)| *id != self.id);
        // Stopped under the lock, so a reader joining now finds it stopped
        // and starts another worker rather than one that is ending.
        if readers.senders.is_empty() {
            self.feed.stop.stop();
        }
    }
}

#[cfg(test)]
mod tests;
