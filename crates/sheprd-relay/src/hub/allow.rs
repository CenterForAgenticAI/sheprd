//! The hub's rate limits: whether an address may do one thing more now.
//! Every one but the dials' counts its own refusals; a dial past its rate
//! may still go through ([`crate::broker::dial`]), so its callers do.

use super::Hub;
use crate::{bucket::Outcome, metrics::RateLimited};
use std::{
    net::IpAddr,
    time::{Duration, Instant},
};

/// The least time between two warnings about owners' dial bursts.
const OWNER_WARNING: Duration = Duration::from_secs(60);

impl Hub {
    /// `outcome`, counted against `limit` when it is a refusal.
    pub(super) fn counted(&self, outcome: Outcome, limit: RateLimited) -> Outcome {
        if outcome != Outcome::Allowed {
            self.metrics.signals.rate_limited(limit);
        }
        outcome
    }

    /// Whether `address` may start another dial now.
    pub fn allow_dial(&self, address: IpAddr) -> Outcome {
        self.dials.check(address)
    }

    /// Whether a dial past the dial rate from `address` may still have its
    /// proof checked: not once it has had too many refused. This bounds
    /// the signature work past the rate without a ban, which would tell the
    /// caller the key it forged for is named. Every refusal spends from it,
    /// named key or not, so what it has left tells nothing either; only an
    /// owner's dial that goes through spends nothing. Only an address that
    /// spent its own budget is held back: a table full of others' leaves
    /// a new one as it was, so a flood from many addresses cannot close
    /// this room to every owner.
    #[must_use]
    pub fn may_prove_past_rate(&self, address: IpAddr) -> bool {
        self.forged.peek(address) != Outcome::Limited
    }

    /// A dial past the dial rate from `address` was refused.
    pub fn refused_past_rate(&self, address: IpAddr) {
        let _ = self.forged.check(address);
    }

    /// An owner's dial went past the dial rate on a private relay, which
    /// lets it through ([`crate::broker::dial`]). Warns at most once a
    /// minute, with how many did since, so a device stuck reconnecting
    /// shows in the log without flooding it. Like every line, it names no
    /// address.
    pub fn owner_burst(&self) {
        let mut bursts = match self.owner_bursts.lock() {
            Ok(bursts) => bursts,
            Err(poisoned) => poisoned.into_inner(),
        };
        bursts.0 = bursts.0.saturating_add(1);
        let now = Instant::now();
        if bursts
            .1
            .is_some_and(|warned| now.saturating_duration_since(warned) < OWNER_WARNING)
        {
            return;
        }
        let dials = std::mem::take(&mut bursts.0);
        bursts.1 = Some(now);
        drop(bursts);
        tracing::warn!(
            dials,
            per_minute = self.limits.dials_per_minute,
            "an owner's devices dialed past the dial rate; let through"
        );
    }

    /// Whether `address` may start another listen now.
    pub fn allow_listen(&self, address: IpAddr) -> Outcome {
        self.counted(self.listens.check(address), RateLimited::Listen)
    }

    /// Whether `address` may publish or delete a static snapshot now.
    pub fn allow_static_publish(&self, address: IpAddr) -> Outcome {
        self.counted(
            self.static_publishes.check(address),
            RateLimited::StaticShare,
        )
    }

    /// Whether `address` may start another QUIC connection now.
    pub fn allow_connect(&self, address: IpAddr) -> Outcome {
        self.counted(self.connects.check(address), RateLimited::Connect)
    }
}
