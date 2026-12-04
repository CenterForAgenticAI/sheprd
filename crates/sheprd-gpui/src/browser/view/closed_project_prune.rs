//! Dropping retained Spaces rows for linked worktrees whose checkout is gone.
//!
//! A worktree removed outside the app, such as with `herdr worktree remove`,
//! or before this fix by merged cleanup, leaves a row that can never reopen.
//! Only this computer's folders are checked, off the UI thread.

use super::store;
use crate::{
    SheprdWindow,
    browser::{Scope, Store},
};
use gpui::Context;
use std::{io, path::Path};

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

/// The `paths` that no longer exist while their parent folder still does.
/// A parent that is missing or unreadable, as on an unmounted volume, keeps
/// the row: the checkout may come back. Blocking.
pub(super) fn removed_checkouts(paths: Vec<String>) -> Vec<String> {
    paths
        .into_iter()
        .filter(|path| {
            let path = Path::new(path);
            matches!(
                std::fs::symlink_metadata(path),
                Err(error) if error.kind() == io::ErrorKind::NotFound
            ) && path
                .parent()
                .and_then(|parent| std::fs::metadata(parent).ok())
                .is_some_and(|parent| parent.is_dir())
        })
        .collect()
}

#[cfg(test)]
mod tests;
