//! Every signed-in GitHub account's last reported allowance, for Settings and
//! `sheprd pr quota`.

use crate::SheprdWindow;
use crate::control::protocol::hosts::AccountQuota;
use sheprd_github::quota::Quota;

impl SheprdWindow {
    /// One entry a login, the main account first. Reads cached state only.
    pub(crate) fn github_quotas(&self) -> Vec<AccountQuota> {
        let now = std::time::Instant::now();
        let mut accounts: Vec<AccountQuota> = Vec::new();
        for auth in self.github_auths().take(128) {
            let Some(profile) = &auth.profile else {
                continue;
            };
            let observed = AccountQuota {
                login: profile.login.clone(),
                // Another program here may have heard of a spent allowance
                // this one has not.
                quota: tighter(
                    auth.quota(),
                    sheprd_github::quota::tightest(&profile.server.account_name(&profile.login)),
                ),
                retry_after_seconds: self
                    .github_rate_limit_wait(auth, now)
                    .map(|wait| wait.as_secs().max(1)),
            };
            if let Some(account) = accounts
                .iter_mut()
                .find(|account| account.login == profile.login)
            {
                // One login can have several credentials. Prefer the allowance
                // GitHub refuses requests for, then a known observation from the
                // latest quota window, then the furthest consumption within that
                // window. Keep the whole observation; never sum shared usage.
                account.quota =
                    account
                        .quota
                        .into_iter()
                        .chain(observed.quota)
                        .max_by_key(|quota| {
                            (
                                quota.retry_after(chrono::Utc::now()).is_some(),
                                quota.reset,
                                quota.used,
                                std::cmp::Reverse(quota.remaining),
                                quota.limit,
                            )
                        });
                account.retry_after_seconds = account
                    .retry_after_seconds
                    .max(observed.retry_after_seconds);
            } else {
                accounts.push(observed);
            }
        }
        accounts
    }
}

/// The one of two observations of an account that runs out first.
fn tighter(own: Option<Quota>, shared: Option<Quota>) -> Option<Quota> {
    let Some(own) = own else { return shared };
    let now = chrono::Utc::now();
    let current = shared.filter(|shared| shared.reset.is_some_and(|reset| reset > now));
    Some(match current {
        Some(shared)
            if shared.remaining < own.remaining || own.reset.is_none_or(|reset| reset <= now) =>
        {
            shared
        }
        _ => own,
    })
}
