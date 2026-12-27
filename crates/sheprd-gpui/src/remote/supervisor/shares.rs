//! Which chats are shared now. This computer's daemon says so in its status;
//! until it next answers, and for shares other computers host, the share
//! dialog's own reading stands, for no longer than the shares themselves.

use super::{Health, Supervisor};
use gpui::{App, Task};
use std::{collections::BTreeMap, time::Duration};
use uuid::Uuid;

/// Shares of one pane, and when each expires.
pub(crate) type Expiries = BTreeMap<Uuid, u64>;

/// A pane's shares this computer's daemon hosts, as the dialog last read them.
#[derive(Default)]
struct Here {
    shares: Expiries,
    /// A status was asked for since, so its answer settles this one.
    asked: bool,
}

/// What the share dialog last read, by [`crate::remote::share_pane_key`].
#[derive(Default)]
pub(super) struct Shares {
    here: BTreeMap<String, Here>,
    /// Each pane's shares on another computer.
    elsewhere: BTreeMap<String, Expiries>,
    /// Panes the daemon stopped sharing, whose links are yet to go.
    ended: Vec<String>,
    expiry: Option<Task<()>>,
}

impl Shares {
    pub(super) fn asked(&mut self) {
        for share in self.here.values_mut() {
            share.asked = true;
        }
    }

    /// Lets go of the panes the daemon, asked since, no longer shares.
    /// Returns whether there were any.
    pub(super) fn answered(&mut self, health: &Health) -> bool {
        let Health::Running(status) = health else {
            return false;
        };
        let ended: Vec<String> = self
            .here
            .iter()
            .filter(|(pane, share)| share.asked && !status.shares.contains_key(*pane))
            .map(|(pane, _)| pane.clone())
            .collect();
        for pane in &ended {
            self.here.remove(pane);
        }
        let any = !ended.is_empty();
        self.ended.extend(ended);
        any
    }
}

impl Supervisor {
    pub(crate) fn is_pane_shared(pane: &str, cx: &App) -> bool {
        cx.try_global::<Self>().is_some_and(|supervisor| {
            let now = crate::remote::now_ms();
            let shares = &supervisor.shares;
            let lasts = |shares: &Expiries| shares.values().any(|expires| *expires > now);
            supervisor.viewers(pane).is_some()
                || (supervisor.config.enabled
                    && shares
                        .here
                        .get(pane)
                        .is_some_and(|here| lasts(&here.shares)))
                || shares.elsewhere.get(pane).is_some_and(lasts)
        })
    }

    /// How many guests read `pane`'s share now, from this computer's
    /// daemon's last status; `None` when it does not share the pane, or is
    /// older than the count. A share hosted on another computer has none.
    pub(crate) fn pane_viewers(pane: &str, cx: &App) -> Option<usize> {
        cx.try_global::<Self>()?.viewers(pane)
    }

    pub(super) fn viewers(&self, pane: &str) -> Option<usize> {
        match &self.health {
            Health::Running(status) => status.shares.get(pane).copied(),
            _ => None,
        }
    }

    /// Replaces what is known of `pane`'s shares, hosted here and elsewhere,
    /// with what their hosts just listed.
    pub(crate) fn set_pane_shares(cx: &mut App, pane: &str, here: Expiries, elsewhere: Expiries) {
        if !cx.has_global::<Self>() {
            return;
        }
        let supervisor = cx.global_mut::<Self>();
        if here.is_empty() {
            supervisor.shares.here.remove(pane);
            supervisor.unshare(pane);
        } else {
            let here = Here {
                shares: here,
                asked: false,
            };
            supervisor.shares.here.insert(pane.to_owned(), here);
        }
        if elsewhere.is_empty() {
            supervisor.shares.elsewhere.remove(pane);
        } else {
            let known = &mut supervisor.shares.elsewhere;
            known.insert(pane.to_owned(), elsewhere);
        }
        Self::arm_share_expiry(cx);
    }

    /// Adds a share just made to those `pane` has.
    pub(crate) fn share_started(
        cx: &mut App,
        pane: &str,
        share: Uuid,
        expires_ms: u64,
        is_here: bool,
    ) {
        if !cx.has_global::<Self>() {
            return;
        }
        let shares = &mut cx.global_mut::<Self>().shares;
        if is_here {
            let here = shares.here.entry(pane.to_owned()).or_default();
            here.shares.insert(share, expires_ms);
            here.asked = false;
        } else {
            let elsewhere = shares.elsewhere.entry(pane.to_owned()).or_default();
            elsewhere.insert(share, expires_ms);
        }
        Self::arm_share_expiry(cx);
    }

    /// Takes away one stopped share, leaving any other `pane` has by now.
    pub(crate) fn share_stopped(cx: &mut App, pane: &str, share: Uuid) {
        if !cx.has_global::<Self>() {
            return;
        }
        let supervisor = cx.global_mut::<Self>();
        if let Some(here) = supervisor.shares.here.get_mut(pane)
            && here.shares.remove(&share).is_some()
            && here.shares.is_empty()
        {
            supervisor.shares.here.remove(pane);
            supervisor.unshare(pane);
        }
        if let Some(elsewhere) = supervisor.shares.elsewhere.get_mut(pane) {
            elsewhere.remove(&share);
            if elsewhere.is_empty() {
                supervisor.shares.elsewhere.remove(pane);
            }
        }
        Self::arm_share_expiry(cx);
    }

    /// Forgets that the last status had `pane` shared, which would show it
    /// until the next.
    fn unshare(&mut self, pane: &str) {
        if let Health::Running(status) = &mut self.health {
            status.shares.remove(pane);
        }
    }

    /// Drops the links of the chats a status just said are shared no more.
    pub(super) fn forget_ended_shares(cx: &mut App) {
        for pane in std::mem::take(&mut cx.global_mut::<Self>().shares.ended) {
            crate::remote::share::forget_ended(&pane, cx);
        }
    }

    /// Redraws when the next share hosted elsewhere expires: no status from
    /// here will say so.
    fn arm_share_expiry(cx: &mut App) {
        let elsewhere = &cx.global::<Self>().shares.elsewhere;
        let next = elsewhere.values().flat_map(Expiries::values).min().copied();
        let task = next.map(|at| {
            let left = Duration::from_millis(at.saturating_sub(crate::remote::now_ms()));
            cx.spawn(async move |cx| {
                cx.background_executor().timer(left).await;
                cx.update(|cx| {
                    cx.global_mut::<Self>()
                        .shares
                        .elsewhere
                        .retain(|_, shares| {
                            shares.retain(|_, expires| *expires > at);
                            !shares.is_empty()
                        });
                    cx.refresh_windows();
                    Self::arm_share_expiry(cx);
                });
            })
        });
        cx.global_mut::<Self>().shares.expiry = task;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
