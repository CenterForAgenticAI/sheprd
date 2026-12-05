//! Dropping retained Spaces rows for linked worktrees whose checkout is gone.
//!
//! A worktree removed outside the app, such as with `herdr worktree remove`,
//! or by merged cleanup before it suppressed its rows, leaves a row that can
//! never reopen.
//! Only this computer's folders are checked, off the UI thread.

use super::store;
use crate::{
    SheprdWindow,
    browser::{Scope, Store},
};
use gpui::Context;
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
};

impl SheprdWindow {
    /// Checks `scope`'s retained linked worktrees in the background and
    /// forgets those whose folder was removed.
    pub(super) fn prune_removed_closed_projects(&self, scope: &Scope, cx: &mut Context<Self>) {
        let paths = store(cx)
            .map(|store| store.closed_linked_worktree_paths(scope))
            .unwrap_or_default();
        if paths.is_empty() {
            return;
        }
        let removed = cx
            .background_executor()
            .spawn(async move { removed_checkouts(paths) });
        let scope = scope.clone();
        cx.spawn(async move |this, cx| {
            let removed = removed.await;
            if removed.is_empty() {
                return;
            }
            let _ = this.update(cx, |_, cx| {
                if Store::update(cx, |store| {
                    store.forget_removed_closed_worktrees(&scope, &removed)
                }) {
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

/// Registrations read from one repository, so a huge `worktrees` folder
/// cannot stall the check.
const MAX_REGISTRATIONS: usize = 4096;
/// The most read of one registration's `gitdir` file, a path and a newline.
const MAX_GITDIR_BYTES: u64 = 8 * 1024;

/// The folders of `worktrees`, each a `(folder, repository key)` pair, whose
/// checkout was removed. The folder may be below the checkout's root, so a
/// removal is judged from the repository rather than the folder's parent:
/// the folder is gone, the repository's Git directory is still there, and no
/// linked worktree registered in it contains the folder. A repository that
/// is missing, as on an unmounted volume, or a checkout Git still lists keeps
/// its row. Blocking.
pub(super) fn removed_checkouts(worktrees: Vec<(String, String)>) -> Vec<String> {
    worktrees
        .into_iter()
        .filter(|(folder, key)| {
            let (folder, key) = (Path::new(folder), Path::new(key));
            folder.is_absolute()
                && key.is_absolute()
                && matches!(
                    std::fs::symlink_metadata(folder),
                    Err(error) if error.kind() == io::ErrorKind::NotFound
                )
                && std::fs::metadata(key).is_ok_and(|key| key.is_dir())
                && registered_checkouts(key)
                    .is_some_and(|checkouts| !checkouts.iter().any(|root| folder.starts_with(root)))
        })
        .map(|(folder, _)| folder)
        .collect()
}

/// The checkout roots of the linked worktrees registered in Git directory
/// `key`, or `None` when they cannot all be read.
fn registered_checkouts(key: &Path) -> Option<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(key.join("worktrees")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    let mut roots = Vec::new();
    for (index, entry) in entries.enumerate() {
        if index == MAX_REGISTRATIONS {
            return None;
        }
        let mut gitdir = String::new();
        let file = std::fs::File::open(entry.ok()?.path().join("gitdir"));
        match file {
            Ok(file) => {
                file.take(MAX_GITDIR_BYTES)
                    .read_to_string(&mut gitdir)
                    .ok()?;
            }
            // A registration Git is still writing, or a stray folder.
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return None,
        }
        // `gitdir` names the checkout's `.git` file.
        if let Some(root) = Path::new(gitdir.trim_end()).parent() {
            roots.push(root.to_path_buf());
        }
    }
    Some(roots)
}

#[cfg(test)]
mod tests;
