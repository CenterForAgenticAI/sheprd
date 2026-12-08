//! The note a new checkout gets naming the pull request or issue it was
//! made for, read from the dialog's pending row and written off the UI
//! thread once the checkout exists.

use super::Pending;
use crate::{
    SheprdWindow,
    repo_items::{self, Item},
};
use gpui::prelude::*;

impl SheprdWindow {
    /// Seeds the in-memory worktree origin cache for `endpoint_id` and writes
    /// `note` into `checkout` off the UI thread, reporting any failure. Shared
    /// by both Herdr 1 and Herdr 2 (kept) checkout creation paths.
    pub(crate) fn write_note(
        &mut self,
        endpoint_id: Option<String>,
        note: Note,
        checkout: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(endpoint_id) = endpoint_id {
            let saved = repo_items::SavedContext::from_item(&note.item, &note.origin);
            self.worktree_origins
                .insert(endpoint_id, checkout.clone(), Some(saved));
            cx.notify();
        }
        let Note { host, item, origin } = note;
        let write = cx
            .background_executor()
            .spawn(async move { repo_items::write_context(&host, &checkout, &item, &origin) });
        cx.spawn(async move |this, cx| {
            let result = write.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result {
                    this.local_error = Some(error.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The note the dialog's pending pull request or issue row leaves in its
    /// new checkout, read when the checkout is asked for so it can be
    /// written once the checkout exists, even after the dialog closed.
    pub(in crate::menu) fn worktree_note(&self) -> Option<Note> {
        let host = self.pr_origin()?;
        let source = self.menu.worktree.as_ref()?;
        let (Some(Pending::Item(item)), Some(origin)) = (&source.pending, &source.lookup.origin)
        else {
            return None;
        };
        Some(Note {
            host,
            item: item.clone(),
            origin: origin.clone(),
        })
    }
}

/// A pull request or issue note for a new checkout: who reads it, the item,
/// and the repository it is from.
#[derive(Debug)]
pub(crate) struct Note {
    host: crate::pull_request::Origin,
    item: Item,
    origin: repo_items::Origin,
}

#[cfg(test)]
impl Note {
    pub(crate) fn test(
        host: crate::pull_request::Origin,
        item: Item,
        origin: repo_items::Origin,
    ) -> Self {
        Self { host, item, origin }
    }
}
