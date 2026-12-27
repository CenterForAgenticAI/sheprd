//! GitHub sign-ins nothing reads with: a saved device's own and additional
//! accounts' that no request used for a while. The main account is never
//! one, since every other falls back to it.

use crate::SheprdWindow;
use gpui::Context;
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SignIn {
    /// A saved SSH device's own account, by endpoint ID.
    Host(String),
    /// An additional or Enterprise account, by its config ID.
    Account(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UnusedSignIn {
    pub(crate) sign_in: SignIn,
    pub(crate) login: String,
    /// The device or Enterprise server it belongs to.
    pub(crate) place: Option<String>,
}

impl SheprdWindow {
    /// In device order, then config order.
    pub(crate) fn unused_github_sign_ins(&self, now: Instant) -> Vec<UnusedSignIn> {
        let hosts = self.endpoints.iter().filter_map(|endpoint| {
            let auth = self.menu.github_hosts.get(&endpoint.id)?;
            Some((
                SignIn::Host(endpoint.id.clone()),
                auth,
                Some(endpoint.label.clone()),
            ))
        });
        let accounts = self.menu.github_accounts.iter().map(|account| {
            (
                SignIn::Account(account.id.clone()),
                &account.auth,
                account
                    .server
                    .is_enterprise()
                    .then(|| account.server.host().to_owned()),
            )
        });
        hosts
            .chain(accounts)
            .filter(|(_, auth, _)| auth.unused(now))
            .filter_map(|(sign_in, auth, place)| {
                Some(UnusedSignIn {
                    sign_in,
                    login: auth.profile.as_ref()?.login.clone(),
                    place,
                })
            })
            .collect()
    }

    /// Signs out the `confirmed` ones, except any used since they were
    /// listed. An additional account keeps its entry, so it can sign in again.
    pub(crate) fn sign_out_unused_github(
        &mut self,
        confirmed: &[UnusedSignIn],
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        let unused = self.unused_github_sign_ins(now);
        let mut count = 0usize;
        for entry in confirmed.iter().filter(|entry| unused.contains(entry)) {
            let auth = match &entry.sign_in {
                SignIn::Host(id) => self.menu.github_hosts.get_mut(id),
                SignIn::Account(id) => self
                    .menu
                    .github_accounts
                    .iter_mut()
                    .find(|account| &account.id == id)
                    .map(|account| &mut account.auth),
            };
            if let Some(auth) = auth.filter(|auth| auth.still_unused(now)) {
                auth.sign_out();
                count += 1;
            }
        }
        if count == 0 {
            return;
        }
        tracing::info!(
            category = "github_accounts",
            count,
            "Signed out unused GitHub accounts"
        );
        self.menu.pr_cache.clear();
        self.menu.pr.clear();
        cx.notify();
    }
}
