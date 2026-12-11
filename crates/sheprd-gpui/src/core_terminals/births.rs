//! When this computer's linked worktrees were made, read on a worker thread
//! for the sidebar's order ([`crate::session_model::Births`]). A linked
//! worktree's `.git` file is written once, when Git adds the worktree, so
//! its file times stand for the worktree's. Asked once per folder: a
//! worktree is made only once.

use crate::session_model::Births;
use sheprd_session::Session;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::mpsc,
    time::SystemTime,
};

/// The most folders one batch reads, so a host with very many worktrees
/// spreads them over several ticks.
const BATCH: usize = 64;

/// Each folder of a batch, with when its worktree was made, if readable.
type Batch = Vec<(String, Option<SystemTime>)>;

/// What the folders answered, and the batch being read.
#[derive(Default)]
pub(super) struct Poller {
    /// `None` for a folder whose time cannot be read, asked no more.
    known: HashMap<String, Option<SystemTime>>,
    asking: Option<mpsc::Receiver<Batch>>,
    births: Births,
}

impl Poller {
    pub(super) fn births(&self) -> Births {
        self.births.clone()
    }

    /// Takes a finished batch and starts the next for folders never asked.
    /// Whether the times known changed.
    pub(super) fn poll(&mut self, folders: Vec<String>) -> bool {
        let mut changed = false;
        if let Some(asking) = &self.asking {
            match asking.try_recv() {
                Ok(answers) => {
                    self.known.extend(answers);
                    self.asking = None;
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => self.asking = None,
            }
        }
        let before = self.known.len();
        self.known.retain(|cwd, _| folders.contains(cwd));
        changed |= self.known.len() != before;
        if changed {
            self.births = Births::new(
                self.known
                    .iter()
                    .filter_map(|(cwd, born)| Some((cwd.clone(), (*born)?)))
                    .collect(),
            );
        }
        let unasked: Vec<String> = folders
            .into_iter()
            .filter(|cwd| !self.known.contains_key(cwd))
            .take(BATCH)
            .collect();
        if unasked.is_empty() {
            return changed;
        }
        let (send, receive) = mpsc::sync_channel(1);
        let started = std::thread::Builder::new()
            .name("worktree-births".into())
            .spawn(move || {
                let answers = unasked
                    .into_iter()
                    .map(|cwd| {
                        let born = born(Path::new(&cwd));
                        (cwd, born)
                    })
                    .collect();
                let _ = send.send(answers);
            });
        if started.is_ok() {
            self.asking = Some(receive);
        }
        changed
    }
}

/// When the linked worktree holding `folder` was made: the time of the
/// nearest `.git` above it, when that is a file, as a linked worktree's is.
pub(super) fn born(folder: &Path) -> Option<SystemTime> {
    let git = folder
        .ancestors()
        .map(|dir| dir.join(".git"))
        .find_map(|git| std::fs::symlink_metadata(git).ok())?;
    if !git.is_file() {
        return None;
    }
    git.created().or_else(|_| git.modified()).ok()
}

/// The folders whose times order the merged list: linked worktrees of the
/// repositories both `herdr_1` and `core` hold one of. Sorted.
pub(super) fn folders(herdr_1: Option<&Session>, core: &Session) -> Vec<String> {
    let linked = |session: &Session| -> HashSet<String> {
        session
            .workspaces
            .iter()
            .filter_map(|workspace| workspace.worktree.as_ref())
            .filter(|tree| tree.linked)
            .map(|tree| tree.key.clone())
            .collect()
    };
    let Some(herdr_1) = herdr_1 else {
        return Vec::new();
    };
    let both: HashSet<String> = linked(herdr_1)
        .intersection(&linked(core))
        .cloned()
        .collect();
    let mut folders: Vec<String> = herdr_1
        .workspaces
        .iter()
        .chain(&core.workspaces)
        .filter(|workspace| {
            workspace
                .worktree
                .as_ref()
                .is_some_and(|tree| tree.linked && both.contains(&tree.key))
        })
        .map(|workspace| workspace.cwd.clone())
        .collect();
    folders.sort();
    folders.dedup();
    folders
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
