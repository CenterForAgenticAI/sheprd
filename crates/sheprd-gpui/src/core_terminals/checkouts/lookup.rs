//! Distinguish an unavailable checkout from a confirmed non-Git directory.

use super::{DEADLINE, in_parallel};
use sheprd_client::ConnectTarget;
use sheprd_remote::{
    teleport::Host,
    work::{Found, Identities, MAX_IDENTITIES, identities},
};
use sheprd_vcs::git::Identity;
use std::{sync::atomic::AtomicBool, time::Instant};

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

/// One answer for each of `folders`, in their order.
pub(super) fn remote(target: &ConnectTarget, folders: &[String]) -> Vec<Lookup> {
    let Ok(host) = Host::new(target) else {
        return folders.iter().map(|_| Lookup::Unavailable).collect();
    };
    ask(folders, |batch| {
        identities(&host, batch, DEADLINE, &AtomicBool::new(false))
    })
}

fn ask(folders: &[String], read: impl Fn(&[String]) -> Identities + Sync) -> Vec<Lookup> {
    let mut answers = Vec::with_capacity(folders.len());
    for batch in folders.chunks(MAX_IDENTITIES) {
        let Identities { found, error } = read(batch);
        let rest = batch.get(found.len()..).unwrap_or_default();
        answers.extend(found.into_iter().map(Lookup::from));
        // A folder that blocks, as on a dead mount, must not hide the ones
        // after it: ask each alone. Any other failure is the host's.
        if batch.len() > 1 && matches!(error, Some(sheprd_client::Error::ScriptTimeout)) {
            answers.extend(in_parallel(rest, |cwd| {
                read(std::slice::from_ref(cwd))
                    .found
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
