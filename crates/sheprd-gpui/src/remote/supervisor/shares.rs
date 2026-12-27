//! Which chats are shared now. This computer's daemon says so in its status;
//! until it next answers, and for shares other computers host, the share
//! dialog's own reading stands, for no longer than the shares themselves.

use super::{Health, Supervisor};
use gpui::{App, Task};
use std::{collections::BTreeMap, time::Duration};

/// A share this computer's daemon hosts, as the dialog last read it.
struct Here {
    expires_ms: u64,
    /// A status was asked for since, so its answer settles this one.
    asked: bool,
}

/// What the share dialog last read, by [`crate::remote::share_pane_key`].
#[derive(Default)]
pub(super) struct Shares {
    here: BTreeMap<String, Here>,
    /// When the last share each pane has on another computer expires.
    elsewhere: BTreeMap<String, u64>,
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
            supervisor.viewers(pane).is_some()
                || (supervisor.config.enabled
                    && shares
                        .here
                        .get(pane)
                        .is_some_and(|share| share.expires_ms > now))
                || shares
                    .elsewhere
                    .get(pane)
                    .is_some_and(|expires| *expires > now)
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

    /// Notes when `pane`'s last shares hosted here and elsewhere expire;
    /// `None` for those it has none of.
    pub(crate) fn set_pane_shares(
        cx: &mut App,
        pane: &str,
        here: Option<u64>,
        elsewhere: Option<u64>,
    ) {
        if !cx.has_global::<Self>() {
            return;
        }
        let supervisor = cx.global_mut::<Self>();
        if here.is_none()
            && let Health::Running(status) = &mut supervisor.health
        {
            // Stopped since the last status, which would show it until the next.
            status.shares.remove(pane);
        }
        let shares = &mut supervisor.shares;
        match here {
            Some(expires_ms) => shares.here.insert(
                pane.to_owned(),
                Here {
                    expires_ms,
                    asked: false,
                },
            ),
            None => shares.here.remove(pane),
        };
        match elsewhere {
            Some(expires_ms) => shares.elsewhere.insert(pane.to_owned(), expires_ms),
            None => shares.elsewhere.remove(pane),
        };
        Self::arm_share_expiry(cx);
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
        let next = cx.global::<Self>().shares.elsewhere.values().min().copied();
        let task = next.map(|at| {
            let left = Duration::from_millis(at.saturating_sub(crate::remote::now_ms()));
            cx.spawn(async move |cx| {
                cx.background_executor().timer(left).await;
                cx.update(|cx| {
                    cx.global_mut::<Self>()
                        .shares
                        .elsewhere
                        .retain(|_, expires| *expires > at);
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
