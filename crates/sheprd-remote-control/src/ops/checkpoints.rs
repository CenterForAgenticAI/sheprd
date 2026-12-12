//! Checkpoint operations: list, take, and restore a checkout's agent
//! checkpoints with the same scripts and refs the desktop's checkpoints
//! dialog uses (`sheprd_vcs::checkpoint::direct`). Blocking.

use sheprd_client::link::{
    Refusal, RefusalKind,
    ops::{Checkout, Checkpoint, CheckpointListing, CheckpointRestored, CheckpointTaken},
};
use sheprd_usage::Host;
use sheprd_vcs::{
    checkpoint::{self, direct},
    git::claim,
};

/// The longest label a checkpoint may be given.
pub(crate) const MAX_LABEL: usize = 200;

pub(crate) fn list(checkout: &Checkout) -> Result<CheckpointListing, Refusal> {
    let checkout = here(checkout)?;
    let checkpoints = direct::list(&checkout, direct::here).map_err(refusal)?;
    Ok(CheckpointListing {
        checkpoints: checkpoints.into_iter().map(listed).collect(),
    })
}

pub(crate) fn take(checkout: &Checkout, label: &str) -> Result<CheckpointTaken, Refusal> {
    if label.len() > MAX_LABEL || label.chars().any(char::is_control) {
        return Err(Refusal::new(
            RefusalKind::BadRequest,
            "a checkpoint label is one line of at most 200 bytes",
        ));
    }
    let _claim = claimed(checkout)?;
    let checkout = here(checkout)?;
    let id = direct::create(&checkout, label, direct::here).map_err(refusal)?;
    Ok(CheckpointTaken { id })
}

pub(crate) fn restore(checkout: &Checkout, id: &str) -> Result<CheckpointRestored, Refusal> {
    if !checkpoint::valid_id(id) {
        return Err(Refusal::new(
            RefusalKind::NotFound,
            "that checkpoint no longer exists",
        ));
    }
    let _claim = claimed(checkout)?;
    let checkout = here(checkout)?;
    direct::restore(&checkout, id, direct::here).map_err(refusal)?;
    Ok(CheckpointRestored {})
}

/// Claims the worktree that has `checkout`'s branch, as Commit and Push
/// claim it: a file lock in its Git folder, so this process and the
/// daemon, whichever runs the operation, never write it at once.
fn claimed(checkout: &Checkout) -> Result<claim::Claim, Refusal> {
    here(checkout)?;
    let resolved = claim::find(&checkout.repo_key, &checkout.branch).map_err(refusal)?;
    claim::claim(&resolved).map_err(refusal)
}

/// The checkout on this machine, when its names have checkpoints' form.
fn here(checkout: &Checkout) -> Result<checkpoint::Checkout, Refusal> {
    checkpoint::Checkout::new(Host::Local, &checkout.repo_key, Some(&checkout.branch)).ok_or_else(
        || {
            Refusal::new(
                RefusalKind::BadRequest,
                "that is not a checkout's repository and branch",
            )
        },
    )
}

fn listed(checkpoint: checkpoint::Checkpoint) -> Checkpoint {
    Checkpoint {
        id: checkpoint.id,
        created: checkpoint.created,
        label: checkpoint.label,
        branch: checkpoint.branch,
        files: checkpoint.diff.files,
        additions: checkpoint.diff.additions,
        deletions: checkpoint.diff.deletions,
    }
}

/// The checkpoint scripts' failure, as a refusal with their own words.
pub(crate) fn refusal(error: sheprd_vcs::Error) -> Refusal {
    use checkpoint::Error;
    let kind = match &error {
        sheprd_vcs::Error::Checkpoint(Error::Missing) => RefusalKind::NotFound,
        sheprd_vcs::Error::Checkpoint(
            Error::Branch | Error::Busy | Error::Checkout | Error::Unborn,
        ) => RefusalKind::Conflict,
        sheprd_vcs::Error::Checkpoint(Error::Claimed)
        | sheprd_vcs::Error::Git(sheprd_vcs::git::Error::Busy) => RefusalKind::Busy,
        sheprd_vcs::Error::Git(
            sheprd_vcs::git::Error::NotCheckout | sheprd_vcs::git::Error::OtherBranch { .. },
        ) => RefusalKind::Conflict,
        _ => RefusalKind::Failed,
    };
    Refusal::new(kind, error.to_string())
}
