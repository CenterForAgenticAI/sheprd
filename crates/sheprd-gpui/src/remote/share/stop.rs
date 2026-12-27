//! Stopping a share. Once asked for it runs to its end, whatever closes
//! meanwhile: a popover clicked away must not leave guests reading.
// i18n: migrated

use super::{BusyState, ShareBackend, ShareDialog, ShareOwner, live};
use crate::{SheprdWindow, i18n::fl, remote::Supervisor};
use gpui::{App, Context, Global};
use sheprd_remote_control::control::{
    Request, Response,
    sharing::{HostRequest, HostResponse},
};
use std::{collections::BTreeSet, sync::atomic::AtomicBool};
use uuid::Uuid;

/// The shares being stopped now, whichever window asked.
#[derive(Default)]
struct Stopping(BTreeSet<Uuid>);

impl Global for Stopping {}

/// When the last shares of the dialog's chat expire: those this computer's
/// daemon hosts, then those another's does.
type Expiries = (Option<u64>, Option<u64>);

impl ShareDialog {
    fn expiries(&self, without: Option<Uuid>) -> Expiries {
        let latest = |owner| {
            self.active
                .iter()
                .filter(|entry| Some(entry.share) != without)
                .filter(|entry| self.active_owners.get(&entry.share) == Some(&owner))
                .map(|entry| entry.expires_ms)
                .max()
        };
        (latest(ShareOwner::Local), latest(ShareOwner::Delegated))
    }

    /// Tells the title bar what the dialog knows is shared, and shows a stop
    /// asked for before this dialog opened.
    pub(super) fn note_active(&mut self, cx: &mut App) {
        let (here, elsewhere) = self.expiries(None);
        Supervisor::set_pane_shares(cx, &self.share_key, here, elsewhere);
        let stopping = &cx.default_global::<Stopping>().0;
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
        if dialog.busy != BusyState::Idle || cx.default_global::<Stopping>().0.contains(&share) {
            return;
        }
        let share_key = dialog.share_key.clone();
        let rest = dialog.expiries(Some(share));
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
        cx.default_global::<Stopping>().0.insert(share);
        cx.spawn(async move |this, cx| {
            let result = revoke.await;
            cx.update(|cx| {
                cx.default_global::<Stopping>().0.remove(&share);
                if result.is_ok() {
                    live::forget(share, cx);
                    Supervisor::set_pane_shares(cx, &share_key, rest.0, rest.1);
                }
                cx.refresh_windows();
            });
            let _ = this.update(cx, |view, cx| {
                view.share_stopped(&share_key, share, result, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Shows how a stop ended in the open dialog, or, when that closed
    /// meanwhile, a failure in the window.
    fn share_stopped(
        &mut self,
        share_key: &str,
        share: Uuid,
        result: Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        let dialog = self
            .menu
            .remote_share
            .as_mut()
            .filter(|dialog| dialog.share_key == share_key);
        match (dialog, result) {
            (Some(dialog), Ok(())) => {
                dialog.busy = BusyState::Idle;
                // A list read before the stop would bring the share back.
                dialog.drop_list();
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
                // One reopened while this ran may not have its list yet.
                if dialog.live.is_listed() {
                    dialog.note_active(cx);
                } else {
                    self.refresh_share_list(cx);
                }
            }
            (Some(dialog), Err(error)) => {
                dialog.busy = BusyState::Idle;
                dialog.error = Some(error);
            }
            (None, Err(error)) => {
                self.local_error = Some(fl!(
                    "remote-share-stop-failed",
                    error = crate::notifications::safe_text(&error, 240)
                ));
            }
            (None, Ok(())) => {}
        }
        cx.notify();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
