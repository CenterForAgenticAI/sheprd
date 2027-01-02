//! Lookups have no PR number until GitHub resolves their branch. Track both
//! the local checkout and the canonical PR so a write also fences aliases.
//! The UI never opens the cache or waits for the network to mark a change.
use super::{Id, Reads, now};
use crate::pull_request::{Input, Origin};
use std::{
    collections::HashMap,
    hash::{BuildHasher, Hash, RandomState},
    sync::{LazyLock, Mutex},
};

// Store just process-local fingerprints, not checkout paths or credentials.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Mark {
    Checkout(u64),
    Pull(u64),
    Account(Id),
}

fn fingerprint(value: impl Hash) -> u64 {
    static HASH: LazyLock<RandomState> = LazyLock::new(RandomState::new);
    HASH.hash_one(value)
}

impl Mark {
    pub(super) fn checkout(origin: &Origin, input: &Input) -> Self {
        Self::Checkout(fingerprint((origin, input)))
    }

    pub(super) fn pull(url: &str) -> Self {
        Self::Pull(fingerprint(url.to_ascii_lowercase()))
    }

    pub(super) fn invalidate(self) {
        let mut changes = CHANGES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        changes.record(self, now().0.saturating_add(1));
    }
}

#[derive(Default)]
struct Changes {
    cutoffs: HashMap<Mark, i64>,
    floor: i64,
}

impl Changes {
    fn record(&mut self, mark: Mark, at: i64) {
        const CAPACITY: usize = 2048;
        if self.cutoffs.len() >= CAPACITY
            && !self.cutoffs.contains_key(&mark)
            && let Some((&oldest, &at)) = self.cutoffs.iter().min_by_key(|(_, t)| **t)
        {
            // Never accept data older than an evicted fence.
            self.floor = self.floor.max(at);
            self.cutoffs.remove(&oldest);
        }
        let cutoff = self.cutoffs.entry(mark).or_default();
        *cutoff = (*cutoff).max(at);
    }
}

static CHANGES: LazyLock<Mutex<Changes>> = LazyLock::new(Mutex::default);

pub(in crate::pull_request) fn invalidate_checkout(origin: &Origin, input: &Input) {
    if super::SEND.get().is_some() {
        Mark::checkout(origin, input).invalidate();
    }
}

/// A confirmed write or webhook for one PR leaves other snapshots usable.
pub fn invalidate_pull(url: &str) {
    if super::SEND.get().is_some() {
        Mark::pull(url).invalidate();
    }
}

impl Reads<'_> {
    pub(super) fn bind(&mut self, id: Id, mark: Mark) {
        let marks = self.marks.entry(id).or_default();
        if !marks.contains(&mark) {
            marks.push(mark);
        }
    }

    pub(super) fn cutoff(&self, id: &Id) -> i64 {
        let changes = CHANGES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.marks
            .get(id)
            .into_iter()
            .flatten()
            .chain([&Mark::Account(self.keys.account)])
            .filter_map(|key| changes.cutoffs.get(key))
            .copied()
            .max()
            .unwrap_or_default()
            .max(changes.floor)
    }
}

pub(super) fn pull_changed(url: &str, observed: i64) -> bool {
    let mark = Mark::pull(url);
    let changes = CHANGES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    changes.cutoffs.get(&mark).is_some_and(|&at| observed < at)
}
