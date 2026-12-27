//! Distinguish an unavailable checkout from a confirmed non-Git directory.

use super::{DEADLINE, MAX_PROBE_WORKERS, in_parallel};
use sheprd_client::ConnectTarget;
use sheprd_remote::{
    teleport::Host,
    work::{Found, Identities, MAX_IDENTITIES, identities},
};
use sheprd_vcs::git::Identity;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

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

/// One answer for each of `folders`, in their order, and whether the host
/// kept answering. Blocked folders can use up the time before the last ones
/// are asked, so each refresh passes another `first` to start from and every
/// folder gets its turn.
pub(super) fn remote(
    target: &ConnectTarget,
    folders: &[String],
    first: usize,
    deadline: Instant,
) -> (Vec<Lookup>, bool) {
    let Ok(host) = Host::new(target) else {
        return (folders.iter().map(|_| Lookup::Unavailable).collect(), false);
    };
    ask_from(first, folders, |batch| {
        identities(&host, batch, DEADLINE, deadline)
    })
}

/// [`ask`], starting with folder `first` and wrapping around.
fn ask_from(
    first: usize,
    folders: &[String],
    read: impl Fn(&[String]) -> Identities + Sync,
) -> (Vec<Lookup>, bool) {
    let first = first % folders.len().max(1);
    let mut turned = folders.to_vec();
    turned.rotate_left(first);
    let (mut answers, answering) = ask(&turned, read);
    answers.rotate_right(first);
    (answers, answering)
}

/// A folder that blocks, as on a dead mount, is passed over and the ones
/// after it are asked together again, in a few parts at a time so that
/// several blocked ones do not wait for each other.
fn ask(folders: &[String], read: impl Fn(&[String]) -> Identities + Sync) -> (Vec<Lookup>, bool) {
    let host = Asking {
        failed: AtomicBool::new(false),
        read,
    };
    let mut answers = host.answers(folders, true);
    let rest = folders.get(answers.len()..).unwrap_or_default();
    let part = rest.len().div_ceil(MAX_PROBE_WORKERS).max(1);
    let parts: Vec<_> = rest.chunks(part).collect();
    answers.extend(
        in_parallel(&parts, |part| host.answers(part, false))
            .into_iter()
            .flatten(),
    );
    (answers, !host.failed.into_inner())
}

/// One refresh's questions to a host.
struct Asking<R> {
    /// The host itself failed, so it is asked nothing more.
    failed: AtomicBool,
    read: R,
}

impl<R: Fn(&[String]) -> Identities> Asking<R> {
    /// The answers for `folders` in their order: all of them, or those up to
    /// and including the first blocked one.
    fn answers(&self, folders: &[String], to_blocked: bool) -> Vec<Lookup> {
        let mut answers = Vec::with_capacity(folders.len());
        while answers.len() < folders.len() {
            if self.failed.load(Ordering::Acquire) {
                answers.resize_with(folders.len(), || Lookup::Unavailable);
                break;
            }
            let rest = &folders[answers.len()..];
            let batch = &rest[..rest.len().min(MAX_IDENTITIES)];
            let Identities {
                found,
                ready,
                error,
            } = (self.read)(batch);
            let short = found.len() < batch.len();
            answers.extend(found.into_iter().map(Lookup::from));
            match error {
                Some(sheprd_client::Error::ScriptTimeout) if ready => {
                    if short {
                        // The script stopped at this folder.
                        answers.push(Lookup::Unavailable);
                        if to_blocked {
                            break;
                        }
                    }
                }
                // The script answers every folder, so a short answer is not
                // its own.
                None if !short => {}
                _ => self.failed.store(true, Ordering::Release),
            }
        }
        answers
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "tests/lookup.rs"]
mod tests;
