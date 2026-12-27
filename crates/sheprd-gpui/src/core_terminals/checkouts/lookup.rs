//! Distinguish an unavailable checkout from a confirmed non-Git directory.

use super::{DEADLINE, in_parallel};
use sheprd_client::ConnectTarget;
use sheprd_remote::{
    teleport::Host,
    work::{Found, Identities, MAX_IDENTITIES, identities},
};
use sheprd_vcs::git::Identity;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// The longest one refresh may keep a host's worker, however many folders it
/// has and whatever the host sends.
const HOST_DEADLINE: Duration = Duration::from_secs(30);

pub(super) enum Lookup {
    Ready(Option<Identity>),
    Unavailable,
}

impl From<Found> for Lookup {
    fn from(found: Found) -> Self {
        match found {
            Found::Checkout(identity) => Self::Ready(Some(identity)),
            Found::Outside => Self::Ready(None),
            Found::Unavailable => Self::Unavailable,
        }
    }
}

pub(super) fn local(cwd: &str, deadline: Instant) -> Lookup {
    match sheprd_vcs::git::identity(cwd, deadline, &|| false) {
        Ok(identity) => Lookup::Ready(identity),
        Err(_) => Lookup::Unavailable,
    }
}

/// One answer for each of `folders`, in their order. Blocked folders can use
/// up the time before the last ones are asked, so each refresh passes another
/// `first` to start from and every folder gets its turn.
pub(super) fn remote(target: &ConnectTarget, folders: &[String], first: usize) -> Vec<Lookup> {
    let Ok(host) = Host::new(target) else {
        return folders.iter().map(|_| Lookup::Unavailable).collect();
    };
    let deadline = Instant::now() + HOST_DEADLINE;
    ask_from(first, folders, |batch| {
        identities(&host, batch, DEADLINE, deadline)
    })
}

/// [`ask`], starting with folder `first` and wrapping around.
fn ask_from(
    first: usize,
    folders: &[String],
    read: impl Fn(&[String]) -> Identities + Sync,
) -> Vec<Lookup> {
    let first = first % folders.len().max(1);
    let mut turned = folders.to_vec();
    turned.rotate_left(first);
    let mut answers = ask(&turned, read);
    answers.rotate_right(first);
    answers
}

fn ask(folders: &[String], read: impl Fn(&[String]) -> Identities + Sync) -> Vec<Lookup> {
    // A folder that blocks, as on a dead mount, must not hide the ones after
    // it. Any other failure is the host's: it is not asked again.
    let failed = AtomicBool::new(false);
    let read = |batch: &[String]| {
        if failed.load(Ordering::Acquire) {
            return Vec::new();
        }
        let Identities { found, error } = read(batch);
        let host_failed = match error {
            // The script answers every folder, so a short answer is not its own.
            None => found.len() < batch.len(),
            Some(sheprd_client::Error::ScriptTimeout) => false,
            Some(_) => true,
        };
        if host_failed {
            failed.store(true, Ordering::Release);
        }
        found
    };
    let mut answers = Vec::with_capacity(folders.len());
    for batch in folders.chunks(MAX_IDENTITIES) {
        let found = read(batch);
        let rest = batch.get(found.len()..).unwrap_or_default();
        answers.extend(found.into_iter().map(Lookup::from));
        if batch.len() > 1 {
            answers.extend(in_parallel(rest, |cwd| {
                read(std::slice::from_ref(cwd))
                    .pop()
                    .map_or(Lookup::Unavailable, Lookup::from)
            }));
        } else {
            answers.extend(rest.iter().map(|_| Lookup::Unavailable));
        }
    }
    answers
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "tests/lookup.rs"]
mod tests;
