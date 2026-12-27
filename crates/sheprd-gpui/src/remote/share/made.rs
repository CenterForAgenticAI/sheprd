//! Shares just made, told to every window showing their chat, and kept over
//! any list whose reading began before them.
// i18n: migrated

use super::{ShareDialog, ShareOwner, live};
use crate::{remote::Supervisor, window::main_window::MainWindow};
use gpui::{App, Global};
use sheprd_remote_control::control::sharing::{ShareCard, ShareCreated, ShareSummary};
use std::collections::{BTreeMap, btree_map::Entry};
use uuid::Uuid;

struct One {
    /// Its place among the shares made since the app started.
    order: u64,
    owner: ShareOwner,
    share_key: String,
    summary: ShareSummary,
}

/// The shares made since the app started, until they stop or expire.
#[derive(Default)]
struct Made {
    count: u64,
    shares: BTreeMap<Uuid, One>,
}

impl Global for Made {}

/// How many shares were made so far: what a list read from now on includes.
pub(super) fn count(cx: &mut App) -> u64 {
    cx.default_global::<Made>().count
}

pub(super) fn forget(share: Uuid, cx: &mut App) {
    cx.default_global::<Made>().shares.remove(&share);
}

impl ShareDialog {
    /// Shows a share this dialog made, and tells the title bar and the other
    /// windows of it.
    pub(super) fn show_created(
        &mut self,
        created: ShareCreated,
        owner: ShareOwner,
        card: ShareCard,
        cx: &mut App,
    ) {
        let summary = created.share.clone();
        self.add(&summary, owner);
        self.drop_list();
        live::remember(&self.share_key, owner, &created, cx);
        Supervisor::share_started(
            cx,
            &self.share_key,
            summary.share,
            summary.expires_ms,
            owner == ShareOwner::Local,
        );
        let now = crate::remote::now_ms();
        let made = cx.default_global::<Made>();
        made.count += 1;
        made.shares.retain(|_, one| one.summary.expires_ms > now);
        made.shares.insert(
            summary.share,
            One {
                order: made.count,
                owner,
                share_key: self.share_key.clone(),
                summary: summary.clone(),
            },
        );
        self.created = Some(created);
        self.created_card = card;
        let share_key = self.share_key.clone();
        // This window is being updated now, so all are told after.
        cx.defer(move |cx| {
            for window in MainWindow::all(cx) {
                let _ = window.update(cx, |view, _, cx| {
                    if let Some(dialog) = view.menu.remote_share.as_mut()
                        && dialog.share_key == share_key
                    {
                        dialog.add(&summary, owner);
                        cx.notify();
                    }
                });
            }
        });
    }

    /// Adds the chat's shares made after a list `since` them began, which it
    /// may lack.
    pub(super) fn add_made(&mut self, since: u64, cx: &mut App) {
        for one in cx.default_global::<Made>().shares.values() {
            if one.order > since && one.share_key == self.share_key {
                self.add(&one.summary, one.owner);
            }
        }
    }

    fn add(&mut self, share: &ShareSummary, owner: ShareOwner) {
        if let Entry::Vacant(slot) = self.active_owners.entry(share.share) {
            slot.insert(owner);
            self.active.push(share.clone());
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
