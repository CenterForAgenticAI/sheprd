//! Whether a sign-in has been used since it loaded, so one nothing reads
//! with can be offered for signing out. A credential is used once a GraphQL
//! or REST request the app needed was sent with it; checking the sign-in
//! itself does not count. No credentials are retained, only their digests.

use crate::Profile;
use secrecy::{ExposeSecret, SecretString};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};

/// A sign-in is called unused only after this long without a request, so
/// features that read now and then have had their turn.
pub const UNUSED_AFTER: Duration = Duration::from_secs(60 * 60);

/// The log context of the query that loads an additional account's
/// organizations: part of checking the sign-in, so not a use of it.
pub(crate) const ORGANIZATIONS: &str = "organizations";

const CAPACITY: usize = 128;
static USED: Mutex<VecDeque<[u8; 32]>> = Mutex::new(VecDeque::new());

fn key(token: &SecretString) -> [u8; 32] {
    Sha256::digest(token.expose_secret().as_bytes()).into()
}

/// Records that a request the app needed is being sent with `token`.
pub(crate) fn mark_used(token: &SecretString) {
    let key = key(token);
    let Ok(mut used) = USED.lock() else { return };
    if used.contains(&key) {
        return;
    }
    if used.len() == CAPACITY {
        used.pop_front();
    }
    used.push_back(key);
}

/// Nonblocking, as the UI thread polls it; `None` while a worker writes.
pub(crate) fn is_used(token: &SecretString) -> Option<bool> {
    Some(USED.try_lock().ok()?.contains(&key(token)))
}

/// One account slot's use since its login was first seen. Outlives a token
/// refresh, which replaces the credential but not who is signed in.
#[derive(Debug, Default)]
pub(crate) struct Idle {
    seen: Option<(String, Instant)>,
    used: bool,
}

impl Idle {
    pub(crate) fn observe(&mut self, profile: Option<&Profile>, now: Instant) {
        let Some(profile) = profile else {
            *self = Self::default();
            return;
        };
        if self
            .seen
            .as_ref()
            .is_none_or(|(login, _)| *login != profile.login)
        {
            *self = Self {
                seen: Some((profile.login.clone(), now)),
                used: false,
            };
        }
        // An unreadable answer counts as used until the next look, never as
        // unused.
        if !self.used && is_used(&profile.token) == Some(true) {
            self.used = true;
        }
    }

    pub(crate) fn unused(&self, now: Instant) -> bool {
        !self.used
            && self
                .seen
                .as_ref()
                .is_some_and(|(_, since)| now.saturating_duration_since(*since) >= UNUSED_AFTER)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn profile(token: &str) -> Profile {
        let mut profile = crate::Auth::connected_fixture().profile.unwrap();
        profile.token = Arc::new(token.into());
        profile
    }

    #[test]
    fn only_a_sign_in_long_without_a_request_is_unused() {
        let start = Instant::now();
        let later = start + UNUSED_AFTER;
        let mut idle = Idle::default();
        assert!(!idle.unused(later), "nobody is signed in");
        idle.observe(Some(&profile("idle-quiet")), start);
        assert!(!idle.unused(start), "it was only just seen");
        assert!(idle.unused(later));
        idle.observe(None, later);
        assert!(!idle.unused(later + UNUSED_AFTER));
    }

    /// Waits out another test's hold on the tracker.
    fn used(token: &SecretString) -> bool {
        loop {
            if let Some(used) = is_used(token) {
                return used;
            }
        }
    }

    /// Through the real request path; nothing listens at the address, and a
    /// request counts once it is sent, whatever comes back.
    #[test]
    fn loading_organizations_is_not_use_but_a_lookup_is() {
        let token = "idle-organizations";
        crate::http::fake_graphql(token, "http://127.0.0.1:1/graphql".into());
        let profile = crate::device::with_organizations(
            profile(token),
            crate::device::InstallationOrganizations::Unavailable,
        );
        assert!(!used(&profile.token));
        let server = crate::ServerToken {
            server: profile.server.clone(),
            token: profile.token.clone(),
        };
        let answer = crate::graphql(
            "pull_request",
            &server,
            "query { viewer { login } }",
            serde_json::json!({}),
            Duration::from_secs(5),
            || false,
            &mut None,
        );
        assert!(answer.is_err());
        assert!(used(&profile.token));
    }

    #[test]
    fn a_request_since_the_last_poll_keeps_the_sign_in() {
        let start = Instant::now();
        let later = start + UNUSED_AFTER;
        let mut auth = crate::Auth::connected_fixture();
        let token = Arc::new(SecretString::from("idle-late"));
        auth.profile.as_mut().unwrap().token = token.clone();
        auth.seed_unused(start);
        while !auth.still_unused(later) {}
        mark_used(&token);
        assert!(auth.unused(later), "as last polled");
        assert!(!auth.still_unused(later));
    }

    #[test]
    fn use_survives_a_token_refresh_but_not_another_login() {
        let start = Instant::now();
        let later = start + UNUSED_AFTER;
        let mut idle = Idle::default();
        mark_used(&"idle-first".into());
        // Another test may hold the lock for a moment.
        while !idle.used {
            idle.observe(Some(&profile("idle-first")), start);
        }
        idle.observe(Some(&profile("idle-refreshed")), later);
        assert!(!idle.unused(later));
        let mut other = profile("idle-other");
        other.login = "someone-else".into();
        idle.observe(Some(&other), later);
        assert!(idle.unused(later + UNUSED_AFTER));
    }
}
