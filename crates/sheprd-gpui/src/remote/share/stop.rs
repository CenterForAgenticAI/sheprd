//! Stopping a share. Once asked for it runs to its end, whatever closes
//! meanwhile: a popover clicked away must not leave guests reading.
// i18n: migrated

use super::{BusyState, ShareBackend, ShareDialog, ShareOwner, live, made};
use crate::{
    SheprdWindow,
    i18n::fl,
    remote::supervisor::{Expiries, Supervisor},
    window::main_window::MainWindow,
};
use gpui::{App, Context, Global};
use sheprd_remote_control::control::{
    Request, Response,
    sharing::{HostRequest, HostResponse},
};
use std::{collections::BTreeSet, sync::atomic::AtomicBool};
use uuid::Uuid;

/// The shares being stopped and those that were, whichever window asked.
#[derive(Default)]
struct Stops {
    running: BTreeSet<Uuid>,
    /// Those stopped, until they would have expired: a list read before the
    /// stop may still answer with them.
    done: Expiries,
}

impl Global for Stops {}

impl ShareDialog {
    /// Settles what a host just listed, from when `since` shares were made,
    /// and tells the title bar.
    pub(super) fn note_listed(&mut self, listed: ShareOwner, since: u64, cx: &mut App) {
        self.add_made(since, cx);
        let done = &cx.default_global::<Stops>().done;
        self.active.retain(|entry| !done.contains_key(&entry.share));
        live::keep_listed(self, listed, cx);
        let of = |owner| -> Expiries {
            self.active
                .iter()
                .filter(|entry| self.active_owners.get(&entry.share) == Some(&owner))
                .map(|entry| (entry.share, entry.expires_ms))
                .collect()
        };
        let (here, elsewhere) = (of(ShareOwner::Local), of(ShareOwner::Delegated));
        Supervisor::set_pane_shares(cx, &self.share_key, here, elsewhere);
        self.show_stopping(cx);
    }

    /// Shows a stop asked for before this dialog opened, or in another window.
    fn show_stopping(&mut self, cx: &mut App) {
        let stopping = &cx.default_global::<Stops>().running;
        if self.busy == BusyState::Idle
            && self
                .active
                .iter()
                .any(|entry| stopping.contains(&entry.share))
        {
            self.busy = BusyState::Stopping;
        }
    }

    /// Lets go of a list being read, which predates what just changed.
    pub(super) fn drop_list(&mut self) {
        self._list_task = None;
        self.live.asking = false;
    }
}

impl SheprdWindow {
    pub(super) fn stop_share(&mut self, share: Uuid, cx: &mut Context<Self>) {
        let Some(dialog) = self.menu.remote_share.as_mut() else {
            return;
        };
        if dialog.busy != BusyState::Idle || cx.default_global::<Stops>().running.contains(&share) {
            return;
        }
        let share_key = dialog.share_key.clone();
        let expires_ms = dialog
            .active
            .iter()
            .find(|entry| entry.share == share)
            .map_or(0, |entry| entry.expires_ms);
        let owner = dialog.active_owners.get(&share).copied().unwrap_or(
            if matches!(dialog.backend, ShareBackend::Delegated { .. }) {
                ShareOwner::Delegated
            } else {
                ShareOwner::Local
            },
        );
        let unexpected = || crate::remote::Error::Unexpected.to_string();
        let revoke = match (&dialog.backend, owner) {
            (ShareBackend::Delegated { connect, .. }, ShareOwner::Delegated) => {
                let connect = connect.clone();
                let host_run = dialog.host_run;
                let request = HostRequest::Revoke { share, grant: None };
                cx.background_executor().spawn(async move {
                    // Its own flag: closing the dialog raises the dialog's.
                    match host_run(&connect, &request, &AtomicBool::new(false)) {
                        Ok(Some(HostResponse::Done)) => Ok(()),
                        Ok(Some(HostResponse::Error(error))) => Err(error.message),
                        Ok(None) => Err(fl!("remote-share-unavailable")),
                        Ok(_) => Err(unexpected()),
                        Err(error) => Err(error.to_string()),
                    }
                })
            }
            _ => {
                let Some(client) = dialog.client.clone() else {
                    dialog.error = Some(fl!("remote-share-unavailable"));
                    cx.notify();
                    return;
                };
                cx.background_executor().spawn(async move {
                    match client
                        .request(Request::ShareRevoke { share, grant: None })
                        .await
                    {
                        Ok(Response::Done) => Ok(()),
                        Ok(_) => Err(unexpected()),
                        Err(error) => Err(error.to_string()),
                    }
                })
            }
        };
        dialog.busy = BusyState::Stopping;
        dialog.error = None;
        cx.default_global::<Stops>().running.insert(share);
        cx.spawn(async move |this, cx| {
            let result = revoke.await;
            cx.update(|cx| {
                let stops = cx.default_global::<Stops>();
                stops.running.remove(&share);
                if result.is_ok() {
                    let now = crate::remote::now_ms();
                    stops.done.retain(|_, expires| *expires > now);
                    stops.done.insert(share, expires_ms);
                    live::forget(share, cx);
                    made::forget(share, cx);
                    Supervisor::share_stopped(cx, &share_key, share);
                }
                cx.refresh_windows();
                let windows = MainWindow::all(cx);
                let mut shown = false;
                for window in &windows {
                    shown |= window
                        .update(cx, |view, _, cx| {
                            view.share_stopped(&share_key, share, &result, cx)
                        })
                        .unwrap_or(false);
                }
                let Err(error) = result else {
                    return;
                };
                if shown {
                    return;
                }
                // Every dialog closed meanwhile: the window that asked says
                // so, or another when that closed too.
                let error = fl!(
                    "remote-share-stop-failed",
                    error = crate::notifications::safe_text(&error, 240)
                );
                let told = this.update(cx, |view, cx| {
                    view.local_error = Some(error.clone());
                    cx.notify();
                });
                if told.is_err()
                    && let Some(window) = windows.first()
                {
                    let _ = window.update(cx, |view, _, cx| {
                        view.local_error = Some(error);
                        cx.notify();
                    });
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Settles this window's dialog, if it shows the share's chat, once a
    /// stop asked for in any window ended. Returns whether it does.
    fn share_stopped(
        &mut self,
        share_key: &str,
        share: Uuid,
        result: &Result<(), String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(dialog) = self
            .menu
            .remote_share
            .as_mut()
            .filter(|dialog| dialog.share_key == share_key)
        else {
            return false;
        };
        // It may be creating a share, or stopping another.
        if dialog.busy == BusyState::Stopping {
            dialog.busy = BusyState::Idle;
        }
        match result {
            Ok(()) => {
                dialog.active.retain(|entry| entry.share != share);
                dialog.active_owners.remove(&share);
                if dialog
                    .created
                    .as_ref()
                    .is_some_and(|created| created.share.share == share)
                {
                    dialog.created = None;
                    dialog.copied = false;
                }
            }
            Err(error) => dialog.error = Some(error.clone()),
        }
        dialog.show_stopping(cx);
        cx.notify();
        true
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(super) mod tests;
