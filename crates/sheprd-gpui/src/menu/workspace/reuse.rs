//! Reusing an existing checkout when Git refuses to check a branch out twice:
//! where its pull comes from and how the pull went. The checkout itself comes
//! from a fresh list (`creations/answer.rs`), never from a failure message.

use crate::{
    i18n::{Localize, fl},
    menu::worktree_source::Pending,
};

/// PR checkouts, especially forks, need not have a configured upstream.
pub(super) fn pull_remote(pending: Option<&Pending>) -> Option<(String, String)> {
    let Pending::Item(item) = pending? else {
        return None;
    };
    item.head.as_ref()?;
    let reference = if item.fork_owner.is_some() {
        format!("refs/pull/{}/head", item.number)
    } else {
        format!("refs/heads/{}", item.branch())
    };
    Some((item.remote.name().to_owned(), reference))
}

pub(super) fn pull_notice(result: crate::Result<()>) -> String {
    match result {
        Ok(()) => fl!("worktree-source-reused"),
        Err(error) => fl!("worktree-source-pull-failed", error = error.localize()),
    }
}

#[cfg(test)]
mod tests;
