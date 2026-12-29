//! The copy of the agents' signing key this computer keeps
//! (`crate::control::commit_key`), as the app asks about it and offers it.
//! No operation gives the key back. Blocking.

use crate::control::commit_key::{Error, Store, System};
use sheprd_client::link::{
    Refusal, RefusalKind,
    ops::{CommitKeyHeld, CommitKeyOffer, CommitKeyStanding},
};
use std::time::{SystemTime, UNIX_EPOCH};

fn store() -> Result<Store<System>, Refusal> {
    let dir = sheprd_client::commit_key::dir().ok_or_else(|| {
        Refusal::new(
            RefusalKind::Failed,
            "this computer's state folder is unknown",
        )
    })?;
    Ok(Store::new(dir, System::Agents))
}

pub(super) fn standing() -> Result<CommitKeyStanding, Refusal> {
    store()?.standing().map_err(|error| refusal(&error))
}

pub(super) fn take(offer: &CommitKeyOffer) -> Result<CommitKeyHeld, Refusal> {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX));
    store()?
        .take(offer, now_ms)
        .map_err(|error| refusal(&error))
}

fn refusal(error: &Error) -> Refusal {
    let kind = match error {
        Error::NotAKey => RefusalKind::BadRequest,
        _ => RefusalKind::Failed,
    };
    Refusal::new(kind, error.to_string())
}
