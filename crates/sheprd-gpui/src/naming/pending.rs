//! Names scripts asked of Herdr 1 that its snapshot does not show yet.
use gpui::Global;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// How long a name asked of Herdr 1 stands in for its snapshot's.
const PENDING: Duration = Duration::from_secs(5);
/// The most names remembered of one space while its renames are pending.
const MAX_KNOWN: usize = 16;

/// A Herdr 1 workspace of one daemon run.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct HerdrSpace {
    pub(crate) endpoint: String,
    pub(crate) boot_id: String,
    pub(crate) workspace: String,
}

/// Names asked of Herdr 1 that its snapshot may not show yet. They are kept so a command right after another builds on it.
#[derive(Default)]
pub(crate) struct PendingNames(HashMap<HerdrSpace, Asked>);

impl Global for PendingNames {}

struct Asked {
    at: Instant,
    /// The names the snapshot may show until the last request lands. Any
    /// other one came from somebody else since, and stands.
    known: Vec<String>,
    latest: String,
}

impl PendingNames {
    pub(crate) fn name(&self, key: &HerdrSpace, shown: &str) -> Option<String> {
        self.0
            .get(key)
            .filter(|asked| {
                asked.at.elapsed() < PENDING && asked.known.iter().any(|name| name == shown)
            })
            .map(|asked| asked.latest.clone())
    }

    /// Forgets the names asked of `key`: a person renamed it in the app.
    pub(super) fn forget(&mut self, key: &HerdrSpace) {
        self.0.remove(key);
    }

    pub(super) fn asked(&mut self, key: HerdrSpace, shown: String, label: String) {
        self.0.retain(|_, asked| asked.at.elapsed() < PENDING);
        let asked = self.0.entry(key).or_insert_with(|| Asked {
            at: Instant::now(),
            known: Vec::new(),
            latest: String::new(),
        });
        asked.at = Instant::now();
        for name in [shown, label.clone()] {
            if !asked.known.contains(&name) {
                asked.known.push(name);
            }
        }
        let extra = asked.known.len().saturating_sub(MAX_KNOWN);
        asked.known.drain(..extra);
        asked.latest = label;
    }
}
